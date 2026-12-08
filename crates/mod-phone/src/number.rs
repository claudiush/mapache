use mapache_presets::{phone_extension, phone_parts, PhoneParts};
use phonenumber::country::Id;
use phonenumber::metadata::DATABASE;
use phonenumber::{Mode, PhoneNumber, Type};

const NANP: &[&str] = &["US", "CA", "AG", "AI", "AS", "BB", "BM", "BS", "DM", "DO", "GD", "GU", "JM", "KN", "KY", "LC", "MP", "MS", "PR", "SX", "TC", "TT", "VC", "VG", "VI"];
const HYPHEN_SPACING: &[&str] = &["ID", "JP"];
const DIN: &[&str] = &["AT", "DE"];
const TOLL_FREE_NATIONAL: &[&str] = &["BR", "DE", "FR", "IE", "IT", "NL", "NZ", "TR"];
const NATIONAL_HYPHENS_AS_SPACES: &[&str] = &["AR", "BR", "SE", "VE"];
const PHONEWORDS: &[&str] = &["AU", "NZ", "SG"];
const PLUS_BEFORE_NATIONAL: &[&str] = &["BL", "GB", "GF", "GP", "MF", "MQ", "PY", "RE", "YT", "ZA"];
const NATIONAL_MAY_BEGIN_WITH_CODE: &[&str] = &["BL", "GF", "GP", "MF", "MQ", "RE", "YT"];
const CODE_WITHOUT_PLUS: &[(&str, &str)] = &[("DE", "49"), ("ID", "62")];
const SHORT_NUMBERS: &[(&str, &str, &str, &str)] = &[("DE", "115", "office", "government"), ("FR", "3631", "amenity", "post_office")];
const INVISIBLE: &[char] = &['\u{00AD}', '\u{200B}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}', '\u{2060}', '\u{2061}', '\u{2062}', '\u{2063}', '\u{2064}', '\u{FEFF}'];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Good,
    Better(String),
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub verdict: Verdict,
    pub number: Option<String>,
    pub not_mobile: bool,
}

impl Reading {
    fn good() -> Reading {
        Reading { verdict: Verdict::Good, number: None, not_mobile: false }
    }

    fn bad() -> Reading {
        Reading { verdict: Verdict::Bad, number: None, not_mobile: false }
    }
}

pub struct Place<'a> {
    pub country: Option<Id>,
    pub has: &'a dyn Fn(&str, &str) -> bool,
}

impl Place<'_> {
    fn code(&self) -> Option<&str> {
        self.country.as_ref().map(|c| c.as_ref())
    }

    fn is(&self, list: &[&str]) -> bool {
        self.code().is_some_and(|c| list.contains(&c))
    }
}

pub fn country(code: &str) -> Option<Id> {
    let id: Id = code.parse().ok()?;
    DATABASE.by_id(id.as_ref()).is_some().then_some(id)
}

pub fn read(text: &str, place: &Place, whatsapp: bool) -> Reading {
    let mut s = text.trim().to_string();
    let mut slipped = false;
    if whatsapp {
        match whatsapp_number(&s) {
            Link::None => {}
            Link::Number(n) => {
                s = n;
                slipped = true;
            }
            Link::Other => return Reading::good(),
            Link::Foreign => return Reading::bad(),
        }
    }
    if let Some(r) = s.strip_prefix("++") {
        s = format!("+{r}");
        slipped = true;
    }
    if let Some(r) = s.strip_prefix("1+")
        && r.trim_start().starts_with(|c: char| c.is_ascii_digit())
    {
        s = format!("+1{r}");
        slipped = true;
    }
    let tw = place.code() == Some("TW");
    let cleaned: String = s.chars().filter(|c| !INVISIBLE.contains(c)).map(|c| if odd_space(c, tw) { ' ' } else { c }).collect();
    if cleaned != s {
        s = cleaned;
        slipped = true;
    }
    if (place.is(NANP) || place.is(PHONEWORDS)) && s.ends_with(|c: char| c.is_ascii_alphabetic()) {
        s = phoneword_digits(&s);
        slipped = true;
    }
    if place.country.is_none() && !s.starts_with('+') {
        return Reading::good();
    }
    read_in(&s, text, place, slipped, whatsapp)
}

fn read_in(s: &str, original: &str, place: &Place, slipped: bool, whatsapp: bool) -> Reading {
    let ext = extension(s, place);
    let core = ext.number;
    if core.chars().any(|c| c.is_alphabetic()) {
        return Reading::bad();
    }
    let digits: String = core.chars().filter(char::is_ascii_digit).collect();
    if let Some(r) = short_number(core, &digits, place) {
        return r;
    }
    let mut slipped = slipped;
    let nanp_slip = place.is(NANP) && nanp_shape(core);
    let parsed = if nanp_slip { None } else { phonenumber::parse(place.country, core).ok().filter(|n| n.is_valid()) };
    let n = match parsed {
        Some(n) => n,
        None => match mend(core, &digits, place) {
            Some(n) => {
                slipped = true;
                n
            }
            None => return Reading::bad(),
        },
    };
    let kind = n.number_type(&DATABASE);
    let ours_id = n.country().id();
    let ours = ours_id.as_ref().map(|i| i.as_ref());
    let nanp = n.code().value() == 1;
    let special = matches!(kind, Type::TollFree | Type::SharedCost | Type::PremiumRate) || (place.code() == Some("TR") && kind == Type::Uan);
    let international = whatsapp || international_wanted(kind, ours, place, original);
    let written = if special && !international { national(&n, ours) } else { international_form(&n, nanp) };
    let squash = |x: &str| -> String { x.chars().filter(|&c| !c.is_whitespace() && !(c == '-' && (nanp || ours.is_some_and(|o| HYPHEN_SPACING.contains(&o))))).collect() };
    let e164 = n.format().mode(Mode::E164).to_string();
    let core_squashed = squash(core);
    let target = if special { squash(&written) } else { e164.clone() };
    let final_hyphen = place.is(&["AR", "BR"]) && {
        let (a, b) = core_squashed.rsplit_once('-').unwrap_or(("", ""));
        a.len() > 1 && a.starts_with('+') && a[1..].chars().all(|c| c.is_ascii_digit()) && b.len() == 4 && b.chars().all(|c| c.is_ascii_digit())
    };
    let same = core_squashed == target || final_hyphen;
    let spacing = core.starts_with("+ ") || core.contains("  ") || core.contains("--") || (place.code() == Some("MA") && run_together(core));
    let ok = !slipped && same && !spacing && (ext.extension.is_none() || ext.usual);
    let not_mobile = !matches!(kind, Type::Mobile | Type::FixedLineOrMobile | Type::Unknown);
    let number = Some(match ext.extension {
        Some(x) => format!("{e164} x{x}"),
        None => e164,
    });
    if ok {
        return Reading { verdict: Verdict::Good, number, not_mobile };
    }
    if let Some((_, cc)) = CODE_WITHOUT_PLUS.iter().find(|(c, _)| place.code() == Some(*c))
        && digits.starts_with(cc)
        && !core.split(cc).next().unwrap_or_default().contains('+')
    {
        return Reading { verdict: Verdict::Bad, number: None, not_mobile };
    }
    let marker = match ext.extension {
        None => String::new(),
        Some(_) if ext.usual => ext.marker.to_string(),
        Some(_) if place.is(DIN) => "-".into(),
        Some(_) if place.code() == Some("TW") => "#".into(),
        Some(_) => " ext. ".into(),
    };
    let better = format!("{written}{marker}{}", ext.extension.unwrap_or_default());
    let verdict = if better == original.trim() { Verdict::Good } else { Verdict::Better(better) };
    Reading { verdict, number, not_mobile }
}

struct Extension<'a> {
    number: &'a str,
    marker: &'a str,
    extension: Option<&'a str>,
    usual: bool,
}

fn extension<'a>(s: &'a str, place: &Place) -> Extension<'a> {
    let valid = |core: &str| phonenumber::parse(place.country, core).ok().is_some_and(|n| n.is_valid());
    if place.is(DIN)
        && let Some(i) = s.rfind(['-', '−', '‐', '‑', '‒', '–', '—', 'ー'])
    {
        let (core, rest) = (s[..i].trim_end(), &s[i..]);
        let dash = rest.chars().next().unwrap_or('-');
        let after = rest[dash.len_utf8()..].trim_start();
        let most = if place.code() == Some("AT") { 8 } else { 5 };
        if !after.is_empty() && after.len() <= most && after.chars().all(|c| c.is_ascii_digit()) && valid(core) {
            let marker = &s[core.len()..s.len() - after.len()];
            return Extension { number: core, marker, extension: Some(after), usual: marker == "-" };
        }
    }
    if place.code() == Some("TW") {
        for m in ["#", "~", "分機"] {
            if let Some(i) = s.find(m) {
                let core = s[..i].trim_end();
                let after = s[i + m.len()..].trim_start();
                if !after.is_empty() && after.chars().all(|c| c.is_ascii_digit()) && valid(core) {
                    let marker = &s[core.len()..s.len() - after.len()];
                    return Extension { number: core, marker, extension: Some(after), usual: marker.trim() == "#" };
                }
            }
        }
    }
    let PhoneParts { number, marker, extension } = phone_parts(s);
    let usual = [" ext. ", " x", "x"].contains(&marker) && !s.ends_with(')');
    Extension { number, marker, extension, usual }
}

fn nanp_shape(core: &str) -> bool {
    let Some(rest) = core.strip_prefix('+') else { return false };
    let rest = rest.strip_prefix('(').map(|r| r.replacen(')', "", 1)).unwrap_or_else(|| rest.to_string());
    let groups: Vec<&str> = rest.split([' ', '-']).collect();
    matches!(groups[..], [a, b, c] if a.len() == 3 && b.len() == 3 && c.len() == 4 && rest.chars().all(|c| c.is_ascii_digit() || c == ' ' || c == '-'))
}

fn run_together(core: &str) -> bool {
    let rest = core.strip_prefix('+').unwrap_or(core);
    let rest = rest.strip_prefix(' ').unwrap_or(rest);
    rest.chars().take_while(char::is_ascii_digit).count() >= 4 && rest.chars().all(|c| c.is_ascii_digit() || c == ' ')
}

fn odd_space(c: char, tw: bool) -> bool {
    (c.is_whitespace() && c != ' ') || matches!(c, '_' | '·' | '•' | '\u{2068}' | '\u{2069}' | '\u{202A}'..='\u{202E}') || (c == '~' && !tw)
}

fn phoneword_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c.to_ascii_uppercase() {
            'A'..='C' => '2',
            'D'..='F' => '3',
            'G'..='I' => '4',
            'J'..='L' => '5',
            'M'..='O' => '6',
            'P'..='S' => '7',
            'T'..='V' => '8',
            'W'..='Z' => '9',
            _ => c,
        })
        .collect()
}

fn short_number(core: &str, digits: &str, place: &Place) -> Option<Reading> {
    if core.starts_with('+') {
        return None;
    }
    let french = place.is(&["FR", "GF", "GP", "YT"]) && digits.len() == 4 && (digits.starts_with('1') || digits.starts_with('3'));
    let listed = SHORT_NUMBERS.iter().any(|&(c, n, k, v)| place.code() == Some(c) && digits == n && (place.has)(k, v));
    if !french && !listed {
        return None;
    }
    let squashed: String = core.chars().filter(|c| !c.is_whitespace()).collect();
    let verdict = if squashed == digits { Verdict::Good } else { Verdict::Better(digits.to_string()) };
    Some(Reading { verdict, number: Some(digits.to_string()), not_mobile: true })
}

fn mend(core: &str, digits: &str, place: &Place) -> Option<PhoneNumber> {
    let country = place.country?;
    let valid = |s: &str, c: Option<Id>| phonenumber::parse(c, s).ok().filter(|n| n.is_valid());
    let squashed: String = core.chars().filter(|c| !c.is_whitespace()).collect();
    let unplussed = |rest: &str| valid(rest, Some(country)).or_else(|| place.is(NATIONAL_MAY_BEGIN_WITH_CODE).then(|| valid(&format!("0{rest}"), Some(country))).flatten());
    if let Some(rest) = core.strip_prefix('+')
        && (place.is(NANP) || place.is(PLUS_BEFORE_NATIONAL))
        && let Some(n) = unplussed(rest)
    {
        let cc = DATABASE.by_id(country.as_ref()).map(|m| m.country_code()).unwrap_or_default();
        let ours = n.country().id() == Some(country);
        if (ours && place.is(NATIONAL_MAY_BEGIN_WITH_CODE)) || !squashed.starts_with(&format!("+{cc}")) {
            return Some(n);
        }
    }
    match place.code() {
        Some("PL") => {
            let national = if squashed.starts_with("+48") { &digits[2..] } else if core.starts_with('+') { return None } else { digits };
            national.strip_prefix('0').and_then(|d| valid(d, Some(country)))
        }
        Some("IT") => {
            let rest = squashed.strip_prefix("+39").filter(|r| r.starts_with(|c: char| ('1'..='9').contains(&c)))?;
            valid(&format!("+390{rest}"), None)
        }
        Some("BR") => {
            let rest = if squashed.starts_with("+55") { &digits[2..] } else if core.starts_with('+') { return None } else { digits };
            let ok = rest.len() == 10 && rest.chars().all(|c| c.is_ascii_digit()) && matches!(rest.as_bytes()[2], b'8' | b'9');
            let n = ok.then(|| valid(&format!("+55{}9{}", &rest[..2], &rest[2..]), None)).flatten()?;
            (n.number_type(&DATABASE) == Type::Mobile).then_some(n)
        }
        _ => None,
    }
}

fn international_wanted(kind: Type, ours: Option<&str>, place: &Place, original: &str) -> bool {
    if place.code() == Some("DE") && kind == Type::SharedCost {
        return true;
    }
    if ours != place.code() || place.is(NANP) {
        return true;
    }
    if place.is(TOLL_FREE_NATIONAL) {
        return false;
    }
    let t = original.trim_start();
    t.contains('+') || t.starts_with("00")
}

fn international_form(n: &PhoneNumber, nanp: bool) -> String {
    let s = n.format().mode(Mode::International).to_string();
    if nanp { s.replace(' ', "-") } else { s }
}

fn national(n: &PhoneNumber, ours: Option<&str>) -> String {
    let s = n.format().mode(Mode::National).to_string();
    match ours {
        Some("PE") => s.replace(['(', ')'], ""),
        Some(c) if NATIONAL_HYPHENS_AS_SPACES.contains(&c) => s.replace('-', " "),
        _ => s,
    }
}

enum Link {
    None,
    Number(String),
    Other,
    Foreign,
}

fn whatsapp_number(s: &str) -> Link {
    let lower = s.to_ascii_lowercase();
    let rest = if let Some((scheme, rest)) = lower.split_once("://") {
        if !scheme.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Link::None;
        }
        if scheme == "whatsapp" {
            return query_phone(rest).map(Link::Number).unwrap_or(Link::Other);
        }
        rest
    } else if ["wa.me/", "whatsapp.com/", "www.whatsapp.com/", "api.whatsapp.com/"].iter().any(|p| lower.starts_with(p)) {
        lower.as_str()
    } else {
        return Link::None;
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let ours = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    if !ours("wa.me") && !ours("whatsapp.com") {
        return Link::Foreign;
    }
    if let Some(n) = query_phone(path) {
        return Link::Number(n);
    }
    let first = path.split(['/', '?', '#']).next().unwrap_or_default();
    if ours("wa.me") && !first.is_empty() && !["qr", "message", "c"].contains(&first) {
        return Link::Number(format!("+{}", first.trim_start_matches('+')));
    }
    Link::Other
}

fn query_phone(s: &str) -> Option<String> {
    let (_, query) = s.split_once('?')?;
    let v = query.split('&').find_map(|p| p.strip_prefix("phone="))?;
    let v = v.replace("%2b", "+").replace("%20", " ");
    let v = v.trim_start_matches(['+', ' ']).trim();
    (!v.is_empty()).then(|| format!("+{v}"))
}

pub fn split(value: &str, place: &Place, whatsapp: bool) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut other = false;
    let mut parts: Vec<String> = Vec::new();
    for p in value.split(';') {
        let p = p.trim();
        match parts.last_mut() {
            Some(last) if !whatsapp && phone_extension(p).is_some() => {
                last.push(';');
                last.push_str(p);
            }
            _ => parts.push(p.to_string()),
        }
    }
    for part in parts.into_iter().filter(|p| !p.is_empty()) {
        if whatsapp {
            out.push(part);
            continue;
        }
        let (pieces, cut) = cut_others(&part, place);
        other |= cut;
        out.extend(pieces);
    }
    (out, other)
}

const WORDS: &[&str] = &["or", "and", "oder", "y", "ou", "o"];

fn cut_others(part: &str, place: &Place) -> (Vec<String>, bool) {
    let readable = |s: &str| read(s, place, false).verdict != Verdict::Bad;
    let slash = part.contains('/');
    let slash_is_space = slash && readable(part);
    let mut pieces: Vec<String> = vec![String::new()];
    let mut cut = false;
    let chars: Vec<char> = part.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let rest: String = chars[i..].iter().collect();
        let comma_ext = c == ',' && rest[1..].trim_start().to_ascii_lowercase().starts_with("ext");
        if (c == ',' && !comma_ext) || c == '|' || (c == '/' && !slash_is_space) {
            pieces.push(String::new());
            cut = true;
            i += 1;
            continue;
        }
        if c == ' ' {
            let lower = rest.to_ascii_lowercase();
            if let Some(w) = WORDS.iter().find(|w| lower[1..].starts_with(**w) && lower[1 + w.len()..].starts_with(' ')) {
                pieces.push(String::new());
                cut = true;
                i += 2 + w.chars().count();
                continue;
            }
        }
        if let Some(p) = pieces.last_mut() {
            p.push(c);
        }
        i += 1;
    }
    let mut pieces: Vec<String> = pieces.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if slash && !slash_is_space && let [a, b] = &part.split('/').map(str::trim).collect::<Vec<_>>()[..] {
        let short = b.len() <= 4 || place.code() == Some("BR");
        let ends_in_digits = b.len() < a.len() && a.as_bytes()[a.len() - b.len()..].iter().all(u8::is_ascii_digit);
        if !b.is_empty() && short && ends_in_digits && b.chars().all(|c| c.is_ascii_digit()) && readable(a) {
            let other = format!("{}{b}", &a[..a.len() - b.len()]);
            if readable(&other) {
                pieces = vec![a.to_string(), other];
            }
        }
    }
    (pieces, cut)
}

#[cfg(test)]
mod tests;
