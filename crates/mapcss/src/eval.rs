#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Str(String),
    Call(String, Vec<Expr>),
    Bin(String, Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num(f64),
    Str(String),
    Bool(bool),
    List(Vec<String>),
    Null,
}

impl Val {
    pub fn is_null(&self) -> bool {
        matches!(self, Val::Null)
    }
    pub fn to_text(&self) -> String {
        match self {
            Val::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", *n as i64),
            Val::Num(n) => format!("{n}"),
            Val::Str(s) => s.clone(),
            Val::Bool(b) => b.to_string(),
            Val::List(l) => l.join(";"),
            Val::Null => String::new(),
        }
    }
    fn num(&self) -> Option<f64> {
        match self {
            Val::Num(n) => Some(*n),
            Val::Str(s) => s.trim().parse().ok(),
            Val::Bool(b) => Some(*b as u8 as f64),
            Val::List(_) | Val::Null => None,
        }
    }
    pub fn truthy(&self) -> bool {
        match self {
            Val::Bool(b) => *b,
            Val::Num(n) => *n != 0.0,
            Val::Str(s) => !s.is_empty() && !matches!(s.as_str(), "false" | "no" | "0"),
            Val::List(l) => !l.is_empty(),
            Val::Null => false,
        }
    }
}

pub struct Ctx<'a> {
    pub tags: &'a [(&'a str, &'a str)],
    pub prop: &'a dyn Fn(&str, &str) -> Val,
    pub obj: &'a dyn Fn(&str, &[Val]) -> Option<Val>,
}

impl<'a> Ctx<'a> {
    pub fn of_tags(tags: &'a [(&'a str, &'a str)]) -> Self {
        Ctx { tags, prop: &no_prop, obj: &no_obj }
    }
}

pub fn no_prop(_: &str, _: &str) -> Val {
    Val::Null
}

pub fn no_obj(_: &str, _: &[Val]) -> Option<Val> {
    None
}

pub const FUNCTIONS: &[&str] = &[
    "tag", "prop", "has_tag_key", "number_of_tags", "concat", "cond", "any", "coalesce", "max", "min", "mod", "num", "to_float", "to_double", "to_int", "round", "str", "tr", "upper", "lower", "trim", "URL_decode", "regexp_match", "get", "split", "count", "uniq_list", "join_list", "tag_regex", "siunit_length", "eval", "println", "replace", "length", "equal", "not", "boolean", "CRC32_checksum",
];

const NULLABLE: &[&str] = &["any", "coalesce", "concat", "cond", "tr", "println", "max", "min", "parent_osm_primitives"];

impl Expr {
    pub fn map_strings(&self, f: &dyn Fn(&str) -> String) -> Expr {
        let m = |e: &Expr| Box::new(e.map_strings(f));
        match self {
            Expr::Str(s) => Expr::Str(f(s)),
            Expr::Num(n) => Expr::Num(*n),
            Expr::Call(n, args) => Expr::Call(n.clone(), args.iter().map(|a| a.map_strings(f)).collect()),
            Expr::Bin(op, a, b) => Expr::Bin(op.clone(), m(a), m(b)),
            Expr::Not(x) => Expr::Not(m(x)),
            Expr::Neg(x) => Expr::Neg(m(x)),
            Expr::If(c, a, b) => Expr::If(m(c), m(a), m(b)),
        }
    }

    pub fn calls(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.each_call(&mut out);
        out
    }
    fn each_call<'e>(&'e self, out: &mut Vec<&'e str>) {
        match self {
            Expr::Num(_) | Expr::Str(_) => {}
            Expr::Call(n, args) => {
                out.push(n.as_str());
                args.iter().for_each(|a| a.each_call(out));
            }
            Expr::Bin(_, a, b) => {
                a.each_call(out);
                b.each_call(out);
            }
            Expr::Not(x) | Expr::Neg(x) => x.each_call(out),
            Expr::If(c, a, b) => {
                c.each_call(out);
                a.each_call(out);
                b.each_call(out);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String),
    Op(String),
}

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '"' || ch == '\'' {
            let mut v = String::new();
            i += 1;
            while i < c.len() && c[i] != ch {
                if c[i] == '\\' && i + 1 < c.len() {
                    i += 1;
                }
                v.push(c[i]);
                i += 1;
            }
            i += 1;
            out.push(Tok::Str(v));
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Num(c[st..i].iter().collect::<String>().parse().map_err(|_| "bad number")?));
        } else if ch.is_alphabetic() || ch == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || matches!(c[i], '_' | ':' | '-')) {
                i += 1;
            }
            out.push(Tok::Ident(c[st..i].iter().collect()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            if ["==", "!=", "<=", ">=", "&&", "||"].contains(&two.as_str()) {
                out.push(Tok::Op(two));
                i += 2;
            } else if ch == '=' {
                out.push(Tok::Op("==".into()));
                i += 1;
            } else if "+-*/%<>!?:(),".contains(ch) {
                out.push(Tok::Op(ch.to_string()));
                i += 1;
            } else {
                return Err(format!("unexpected {ch}"));
            }
        }
    }
    Ok(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek_op(&self, op: &str) -> bool {
        matches!(self.t.get(self.i), Some(Tok::Op(o)) if o == op)
    }
    fn eat(&mut self, op: &str) -> bool {
        let y = self.peek_op(op);
        if y {
            self.i += 1;
        }
        y
    }
    fn expr(&mut self) -> Result<Expr, String> {
        let c = self.binary(0)?;
        if self.eat("?") {
            let a = self.expr()?;
            if !self.eat(":") {
                return Err("expected :".into());
            }
            let b = self.expr()?;
            return Ok(Expr::If(Box::new(c), Box::new(a), Box::new(b)));
        }
        Ok(c)
    }
    fn binary(&mut self, level: usize) -> Result<Expr, String> {
        const LEVELS: &[&[&str]] = &[&["||"], &["&&"], &["==", "!=", "<", ">", "<=", ">="], &["+", "-"], &["*", "/", "%"]];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut left = self.binary(level + 1)?;
        while let Some(op) = LEVELS[level].iter().find(|op| self.peek_op(op)) {
            self.i += 1;
            let right = self.binary(level + 1)?;
            left = Expr::Bin(op.to_string(), Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("!") {
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        if self.eat("-") {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        self.atom()
    }
    fn atom(&mut self) -> Result<Expr, String> {
        let t = self.t.get(self.i).cloned().ok_or("unexpected end")?;
        self.i += 1;
        match t {
            Tok::Num(n) => Ok(Expr::Num(n)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Op(o) if o == "(" => {
                let e = self.expr()?;
                if !self.eat(")") {
                    return Err("expected )".into());
                }
                Ok(e)
            }
            Tok::Ident(name) => {
                if self.eat("(") {
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(")") {
                                break;
                            }
                            if !self.eat(",") {
                                return Err("expected , or )".into());
                            }
                        }
                    }
                    Ok(Expr::Call(name, args))
                } else {
                    Ok(Expr::Str(name))
                }
            }
            Tok::Op(o) => Err(format!("unexpected {o}")),
        }
    }
}

pub fn parse(s: &str) -> Result<Expr, String> {
    let mut p = P { t: lex(s)?, i: 0 };
    let e = p.expr()?;
    if p.i != p.t.len() {
        return Err("trailing input".into());
    }
    Ok(e)
}

pub fn eval(e: &Expr, cx: &Ctx) -> Val {
    let tag = |k: &str| cx.tags.iter().find(|(tk, _)| *tk == k).map(|(_, v)| v.to_string());
    match e {
        Expr::Num(n) => Val::Num(*n),
        Expr::Str(s) => Val::Str(s.clone()),
        Expr::Not(x) => Val::Bool(!eval(x, cx).truthy()),
        Expr::Neg(x) => eval(x, cx).num().map_or(Val::Null, |n| Val::Num(-n)),
        Expr::If(c, a, b) => {
            if eval(c, cx).truthy() {
                eval(a, cx)
            } else {
                eval(b, cx)
            }
        }
        Expr::Bin(op, a, b) => {
            let (x, y) = (eval(a, cx), eval(b, cx));
            match op.as_str() {
                "&&" => Val::Bool(x.truthy() && y.truthy()),
                "||" => Val::Bool(x.truthy() || y.truthy()),
                "==" | "!=" | "<" | ">" | "<=" | ">=" if x.is_null() || y.is_null() => Val::Null,
                "==" => Val::Bool(match (x.num(), y.num()) {
                    (Some(p), Some(q)) => p == q,
                    _ => x.to_text() == y.to_text(),
                }),
                "!=" => Val::Bool(match (x.num(), y.num()) {
                    (Some(p), Some(q)) => p != q,
                    _ => x.to_text() != y.to_text(),
                }),
                _ => match (x.num(), y.num()) {
                    (Some(p), Some(q)) => match op.as_str() {
                        "+" => Val::Num(p + q),
                        "-" => Val::Num(p - q),
                        "*" => Val::Num(p * q),
                        "/" if q != 0.0 => Val::Num(p / q),
                        "%" if q != 0.0 => Val::Num(p % q),
                        "<" => Val::Bool(p < q),
                        ">" => Val::Bool(p > q),
                        "<=" => Val::Bool(p <= q),
                        ">=" => Val::Bool(p >= q),
                        _ => Val::Null,
                    },
                    _ if op == "+" && !x.is_null() && !y.is_null() => Val::Str(x.to_text() + &y.to_text()),
                    _ => Val::Null,
                },
            }
        }
        Expr::Call(f, args) => {
            let v: Vec<Val> = args.iter().map(|a| eval(a, cx)).collect();
            if v.iter().any(Val::is_null) && !NULLABLE.contains(&f.as_str()) {
                return Val::Null;
            }
            let s = |i: usize| v.get(i).map(Val::to_text).unwrap_or_default();
            let list = |i: usize| match v.get(i) {
                Some(Val::List(l)) => Some(l),
                _ => None,
            };
            match f.as_str() {
                "tag" => tag(&s(0)).map_or(Val::Null, Val::Str),
                "prop" => (cx.prop)(&s(0), &s(1)),
                "has_tag_key" => Val::Bool(tag(&s(0)).is_some()),
                "number_of_tags" => Val::Num(cx.tags.len() as f64),
                "concat" => Val::Str(v.iter().map(Val::to_text).collect()),
                "cond" => {
                    if v.first().is_some_and(Val::truthy) {
                        v.get(1).cloned().unwrap_or(Val::Null)
                    } else {
                        v.get(2).cloned().unwrap_or(Val::Null)
                    }
                }
                "any" | "coalesce" => v.into_iter().find(|x| !x.is_null()).unwrap_or(Val::Null),
                "max" => v.iter().filter_map(Val::num).reduce(f64::max).map_or(Val::Null, Val::Num),
                "min" => v.iter().filter_map(Val::num).reduce(f64::min).map_or(Val::Null, Val::Num),
                "mod" => match (v.first().and_then(Val::num), v.get(1).and_then(Val::num)) {
                    (Some(a), Some(b)) if b != 0.0 => Val::Num(a % b),
                    _ => Val::Null,
                },
                "num" | "to_float" | "to_double" => v.first().and_then(Val::num).map_or(Val::Null, Val::Num),
                "to_int" => v.first().and_then(Val::num).map_or(Val::Null, |n| Val::Num(n.trunc())),
                "round" => v.first().and_then(Val::num).map_or(Val::Null, |n| Val::Num(n.round())),
                "str" | "tr" => {
                    let mut t = s(0);
                    for (i, a) in v.iter().enumerate().skip(1) {
                        t = t.replace(&format!("{{{}}}", i - 1), &a.to_text());
                    }
                    Val::Str(t)
                }
                "upper" => Val::Str(s(0).to_uppercase()),
                "lower" => Val::Str(s(0).to_lowercase()),
                "trim" => Val::Str(s(0).trim().to_string()),
                "URL_decode" => Val::Str(mapache_core::text::percent_decode(&s(0), true)),
                "regexp_match" => match regex::Regex::new(&s(0)).ok().and_then(|re| re.captures(&s(1)).map(|c| c.iter().map(|g| g.map_or(String::new(), |g| g.as_str().to_string())).collect())) {
                    Some(l) => Val::List(l),
                    None => Val::Null,
                },
                "get" => match (list(0), v.get(1).and_then(Val::num)) {
                    (Some(l), Some(i)) if i.round() >= 0.0 => l.get(i.round() as usize).cloned().map_or(Val::Null, Val::Str),
                    _ => Val::Null,
                },
                "split" => Val::List(s(1).split(&s(0)).map(str::to_string).collect()),
                "count" => list(0).map_or(Val::Null, |l| Val::Num(l.len() as f64)),
                "uniq_list" => list(0).map_or(Val::Null, |l| {
                    let mut out: Vec<String> = Vec::new();
                    for x in l {
                        if !out.contains(x) {
                            out.push(x.clone());
                        }
                    }
                    Val::List(out)
                }),
                "join_list" => list(1).map_or(Val::Null, |l| Val::Str(l.join(&s(0)))),
                "tag_regex" => match regex::Regex::new(&format!("{}{}", if s(1).is_empty() { String::new() } else { format!("(?{})", s(1)) }, s(0))) {
                    Ok(re) => Val::List(cx.tags.iter().filter(|(k, _)| re.is_match(k)).map(|(_, v)| v.to_string()).collect()),
                    Err(_) => Val::Null,
                },
                "siunit_length" => mapache_core::measure::metres_any_unit(&s(0)).map_or(Val::Null, Val::Num),
                "eval" => v.first().cloned().unwrap_or(Val::Null),
                "println" => v.first().cloned().unwrap_or(Val::Null),
                "replace" => Val::Str(s(0).replace(&s(1), &s(2))),
                "length" => Val::Num(s(0).chars().count() as f64),
                "equal" => Val::Bool(s(0) == s(1)),
                "not" => Val::Bool(!v.first().is_some_and(Val::truthy)),
                "boolean" => Val::Bool(v.first().is_some_and(Val::truthy)),
                "CRC32_checksum" => Val::Num(crc32(s(0).as_bytes()) as f64),
                _ => (cx.obj)(f, &v).unwrap_or(Val::Null),
            }
        }
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str, tags: &[(&str, &str)]) -> String {
        let prop = |k: &str, _: &str| if k == "width" { Val::Num(2.0) } else { Val::Null };
        eval(&parse(src).unwrap(), &Ctx { tags, prop: &prop, obj: &no_obj }).to_text()
    }

    #[test]
    fn expressions() {
        let t = [("name", "Main"), ("ref", "12"), ("lanes", "3")];
        assert_eq!(run(r#"cond(has_tag_key(ref), concat(tag(name), " (", tag(ref), ")"), tag(name))"#, &t), "Main (12)");
        assert_eq!(run("prop(width) + 2", &t), "4");
        assert_eq!(run("max(tag(lanes) * 1.5, 2)", &t), "4.5");
        assert_eq!(run(r#"tag("lanes") > 2 ? "wide" : "narrow""#, &t), "wide");
        assert_eq!(run("any(tag(missing), tag(ref))", &t), "12");
        assert_eq!(run(r#"tr("{0} lanes", tag(lanes))"#, &t), "3 lanes");
        assert!(parse("concat(").is_err());
        assert_eq!(run(r#"CRC32_checksum("The quick brown fox jumps over the lazy dog")"#, &t), "1095738169");
        assert_eq!(run("CRC32_checksum(tag(name))", &t), run(r#"CRC32_checksum("Main")"#, &t));
    }

    #[test]
    fn what_validator_rules_use() {
        let t = [("wikipedia", "en:wiki/New_York%20City"), ("ele", "123.456"), ("height", "2,5")];
        let w = r#"regexp_match("(?i)^([-a-z]+:)wiki/(.*)$", tag("wikipedia"))"#;
        assert_eq!(run(&format!("concat(get({w}, 1), trim(replace(URL_decode(get({w}, 2)), \"_\", \" \")))"), &t), "en:New York City");
        assert_eq!(run(r#"get(regexp_match("^x(.)$", tag("ele")), 1)"#, &t), "");
        assert_eq!(run(r#"concat("ele=", round(tag("ele") * 100) / 100)"#, &t), "ele=123.46");
        assert_eq!(run(r#"concat("height", "=", replace(tag("height"), ",", "."))"#, &t), "height=2.5");
        assert_eq!(run(r#"println(upper("a"))"#, &t), "A");
        assert_eq!(run(r#"URL_decode("caf%C3%A9+au%2")"#, &t), "café au%2");
        let e = parse(r#"tag("{0.key}")"#).unwrap().map_strings(&|s| s.replace("{0.key}", "height"));
        assert_eq!(eval(&e, &Ctx::of_tags(&t)).to_text(), "2,5");
    }

    #[test]
    fn what_rule_conditions_use() {
        let t = [("lanes", "3"), ("turn:lanes", "left|through|right"), ("vending", "drinks;food;drinks"), ("placement:forward", "transition"), ("placement:backward", "transition"), ("maxspeed", "30 mph"), ("height", "12'6\""), ("roof:height", "0 m")];
        let yes = |src: &str| eval(&parse(src).unwrap(), &Ctx::of_tags(&t)) == Val::Bool(true);
        assert!(yes(r#"tag(lanes) = eval(count(split("|", tag("turn:lanes"))))"#));
        assert!(yes(r#"mod(tag(lanes), 2) = 1"#));
        assert!(yes(r#"count(uniq_list(split(";", tag("vending")))) == 2"#));
        assert!(yes(r#"join_list("", uniq_list(tag_regex("^placement:.*$"))) == transition"#));
        assert!(yes(r#"get(split(" ", tag(maxspeed)), 0) > 20"#));
        assert!(yes(r#"number_of_tags() = 8"#));
        assert!(yes(r#"siunit_length(tag(height)) < 3.82 && siunit_length(tag("roof:height")) == 0"#));
        assert!(!yes(r#"tag(lanes) != eval(count(split("|", tag("change:lanes"))))"#));
        assert!(!yes(r#"tag(lanes) == eval(count(split("|", tag("change:lanes"))))"#));
        assert!(!yes(r#"tag("voltage:secondary") < tag("voltage:primary")"#));
        assert!(yes(r#"any(tag(layer), "0") = "0""#));
        let obj = |f: &str, a: &[Val]| (f == "parent_tag" && a == [Val::Str("amenity".into())]).then(|| Val::Str("school".into()));
        assert_eq!(eval(&parse(r#"parent_tag("amenity")"#).unwrap(), &Ctx { tags: &t, prop: &no_prop, obj: &obj }).to_text(), "school");
        assert_eq!(parse(r#"count(parent_tags(x)) == 0 || tag(a)"#).unwrap().calls(), ["count", "parent_tags", "tag"]);
    }
}
