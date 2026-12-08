use mapache_core::{DataSet, Prim};
use mapache_validator::{issue, Issue, Severity};

pub const CATALOG: &[(&str, &str)] = &[("hours_invalid", "Invalid opening hours or times")];

const TIMES: &[(&str, &str)] = &[("collection_times", "Invalid collection times"), ("service_times", "Invalid service times")];

fn message(key: &str) -> Option<&'static str> {
    if crate::is_hours_key(key) {
        return Some("Invalid opening hours");
    }
    TIMES.iter().find(|(k, _)| *k == key).map(|(_, m)| *m)
}

pub fn unreadable_at(value: &str) -> Option<usize> {
    use opening_hours_syntax::Error;
    match opening_hours_syntax::parse(value) {
        Ok(_) => None,
        Err(Error::Syntax(e)) => Some(match e.location {
            pest::error::InputLocation::Pos(at) | pest::error::InputLocation::Span((at, _)) => at,
        }),
        Err(e) if e.is_implementation_error() || matches!(e, Error::Unsupported(_)) => None,
        Err(_) => Some(0),
    }
}

pub fn unreadable_times_at(value: &str) -> Option<usize> {
    let b = value.as_bytes();
    let near = |mut i: usize, back: bool| -> Option<u8> {
        loop {
            if back {
                i = i.checked_sub(1)?;
            } else if i >= b.len() {
                return None;
            }
            if !b[i].is_ascii_whitespace() {
                return Some(b[i]);
            }
            if !back {
                i += 1;
            }
        }
    };
    let (mut read, mut added) = (String::with_capacity(value.len() + 8), Vec::new());
    let (mut i, mut quoted, mut from) = (0, false, 0);
    while i < b.len() {
        if b[i] == b'\x22' {
            quoted = !quoted;
        }
        let starts = !quoted && b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_digit() || b[i - 1] == b':'));
        let hours = (i..b.len().min(i + 2)).take_while(|&j| b[j].is_ascii_digit()).count();
        let end = i + hours + 3;
        let time = starts && hours > 0 && end <= b.len() && b[i + hours] == b':' && b[i + hours + 1..end].iter().all(u8::is_ascii_digit) && b.get(end).is_none_or(|c| !c.is_ascii_digit());
        if time {
            let point = !matches!(near(i, true), Some(b'-' | b'+' | b'/')) && !matches!(near(end, false), Some(b'-' | b'+' | b'/'));
            if point {
                read.push_str(&value[from..end]);
                read.push('+');
                added.push(end);
                from = end;
            }
            i = end;
            continue;
        }
        i += 1;
    }
    read.push_str(&value[from..]);
    unreadable_at(&read).map(|at| at - added.iter().enumerate().filter(|(n, e)| **e + n < at).count())
}

pub fn check(ds: &DataSet, p: Prim, out: &mut Vec<Issue>) {
    if !ds.is_live(p) {
        return;
    }
    for (k, v) in ds.tag_pairs(p).filter(|(_, v)| !v.trim().is_empty()) {
        let Some(message) = message(k) else { continue };
        let found = if crate::is_hours_key(k) { unreadable_at(v) } else { unreadable_times_at(v) };
        let Some(at) = found else { continue };
        let rest: String = v.get(at..).unwrap_or(v).chars().take(24).collect();
        let detail = if at == 0 || rest.is_empty() { format!("{k}={v}: not in the opening hours syntax") } else { format!("{k}={v}: can't be read from “{rest}”") };
        out.push(issue(Severity::Warning, "hours_invalid", message, detail, vec![p], None).on_key(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &[&str] = &[
        "24/7",
        "Mo-Fr 09:00-18:00",
        "Mo-Fr 9:00-17:00",
        "mo-fr 09:00-18:00",
        "Mo-Fr 08:00-12:00,13:00-17:30; Sa 09:00-12:00; PH off",
        "Mo-Fr 22:00-02:00",
        "Fr 17:00+",
        "sunrise-sunset",
        "Mo-Su (sunset-01:00)-24:00",
        "Jun-Sep Mo-Su 10:00-20:00",
        "SH Mo-Fr 08:00-12:00",
        "week 01-53/2 Mo 08:00-12:00",
        "Dec 25 off",
        "Mo 09:00-12:00 || \"call\"",
        "\"by appointment\"",
        "Mo-Fr 08:00-18:00; Sa 10:00-14:00 \"summer only\"",
    ];

    #[test]
    fn opening_hours_as_the_wiki_writes_them() {
        for v in GOOD {
            assert_eq!(unreadable_at(v), None, "{v}");
        }
    }

    #[test]
    fn what_cant_be_read_and_where() {
        assert_eq!(unreadable_at("asdad"), Some(0));
        assert_eq!(unreadable_at("Mo-Fr 9-17"), Some(6));
        assert!(unreadable_at("Lunes 9:00-14:00").is_some());
        assert!(unreadable_at("Mo-Fr 08:00-18:00 and Sa").is_some());
    }

    #[test]
    fn the_panels_own_values_are_read() {
        for v in GOOD {
            if let Some(h) = crate::syntax::parse_all(v) {
                let written = crate::syntax::format_all(&h);
                assert_eq!(unreadable_at(&written), None, "{v} → {written}");
            }
        }
    }

    #[test]
    fn about_its_key() {
        let mut ds = DataSet::new();
        let p = crate::tests::node(&mut ds, &[("shop", "bakery"), ("opening_hours", "asdad"), ("opening_hours:kitchen", "Mo 9-12"), ("opening_hours:url", "x y")]);
        let mut out = Vec::new();
        check(&ds, p, &mut out);
        let got: Vec<(&str, &str)> = out.iter().map(|i| (i.key.as_deref().unwrap(), i.detail.as_str())).collect();
        assert_eq!(got, [("opening_hours", "opening_hours=asdad: not in the opening hours syntax"), ("opening_hours:kitchen", "opening_hours:kitchen=Mo 9-12: can't be read from “9-12”")]);
    }

    #[test]
    fn points_in_time_where_times_are_points() {
        for v in ["Mo-Fr 09:00,17:00; Sa 10:00", "Mo-Sa 9:00", "Mo-Fr (sunrise+01:00)-12:00", "Mo-Fr (sunset-00:30)-22:00", "Su 10:00-11:00", "Mo-Fr 08:00-12:00/01:00", "Mo-Fr 17:00+", "Mo 09:00 \"10:00\""] {
            assert_eq!(unreadable_times_at(v), None, "{v}");
        }
        assert_eq!(unreadable_times_at("Mo-Fr 09:00,17:00 x"), Some(18));
        assert_eq!(unreadable_times_at("asdad"), Some(0));
        assert!(unreadable_at("Mo-Fr 09:00").is_some());
    }

    #[test]
    fn collection_and_service_times() {
        let mut ds = DataSet::new();
        let good = crate::tests::node(&mut ds, &[("amenity", "post_box"), ("collection_times", "Mo-Fr 09:00,17:00; Sa 10:00"), ("service_times", "Su 10:00-11:00")]);
        let bad = crate::tests::node(&mut ds, &[("amenity", "post_box"), ("collection_times", "Mo-Fr 9h"), ("service_times", "domingo 10:00")]);
        let mut out = Vec::new();
        check(&ds, good, &mut out);
        assert!(out.is_empty(), "{out:?}");
        check(&ds, bad, &mut out);
        let got: Vec<(&str, &str)> = out.iter().map(|i| (i.key.as_deref().unwrap(), i.message.as_str())).collect();
        assert_eq!(got, [("collection_times", "Invalid collection times"), ("service_times", "Invalid service times")]);
    }
}
