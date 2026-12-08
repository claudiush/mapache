use mapache_core::testkit::Builder;
use mapache_core::{DataSet, Prim};
use mapache_editor::module::Module;
use mapache_validator::Issue;
use serde_json::json;

const MADRID: (f64, f64) = (40.4168, -3.7038);
const MEXICO_CITY: (f64, f64) = (19.4326, -99.1332);

fn issues_at(at: (f64, f64), tags: &[(&str, &str)]) -> Vec<Issue> {
    mapache_core::borders::set_real_places(|server| server != Some("https://elsewhere.example.org"));
    let mut b = Builder::new();
    let mut all = vec![("shop", "bakery")];
    all.extend_from_slice(tags);
    let n = b.node(at.0, at.1, &all);
    let ds = b.done();
    let mut out = Vec::new();
    crate::checks::check(&ds, Prim::Node(n), &mut out);
    out
}

fn codes(issues: &[Issue]) -> Vec<&str> {
    issues.iter().map(|i| i.code).collect()
}

fn fixed(issue: &Issue) -> serde_json::Value {
    let fix = issue.fix.as_ref().expect("a fix");
    assert_eq!(fix.action, "edit.set_tags");
    fix.params["tags"].clone()
}

#[test]
fn numbers_written_well_say_nothing() {
    assert!(issues_at(MADRID, &[("phone", "+34 912 34 56 78"), ("mobile", "+34 600 00 00 00")]).is_empty());
    assert!(issues_at(MADRID, &[("phone", "+34 912345678;+34 91 123 45 67")]).is_empty());
    assert!(issues_at(MEXICO_CITY, &[("phone", "+52 55 1234 5678"), ("contact:whatsapp", "https://wa.me/message/ZQ4YRTMO7OUAJ1")]).is_empty());
}

#[test]
fn a_national_number_gets_its_country_code() {
    let issues = issues_at(MADRID, &[("phone", "912 34 56 78")]);
    assert_eq!(codes(&issues), ["phone_format"]);
    assert_eq!(fixed(&issues[0]), json!({ "phone": "+34 912 34 56 78" }));
    assert_eq!(issues[0].detail, "phone: 912 34 56 78 → +34 912 34 56 78");
    let issues = issues_at(MEXICO_CITY, &[("phone", "55 1234 5678")]);
    assert_eq!(fixed(&issues[0]), json!({ "phone": "+52 55 1234 5678" }));
}

#[test]
fn a_number_not_valid_there() {
    let issues = issues_at(MADRID, &[("phone", "+34 912 34 56 78;12 34")]);
    assert_eq!(codes(&issues), ["phone_invalid"]);
    assert_eq!(issues[0].detail, "phone: 12 34 isn't a valid number in ES");
    assert_eq!(issues[0].key.as_deref(), Some("phone"));
    assert_eq!(serde_json::to_value(&issues[0]).unwrap()["key"], "phone");
    assert!(issues[0].fix.is_none());
}

#[test]
fn other_separators_become_semicolons() {
    let issues = issues_at(MADRID, &[("phone", "+34 912 34 56 78, +34 600 00 00 00")]);
    assert_eq!(codes(&issues), ["phone_separator"]);
    assert_eq!(fixed(&issues[0]), json!({ "phone": "+34 912 34 56 78;+34 600 00 00 00" }));
}

#[test]
fn extensions_as_the_wiki_writes_them() {
    assert!(issues_at(MADRID, &[("phone", "+34 912 34 56 78 ext. 12")]).is_empty());
    assert!(issues_at(MADRID, &[("phone", "+34 912 34 56 78 x12")]).is_empty());
    let issues = issues_at(MADRID, &[("phone", "+34 912 34 56 78;ext=12")]);
    assert_eq!(fixed(&issues[0]), json!({ "phone": "+34 912 34 56 78 ext. 12" }));
}

#[test]
fn a_landline_in_mobile_moves_to_phone() {
    let issues = issues_at(MADRID, &[("mobile", "+34 912 34 56 78;+34 600 00 00 00")]);
    assert_eq!(codes(&issues), ["phone_not_mobile"]);
    assert_eq!(fixed(&issues[0]), json!({ "mobile": "+34 600 00 00 00", "phone": "+34 912 34 56 78" }));
    let issues = issues_at(MADRID, &[("contact:mobile", "+34 912 34 56 78"), ("contact:phone", "+34 913 00 00 00")]);
    assert_eq!(fixed(&issues[0]), json!({ "contact:mobile": null, "contact:phone": "+34 913 00 00 00;+34 912 34 56 78" }));
    let issues = issues_at(MADRID, &[("mobile", "+34 912 34 56 78"), ("phone", "+34 913 00 00 00, +34 914 00 00 00")]);
    let moved = issues.iter().find(|i| i.code == "phone_not_mobile").unwrap();
    assert_eq!(fixed(moved), json!({ "mobile": null, "phone": "+34 913 00 00 00;+34 914 00 00 00;+34 912 34 56 78" }));
}

#[test]
fn the_same_number_twice() {
    let issues = issues_at(MADRID, &[("phone", "+34 912 34 56 78"), ("contact:phone", "+34 912345678")]);
    assert_eq!(codes(&issues), ["phone_duplicate"]);
    assert_eq!(fixed(&issues[0]), json!({ "contact:phone": null }));
    assert_eq!(issues[0].detail, "+34 912345678 is in phone and in contact:phone");
    let issues = issues_at(MADRID, &[("phone", "+34 912 34 56 78;+34 600 00 00 00;+34 912 34 56 78")]);
    assert_eq!(fixed(&issues[0]), json!({ "phone": "+34 912 34 56 78;+34 600 00 00 00" }));
    let issues = issues_at(MADRID, &[("phone", "+34 912 34 56 78"), ("mobile", "+34 912 34 56 78")]);
    assert_eq!(codes(&issues), ["phone_duplicate"]);
    assert_eq!(fixed(&issues[0]), json!({ "mobile": null }));
    assert!(issues_at(MADRID, &[("phone", "+34 912 34 56 78"), ("fax", "+34 912 34 56 78")]).is_empty());
}

#[test]
fn numbered_keys_go_into_one() {
    let issues = issues_at(MADRID, &[("phone", "+34 912 34 56 78"), ("phone_2", "+34 600 00 00 00")]);
    assert_eq!(codes(&issues), ["phone_numbered_key"]);
    assert_eq!(fixed(&issues[0]), json!({ "phone": "+34 912 34 56 78;+34 600 00 00 00", "phone_2": null }));
    let issues = issues_at(MADRID, &[("phone", "+34 912 34 56 78"), ("phone_2", " ")]);
    assert_eq!(fixed(&issues[0]), json!({ "phone_2": null }));
    for (k, base) in [("phone1", "phone"), ("phone:2", "phone"), ("contact:phone_2", "contact:phone"), ("contact1:phone", "contact:phone")] {
        assert_eq!(super::checks::numbered_key(k), Some(base), "{k}");
    }
    for k in ["phone", "phone:mobile", "contact:phone", "phone:es"] {
        assert_eq!(super::checks::numbered_key(k), None, "{k}");
    }
}

#[test]
fn nothing_on_a_map_of_another_world() {
    mapache_core::borders::set_real_places(|server| server != Some("https://elsewhere.example.org"));
    let mut b = Builder::new();
    let n = b.node(MADRID.0, MADRID.1, &[("shop", "bakery"), ("phone", "12")]);
    let mut ds: DataSet = b.done();
    ds.server = Some("https://elsewhere.example.org".into());
    let mut out = Vec::new();
    crate::checks::check(&ds, Prim::Node(n), &mut out);
    assert!(out.is_empty());
}

#[test]
fn checks_run_in_the_validator() {
    mapache_core::borders::set_real_places(|server| server != Some("https://elsewhere.example.org"));
    let mut b = Builder::new();
    b.node(MADRID.0, MADRID.1, &[("shop", "bakery"), ("phone", "912 34 56 78"), ("mobile", "+34 912 34 56 79")]);
    let ds = b.done();
    mapache_validator::set_checks(crate::Phone.checks(), crate::Phone.check_catalog());
    mapache_validator::set_off_by_default(crate::Phone.off_by_default());
    let found = |ds: &DataSet| -> Vec<&'static str> { mapache_validator::validate(ds, mapache_validator::Scope::All).iter().map(|i| i.code).filter(|c| c.starts_with("phone_")).collect() };
    assert_eq!(found(&ds), ["phone_not_mobile"]);
}
