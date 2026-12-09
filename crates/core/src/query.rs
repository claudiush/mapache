use crate::value::Unit;
use crate::{DataSet, OsmId, OsmType, Prim};

#[derive(Clone, Debug)]
pub struct Pattern {
    pub written: String,
    pub re: regex::Regex,
}

impl PartialEq for Pattern {
    fn eq(&self, o: &Pattern) -> bool {
        self.written == o.written
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Exact(String),
    Glob(KeyPattern),
}

#[derive(Clone, Debug)]
pub struct KeyPattern {
    pub written: String,
    pub re: regex::Regex,
    ends: Ends,
}

#[derive(Clone, Debug)]
enum Ends {
    Start(String),
    End(String),
    Other,
}

impl PartialEq for KeyPattern {
    fn eq(&self, o: &KeyPattern) -> bool {
        self.written == o.written
    }
}

impl KeyPattern {
    fn matches(&self, key: &str) -> bool {
        match &self.ends {
            Ends::Start(s) => key.starts_with(s.as_str()),
            Ends::End(s) => key.ends_with(s.as_str()),
            Ends::Other => self.re.is_match(key),
        }
    }
}

impl Key {
    pub fn parse(w: &str) -> Result<Key, String> {
        if w.contains('"') || !w.contains('*') {
            return Ok(Key::Exact(unquote(w)));
        }
        let body = w.split('*').map(regex_literal).collect::<Vec<_>>().join(".*");
        let re = regex::Regex::new(&format!("^{body}$")).map_err(|e| format!("bad key {w:?}: {e}"))?;
        let ends = match w.split_once('*') {
            Some((start, "")) if !start.contains('*') => Ends::Start(start.to_string()),
            Some(("", end)) if !end.contains('*') => Ends::End(end.to_string()),
            _ => Ends::Other,
        };
        Ok(Key::Glob(KeyPattern { written: w.to_string(), re, ends }))
    }

    pub fn text(&self) -> &str {
        match self {
            Key::Exact(k) => k,
            Key::Glob(g) => &g.written,
        }
    }

    pub fn matches(&self, key: &str) -> bool {
        match self {
            Key::Exact(k) => k == key,
            Key::Glob(g) => g.matches(key),
        }
    }
}

fn contains_folded(v: &str, lower: &str) -> bool {
    if v.is_ascii() {
        let (v, x) = (v.as_bytes(), lower.as_bytes());
        lower.is_ascii() && (x.is_empty() || v.windows(x.len()).any(|w| w.eq_ignore_ascii_case(x)))
    } else {
        v.to_lowercase().contains(lower)
    }
}

impl From<&str> for Key {
    fn from(k: &str) -> Key {
        Key::Exact(k.to_string())
    }
}

impl From<String> for Key {
    fn from(k: String) -> Key {
        Key::Exact(k)
    }
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Key::Exact(k) => write!(f, "{}", written(k)),
            Key::Glob(g) => write!(f, "{}", g.written),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Gt,
    Ge,
    Lt,
    Le,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Version,
    Changeset,
    Timestamp,
    Nodes,
    Ways,
}

impl Count {
    const ALL: [Count; 5] = [Count::Version, Count::Changeset, Count::Timestamp, Count::Nodes, Count::Ways];

    fn name(self) -> &'static str {
        match self {
            Count::Version => "version",
            Count::Changeset => "changeset",
            Count::Timestamp => "timestamp",
            Count::Nodes => "nodes",
            Count::Ways => "ways",
        }
    }

    fn of(self, ds: &DataSet, p: Prim) -> Option<i64> {
        let known = |n: i64| (n > 0).then_some(n);
        match (self, p) {
            (Count::Version, _) => known(ds.meta(p).version as i64),
            (Count::Changeset, _) => known(ds.meta(p).changeset as i64),
            (Count::Timestamp, _) => known(ds.meta(p).timestamp),
            (Count::Nodes, Prim::Way(w)) => Some(ds.way(w).nodes.len() as i64),
            (Count::Ways, Prim::Node(n)) => Some(ds.parent_ways(n).len() as i64),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Range {
    pub lo: Option<i64>,
    pub hi: Option<i64>,
    pub written: String,
}

impl Range {
    fn parse(of: Count, w: &str) -> Result<Range, String> {
        let (op, v) = [">=", "<=", ">", "<"].iter().find_map(|op| w.strip_prefix(op).map(|v| (*op, v))).unwrap_or(("", w));
        let (start, end) = if of == Count::Timestamp {
            crate::timestamp::period(v).ok_or_else(|| format!("not a date in {}:{w} (2020, 2020-05 or 2020-05-17)", of.name()))?
        } else {
            let n: i64 = v.parse().ok().filter(|n| *n >= 0).ok_or_else(|| format!("not a number in {}:{w}", of.name()))?;
            (n, n + 1)
        };
        let (lo, hi) = match op {
            ">" => (Some(end), None),
            ">=" => (Some(start), None),
            "<" => (None, Some(start)),
            "<=" => (None, Some(end)),
            _ => (Some(start), Some(end)),
        };
        Ok(Range { lo, hi, written: w.to_string() })
    }

    fn holds(&self, n: i64) -> bool {
        self.lo.is_none_or(|lo| n >= lo) && self.hi.is_none_or(|hi| n < hi)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Within {
    Way,
    Relation,
    RelationWhere(Box<Term>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    Has(Key),
    Lacks(Key),
    Eq(Key, Vec<String>),
    Ne(Key, Vec<String>),
    NotContains(Key, String),
    NotRegex(Key, Pattern),
    Contains(Key, String),
    Regex(Key, Pattern),
    Compare { key: Key, abs: bool, op: Op, value: f64, unit: Option<Unit> },
    Type(OsmType),
    Closed,
    Untagged,
    Only(Vec<String>),
    In { within: Within, negated: bool },
    Modified,
    New,
    Id(OsmId),
    User { name: String, negated: bool },
    Count { of: Count, range: Range, negated: bool },
}

fn raw_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let (mut regex, mut escaped) = (false, false);
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if regex {
            cur.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '/' {
                let ends_at = |j: usize| chars.get(j).is_none_or(|n| n.is_whitespace());
                regex = !(ends_at(i + 1) || (chars.get(i + 1) == Some(&'i') && ends_at(i + 2)));
            }
            continue;
        }
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            '/' if !quoted && cur.ends_with('~') => {
                regex = true;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn unquote(s: &str) -> String {
    s.replace('"', "")
}

fn object_id(w: &str) -> Option<OsmId> {
    let digits = w.get(1..)?;
    let number = digits.strip_prefix('-').unwrap_or(digits);
    (w.starts_with(['n', 'w', 'r']) && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| w.parse().ok()).flatten()
}

fn find_outside(s: &str, pat: &[char]) -> Option<usize> {
    let mut quoted = false;
    for (i, c) in s.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && pat.contains(&c) {
            return Some(i);
        }
    }
    None
}

impl Term {
    pub fn parse(word: &str) -> Result<Term, String> {
        let w = word.trim();
        if w.is_empty() {
            return Err("empty condition".into());
        }
        match w {
            "modified" => return Ok(Term::Modified),
            "new" => return Ok(Term::New),
            "closed" => return Ok(Term::Closed),
            "untagged" => return Ok(Term::Untagged),
            _ => {}
        }
        if let Some(id) = object_id(w) {
            return Ok(Term::Id(id));
        }
        let (negated, bare) = match w.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, w),
        };
        if let Some(name) = bare.strip_prefix("user:") {
            let name = unquote(name);
            if name.is_empty() {
                return Err(format!("no user name in {w:?}"));
            }
            return Ok(Term::User { name, negated });
        }
        if let Some((of, v)) = Count::ALL.iter().find_map(|c| bare.strip_prefix(c.name()).and_then(|r| r.strip_prefix(':')).map(|v| (*c, v))) {
            return Ok(Term::Count { of, range: Range::parse(of, v)?, negated });
        }
        if let Some(ty) = w.strip_prefix("type:") {
            return Ok(Term::Type(OsmType::parse(ty).ok_or_else(|| format!("unknown type: {ty}"))?));
        }
        if let Some(keys) = w.strip_prefix("only:") {
            let keys: Vec<String> = keys.split(',').map(|k| unquote(k.trim())).filter(|k| !k.is_empty()).collect();
            return Ok(Term::Only(keys));
        }
        let (negated, inner) = match (w.strip_prefix("-in:"), w.strip_prefix("in:")) {
            (Some(r), _) => (true, Some(r)),
            (_, Some(r)) => (false, Some(r)),
            _ => (false, None),
        };
        if let Some(r) = inner {
            let within = match r {
                "way" => Within::Way,
                "relation" => Within::Relation,
                r => Within::RelationWhere(Box::new(Term::parse(r)?)),
            };
            return Ok(Term::In { within, negated });
        }
        let empty_key = || format!("empty key in condition {w:?}");
        if let Some(i) = find_outside(w, &['>', '<']) {
            let (k, rest) = w.split_at(i);
            let (op, n) = match rest {
                r if r.starts_with(">=") => (Op::Ge, &r[2..]),
                r if r.starts_with("<=") => (Op::Le, &r[2..]),
                r if r.starts_with('>') => (Op::Gt, &r[1..]),
                r => (Op::Lt, &r[1..]),
            };
            let k = k.trim();
            let (k, abs) = match k.strip_prefix('|').and_then(|x| x.strip_suffix('|')) {
                Some(inner) => (inner.trim(), true),
                None => (k, false),
            };
            if unquote(k).is_empty() {
                return Err(empty_key());
            }
            let (value, unit) = crate::value::threshold(&unquote(n)).ok_or_else(|| format!("not a number in condition {w:?}"))?;
            return Ok(Term::Compare { key: Key::parse(k)?, abs, op, value, unit });
        }
        if let Some(i) = w.find("!=") {
            let (k, v) = (&w[..i], &w[i + 2..]);
            if unquote(k).is_empty() {
                return Err(empty_key());
            }
            let vs: Vec<String> = if v.starts_with('"') { vec![unquote(v)] } else { v.split('|').map(|x| x.trim().to_string()).collect() };
            return if vs.iter().any(String::is_empty) && vs.len() > 1 { Err(format!("empty value in condition {w:?}")) } else { Ok(Term::Ne(Key::parse(k)?, vs)) };
        }
        if let Some(i) = find_outside(w, &['~']) {
            let negated = i > 0 && w[..i].ends_with('!');
            let (k, v) = (&w[..if negated { i - 1 } else { i }], &w[i + 1..]);
            if unquote(k).is_empty() {
                return Err(empty_key());
            }
            if negated {
                return match Term::parse(&format!("{k}~{v}"))? {
                    Term::Regex(k, pat) => Ok(Term::NotRegex(k, pat)),
                    Term::Contains(k, v) => Ok(Term::NotContains(k, v)),
                    _ => Err(format!("bad condition {w:?}")),
                };
            }
            if let Some(body) = v.strip_prefix('/') {
                let (body, any_case) = match (body.strip_suffix("/i"), body.strip_suffix('/')) {
                    (Some(b), _) => (b, true),
                    (_, Some(b)) => (b, false),
                    _ => return Err(format!("a regular expression ends with / in {w:?}")),
                };
                let re = regex::Regex::new(&if any_case { format!("(?i){body}") } else { body.to_string() }).map_err(|e| format!("bad regular expression in {w:?}: {e}"))?;
                return Ok(Term::Regex(Key::parse(k)?, Pattern { written: v.to_string(), re }));
            }
            return Ok(Term::Contains(Key::parse(k)?, unquote(v).to_lowercase()));
        }
        if let Some(i) = find_outside(w, &['=']) {
            let (k, v) = (&w[..i], &w[i + 1..]);
            if unquote(k).is_empty() {
                return Err(empty_key());
            }
            if unquote(k).starts_with('-') {
                return Err(format!("bad condition {w:?}"));
            }
            if v == "*" {
                return Ok(Term::Has(Key::parse(k)?));
            }
            let vs: Vec<String> = if v.starts_with('"') { vec![unquote(v)] } else { v.split('|').map(|x| x.trim().to_string()).collect() };
            return if vs.iter().any(String::is_empty) { Err(format!("empty value in condition {w:?}")) } else { Ok(Term::Eq(Key::parse(k)?, vs)) };
        }
        if let Some(k) = w.strip_prefix('-') {
            let k = k.trim();
            return if unquote(k).is_empty() { Err(format!("bad condition {w:?}")) } else { Ok(Term::Lacks(Key::parse(k)?)) };
        }
        Ok(Term::Has(Key::parse(w)?))
    }

    pub fn on_key(&self) -> Option<&Key> {
        match self {
            Term::Has(k) | Term::Lacks(k) | Term::Eq(k, _) | Term::Ne(k, _) | Term::Contains(k, _) | Term::Regex(k, _) | Term::NotContains(k, _) | Term::NotRegex(k, _) | Term::Compare { key: k, .. } => Some(k),
            _ => None,
        }
    }

    pub fn key(&self) -> Option<&str> {
        match self.on_key()? {
            Key::Exact(k) => Some(k),
            Key::Glob(_) => None,
        }
    }

    pub fn required_key(&self) -> Option<&str> {
        if self.negative() { None } else { self.key() }
    }

    fn negative(&self) -> bool {
        matches!(self, Term::Lacks(_) | Term::Ne(..) | Term::NotContains(..) | Term::NotRegex(..))
    }

    fn passes(&self, v: &str) -> bool {
        match self {
            Term::Has(_) | Term::Lacks(_) => true,
            Term::Eq(_, vs) | Term::Ne(_, vs) => vs.iter().any(|x| x == v),
            Term::Contains(_, x) | Term::NotContains(_, x) => contains_folded(v, x),
            Term::Regex(_, pat) | Term::NotRegex(_, pat) => pat.re.is_match(v),
            Term::Compare { abs, op, value, unit, .. } => crate::value::number(v, *unit).is_some_and(|n| {
                let n = if *abs { n.abs() } else { n };
                match op {
                    Op::Gt => n > *value,
                    Op::Ge => n >= *value,
                    Op::Lt => n < *value,
                    Op::Le => n <= *value,
                }
            }),
            _ => false,
        }
    }

    pub fn key_on<'a>(&'a self, ds: &'a DataSet, p: Prim) -> Option<&'a str> {
        match self.on_key()? {
            Key::Exact(k) => Some(k),
            g @ Key::Glob(_) => ds.tags(p).iter().map(|&(k, v)| (ds.str(k), ds.str(v))).find(|&(k, v)| g.matches(k) && self.passes(v)).map(|(k, _)| k),
        }
    }

    pub fn holds(&self, ds: &DataSet, p: Prim) -> bool {
        match self {
            Term::Type(ty) => ds.osm_id(p).kind == *ty,
            Term::Closed => matches!(p, Prim::Way(w) if ds.way(w).is_closed()),
            Term::Untagged => ds.tags(p).is_empty(),
            Term::Only(keys) => ds.tags(p).iter().all(|(k, _)| keys.iter().any(|x| x == ds.str(*k))),
            Term::In { within, negated } => {
                let inside = match within {
                    Within::Way => matches!(p, Prim::Node(n) if !ds.is_standalone(n)),
                    Within::Relation => ds.relations_of(p).iter().any(|&r| ds.is_live(Prim::Relation(r))),
                    Within::RelationWhere(t) => ds.relations_of(p).iter().any(|&r| ds.is_live(Prim::Relation(r)) && t.holds(ds, Prim::Relation(r))),
                };
                inside != *negated
            }
            Term::Modified => {
                let edited = |q: Prim| ds.meta(q).is_edited();
                edited(p) || matches!(p, Prim::Way(w) if ds.way(w).nodes.iter().any(|&n| edited(Prim::Node(n))))
            }
            Term::New => ds.meta(p).is_new(),
            Term::Id(id) => ds.osm_id(p) == *id,
            Term::User { name, negated } => {
                let user = ds.meta(p).user;
                (user != crate::Sym::EMPTY && ds.str(user) == name) != *negated
            }
            Term::Count { of, range, negated } => of.of(ds, p).is_some_and(|n| range.holds(n)) != *negated,
            _ => {
                let Some(k) = self.on_key() else { return false };
                let some = match k {
                    Key::Exact(k) => ds.tag(p, k).is_some_and(|v| self.passes(v)),
                    Key::Glob(_) => self.key_on(ds, p).is_some(),
                };
                some != self.negative()
            }
        }
    }
}

fn written(s: &str) -> String {
    if s.is_empty() || s.contains(|c: char| c.is_whitespace() || "\"|=~<>!*".contains(c)) { format!("\"{s}\"") } else { s.to_string() }
}

impl std::fmt::Display for Term {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Term::Has(k) => write!(f, "{k}"),
            Term::Lacks(k) => write!(f, "-{k}"),
            Term::Eq(k, vs) if vs.len() == 1 => write!(f, "{k}={}", written(&vs[0])),
            Term::Eq(k, vs) => write!(f, "{k}={}", vs.join("|")),
            Term::Ne(k, vs) if vs.len() == 1 => write!(f, "{k}!={}", written(&vs[0])),
            Term::Ne(k, vs) => write!(f, "{k}!={}", vs.join("|")),
            Term::NotContains(k, v) => write!(f, "{k}!~{}", written(v)),
            Term::NotRegex(k, pat) => write!(f, "{k}!~{}", pat.written),
            Term::Contains(k, v) => write!(f, "{k}~{}", written(v)),
            Term::Regex(k, pat) => write!(f, "{k}~{}", pat.written),
            Term::Compare { key, abs, op, value, unit } => {
                let key = if *abs { format!("|{key}|") } else { key.to_string() };
                let op = match op {
                    Op::Gt => ">",
                    Op::Ge => ">=",
                    Op::Lt => "<",
                    Op::Le => "<=",
                };
                let n = |x: f64| {
                    let s = format!("{x:.4}");
                    let s = s.trim_end_matches('0').trim_end_matches('.');
                    if s.is_empty() || s == "-" { "0".to_string() } else { s.to_string() }
                };
                let value = match unit {
                    None => n(*value),
                    Some(Unit::Ratio) => format!("{}%", n(value * 100.0)),
                    Some(Unit::Metre) => format!("{}m", n(*value)),
                    Some(Unit::Kmh) => format!("{}km/h", n(*value)),
                    Some(Unit::Tonne) => format!("{}t", n(*value)),
                    Some(Unit::Degree) => format!("{}°", n(*value)),
                };
                write!(f, "{key}{op}{value}")
            }
            Term::Type(ty) => write!(f, "type:{}", ty.name()),
            Term::Closed => write!(f, "closed"),
            Term::Untagged => write!(f, "untagged"),
            Term::Only(keys) => write!(f, "only:{}", keys.join(",")),
            Term::In { within, negated } => {
                let neg = if *negated { "-" } else { "" };
                match within {
                    Within::Way => write!(f, "{neg}in:way"),
                    Within::Relation => write!(f, "{neg}in:relation"),
                    Within::RelationWhere(t) => write!(f, "{neg}in:{t}"),
                }
            }
            Term::Modified => write!(f, "modified"),
            Term::New => write!(f, "new"),
            Term::Id(id) => write!(f, "{id}"),
            Term::User { name, negated } => {
                let neg = if *negated { "-" } else { "" };
                if name.contains(char::is_whitespace) { write!(f, "{neg}user:\"{name}\"") } else { write!(f, "{neg}user:{name}") }
            }
            Term::Count { of, range, negated } => write!(f, "{}{}:{}", if *negated { "-" } else { "" }, of.name(), range.written),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    groups: Vec<Vec<Term>>,
}

impl Query {
    pub fn parse(s: &str) -> Result<Query, String> {
        let mut groups = vec![Vec::new()];
        for t in raw_words(s) {
            if t == "|" || t == "OR" {
                groups.push(Vec::new());
                continue;
            }
            groups.last_mut().unwrap().push(Term::parse(&t)?);
        }
        if groups.iter().any(Vec::is_empty) {
            return Err(if groups.len() == 1 { "empty query".into() } else { "empty alternative around |".into() });
        }
        Ok(Query { groups })
    }

    pub fn groups(&self) -> &[Vec<Term>] {
        &self.groups
    }

    pub fn asks_edits(&self) -> bool {
        self.groups.iter().flatten().any(|t| *t == Term::Modified)
    }

    pub fn asks_local(&self) -> bool {
        self.groups.iter().flatten().any(|t| matches!(t, Term::Modified | Term::New) || matches!(t, Term::Id(id) if id.id < 0))
    }

    pub fn looks_like_query(s: &str) -> bool {
        let s = s.strip_prefix('-').unwrap_or(s);
        s.contains(['=', '~', '*']) || ["type:", "in:", "only:", "user:", "version:", "changeset:", "timestamp:", "nodes:", "ways:"].iter().any(|p| s.starts_with(p))
    }

    pub fn matches(&self, ds: &DataSet, p: Prim) -> bool {
        self.groups.iter().any(|g| g.iter().all(|t| t.holds(ds, p)))
    }

    pub fn run(&self, ds: &DataSet) -> Vec<Prim> {
        self.found(ds).collect()
    }

    pub fn count(&self, ds: &DataSet) -> usize {
        self.found(ds).count()
    }

    fn found<'a>(&'a self, ds: &'a DataSet) -> impl Iterator<Item = Prim> + 'a {
        let types: Vec<Option<OsmType>> = self.groups.iter().map(|g| g.iter().find_map(|t| if let Term::Type(ty) = t { Some(*ty) } else { None })).collect();
        let only = match types.first() {
            Some(&Some(t)) if types.iter().all(|x| *x == Some(t)) => Some(t),
            _ => None,
        };
        let ids: Option<Vec<OsmId>> = self.groups.iter().map(|g| g.iter().find_map(|t| if let Term::Id(id) = t { Some(*id) } else { None })).collect();
        let ids = ids.map(|mut ids| {
            ids.sort();
            ids.dedup();
            ids
        });
        let scan = ids.is_none();
        let want = move |ty| scan && only.is_none_or(|o| o == ty);
        let nodes = want(OsmType::Node).then(|| ds.node_indices().map(Prim::Node));
        let ways = want(OsmType::Way).then(|| ds.way_indices().map(Prim::Way));
        let relations = want(OsmType::Relation).then(|| ds.relation_indices().map(Prim::Relation));
        let named = ids.into_iter().flatten().filter_map(|id| ds.find(id));
        let all = nodes.into_iter().flatten().chain(ways.into_iter().flatten()).chain(relations.into_iter().flatten()).chain(named);
        all.filter(move |&p| ds.is_live(p) && self.matches(ds, p))
    }
}

impl Query {
    pub fn to_overpass(&self, area: &str) -> Result<String, String> {
        let q = crate::text::escape_quotes;
        let bb = format!("({area})");
        let mut statements = String::new();
        for g in &self.groups {
            let id = g.iter().find_map(|t| if let Term::Id(id) = t { Some(*id) } else { None });
            let ty = g.iter().find_map(|t| if let Term::Type(ty) = t { Some(ty.name()) } else { None }).unwrap_or("nwr");
            let ty = match g.iter().find_map(|t| if let Term::Count { of: of @ (Count::Nodes | Count::Ways), .. } = t { Some(*of) } else { None }) {
                Some(Count::Nodes) if ty == "nwr" => "way",
                Some(Count::Ways) if ty == "nwr" => "node",
                _ => ty,
            };
            let (ty, bb) = match id {
                Some(id) => (id.kind.name(), format!("({})", id.id)),
                None => (ty, bb.clone()),
            };
            let mut filters = String::new();
            for t in g {
                let cant = || Err(format!("{t} can't be asked of Overpass"));
                if let Some(Key::Glob(key)) = t.on_key() {
                    filters.push_str(&glob_overpass(t, key)?);
                    continue;
                }
                filters.push_str(&match t {
                    Term::Has(k) => format!("[\"{}\"]", q(k.text())),
                    Term::Lacks(k) => format!("[!\"{}\"]", q(k.text())),
                    Term::Eq(k, vs) if vs.len() == 1 => format!("[\"{}\"=\"{}\"]", q(k.text()), q(&vs[0])),
                    Term::Eq(k, vs) => format!("[\"{}\"~\"^({})$\"]", q(k.text()), q(&one_of(vs))),
                    Term::Ne(k, vs) if vs.len() == 1 => format!("[\"{}\"!=\"{}\"]", q(k.text()), q(&vs[0])),
                    Term::Ne(k, vs) => format!("[\"{}\"!~\"^({})$\"]", q(k.text()), q(&one_of(vs))),
                    Term::NotContains(k, v) => format!("[\"{}\"!~\"{}\",i]", q(k.text()), q(&regex_literal(v))),
                    Term::NotRegex(k, pat) => {
                        let body = pat.re.as_str();
                        match body.strip_prefix("(?i)") {
                            Some(b) => format!("[\"{}\"!~\"{}\",i]", q(k.text()), q(b)),
                            None => format!("[\"{}\"!~\"{}\"]", q(k.text()), q(body)),
                        }
                    }
                    Term::Contains(k, v) => format!("[\"{}\"~\"{}\",i]", q(k.text()), q(&regex_literal(v))),
                    Term::Regex(k, pat) => {
                        let body = pat.re.as_str();
                        match body.strip_prefix("(?i)") {
                            Some(b) => format!("[\"{}\"~\"{}\",i]", q(k.text()), q(b)),
                            None => format!("[\"{}\"~\"{}\"]", q(k.text()), q(body)),
                        }
                    }
                    Term::Compare { key, abs: false, op, value, unit: None } => {
                        let op = match op {
                            Op::Gt => ">",
                            Op::Ge => ">=",
                            Op::Lt => "<",
                            Op::Le => "<=",
                        };
                        format!("[\"{}\"](if:number(t[\"{}\"]){op}{value})", q(key.text()), q(key.text()))
                    }
                    Term::Closed => "(if:is_closed())".to_string(),
                    Term::Untagged => "(if:count_tags()==0)".to_string(),
                    Term::Compare { .. } | Term::Only(_) | Term::In { .. } => return cant(),
                    Term::Id(id) if id.id < 0 => return cant(),
                    Term::User { name, negated: false } => format!("(user:\"{}\")", q(name)),
                    Term::User { name, negated: true } => format!("(if:user()!=\"{}\")", q(name)),
                    Term::Count { of: Count::Ways, .. } => return cant(),
                    Term::Count { of, range, negated } => overpass_count(*of, range, *negated),
                    Term::Type(_) | Term::Modified | Term::New | Term::Id(_) => String::new(),
                });
            }
            statements.push_str(&format!("  {ty}{filters}{bb};\n"));
        }
        Ok(format!("[out:xml][timeout:120];\n(\n{statements});\n(._;>;);\nout meta;"))
    }
}

impl Query {
    pub fn to_mapcss(&self, kind: Option<&str>) -> Result<Vec<String>, String> {
        let q = crate::text::escape_quotes;
        self.groups
            .iter()
            .map(|g| {
                let ty = g.iter().find_map(|t| if let Term::Type(ty) = t { Some(ty.name()) } else { None }).or(kind).unwrap_or("*");
                let mut sel = ty.to_string();
                for t in g {
                    if let Some(Key::Glob(key)) = t.on_key() {
                        sel.push_str(&glob_mapcss(t, key)?);
                        continue;
                    }
                    sel.push_str(&match t {
                        Term::Has(k) => format!("[\"{}\"]", q(k.text())),
                        Term::Lacks(k) => format!("[!\"{}\"]", q(k.text())),
                        Term::Eq(k, vs) if vs.len() == 1 => format!("[\"{}\"=\"{}\"]", q(k.text()), q(&vs[0])),
                        Term::Eq(k, vs) => format!("[\"{}\"=~/^({})$/]", q(k.text()), slashed(&one_of(vs))),
                        Term::Ne(k, vs) if vs.len() == 1 => format!("[\"{}\"!=\"{}\"]", q(k.text()), q(&vs[0])),
                        Term::Ne(k, vs) => format!("[\"{}\"!~/^({})$/]", q(k.text()), slashed(&one_of(vs))),
                        Term::NotContains(k, v) => format!("[\"{}\"!~/(?i){}/]", q(k.text()), slashed(&regex_literal(v))),
                        Term::NotRegex(k, pat) => format!("[\"{}\"!~/{}/]", q(k.text()), slashed(pat.re.as_str())),
                        Term::Contains(k, v) => format!("[\"{}\"=~/(?i){}/]", q(k.text()), slashed(&regex_literal(v))),
                        Term::Regex(k, pat) => format!("[\"{}\"=~/{}/]", q(k.text()), slashed(pat.re.as_str())),
                        Term::Compare { key, abs: false, op, value, unit: None } => {
                            let op = match op {
                                Op::Gt => ">",
                                Op::Ge => ">=",
                                Op::Lt => "<",
                                Op::Le => "<=",
                            };
                            format!("[\"{}\"{op}{value}]", q(key.text()))
                        }
                        Term::Closed => ":closed".to_string(),
                        Term::Untagged => ":untagged".to_string(),
                        Term::Compare { .. } | Term::Only(_) | Term::In { .. } | Term::Id(_) | Term::User { .. } | Term::Count { .. } => return Err(format!("{t} can't be said in MapCSS")),
                        Term::Type(_) | Term::Modified | Term::New => String::new(),
                    });
                }
                Ok(sel)
            })
            .collect()
    }
}

fn overpass_count(of: Count, range: &Range, negated: bool) -> String {
    let (value, bound): (&str, &dyn Fn(i64) -> String) = match of {
        Count::Version => ("version()", &|n| n.to_string()),
        Count::Changeset => ("changeset()", &|n| n.to_string()),
        Count::Timestamp => ("date(timestamp())", &|t| format!("date(\"{}\")", crate::timestamp::format(t))),
        Count::Nodes | Count::Ways => ("count_members()", &|n| n.to_string()),
    };
    let cond = match (range.lo, range.hi) {
        (Some(lo), Some(hi)) if hi == lo + 1 && of != Count::Timestamp => format!("{value}=={}", bound(lo)),
        (lo, hi) => {
            let parts: Vec<String> = lo.map(|lo| format!("{value}>={}", bound(lo))).into_iter().chain(hi.map(|hi| format!("{value}<{}", bound(hi)))).collect();
            parts.join("&&")
        }
    };
    if negated { format!("(if:!({cond}))") } else { format!("(if:{cond})") }
}

fn regex_literal(s: &str) -> String {
    s.chars().flat_map(|c| if "\\.^$|?*+()[]{}".contains(c) { vec!['\\', c] } else { vec![c] }).collect()
}

fn slashed(re: &str) -> String {
    let mut out = String::with_capacity(re.len());
    let mut escaped = false;
    for c in re.chars() {
        if c == '/' && !escaped {
            out.push('\\');
        }
        escaped = c == '\\' && !escaped;
        out.push(c);
    }
    out
}

fn one_of(vs: &[String]) -> String {
    vs.iter().map(|v| regex_literal(v)).collect::<Vec<_>>().join("|")
}

fn glob_overpass(t: &Term, key: &KeyPattern) -> Result<String, String> {
    let q = crate::text::escape_quotes;
    let (value, any_case) = match t {
        Term::Has(_) => (".".to_string(), false),
        Term::Eq(_, vs) => (format!("^({})$", one_of(vs)), false),
        Term::Contains(_, v) => (regex_literal(v), true),
        Term::Regex(_, pat) => match pat.re.as_str().strip_prefix("(?i)") {
            Some(b) => (b.to_string(), true),
            None => (pat.re.as_str().to_string(), false),
        },
        _ => return Err(format!("{t} can't be asked of Overpass")),
    };
    Ok(format!("[~\"{}\"~\"{}\"{}]", q(key.re.as_str()), q(&value), if any_case { ",i" } else { "" }))
}

fn glob_mapcss(t: &Term, key: &KeyPattern) -> Result<String, String> {
    let k = slashed(key.re.as_str());
    let value = match t {
        Term::Has(_) => return Ok(format!("[/{k}/]")),
        Term::Lacks(_) => return Ok(format!("[!/{k}/]")),
        Term::Eq(_, vs) | Term::Ne(_, vs) => format!("^({})$", one_of(vs)),
        Term::Contains(_, v) | Term::NotContains(_, v) => format!("(?i){}", regex_literal(v)),
        Term::Regex(_, pat) | Term::NotRegex(_, pat) => pat.re.as_str().to_string(),
        _ => return Err(format!("{t} can't be said in MapCSS")),
    };
    Ok(format!("[/{k}/{}/{}/]", if t.negative() { "!~" } else { "=~" }, slashed(&value)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_patterns_and_text_as_the_regular_expression_says() {
        let keys = ["name", "name:es", "old_name", "name:", "lanes", "turn:lanes", "lanes:forward", "", "a*b", "NAME:es"];
        for w in ["name:*", "*:lanes", "*name", "*", "na*e", "*:*", "turn:*:forward"] {
            let Key::Glob(g) = Key::parse(w).unwrap() else { panic!("{w}") };
            for k in keys {
                assert_eq!(g.matches(k), g.re.is_match(k), "{w} {k}");
            }
        }
        for (v, x) in [("Main Street", "main st"), ("MAIN", "ain"), ("abc", ""), ("", "a"), ("Calle Núñez", "núñez"), ("ÁRBOL", "árbol"), ("x", "é"), ("cafe", "café"), ("Straße", "strasse"), ("CAFÉ", "café")] {
            assert_eq!(contains_folded(v, x), v.to_lowercase().contains(x), "{v} {x}");
        }
    }

    #[test]
    fn a_new_object_read_from_a_file_is_modified() {
        let mut ds = DataSet::new();
        let n = ds.load_node(crate::Meta { id: -1, ..Default::default() }, Default::default(), crate::LatLon::from_degrees(0.0, 0.0));
        ds.finish_load();
        assert!(!ds.meta(Prim::Node(n)).is_modified(), "no flag from the file");
        assert_eq!(Query::parse("modified").unwrap().run(&ds), [Prim::Node(n)]);
    }

    #[test]
    fn mapcss_from_a_query() {
        let q = Query::parse(r#"highway=bus_stop | building -addr:housenumber type:way | name~"st. ana""#).unwrap();
        assert_eq!(q.to_mapcss(Some("node")).unwrap(), [r#"node["highway"="bus_stop"]"#, r#"way["building"][!"addr:housenumber"]"#, r#"node["name"=~/(?i)st\. ana/]"#]);
        assert_eq!(Query::parse("amenity").unwrap().to_mapcss(None).unwrap(), [r#"*["amenity"]"#]);
        assert_eq!(Query::parse(r"url~/^https?:\/\// x~/c/d/").unwrap().to_mapcss(None).unwrap(), [r#"*["url"=~/^https?:\/\//]["x"=~/c\/d/]"#]);
    }

    #[test]
    fn overpass_from_a_query() {
        let ql = Query::parse(r#"highway=bus_stop | building -addr:housenumber type:way | name~"st. ana""#).unwrap().to_overpass("{{bbox}}").unwrap();
        assert_eq!(
            ql,
            r#"[out:xml][timeout:120];
(
  nwr["highway"="bus_stop"]({{bbox}});
  way["building"][!"addr:housenumber"]({{bbox}});
  nwr["name"~"st\\. ana",i]({{bbox}});
);
(._;>;);
out meta;"#
        );
    }

    #[test]
    fn what_was_edited() {
        use crate::{Edit, LatLon, Meta};
        let mut ds = DataSet::new();
        let n: Vec<_> = (0..3).map(|i| ds.load_node(Meta { id: i + 1, version: 1, ..Default::default() }, Default::default(), LatLon::from_degrees(0.0, i as f64 * 0.001))).collect();
        let t = ds.make_tags([("highway", "residential")]);
        let road = ds.load_way(Meta { id: 10, version: 1, ..Default::default() }, t.clone(), vec![n[0], n[1]]);
        let other = ds.load_way(Meta { id: 11, version: 1, ..Default::default() }, t, vec![n[1], n[2]]);
        ds.finish_load();
        let q = Query::parse("modified").unwrap();
        assert!(q.run(&ds).is_empty(), "nothing edited");
        ds.apply_all(vec![Edit::Coord { node: n[0], coord: LatLon::from_degrees(0.0001, 0.0) }]);
        let p = ds.alloc_node(LatLon::from_degrees(1.0, 1.0));
        let e = ds.create_edit(Prim::Node(p));
        ds.apply_all(vec![e]);
        let got = q.run(&ds);
        assert!(got.contains(&Prim::Node(n[0])) && got.contains(&Prim::Way(road)) && got.contains(&Prim::Node(p)));
        assert!(!got.contains(&Prim::Way(other)) && !got.contains(&Prim::Node(n[2])));
        assert_eq!(Query::parse("new").unwrap().run(&ds), [Prim::Node(p)]);
    }

    #[test]
    fn parses_terms() {
        let q = Query::parse(r#"highway=residential name~"main st" -oneway type:way"#).unwrap();
        assert_eq!(q.groups[0].len(), 4);
        assert_eq!(q.groups[0][1], Term::Contains("name".into(), "main st".into()));
        assert_eq!(q.groups[0][0], Term::Eq("highway".into(), vec!["residential".into()]));
        assert!(Query::parse("  ").is_err());
        assert_eq!(Query::parse("landuse | natural OR leisure=park").unwrap().groups.len(), 3);
        assert!(Query::parse("landuse |").is_err());
        assert!(Query::looks_like_query("building=yes"));
        assert!(!Query::looks_like_query("orthogonalize"));
    }
}

#[cfg(test)]
mod language_tests {
    use super::*;
    use crate::testkit::Builder;

    #[test]
    fn terms_read_and_written() {
        for w in ["highway=footway|path", "kerb", "-name", "|incline|>8%", "width<=1.2m", "lanes>2", "maxspeed<30km/h", "incline>=0", "ref~/^A-?\\d+$/i", "name~main", "type:way", "closed", "untagged", "only:type,name", "in:way", "-in:relation", "in:type=route", "name!=Main", "surface!=asphalt|concrete", "name!~main", "ref!~/^A/i", r#"turn:lanes="left|through""#, r#"name="Main Street""#] {
            assert_eq!(Term::parse(w).unwrap().to_string(), w, "{w}");
        }
        assert_eq!(Term::parse(r#"turn:lanes="left|through""#).unwrap(), Term::Eq("turn:lanes".into(), vec!["left|through".into()]));
        assert_eq!(Term::parse("highway=a|b").unwrap(), Term::Eq("highway".into(), vec!["a".into(), "b".into()]));
        assert_eq!(Term::parse("|incline|>8%").unwrap(), Term::Compare { key: "incline".into(), abs: true, op: Op::Gt, value: 0.08, unit: Some(Unit::Ratio) });
        for bad in ["k=", "=v", "-", "-k=v", "k~/x", "k~/(/", "incline>steep", "type:area", ">3", ""] {
            assert!(Term::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn what_each_term_holds_for() {
        let mut b = Builder::new();
        let n: Vec<_> = (0..4).map(|i| b.node(0.0, i as f64 * 0.001, &[])).collect();
        let alone = b.node(1.0, 1.0, &[]);
        let ring = b.way(&[n[0], n[1], n[2], n[0]], &[("building", "yes")]);
        let road = b.way(&[n[2], n[3]], &[("highway", "primary"), ("maxspeed", "50 mph"), ("ref", "A-7"), ("incline", "-10%")]);
        let route = b.rel(&[(Prim::Way(road), "")], &[("type", "route"), ("route", "bus")]);
        let mp = b.rel(&[(Prim::Way(ring), "outer")], &[("type", "multipolygon")]);
        let ds = b.done();
        let q = |s: &str| {
            let q = Query::parse(s).unwrap();
            let found = q.run(&ds);
            assert_eq!(q.count(&ds), found.len(), "count as run: {s}");
            found
        };
        let (ring, road, route, mp) = (Prim::Way(ring), Prim::Way(road), Prim::Relation(route), Prim::Relation(mp));
        assert_eq!(q("highway=primary|secondary"), [road]);
        assert!(q("maxspeed>70").is_empty(), "50 mph read with no unit asked: not a number");
        assert_eq!(q("maxspeed>70km/h"), [road], "50 mph is 80 km/h");
        assert_eq!(q("|incline|>8%"), [road]);
        assert_eq!(q("ref~/^A-?\\d+$/"), [road]);
        assert_eq!(q("highway highway!=secondary|primary"), Vec::<Prim>::new());
        assert_eq!(q("highway!=secondary|tertiary type:way"), [ring, road], "a missing key holds");
        assert_eq!(q("type:way ref!~/^A/"), [ring]);
        assert_eq!(q("type:way ref!~a-"), [ring], "any case");
        assert_eq!(q("ref~/^A -?/ | maxspeed~/^\\d+ ?MPH$/i highway"), [road]);
        assert_eq!(Query::parse("name~/a b/i highway").unwrap().groups()[0].len(), 2);
        assert_eq!(Query::parse("name~/a\\/ b/ x~/c/d/").unwrap().groups()[0].iter().map(|t| t.to_string()).collect::<Vec<_>>(), ["name~/a\\/ b/", "x~/c/d/"]);
        assert!(q("ref~/^a/").is_empty() && q("ref~/^a/i") == [road]);
        assert_eq!(q("closed"), [ring]);
        assert_eq!(q("in:type=route"), [road]);
        assert_eq!(q("in:relation type:way"), [ring, road]);
        assert_eq!(q("type:node -in:way"), [Prim::Node(alone)]);
        assert!(q("untagged type:node").contains(&Prim::Node(alone)));
        assert_eq!(q("type=multipolygon only:type"), [mp]);
        assert_eq!(q("type=route only:type"), Vec::<Prim>::new());
        assert!(q("type:relation").contains(&route));
    }

    #[test]
    fn key_patterns() {
        for w in ["name:*", "*:lanes", "*name*", "-name:*", "name:*=Paris", "*=FIXME", "name:*~paris", "name:*!=Paris", "name:*!~/^A/i", "*:width>3", "|*:incline|>8%", "in:name:*", r#""a*b""#, r#"k="*""#] {
            assert_eq!(Term::parse(w).unwrap().to_string(), w, "{w}");
        }
        assert!(matches!(Term::parse("name:*").unwrap(), Term::Has(Key::Glob(_))));
        assert_eq!(Term::parse(r#""a*b""#).unwrap(), Term::Has(Key::Exact("a*b".into())));
        assert_eq!(Term::parse("name:*=*").unwrap().to_string(), "name:*", "any value: has it");
        assert_eq!(Term::parse("k=\"*\"").unwrap(), Term::Eq("k".into(), vec!["*".into()]), "the value *");
        assert_eq!(Term::parse("name:*").unwrap().key(), None, "a pattern names no one key");
        assert_eq!(Term::parse("name:*=Paris").unwrap().required_key(), None);

        let mut b = Builder::new();
        let paris = b.node(0.0, 0.0, &[("name", "Paris"), ("name:fr", "Paris"), ("name:es", "París")]);
        let plain = b.node(0.0, 0.001, &[("name", "Lyon"), ("old_name", "Lugdunum")]);
        let road = b.node(0.0, 0.002, &[("turn:lanes", "left|through"), ("width:lanes", "3|2.5"), ("note", "FIXME")]);
        let ds = b.done();
        let (paris, plain, road) = (Prim::Node(paris), Prim::Node(plain), Prim::Node(road));
        let q = |s: &str| Query::parse(s).unwrap().run(&ds);
        assert_eq!(q("name:*"), [paris]);
        assert_eq!(q("-name:*"), [plain, road], "no key that matches");
        assert_eq!(q("*:lanes"), [road]);
        assert_eq!(q("*name"), [paris, plain], "`*` also stands for nothing: name itself");
        assert_eq!(q("*_name"), [plain]);
        assert_eq!(q("name:*=París"), [paris]);
        assert_eq!(q("name:*~parís"), [paris], "any case");
        assert_eq!(q("name:*~/^Par/"), [paris]);
        assert_eq!(q("*=FIXME"), [road]);
        assert!(q("*:lanes>3").is_empty(), "not a number: no key passes");
        assert_eq!(q("*:lanes~3"), [road]);
        assert_eq!(q("name:*!=Paris"), [plain, road], "name:fr is Paris");
        assert_eq!(q("name:*!=Berlin"), [paris, plain, road]);
        assert_eq!(q("name:*!~par"), [plain, road]);
        assert_eq!(q("*"), [paris, plain, road], "any key: tagged");
        let t = Term::parse("name:*=París").unwrap();
        assert_eq!(t.key_on(&ds, paris), Some("name:es"));
        assert_eq!(t.key_on(&ds, plain), None);
        assert_eq!(Term::parse("name").unwrap().key_on(&ds, road), Some("name"), "one key: itself");
    }

    #[test]
    fn key_patterns_in_overpass_and_mapcss() {
        let q = Query::parse("name:*=Paris *:lanes name:*~st. -fixme").unwrap();
        assert!(q.to_overpass("{{bbox}}").unwrap().contains(r#"  nwr[~"^name:.*$"~"^(Paris)$"][~"^.*:lanes$"~"."][~"^name:.*$"~"st\\.",i][!"fixme"]({{bbox}});"#));
        assert_eq!(q.to_mapcss(Some("node")).unwrap(), [r#"node[/^name:.*$/=~/^(Paris)$/][/^.*:lanes$/][/^name:.*$/=~/(?i)st\./][!"fixme"]"#]);
        let q = Query::parse("-name:* addr:*!=x *:url!~/^https?:\\/\\//").unwrap();
        assert_eq!(q.to_mapcss(None).unwrap(), [r#"*[!/^name:.*$/][/^addr:.*$/!~/^(x)$/][/^.*:url$/!~/^https?:\/\//]"#]);
        for s in ["-name:*", "name:*!=x", "name:*!~x", "*:width>3"] {
            assert!(Query::parse(s).unwrap().to_overpass("{{bbox}}").is_err(), "{s}");
        }
        assert!(Query::parse("*:width>3").unwrap().to_mapcss(None).is_err());
        assert!(Query::looks_like_query("name:*"));
    }

    #[test]
    fn objects_by_id() {
        let mut b = Builder::new();
        let a = b.node(0.0, 0.0, &[("amenity", "bench")]);
        let c = b.node(0.0, 0.001, &[]);
        let w = b.way(&[a, c], &[("highway", "footway")]);
        let ds = b.done();
        let (an, wn) = (ds.osm_id(Prim::Node(a)), ds.osm_id(Prim::Way(w)));
        let q = |s: &str| Query::parse(s).unwrap().run(&ds);
        assert_eq!(q(&an.to_string()), [Prim::Node(a)]);
        assert_eq!(q(&format!("{an} | {wn} | {an}")).len(), 2, "each once");
        assert_eq!(q(&format!("{wn} highway")), [Prim::Way(w)]);
        assert!(q(&format!("{wn} -highway")).is_empty());
        assert_eq!(q(&format!("{an} | highway")).len(), 2, "with other alternatives: all looked at");
        assert!(q("r999").is_empty());
        for w in ["n123", "w45", "r6", "n-1"] {
            assert_eq!(Term::parse(w).unwrap().to_string(), w);
        }
        for key in ["node1", "N1", "n+1", "n", "n-", "nx1", "w1.5"] {
            assert!(!matches!(Term::parse(key), Ok(Term::Id(_))), "{key} is a key");
        }
        let ql = Query::parse("n123 | w45 highway").unwrap().to_overpass("{{bbox}}").unwrap();
        assert!(ql.contains("  node(123);\n  way[\"highway\"](45);\n"), "{ql}");
        assert!(Query::parse("n123").unwrap().to_mapcss(None).is_err());
        let local = Query::parse("n-1").unwrap();
        assert!(local.asks_local() && local.to_overpass("{{bbox}}").is_err());
        assert!(!Query::parse("n123").unwrap().asks_local());
    }

    #[test]
    fn edits_and_counts() {
        use crate::{LatLon, Meta, Tags};
        let mut ds = DataSet::new();
        let (ana, bo) = (ds.intern("ana"), ds.intern("Bo Bo"));
        let t = |s: &str| crate::timestamp::parse(s).unwrap();
        let m = |id, user, version, changeset, at: &str| Meta { id, user, version, changeset, timestamp: t(at), ..Default::default() };
        let a = ds.load_node(m(1, ana, 1, 10, "2012-06-01T00:00:00Z"), Tags::default(), LatLon::from_degrees(0.0, 0.0));
        let b = ds.load_node(m(2, bo, 4, 20, "2020-05-17T23:59:59Z"), Tags::default(), LatLon::from_degrees(0.0, 0.001));
        let c = ds.load_node(m(3, ana, 2, 20, "2021-01-01T00:00:00Z"), Tags::default(), LatLon::from_degrees(0.001, 0.0));
        let bare = ds.load_node(Meta { id: 4, ..Default::default() }, Tags::default(), LatLon::from_degrees(0.001, 0.001));
        let w = ds.load_way(m(10, bo, 3, 20, "2020-05-18T00:00:00Z"), Tags::default(), vec![a, b, c, a]);
        let w2 = ds.load_way(m(11, bo, 1, 30, "2024-01-01T00:00:00Z"), Tags::default(), vec![b, c]);
        ds.finish_load();
        let (a, b, c, bare, w, w2) = (Prim::Node(a), Prim::Node(b), Prim::Node(c), Prim::Node(bare), Prim::Way(w), Prim::Way(w2));
        let q = |s: &str| {
            let q = Query::parse(s).unwrap();
            let mut found = q.run(&ds);
            found.sort();
            found
        };
        assert_eq!(q("user:ana"), [a, c]);
        assert_eq!(q(r#"user:"Bo Bo" type:node"#), [b]);
        assert_eq!(q("-user:ana type:node"), [b, bare], "no user known: not ana's");
        assert_eq!(q("changeset:20"), [b, c, w]);
        assert_eq!(q("version:1"), [a, w2]);
        assert_eq!(q("version:>=3"), [b, w]);
        assert_eq!(q("version:<2"), [a, w2], "an unknown version is in no range");
        assert_eq!(q("-version:<2 type:node"), [b, c, bare]);
        assert_eq!(q("timestamp:2020"), [b, w]);
        assert_eq!(q("timestamp:2020-05-17"), [b], "the whole day, UTC");
        assert_eq!(q("timestamp:<2020"), [a]);
        assert_eq!(q("timestamp:<=2020"), [a, b, w]);
        assert_eq!(q("timestamp:>2020"), [c, w2]);
        assert_eq!(q("timestamp:>=2020-05-18"), [c, w, w2]);
        assert_eq!(q("nodes:4"), [w], "a closed way counts its first node twice");
        assert_eq!(q("nodes:<3"), [w2]);
        assert_eq!(q("ways:2"), [b, c]);
        assert_eq!(q("ways:0"), [bare]);
        assert_eq!(q("ways:1 | -nodes:>0 type:way"), [a]);
        for w in ["user:ana", "-user:ana", r#"user:"Bo Bo""#, "version:1", "version:>=3", "-changeset:20", "timestamp:2020-05", "timestamp:<2015", "nodes:>500", "ways:>2"] {
            assert_eq!(Term::parse(w).unwrap().to_string(), w);
        }
        for bad in ["user:", "version:x", "version:-1", "timestamp:2020-13", "timestamp:yesterday", "nodes:"] {
            assert!(Term::parse(bad).is_err(), "{bad}");
        }
        assert!(Query::looks_like_query("user:ana") && Query::looks_like_query("-timestamp:2020"));
        let ql = |s: &str| Query::parse(s).unwrap().to_overpass("{{bbox}}").unwrap();
        assert!(ql("user:ana").contains(r#"  nwr(user:"ana")({{bbox}});"#), "{}", ql("user:ana"));
        assert!(ql("-user:ana").contains(r#"nwr(if:user()!="ana")"#));
        assert!(ql("changeset:20").contains("nwr(if:changeset()==20)"));
        assert!(ql("version:>3").contains("nwr(if:version()>=4)"));
        assert!(ql("-version:1").contains("nwr(if:!(version()==1))"));
        assert!(ql("timestamp:2020").contains(r#"nwr(if:date(timestamp())>=date("2020-01-01T00:00:00Z")&&date(timestamp())<date("2021-01-01T00:00:00Z"))"#), "{}", ql("timestamp:2020"));
        assert!(ql("nodes:>500").contains("  way(if:count_members()>=501)({{bbox}});"));
        assert!(Query::parse("ways:>2").unwrap().to_overpass("{{bbox}}").is_err());
        for s in ["user:ana", "version:1", "timestamp:2020", "nodes:3"] {
            assert!(Query::parse(s).unwrap().to_mapcss(None).is_err(), "{s}");
        }
    }

    #[test]
    fn what_overpass_and_mapcss_cant_say() {
        let q = Query::parse("highway=a|b maxspeed>50 closed").unwrap();
        assert_eq!(q.to_mapcss(Some("way")).unwrap(), [r#"way["highway"=~/^(a|b)$/]["maxspeed">50]:closed"#]);
        assert!(q.to_overpass("{{bbox}}").unwrap().contains(r#"  nwr["highway"~"^(a|b)$"]["maxspeed"](if:number(t["maxspeed"])>50)(if:is_closed())({{bbox}});"#));
        for s in ["in:way", "only:name", "width>2m", "|incline|>8%"] {
            let q = Query::parse(s).unwrap();
            assert!(q.to_mapcss(None).is_err() && q.to_overpass("{{bbox}}").is_err(), "{s}");
        }
    }
}

#[cfg(test)]
mod count_tests {
    use crate::{DataSet, LatLon, Meta};

    #[test]
    fn value_and_key_counts() {
        let mut ds = DataSet::new();
        for (i, v) in ["residential", "residential", "service"].iter().enumerate() {
            let t = ds.make_tags([("highway", *v)]);
            ds.load_node(Meta { id: i as i64 + 1, ..Default::default() }, t, LatLon::from_degrees(0.0, 0.0));
        }
        let t = ds.make_tags([("name", "x")]);
        ds.load_node(Meta { id: 9, ..Default::default() }, t, LatLon::from_degrees(0.0, 0.0));
        ds.finish_load();
        assert_eq!(ds.value_counts("highway"), vec![("residential".to_string(), 2), ("service".to_string(), 1)]);
        assert_eq!(ds.key_counts()[0], ("highway".to_string(), 3));
        assert!(ds.value_counts("nope").is_empty());
    }
}
