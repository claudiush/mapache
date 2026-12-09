use mapache_core::testkit::Builder;
use mapache_core::Prim;

#[test]
fn my_rules_show_on_the_selected_object_edited_or_not() {
    let dir = std::env::temp_dir().join(format!("mapache-selected-packs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    mapache_packs::manage::set_root(Some(dir.clone()));
    mapache_validator::packs::register();
    let rule = serde_json::from_value(serde_json::json!({ "when": "highway=residential -surface", "say": "Street without surface", "severity": "info" })).unwrap();
    mapache_packs::manage::set_local_rules(vec![rule]).expect("My rules kept");

    let mut b = Builder::new();
    let (n1, n2) = (b.node(40.0, -3.0, &[]), b.node(40.001, -3.0, &[]));
    let w = Prim::Way(b.way(&[n1, n2], &[("highway", "residential"), ("name", "Calle Amado Nervo")]));
    let ds = b.done();
    assert!(!ds.meta(w).is_edited());
    let mine = |issues: Vec<mapache_validator::Issue>| issues.into_iter().filter(|i| i.source.as_ref().is_some_and(|s| s.pack == mapache_packs::manage::LOCAL)).map(|i| (i.message, i.key)).collect::<Vec<_>>();

    assert_eq!(mine(mapache_validator::validate_selected(&ds, w)), [("My rules: Street without surface".to_string(), Some("surface".to_string()))]);
    assert!(mine(mapache_validator::validate_objects(&ds, &[w])).is_empty(), "the Issues tab: edited objects only");

    mapache_packs::manage::set_root(None);
    let _ = std::fs::remove_dir_all(&dir);
}
