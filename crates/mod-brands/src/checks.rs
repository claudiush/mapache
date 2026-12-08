use mapache_core::{DataSet, Prim};
use mapache_validator::{issue, Fix, Issue, Severity};
use serde_json::json;

pub const CATALOG: &[(&str, &str)] = &[("brand_tags", "Brand tags missing")];

pub fn check(ds: &DataSet, p: Prim, out: &mut Vec<Issue>) {
    if !mapache_validator::is_enabled("brand_tags") || !mapache_io::osm_auth::on_earth(ds.server.as_deref()) {
        return;
    }
    let Some(index) = crate::index() else { return };
    if ds.tags(p).is_empty() {
        return;
    }
    let Some(item) = index.matches(ds, p).into_iter().next() else { return };
    let missing: Vec<String> = item.changes(ds, p).into_iter().filter(|(_, have, _)| have.is_none()).map(|(k, _, _)| k).collect();
    if missing.is_empty() {
        return;
    }
    out.push(issue(Severity::Warning, "brand_tags", "Brand tags missing", format!("{} ({}): add {}", item.name, item.kind.label(), missing.join(", ")), vec![p], Some(Fix::new("Add the brand's tags", "tool.brand_set", json!({ "id": item.id, "only_missing": true })))).on_key(&missing[0]));
}
