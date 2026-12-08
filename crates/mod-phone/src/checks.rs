use mapache_core::borders::{real_place_of, real_places, Borders};
use mapache_core::{DataSet, Prim};
use mapache_validator::{issue, set_tags_fix, Issue, Severity};
use serde_json::{Map, Value};

use crate::number::{self, Place, Reading, Verdict};

pub const CATALOG: &[(&str, &str)] = &[
    ("phone_invalid", "Invalid phone number"),
    ("phone_format", "Phone number written an unusual way"),
    ("phone_separator", "Phone numbers not separated by ;"),
    ("phone_not_mobile", "Not a mobile number in a mobile key"),
    ("phone_duplicate", "Same phone number twice"),
    ("phone_numbered_key", "Phone number in a numbered key"),
];

pub const OFF_BY_DEFAULT: &[&str] = &["phone_format"];

const PHONE_KEYS: &[&str] = &["phone", "contact:phone", "mobile", "contact:mobile", "phone:mobile"];
const MOBILE_KEYS: &[&str] = &["mobile", "contact:mobile", "phone:mobile"];
const FAX_KEYS: &[&str] = &["fax", "contact:fax"];
const WHATSAPP: &str = "contact:whatsapp";

pub(crate) fn numbered_key(key: &str) -> Option<&'static str> {
    let (contact, rest) = match key.strip_prefix("contact:") {
        Some(r) => (true, r),
        None => (false, key),
    };
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let numbered = rest.strip_prefix("phone").is_some_and(|n| digits(n.strip_prefix(['_', ':']).unwrap_or(n)));
    if numbered {
        return Some(if contact { "contact:phone" } else { "phone" });
    }
    key.strip_prefix("contact").and_then(|r| r.strip_suffix(":phone")).filter(|n| digits(n)).map(|_| "contact:phone")
}

fn country_of(ds: &DataSet, p: Prim) -> Option<phonenumber::country::Id> {
    let at = real_place_of(ds, p)?;
    Borders::builtin().countries_at(at.lon(), at.lat()).iter().find_map(|c| number::country(c))
}

struct Found {
    key: &'static str,
    text: String,
    reading: Reading,
}

impl Found {
    fn written(&self) -> &str {
        match &self.reading.verdict {
            Verdict::Better(b) => b,
            _ => &self.text,
        }
    }
}

fn tags(pairs: &[(&str, Option<String>)]) -> Value {
    let map: Map<String, Value> = pairs.iter().map(|(k, v)| (k.to_string(), v.clone().map_or(Value::Null, Value::String))).collect();
    Value::Object(map)
}

fn with(ds: &DataSet, p: Prim, found: &[Found], key: &str, more: &str) -> String {
    let mut all: Vec<&str> = found.iter().filter(|f| f.key == key).map(|f| f.text.as_str()).collect();
    if all.is_empty()
        && let Some(have) = ds.tag(p, key).map(str::trim).filter(|v| !v.is_empty())
    {
        all.push(have);
    }
    all.push(more);
    all.join(";")
}

fn without(numbers: &[&Found], skip: &Found) -> Option<String> {
    let rest: Vec<&str> = numbers.iter().filter(|f| !std::ptr::eq(**f, skip)).map(|f| f.text.as_str()).collect();
    (!rest.is_empty()).then(|| rest.join(";"))
}

pub fn check(ds: &DataSet, p: Prim, out: &mut Vec<Issue>) {
    if !ds.is_live(p) {
        return;
    }
    let keys: Vec<(&'static str, &str)> = ds
        .tag_pairs(p)
        .filter_map(|(k, v)| PHONE_KEYS.iter().chain(FAX_KEYS).chain([&WHATSAPP]).find(|x| **x == k).map(|x| (*x, v)))
        .collect();
    let numbered_keys: Vec<(&str, &str, &'static str)> = ds.tag_pairs(p).filter_map(|(k, v)| numbered_key(k).map(|b| (k, v, b))).collect();
    if (keys.is_empty() && numbered_keys.is_empty()) || !real_places(ds) {
        return;
    }
    let country = country_of(ds, p);
    let has = |k: &str, v: &str| ds.tag(p, k) == Some(v);
    let place = Place { country, has: &has };
    let mut found: Vec<Found> = Vec::new();
    for (k, v) in keys {
        let whatsapp = k == WHATSAPP;
        let (texts, other) = number::split(v, &place, whatsapp);
        let start = found.len();
        found.extend(texts.into_iter().map(|text| Found { key: k, reading: number::read(&text, &place, whatsapp), text }));
        let mine = &found[start..];
        if other {
            let joined = mine.iter().map(|f| f.text.as_str()).collect::<Vec<_>>().join(";");
            out.push(issue(Severity::Warning, "phone_separator", "Phone numbers not separated by ;", format!("{k}={v}"), vec![p], set_tags_fix(tags(&[(k, Some(joined))]), "Separate with ;")).on_key(k));
        }
        let bad: Vec<&str> = mine.iter().filter(|f| f.reading.verdict == Verdict::Bad).map(|f| f.text.as_str()).collect();
        if !bad.is_empty() {
            let bad = bad.join(", ");
            let detail = match country.as_ref().map(|c| c.as_ref()) {
                Some(country) => format!("{k}: {bad} isn't a valid number in {country}"),
                None => format!("{k}: {bad} isn't a valid number"),
            };
            out.push(issue(Severity::Warning, "phone_invalid", "Invalid phone number", detail, vec![p], None).on_key(k));
        }
        let changes: Vec<String> = mine.iter().filter(|f| matches!(f.reading.verdict, Verdict::Better(_))).map(|f| format!("{} → {}", f.text, f.written())).collect();
        if !changes.is_empty() {
            let joined = mine.iter().map(Found::written).collect::<Vec<_>>().join(";");
            out.push(issue(Severity::Warning, "phone_format", "Phone number written an unusual way", format!("{k}: {}", changes.join(", ")), vec![p], set_tags_fix(tags(&[(k, Some(joined))]), "Write it the usual way")).on_key(k));
        }
    }
    for (k, v, base) in numbered_keys {
        let fix = if v.trim().is_empty() { set_tags_fix(tags(&[(k, None)]), format!("Remove {k}")) } else { set_tags_fix(tags(&[(base, Some(with(ds, p, &found, base, v.trim()))), (k, None)]), format!("Move to {base}")) };
        out.push(issue(Severity::Info, "phone_numbered_key", "Phone number in a numbered key", format!("{k}: numbers go together in {base}, separated by ;"), vec![p], fix).on_key(k));
    }
    duplicates(p, &found, out);
    not_mobile(ds, p, &found, out);
}

fn duplicates(p: Prim, found: &[Found], out: &mut Vec<Issue>) {
    let group = |k: &'static str| -> &'static str { if PHONE_KEYS.contains(&k) { "phone" } else { k } };
    let rank = |k: &str| PHONE_KEYS.iter().chain(FAX_KEYS).position(|x| *x == k).unwrap_or(usize::MAX);
    let mut order: Vec<&Found> = found.iter().filter(|f| f.key != WHATSAPP && f.reading.number.is_some()).collect();
    order.sort_by_key(|f| rank(f.key));
    for (i, later) in order.iter().enumerate() {
        let Some(first) = order[..i].iter().find(|f| group(f.key) == group(later.key) && f.reading.number == later.reading.number) else { continue };
        let k = later.key;
        let of_key: Vec<&Found> = found.iter().filter(|f| f.key == k).collect();
        let fix = set_tags_fix(tags(&[(k, without(&of_key, later))]), format!("Remove it from {k}"));
        let (number, other) = (&later.text, first.key);
        let detail = if other == k { format!("{number} is twice in {k}") } else { format!("{number} is in {other} and in {k}") };
        out.push(issue(Severity::Warning, "phone_duplicate", "Same phone number twice", detail, vec![p], fix).on_key(k));
    }
}

fn not_mobile(ds: &DataSet, p: Prim, found: &[Found], out: &mut Vec<Issue>) {
    let target = if ds.tag(p, "phone").is_none() && ds.tag(p, "contact:phone").is_some() { "contact:phone" } else { "phone" };
    for f in found.iter().filter(|f| MOBILE_KEYS.contains(&f.key) && f.reading.not_mobile && f.reading.verdict != Verdict::Bad) {
        let elsewhere = found.iter().any(|o| !MOBILE_KEYS.contains(&o.key) && o.key != WHATSAPP && !FAX_KEYS.contains(&o.key) && o.reading.number == f.reading.number);
        if elsewhere {
            continue;
        }
        let of_key: Vec<&Found> = found.iter().filter(|o| o.key == f.key).collect();
        let fix = set_tags_fix(tags(&[(f.key, without(&of_key, f)), (target, Some(with(ds, p, found, target, f.written())))]), format!("Move it to {target}"));
        let (k, number) = (f.key, &f.text);
        out.push(issue(Severity::Warning, "phone_not_mobile", "Not a mobile number in a mobile key", format!("{k}: {number} isn't a mobile number"), vec![p], fix).on_key(k));
    }
}
