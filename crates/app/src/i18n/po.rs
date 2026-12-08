#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    pub comments: Vec<String>,
    pub notes: Vec<String>,
    pub refs: Vec<String>,
    pub fuzzy: bool,
    pub ctxt: Option<String>,
    pub id: String,
    pub plural: Option<String>,
    pub strs: Vec<String>,
}

impl Entry {
    #[cfg(test)]
    pub fn new(ctxt: Option<&str>, id: &str, plural: Option<&str>) -> Self {
        Entry { ctxt: ctxt.map(str::to_string), id: id.to_string(), plural: plural.map(str::to_string), strs: vec![String::new(); if plural.is_some() { 2 } else { 1 }], ..Default::default() }
    }

    pub fn translated(&self) -> bool {
        !self.fuzzy && !self.strs.is_empty() && self.strs.iter().all(|s| !s.is_empty())
    }

    pub fn key(&self) -> String {
        key(self.ctxt.as_deref(), &self.id)
    }
}

pub fn key(ctxt: Option<&str>, id: &str) -> String {
    match ctxt {
        Some(c) => format!("{c}\u{4}{id}"),
        None => id.to_string(),
    }
}

pub fn parse(src: &str) -> Result<Vec<Entry>, String> {
    #[derive(PartialEq)]
    enum Field {
        None,
        Ctxt,
        Id,
        Plural,
        Str(usize),
    }
    let mut out = Vec::new();
    let mut e = Entry::default();
    let mut field = Field::None;
    let mut has_id = false;
    let finish = |e: &mut Entry, has_id: &mut bool, out: &mut Vec<Entry>| {
        if *has_id {
            out.push(std::mem::take(e));
        }
        *e = Entry::default();
        *has_id = false;
    };
    for (n, line) in src.lines().enumerate() {
        let line = line.trim();
        let err = |m: &str| format!("line {}: {m}", n + 1);
        if line.is_empty() {
            finish(&mut e, &mut has_id, &mut out);
            field = Field::None;
            continue;
        }
        if let Some(comment) = line.strip_prefix('#') {
            if matches!(field, Field::Str(_)) {
                finish(&mut e, &mut has_id, &mut out);
                field = Field::None;
            }
            match line.get(..2).unwrap_or("#") {
                "#," => e.fuzzy |= line[2..].split(',').any(|f| f.trim() == "fuzzy"),
                "#:" => e.refs.extend(line[2..].split_whitespace().map(str::to_string)),
                "#." => e.notes.push(line[2..].trim().to_string()),
                "#~" | "#|" => {}
                _ => e.comments.push(comment.trim().to_string()),
            }
            continue;
        }
        if line.starts_with('"') {
            let s = unquote(line).ok_or_else(|| err("bad string"))?;
            match field {
                Field::Ctxt => e.ctxt.get_or_insert_default().push_str(&s),
                Field::Id => e.id.push_str(&s),
                Field::Plural => e.plural.get_or_insert_default().push_str(&s),
                Field::Str(i) => e.strs[i].push_str(&s),
                Field::None => return Err(err("text outside a message")),
            }
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).ok_or_else(|| err("expected a keyword and a string"))?;
        let s = unquote(rest.trim()).ok_or_else(|| err("bad string"))?;
        if matches!(word, "msgctxt" | "msgid") && (matches!(field, Field::Str(_)) || (word == "msgctxt" && has_id)) {
            finish(&mut e, &mut has_id, &mut out);
        }
        field = match word {
            "msgctxt" => {
                e.ctxt = Some(s);
                Field::Ctxt
            }
            "msgid" => {
                e.id = s;
                has_id = true;
                Field::Id
            }
            "msgid_plural" => {
                e.plural = Some(s);
                Field::Plural
            }
            "msgstr" => {
                e.strs = vec![s];
                Field::Str(0)
            }
            w if w.starts_with("msgstr[") && w.ends_with(']') => {
                let i: usize = w[7..w.len() - 1].parse().map_err(|_| err("bad plural index"))?;
                if e.strs.len() <= i {
                    e.strs.resize(i + 1, String::new());
                }
                e.strs[i] = s;
                Field::Str(i)
            }
            w => return Err(err(&format!("unknown keyword {w}"))),
        };
    }
    finish(&mut e, &mut has_id, &mut out);
    Ok(out)
}

fn unquote(s: &str) -> Option<String> {
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next()? {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            c => c,
        });
    }
    Some(out)
}

#[cfg(test)]
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
fn field(out: &mut String, word: &str, s: &str) {
    let inner = s.strip_suffix('\n').unwrap_or(s);
    if !inner.contains('\n') {
        out.push_str(&format!("{word} {}\n", quote(s)));
        return;
    }
    out.push_str(&format!("{word} \"\"\n"));
    for line in s.split_inclusive('\n') {
        out.push_str(&quote(line));
        out.push('\n');
    }
}

#[cfg(test)]
pub fn write(entries: &[Entry]) -> String {
    let mut out = String::new();
    for (i, e) in entries.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        for c in &e.comments {
            out.push_str(if c.is_empty() { "#\n" } else { "# " });
            if !c.is_empty() {
                out.push_str(c);
                out.push('\n');
            }
        }
        for n in &e.notes {
            out.push_str(&format!("#. {n}\n"));
        }
        if !e.refs.is_empty() {
            out.push_str(&format!("#: {}\n", e.refs.join(" ")));
        }
        if e.fuzzy {
            out.push_str("#, fuzzy\n");
        }
        if let Some(c) = &e.ctxt {
            field(&mut out, "msgctxt", c);
        }
        field(&mut out, "msgid", &e.id);
        match &e.plural {
            Some(p) => {
                field(&mut out, "msgid_plural", p);
                for (i, s) in e.strs.iter().enumerate() {
                    field(&mut out, &format!("msgstr[{i}]"), s);
                }
            }
            None => field(&mut out, "msgstr", e.strs.first().map(String::as_str).unwrap_or("")),
        }
    }
    out
}

pub fn header<'a>(entries: &'a [Entry], name: &str) -> Option<&'a str> {
    let h = entries.iter().find(|e| e.id.is_empty() && e.ctxt.is_none())?;
    h.strs.first()?.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()))
}

#[derive(Debug, Clone)]
pub struct Plural {
    pub forms: usize,
    expr: Expr,
}

impl Default for Plural {
    fn default() -> Self {
        Plural::parse("nplurals=2; plural=(n != 1);").unwrap()
    }
}

impl Plural {
    pub fn parse(header: &str) -> Option<Self> {
        let mut forms = None;
        let mut expr = None;
        for part in header.split(';') {
            let Some((k, v)) = part.split_once('=') else { continue };
            match k.trim() {
                "nplurals" => forms = v.trim().parse().ok(),
                "plural" => {
                    let mut p = Parser { s: v.as_bytes(), i: 0 };
                    let e = p.ternary()?;
                    p.ws();
                    expr = (p.i == p.s.len()).then_some(e);
                }
                _ => {}
            }
        }
        Some(Plural { forms: forms?, expr: expr? })
    }

    pub fn index(&self, n: u64) -> usize {
        (self.expr.eval(n) as usize).min(self.forms.saturating_sub(1))
    }
}

#[derive(Debug, Clone)]
enum Expr {
    N,
    Num(u64),
    Not(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, Copy)]
enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl Expr {
    fn eval(&self, n: u64) -> u64 {
        match self {
            Expr::N => n,
            Expr::Num(v) => *v,
            Expr::Not(e) => (e.eval(n) == 0) as u64,
            Expr::If(c, a, b) => if c.eval(n) != 0 { a.eval(n) } else { b.eval(n) },
            Expr::Bin(op, a, b) => {
                let (a, b) = (a.eval(n), b.eval(n));
                match op {
                    Op::Or => (a != 0 || b != 0) as u64,
                    Op::And => (a != 0 && b != 0) as u64,
                    Op::Eq => (a == b) as u64,
                    Op::Ne => (a != b) as u64,
                    Op::Lt => (a < b) as u64,
                    Op::Le => (a <= b) as u64,
                    Op::Gt => (a > b) as u64,
                    Op::Ge => (a >= b) as u64,
                    Op::Add => a.wrapping_add(b),
                    Op::Sub => a.wrapping_sub(b),
                    Op::Mul => a.wrapping_mul(b),
                    Op::Div => a.checked_div(b).unwrap_or(0),
                    Op::Rem => a.checked_rem(b).unwrap_or(0),
                }
            }
        }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn eat(&mut self, tok: &str) -> bool {
        self.ws();
        let hit = self.s[self.i..].starts_with(tok.as_bytes());
        if hit {
            self.i += tok.len();
        }
        hit
    }

    fn ternary(&mut self) -> Option<Expr> {
        let c = self.binary(0)?;
        if !self.eat("?") {
            return Some(c);
        }
        let a = self.ternary()?;
        self.eat(":").then_some(())?;
        let b = self.ternary()?;
        Some(Expr::If(Box::new(c), Box::new(a), Box::new(b)))
    }

    fn binary(&mut self, level: usize) -> Option<Expr> {
        const LEVELS: &[&[(&str, Op)]] = &[
            &[("||", Op::Or)],
            &[("&&", Op::And)],
            &[("==", Op::Eq), ("!=", Op::Ne)],
            &[("<=", Op::Le), (">=", Op::Ge), ("<", Op::Lt), (">", Op::Gt)],
            &[("+", Op::Add), ("-", Op::Sub)],
            &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Rem)],
        ];
        let Some(ops) = LEVELS.get(level) else { return self.unary() };
        let mut left = self.binary(level + 1)?;
        'more: loop {
            for (tok, op) in *ops {
                if self.eat(tok) {
                    let right = self.binary(level + 1)?;
                    left = Expr::Bin(*op, Box::new(left), Box::new(right));
                    continue 'more;
                }
            }
            return Some(left);
        }
    }

    fn unary(&mut self) -> Option<Expr> {
        if self.eat("!") {
            return Some(Expr::Not(Box::new(self.unary()?)));
        }
        if self.eat("(") {
            let e = self.ternary()?;
            return self.eat(")").then_some(e);
        }
        if self.eat("n") {
            return Some(Expr::N);
        }
        self.ws();
        let start = self.i;
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok().map(Expr::Num)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_rules() {
        let en = Plural::default();
        assert_eq!((en.index(0), en.index(1), en.index(2)), (1, 0, 1));
        let ja = Plural::parse("nplurals=1; plural=0;").unwrap();
        assert_eq!(ja.index(7), 0);
        let ru = Plural::parse("nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);").unwrap();
        let forms: Vec<usize> = [1, 21, 2, 4, 22, 5, 11, 12, 20, 111].iter().map(|&n| ru.index(n)).collect();
        assert_eq!(forms, [0, 0, 1, 1, 1, 2, 2, 2, 2, 2]);
        let ar = Plural::parse("nplurals=6; plural=(n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 ? 4 : 5);").unwrap();
        let forms: Vec<usize> = [0, 1, 2, 5, 15, 100].iter().map(|&n| ar.index(n)).collect();
        assert_eq!(forms, [0, 1, 2, 3, 4, 5]);
        assert!(Plural::parse("nplurals=2; plural=(n !=").is_none());
    }

    #[test]
    fn read_and_write() {
        let src = r#"# Spanish translation.
msgid ""
msgstr ""
"Language: es\n"
"Plural-Forms: nplurals=2; plural=(n != 1);\n"

#. TRANSLATORS: a verb.
#: crates/app/src/main.rs:10
msgctxt "verb"
msgid "Open"
msgstr "Abrir"

#: crates/app/src/review.rs:3 crates/app/src/main.rs:5
msgid "{n} change"
msgid_plural "{n} changes"
msgstr[0] "{n} cambio"
msgstr[1] "{n} cambios"

#, fuzzy
msgid "Say \"hi\"\n"
"to all"
msgstr ""

#~ msgid "Gone"
#~ msgstr "Ido"
"#;
        let entries = parse(src).unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(header(&entries, "language"), Some("es"));
        assert_eq!(entries[1].key(), "verb\u{4}Open");
        assert_eq!(entries[1].notes, ["TRANSLATORS: a verb."]);
        assert_eq!(entries[2].strs, ["{n} cambio", "{n} cambios"]);
        assert_eq!(entries[2].refs.len(), 2);
        assert_eq!(entries[3].id, "Say \"hi\"\nto all");
        assert!(entries[3].fuzzy && !entries[3].translated());
        assert_eq!(parse(&write(&entries)).unwrap(), entries);
        assert!(write(&entries).contains("msgid \"\"\n\"Say \\\"hi\\\"\\n\"\n\"to all\"\n"));
    }
}
