pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn parse(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> { s.get(r)?.parse().ok() };
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se)
}

pub fn format(t: i64) -> String {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

pub fn period(s: &str) -> Option<(i64, i64)> {
    let parts: Vec<&str> = s.split('-').collect();
    let num = |i: usize, len: usize| parts.get(i).filter(|p| p.len() == len && p.bytes().all(|b| b.is_ascii_digit())).and_then(|p| p.parse::<i64>().ok());
    let y = num(0, 4)?;
    let at = |y, m, d| days_from_civil(y, m, d) * 86_400;
    match parts.len() {
        1 => Some((at(y, 1, 1), at(y + 1, 1, 1))),
        2 => {
            let m = num(1, 2).filter(|m| (1..=12).contains(m))?;
            Some((at(y, m, 1), if m == 12 { at(y + 1, 1, 1) } else { at(y, m + 1, 1) }))
        }
        3 => {
            let (m, d) = (num(1, 2).filter(|m| (1..=12).contains(m))?, num(2, 2)?);
            let start = at(y, m, d);
            (d >= 1 && civil_from_days(start / 86_400) == (y, m, d)).then_some((start, start + 86_400))
        }
        _ => None,
    }
}

pub fn minutes(t: i64) -> String {
    format(t)[..16].replace('T', " ")
}

pub fn day(t: i64) -> String {
    format(t)[..10].to_string()
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    #[test]
    fn periods_as_written() {
        let t = |s: &str| super::parse(s).unwrap();
        assert_eq!(super::period("2020"), Some((t("2020-01-01T00:00:00Z"), t("2021-01-01T00:00:00Z"))));
        assert_eq!(super::period("2020-12"), Some((t("2020-12-01T00:00:00Z"), t("2021-01-01T00:00:00Z"))));
        assert_eq!(super::period("2024-02-29"), Some((t("2024-02-29T00:00:00Z"), t("2024-03-01T00:00:00Z"))));
        for bad in ["20", "2020-13", "2020-4", "2023-02-29", "2020-04-31", "2020-01-00", "2020-01-01-01", "x", ""] {
            assert_eq!(super::period(bad), None, "{bad}");
        }
    }

    #[test]
    fn for_people() {
        use super::{day, minutes};
        assert_eq!(minutes(0), "1970-01-01 00:00");
        assert_eq!(minutes(1_709_648_400), "2024-03-05 14:20");
        assert_eq!(day(1_709_648_400), "2024-03-05");
        assert_eq!(minutes(-60), "1969-12-31 23:59");
    }

    #[test]
    fn roundtrip() {
        for s in ["1970-01-01T00:00:00Z", "2024-02-29T23:59:59Z", "2012-09-12T08:05:01Z"] {
            assert_eq!(super::format(super::parse(s).unwrap()), s);
        }
        assert_eq!(super::parse("1970-01-02T00:00:00Z"), Some(86_400));
        assert_eq!(super::parse("garbage"), None);
    }
}
