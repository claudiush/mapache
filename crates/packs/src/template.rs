use mapache_core::query::Term;
use mapache_core::{DataSet, Prim};
use regex::Regex;
use serde_json::{Map, Value};

#[derive(Clone, Debug)]
pub struct Template(Vec<Piece>);

#[derive(Clone, Debug)]
enum Piece {
    Text(String),
    Field { term: usize, part: Part, filters: Vec<Filter> },
}

#[derive(Clone, Copy, Debug)]
enum Part {
    Key,
    Value,
    Tag,
}

#[derive(Clone, Debug)]
enum Filter {
    Replace(String, String),
    Regex(Regex, String),
    Lower,
    Upper,
    Trim,
}

impl Template {
    pub fn parse(s: &str) -> Result<Template, String> {
        let mut pieces = Vec::new();
        let mut text = String::new();
        let mut rest = s;
        while let Some(at) = rest.find('{') {
            text.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 || after.as_bytes().get(digits) != Some(&b'.') {
                text.push('{');
                rest = after;
                continue;
            }
            let term: usize = after[..digits].parse().map_err(|_| format!("{{{}: too big a term", &after[..digits]))?;
            let (inside, tail) = field_end(&after[digits + 1..]).ok_or_else(|| format!("{{{}… isn't closed with }}", &after[..digits]))?;
            let mut parts = split_filters(inside).into_iter();
            let part = match parts.next().unwrap_or_default().trim() {
                "key" => Part::Key,
                "value" => Part::Value,
                "tag" => Part::Tag,
                other => return Err(format!("{{{term}.{other}}}: key, value or tag")),
            };
            let filters = parts.map(|f| filter(f.trim())).collect::<Result<Vec<_>, _>>()?;
            if !text.is_empty() {
                pieces.push(Piece::Text(std::mem::take(&mut text)));
            }
            pieces.push(Piece::Field { term, part, filters });
            rest = tail;
        }
        text.push_str(rest);
        if !text.is_empty() {
            pieces.push(Piece::Text(text));
        }
        Ok(Template(pieces))
    }

    pub fn terms(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().filter_map(|p| if let Piece::Field { term, .. } = p { Some(*term) } else { None })
    }

    pub fn fill(&self, group: &[Term], ds: &DataSet, p: Prim) -> String {
        self.fill_by(|term| {
            let t = group.get(term);
            let key = t.and_then(|t| t.key_on(ds, p)).or_else(|| t.and_then(Term::on_key).map(|k| k.text())).unwrap_or_default();
            (key.to_string(), Some(ds.tag(p, key).unwrap_or_default().to_string()))
        })
    }

    pub fn describe(&self, group: &[Term]) -> String {
        self.fill_by(|term| match group.get(term) {
            Some(Term::Eq(k, vs) | Term::Ne(k, vs)) => (k.text().to_string(), Some(vs.join("|"))),
            Some(t) => (t.on_key().map(|k| k.text()).unwrap_or_default().to_string(), None),
            None => (String::new(), None),
        })
    }

    fn fill_by(&self, field: impl Fn(usize) -> (String, Option<String>)) -> String {
        let mut out = String::new();
        for piece in &self.0 {
            match piece {
                Piece::Text(t) => out.push_str(t),
                Piece::Field { term, part, filters } => {
                    let (key, value) = field(*term);
                    let Some(value) = value else {
                        out.push_str(if matches!(part, Part::Value) { "…" } else { &key });
                        continue;
                    };
                    let mut s = match part {
                        Part::Key => key,
                        Part::Value => value,
                        Part::Tag if value.is_empty() => key,
                        Part::Tag => format!("{key}={value}"),
                    };
                    for f in filters {
                        s = match f {
                            Filter::Replace(a, b) => s.replace(a.as_str(), b),
                            Filter::Regex(re, to) => re.replace_all(&s, to.as_str()).into_owned(),
                            Filter::Lower => s.to_lowercase(),
                            Filter::Upper => s.to_uppercase(),
                            Filter::Trim => s.trim().to_string(),
                        };
                    }
                    out.push_str(&s);
                }
            }
        }
        out
    }
}

fn field_end(s: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let mut escaped = false;
    for (i, ch) in s.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '\'' => quoted = !quoted,
            '}' if !quoted => return Some((&s[..i], &s[i + 1..])),
            _ => {}
        }
    }
    None
}

fn split_filters(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut quoted, mut escaped, mut from) = (false, false, 0);
    for (i, ch) in s.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '\'' => quoted = !quoted,
            '|' if !quoted => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

fn filter(f: &str) -> Result<Filter, String> {
    let (name, args) = match f.split_once('(') {
        Some((name, rest)) => (name.trim(), Some(rest.strip_suffix(')').ok_or_else(|| format!("{f}: no closing )"))?)),
        None => (f, None),
    };
    let args = args.map(quoted_args).transpose()?.unwrap_or_default();
    let two = |args: Vec<String>| -> Result<(String, String), String> {
        match <[String; 2]>::try_from(args) {
            Ok([a, b]) => Ok((a, b)),
            Err(_) => Err(format!("{name} takes two texts in quotes: {name}('a', 'b')")),
        }
    };
    match name {
        "replace" => two(args).map(|(a, b)| Filter::Replace(a, b)),
        "regex" => {
            let (re, to) = two(args)?;
            Regex::new(&re).map(|r| Filter::Regex(r, to)).map_err(|e| format!("regex {re:?}: {e}"))
        }
        "lower" | "upper" | "trim" if !args.is_empty() => Err(format!("{name} takes nothing")),
        "lower" => Ok(Filter::Lower),
        "upper" => Ok(Filter::Upper),
        "trim" => Ok(Filter::Trim),
        _ => Err(format!("no filter {name:?} (replace, regex, lower, upper, trim)")),
    }
}

fn quoted_args(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        match chars.next() {
            None => return Ok(out),
            Some('\'') => {}
            Some(c) => return Err(format!("{s}: texts go in single quotes (found {c:?})")),
        }
        let mut arg = String::new();
        loop {
            match chars.next() {
                None => return Err(format!("{s}: a quote isn't closed")),
                Some('\\') => match chars.next_if(|&c| c == '\'' || c == '\\') {
                    Some(c) => arg.push(c),
                    None => arg.push('\\'),
                },
                Some('\'') => break,
                Some(c) => arg.push(c),
            }
        }
        out.push(arg);
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        match chars.next() {
            None => return Ok(out),
            Some(',') => {}
            Some(c) => return Err(format!("{s}: a comma between texts (found {c:?})")),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Texts(Vec<(String, Template)>);

impl Texts {
    pub fn parse(t: &crate::pack::Text) -> Result<Texts, String> {
        t.0.iter().map(|(lang, s)| Ok((lang.clone(), Template::parse(s)?))).collect::<Result<_, String>>().map(Texts)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, lang: &str) -> Option<&Template> {
        let find = |l: &str| self.0.iter().find(|(x, _)| x == l).map(|(_, t)| t);
        find(lang).or_else(|| find("en")).or_else(|| self.0.first().map(|(_, t)| t))
    }

    pub fn terms(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().flat_map(|(_, t)| t.terms())
    }
}

#[derive(Clone, Debug)]
pub enum Filled {
    Text(Template),
    List(Vec<Filled>),
    Object(Vec<(Template, Filled)>),
    Other(Value),
}

impl Filled {
    pub fn parse(v: &Value) -> Result<Filled, String> {
        Ok(match v {
            Value::String(s) => Filled::Text(Template::parse(s)?),
            Value::Array(a) => Filled::List(a.iter().map(Filled::parse).collect::<Result<_, _>>()?),
            Value::Object(o) => Filled::Object(o.iter().map(|(k, v)| Ok((Template::parse(k)?, Filled::parse(v)?))).collect::<Result<_, String>>()?),
            other => Filled::Other(other.clone()),
        })
    }

    pub fn terms(&self) -> Vec<usize> {
        match self {
            Filled::Text(t) => t.terms().collect(),
            Filled::List(a) => a.iter().flat_map(Filled::terms).collect(),
            Filled::Object(o) => o.iter().flat_map(|(k, v)| k.terms().chain(v.terms())).collect(),
            Filled::Other(_) => Vec::new(),
        }
    }

    pub fn fill(&self, group: &[Term], ds: &DataSet, p: Prim) -> Value {
        match self {
            Filled::Text(t) => Value::String(t.fill(group, ds, p)),
            Filled::List(a) => Value::Array(a.iter().map(|x| x.fill(group, ds, p)).collect()),
            Filled::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.fill(group, ds, p), v.fill(group, ds, p))).collect::<Map<_, _>>()),
            Filled::Other(v) => v.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::B;

    fn filled(t: &str, query: &str, tags: &[(&str, &str)]) -> String {
        let mut b = B::new();
        let w = b.way(tags);
        let q = mapache_core::query::Query::parse(query).unwrap();
        Template::parse(t).unwrap().fill(&q.groups()[0], &b.0.ds, w)
    }

    #[test]
    fn fields_and_filters() {
        let tags = [("height", "7,5 "), ("maxspeed", "30 MPH")];
        assert_eq!(filled("{0.tag}: {0.key} is {0.value}", "height", &tags), "height=7,5 : height is 7,5 ");
        assert_eq!(filled("{0.value|replace(',', '.')|trim}", "height", &tags), "7.5");
        assert_eq!(filled("{1.value|lower|regex('^(\\d+) ?mph$', '$1 mph')}", "height maxspeed", &tags), "30 mph");
        assert_eq!(filled("{0.value|regex('(\\d),(\\d)', '$1.$2')|trim}", "height", &tags), "7.5");
        assert_eq!(filled("{0.value|replace(',', '\\\\')}", "height", &tags), "7\\5 ");
        assert_eq!(filled("{0.value|replace(',', '}|\\'')}", "height", &tags), "7}|'5 ");
        assert_eq!(filled("{x} {.value} {", "height", &tags), "{x} {.value} {");
        assert_eq!(filled("[{0.value}]", "-name", &tags), "[]");
        let names = [("name", "Paris"), ("name:es", "París"), ("name:fr", "Paris")];
        assert_eq!(filled("{0.tag}", "name:*~í", &names), "name:es=París");
        assert_eq!(filled("[{0.key}]", "-old_name:*", &names), "[old_name:*]");
    }

    #[test]
    fn described_from_the_query() {
        let said = |t: &str, query: &str| Template::parse(t).unwrap().describe(&mapache_core::query::Query::parse(query).unwrap().groups()[0]);
        assert_eq!(said("{0.tag} without {1.key}", "highway=footway -surface"), "highway=footway without surface");
        assert_eq!(said("{0.tag} with {1.tag} ({1.value})", "building=yes|house name"), "building=yes|house with name (…)");
        assert_eq!(said("{0.value|upper}", "ref"), "…");
        assert_eq!(said("{0.key} without {1.tag}", "iata aeroway!=aerodrome"), "iata without aeroway=aerodrome");
        assert_eq!(said("{0.tag} and {1.key}", "name:*=Paris *:lanes"), "name:*=Paris and *:lanes");
    }

    #[test]
    fn mistakes_are_said() {
        let err = |t: &str| Template::parse(t).err().unwrap_or_default();
        assert!(err("{0.vaule}").contains("key, value or tag"));
        assert!(err("{0.value").contains("isn't closed"));
        assert!(err("{0.value|reverse}").contains("no filter"));
        assert!(err("{0.value|replace(',')}").contains("two texts"));
        assert!(err("{0.value|replace(\",\", \".\")}").contains("single quotes"));
        assert!(err("{0.value|regex('(', 'x')}").contains("regex"));
        assert_eq!(Template::parse("{2.key}{0.value|trim}").unwrap().terms().collect::<Vec<_>>(), [2, 0]);
    }
}
