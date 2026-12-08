use super::*;

const CASES: &[(&str, &str, &str, &str, &str, bool)] = &[
    ("GB", "phone", "", "+442079460000", "", false),
    ("GB", "phone", "", "+ 44 20 79 46 00 00", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44  20 79 46 00 00", "+44 20 7946 0000", false),
    ("GB", "phone", "", "02079460000", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44 20 7946 0000", "", false),
    ("GB", "phone", "", "020 7946  0000", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44 20 7946 0000 x123", "", false),
    ("GB", "phone", "", "+44 20 7946 0000 ext.123", "+44 20 7946 0000 ext. 123", false),
    ("GB", "phone", "", "+44 20 7946 0000 extension 123", "+44 20 7946 0000 ext. 123", false),
    ("GB", "phone", "", "+44 7946 123456", "", false),
    ("GB", "mobile", "", "+44 20 7946 0000", "!", true),
    ("GB", "phone", "", "0800 00 1234", "", false),
    ("GB", "phone", "", "+44 800 00 1234", "", false),
    ("GB", "phone", "", "0800-00-1234", "0800 001234", false),
    ("GB", "phone", "", "(+44) 0800 00 1234", "+44 800 001234", false),
    ("GB", "phone", "", "0044 0800 00 1234", "+44 800 001234", false),
    ("GB", "phone", "", "+44 20\t7946\t0000", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44 20\u{2009}7946\u{2009}00\u{2009}00", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44 20_7946_0000", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44 20·7946·0000", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44~20~7946~0000", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44 \u{2069}20 7946 0000", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44 \u{2068}20 7946 0000", "+44 20 7946 0000", false),
    ("GB", "phone", "", "+44 \u{202D}20 7946 0000\u{202C}", "+44 20 7946 0000", false),
    ("ZA", "phone", "", "011 555 1234", "+27 11 555 1234", false),
    ("ZA", "phone", "", "+27 11 555 1234", "", false),
    ("ZA", "phone", "", "011 555", "!", false),
    ("ZA", "phone", "", "+27 51 435 GPJA", "!", false),
    ("US", "phone", "", "213 373 4253", "+1-213-373-4253", false),
    ("US", "phone", "", "+121 337 34253", "", false),
    ("US", "phone", "", "+1-213-373-4253", "", false),
    ("US", "phone", "", "+1-213--373-4253", "+1-213-373-4253", false),
    ("US", "phone", "", "866-590-0601", "+1-866-590-0601", false),
    ("US", "phone", "", "+1 304-845-9810 x403", "", false),
    ("US", "phone", "", "+1-304-845-9810 extension 403", "+1-304-845-9810 ext. 403", false),
    ("US", "phone", "", "1-870-KAKESNY", "+1-870-525-3769", false),
    ("US", "phone", "", "1-870-kakesny", "+1-870-525-3769", false),
    ("US", "phone", "", "1-870-kak-3769", "!", false),
    ("AU", "phone", "", "1300-TICKET", "1300 842 538", false),
    ("NZ", "phone", "", "0800-PHONES", "0800 746 637", false),
    ("SG", "phone", "", "1800-SINGAPO", "1800 746 4276", false),
    ("PL", "phone", "", "0586774478", "+48 58 677 44 78", false),
    ("PL", "phone", "", "+48 02787", "!", false),
    ("PL", "phone", "", "+48 0586774478", "+48 58 677 44 78", false),
    ("PL", "phone", "", "+48 0586774478 ext. 3", "+48 58 677 44 78 ext. 3", false),
    ("PL", "phone", "", "0000000000", "!", false),
    ("PL", "phone", "", "+48 0586774478 wew. 123", "+48 58 677 44 78 ext. 123", false),
    ("PL", "phone", "", "+48 0586774478 (wewn 123)", "+48 58 677 44 78 ext. 123", false),
    ("DE", "phone", "", "+49 491 4567-1234", "", false),
    ("DE", "phone", "", "+49 491 4567\u{2012}1234", "+49 491 4567-1234", false),
    ("DE", "phone", "", "+49 491 4567-12345", "", false),
    ("DE", "phone", "", "+49 491-4567-1234", "+49 491 4567-1234", false),
    ("DE", "phone", "", "+49 491-4567 - 1234", "+49 491 4567-1234", false),
    ("DE", "phone", "", "+49-4761-3163", "+49 4761 3163", false),
    ("DE", "phone", "", "49 4761 3163", "!", false),
    ("DE", "phone", "", "(+49) 04761 3163", "+49 4761 3163", false),
    ("DE", "phone", "", "-49 521 557666", "!", false),
    ("DE", "phone", "", "(0800) 1234 567", "0800 1234567", false),
    ("DE", "phone", "", "0800 1234 567-123", "", false),
    ("DE", "phone", "", "+49 800 1234 567", "0800 1234567", false),
    ("DE", "phone", "", "0180 4 370037-358", "+49 180 4 370037-358", false),
    ("DE", "phone", "", "+49 180 4 370037-358", "", false),
    ("AT", "phone", "", "800 8481 0000", "0800 84810000", false),
    ("FR", "phone", "", "0820 39 39 00", "", false),
    ("FR", "phone", "", "+33 820 39 39 00", "0 820 39 39 00", false),
    ("RE", "phone", "", "+33 800 39 39 00", "", false),
    ("FR", "phone", "", "+1-800-331-1234", "", false),
    ("IT", "phone", "", "+39712345678", "+39 071 234 5678", false),
    ("IT", "phone", "", "+391234", "!", false),
    ("IT", "phone", "", "+39 90377129", "+39 090 377129", false),
    ("MA", "phone", "", "+212522312345", "+212 5 22 31 23 45", false),
    ("MA", "phone", "", "+2125223 12345", "+212 5 22 31 23 45", false),
    ("MA", "phone", "", "+ 212 5 22 31 23 45", "+212 5 22 31 23 45", false),
    ("MA", "phone", "", "+212 522 312 345", "", false),
    ("TW", "phone", "", "+886 2 2938 2300#630", "", false),
    ("TW", "phone", "", "+886 2 2938 2300 ext. 630", "", false),
    ("TW", "phone", "", "+886 2 2938 2300~630", "+886 2 2938 2300#630", false),
    ("TW", "phone", "", "+886 2 2938 2300分機630", "+886 2 2938 2300#630", false),
    ("TW", "phone", "", "+886 2 2938 2300 #630", "", false),
    ("SE", "phone", "", "0771-369-123", "077 136 91 23", false),
    ("BR", "phone", "", "4001-1234", "4001 1234", false),
    ("PE", "phone", "", "0800-12345", "0800 12345", false),
    ("VE", "phone", "", "0800-1234567", "0800 1234567", false),
    ("TR", "phone", "", "444 1234", "", false),
    ("TR", "phone", "", "+90 444 1234", "444 1 234", false),
    ("ZA", "contact:whatsapp", "", "27123456789", "+27 12 345 6789", false),
    ("ZA", "contact:whatsapp", "", "wa.me/27123456789", "+27 12 345 6789", false),
    ("ZA", "contact:whatsapp", "", "https://wa.me/27123456789", "+27 12 345 6789", false),
    ("ZA", "contact:whatsapp", "", "https://api.whatsapp.com/send?phone=%2B27123456789", "+27 12 345 6789", false),
    ("GB", "contact:whatsapp", "", "https://wa.me/27123456789", "+27 12 345 6789", false),
    ("BR", "contact:whatsapp", "", "https://api.whatsapp.com/send?phone=5508000874000", "+55 800 087 4000", false),
    ("ZA", "contact:whatsapp", "", "https://wa.me/message/ZQ4YRTMO7OUAJ1", "", false),
    ("ZA", "contact:whatsapp", "", "https://wa.me/qr/ZQ4YRTMO7OUAJ1", "", false),
    ("ZA", "contact:whatsapp", "", "https://wa.me/c/123456798", "", false),
    ("ZA", "contact:whatsapp", "", "https://www.whatsapp.com/channel/ABCD1234", "", false),
    ("ZA", "contact:mobile", "", "https://www.whatsapp.com/channel/ABCD1234", "!", false),
    ("US", "phone", "", "+442079460000", "", false),
    ("GB", "phone", "", "+442079460000", "", false),
    ("CA", "phone", "", "+1-888-865-1234", "", false),
    ("US", "phone", "", "+1-88\u{200D}8-865-1234", "+1-888-865-1234", false),
    ("US", "phone", "", "+1-800-331-1234 x1", "", false),
];

fn reading(country: &str, key: &str, tags: &str, text: &str) -> Reading {
    let tags: Vec<(&str, &str)> = tags.split(';').filter_map(|kv| kv.split_once('=')).collect();
    let has = |k: &str, v: &str| tags.iter().any(|&(a, b)| a == k && b == v);
    read(text, &Place { country: super::country(country), has: &has }, key == "contact:whatsapp")
}

#[test]
fn phone_reports_cases() {
    let mut wrong = Vec::new();
    for &(country, key, tags, text, expected, not_mobile) in CASES {
        let r = reading(country, key, tags, text);
        let want = match expected {
            "" => Verdict::Good,
            "!" => Verdict::Bad,
            e => Verdict::Better(e.to_string()),
        };
        let mobile_ok = !not_mobile || r.not_mobile;
        if (r.verdict != want && !not_mobile) || !mobile_ok {
            wrong.push(format!("{country} {key} {text:?}: {:?}, not mobile {} (want {want:?}, not mobile {not_mobile})", r.verdict, r.not_mobile));
        }
    }
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), CASES.len(), wrong.join("\n"));
}

fn numbers(country: &str, key: &str, value: &str) -> (Vec<String>, bool) {
    let has = |_: &str, _: &str| false;
    let place = Place { country: super::country(country), has: &has };
    let whatsapp = key == "contact:whatsapp";
    let (list, other) = split(value, &place, whatsapp);
    let shown = list
        .iter()
        .map(|n| match read(n, &place, whatsapp).verdict {
            Verdict::Good => n.clone(),
            Verdict::Better(b) => b,
            Verdict::Bad => "!".into(),
        })
        .collect();
    (shown, other)
}

#[test]
fn values_cut_into_numbers() {
    let cases: &[(&str, &str, &str, &[&str], bool)] = &[
        ("GB", "phone", "+44 1389 123456; 01389 123457", &["+44 1389 123456", "+44 1389 123457"], false),
        ("GB", "phone", "+44 1389 123456; +44 1389", &["+44 1389 123456", "!"], false),
        ("GB", "phone", "+44 20 7946 0000, ext 123", &["+44 20 7946 0000 ext. 123"], false),
        ("GB", "phone", r"+44 20 7946 0000\;ext=123", &["+44 20 7946 0000 ext. 123"], false),
        ("GB", "phone", "+44 20 7946 0000;ext=123", &["+44 20 7946 0000 ext. 123"], false),
        ("GB", "phone", "+44 1389 123456 or +44 1389 123457", &["+44 1389 123456", "+44 1389 123457"], true),
        ("GB", "phone", "+44 1389 123456 and +44 1389 123457", &["+44 1389 123456", "+44 1389 123457"], true),
        ("GB", "phone", "+44 1389 123456 ou +44 1389 123457", &["+44 1389 123456", "+44 1389 123457"], true),
        ("GB", "phone", "+44 1389 123456, +44 1389 123457", &["+44 1389 123456", "+44 1389 123457"], true),
        ("GB", "phone", "+44 1389 123456/+44 1389 123457", &["+44 1389 123456", "+44 1389 123457"], true),
        ("GB", "phone", "+44 1389 123456/ +44 1389 123457", &["+44 1389 123456", "+44 1389 123457"], true),
        ("AT", "phone", "+43 664 1234567 / +43 3332 12345", &["+43 664 1234567", "+43 3332 12345"], true),
        ("ZA", "contact:whatsapp", "https://api.whatsapp.com/send?phone=%2B27793145853", &["+27 79 314 5853"], false),
        ("GB", "contact:whatsapp", "https://wa.me/message/ZQ4YRTMO7OUAJ1", &["https://wa.me/message/ZQ4YRTMO7OUAJ1"], false),
        ("GB", "phone", "++44 1389 123456", &["+44 1389 123456"], false),
        ("GB", "phone", "+20 7946 0000", &["+44 20 7946 0000"], false),
        ("GP", "phone", "+590 82 00 00", &["+590 590 82 00 00"], false),
        ("FR", "phone", "+33 5 633611", &["!"], false),
        ("DE", "phone", "+40 9104 15566", &["!"], false),
        ("US", "phone", "+(516) 733-8400", &["+1-516-733-8400"], false),
        ("US", "phone", "+516-733-8400", &["+1-516-733-8400"], false),
        ("US", "phone", "+516 733 8400", &["+1-516-733-8400"], false),
        ("US", "phone", "+647-937-1234", &["+1-647-937-1234"], false),
        ("US", "phone", "1+951 736 4567", &["+1-951-736-4567"], false),
        ("US", "phone", "1-870-KAKESNY", &["+1-870-525-3769"], false),
        ("AU", "phone", "1300-TICKET", &["1300 842 538"], false),
        ("MA", "phone", "+212522941234/45", &["+212 5 22 94 12 34", "+212 5 22 94 12 45"], true),
        ("MA", "phone", "+212522941234/5", &["+212 5 22 94 12 34", "+212 5 22 94 12 35"], true),
        ("MA", "phone", "+212522941234/3579", &["+212 5 22 94 12 34", "+212 5 22 94 35 79"], true),
        ("MA", "phone", "+212522941234/56789", &["+212 5 22 94 12 34", "!"], true),
        ("MA", "phone", "+21252294123/31", &["!", "!"], true),
        ("US", "phone", "+44 2079460000; +1-304-845-9810", &["+44 2079460000", "+1-304-845-9810"], false),
        ("ES", "phone", "+34 912 34 56 78 o +34 600 00 00 00", &["+34 912 34 56 78", "+34 600 00 00 00"], true),
        ("DE", "phone", "030/1234567", &["+49 30 1234567"], false),
        ("DE", "phone", "+49 30 1234\u{2013}56/578", &["+49 30 123456578"], false),
        ("GB", "phone", "+44 20 7946 000\u{2013}0/12", &["+44 20 7946 0000", "!"], true),
        ("ES", "phone", "+34 912 34 56 78;ext=", &["+34 912 34 56 78", "!"], false),
    ];
    let mut wrong = Vec::new();
    for &(country, key, value, want, other) in cases {
        let got = numbers(country, key, value);
        if got.0 != want || got.1 != other {
            wrong.push(format!("{country} {value:?}: {got:?}, want ({want:?}, {other})"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn brazils_missing_nine_however_written() {
    let has = |_: &str, _: &str| false;
    let brazil = Place { country: super::country("BR"), has: &has };
    for written in ["+55 11 8123-4567", "+55 (11) 8123-4567", "+5511812345 67"] {
        assert_eq!(read(written, &brazil, false).verdict, Verdict::Better("+55 11 98123-4567".into()), "{written}");
    }
}

#[test]
fn where_the_country_is_not_known() {
    let has = |_: &str, _: &str| false;
    let nowhere = Place { country: None, has: &has };
    assert_eq!(read("912 34 56 78", &nowhere, false).verdict, Verdict::Good);
    assert_eq!(read("+34 912 34 56 78", &nowhere, false).verdict, Verdict::Good);
    assert_eq!(read("+34 (912) 34.56.78", &nowhere, false).verdict, Verdict::Better("+34 912 34 56 78".into()));
    assert_eq!(read("+34 1", &nowhere, false).verdict, Verdict::Bad);
}
