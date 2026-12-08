use std::collections::BTreeMap;

pub mod mapcss;
pub mod mapcss_pack;

pub type Check = fn(&DataSet, Prim, &mut Vec<Issue>);

static CHECKS: std::sync::RwLock<Vec<Check>> = std::sync::RwLock::new(Vec::new());
static MODULE_CATALOG: std::sync::RwLock<Vec<(&'static str, &'static str)>> = std::sync::RwLock::new(Vec::new());

pub fn set_checks(checks: Vec<Check>, catalog: Vec<(&'static str, &'static str)>) {
    if let Ok(mut c) = CHECKS.write() {
        *c = checks;
    }
    if let Ok(mut c) = MODULE_CATALOG.write() {
        *c = catalog;
    }
    mapache_packs::checks::set_stands_in(stands_in);
}

pub fn stands_in(code: &str) -> bool {
    is_enabled(code) && (module_catalog().iter().any(|(c, _)| *c == code) || BUILTIN.iter().any(|(c, _)| *c == code))
}

pub fn check_title(code: &str) -> Option<&'static str> {
    BUILTIN.iter().chain(mapache_packs::checks::CATALOG).copied().chain(module_catalog()).find(|(c, _)| *c == code).map(|(_, t)| t)
}

static GIVEN: std::sync::RwLock<Option<BTreeMap<String, CheckSetting>>> = std::sync::RwLock::new(None);

pub fn set_check_settings(given: Option<BTreeMap<String, CheckSetting>>) {
    if let Ok(mut g) = GIVEN.write() {
        *g = given;
    }
}

pub fn check_settings() -> BTreeMap<String, CheckSetting> {
    GIVEN.read().ok().and_then(|g| g.clone()).unwrap_or_else(mapache_packs::manage::check_settings)
}

pub const INTEGRITY: &[&str] = &["degenerate_way", "empty_relation", "deleted_reference", "multipolygon_unclosed", "multipolygon_inner_outside"];

static OFF_BY_DEFAULT: std::sync::RwLock<Vec<&'static str>> = std::sync::RwLock::new(Vec::new());

pub fn set_off_by_default(codes: Vec<&'static str>) {
    if let Ok(mut o) = OFF_BY_DEFAULT.write() {
        *o = codes;
    }
}

pub fn is_off_by_default(id: &str) -> bool {
    mapache_packs::checks::ON_REQUEST.contains(&id) || OFF_BY_DEFAULT.read().is_ok_and(|o| o.contains(&id))
}

pub fn is_enabled(id: &str) -> bool {
    enabled_with(id, &check_settings())
}

fn enabled_with(id: &str, settings: &BTreeMap<String, CheckSetting>) -> bool {
    INTEGRITY.contains(&id) || settings.get(id).and_then(|s| s.off).map_or_else(|| !is_off_by_default(id), |off| !off)
}

pub fn set_check(code: &str, on: Option<bool>, severity: Option<Option<mapache_packs::pack::Severity>>) -> Result<(), String> {
    if INTEGRITY.contains(&code) {
        return Err(format!("{code} checks the data's integrity: it is always on"));
    }
    let mut s = mapache_packs::manage::check_changes().get(code).cloned().unwrap_or_default();
    if let Some(on) = on {
        let default_on = enabled_with(code, &mapache_packs::manage::pack_check_settings());
        s.off = (on != default_on).then_some(!on);
    }
    if let Some(sev) = severity {
        s.severity = sev;
    }
    mapache_packs::manage::set_check(code, s)
}

fn severity_with(id: &str, settings: &BTreeMap<String, CheckSetting>) -> Option<Severity> {
    if INTEGRITY.contains(&id) {
        return None;
    }
    settings.get(id).and_then(|s| s.severity).map(|s| match s {
        mapache_packs::pack::Severity::Error => Severity::Error,
        mapache_packs::pack::Severity::Warning => Severity::Warning,
        mapache_packs::pack::Severity::Info => Severity::Info,
    })
}

pub const BUILTIN: &[(&str, &str)] = &[
    ("deprecated_tags", "Outdated tags"),
    ("fixme", "Marked fixme"),
    ("mismatched_geometry", "Tags that don't fit the geometry"),
    ("wiki_geometry", "Tags the OSM wiki documents for other geometries"),
    ("wikidata_missing", "Wikidata item that doesn't exist"),
    ("wikidata_redirect", "Wikidata item merged into another"),
    ("wikidata_not_a_place", "Wikidata item that isn't the place"),
    ("wikidata_far", "Far from its Wikidata item"),
    ("wikidata_kind", "Tags unlike its Wikidata item's"),
    ("untagged_node", "Untagged point"),
    ("untagged_way", "Untagged way"),
    ("degenerate_way", "Way with < 2 nodes"),
    ("unclosed_area", "Unclosed area"),
    ("unknown_highway", "Unknown highway value"),
    ("decimal_comma", "Decimal comma in a measurement"),
    ("field_value", "Value that doesn't fit its field"),
    ("almost_junction", "Road ends near another"),
    ("disconnected_way", "Road not connected"),
    ("duplicate_nodes", "Duplicate nodes"),
    ("crossing_ways", "Ways that cross"),
    ("empty_relation", "Relation without members"),
    ("deleted_reference", "Refers to deleted objects"),
    ("relation_type", "Relation without type"),
    ("multipolygon_unclosed", "Multipolygon ring not closed"),
    ("multipolygon_inner_outside", "Inner ring outside the area"),
    ("multipolygon_untagged", "Multipolygon without area tags"),
];

pub fn module_catalog() -> Vec<(&'static str, &'static str)> {
    MODULE_CATALOG.read().map(|c| c.clone()).unwrap_or_default()
}

pub mod packs;
pub mod wikidata;
pub use wikidata::{set_wikidata, ItemFacts, WikidataLookup};

pub type TagGeometry = std::sync::Arc<dyn Fn(&str, Option<&str>) -> Option<[bool; 4]> + Send + Sync>;

static WIKI_GEOMETRY: std::sync::RwLock<Option<TagGeometry>> = std::sync::RwLock::new(None);

pub fn set_wiki_geometry(f: Option<TagGeometry>) {
    if let Ok(mut g) = WIKI_GEOMETRY.write() {
        *g = f;
    }
}

use mapache_core::{plane, BBox, DataSet, LatLon, NodeIdx, Prim, WayIdx};
use rustc_hash::{FxHashMap, FxHashSet};
use serde::Serialize;
use serde_json::{json, Value};

pub use mapache_packs::pack::CheckSetting;
pub use mapache_packs::{Fix, Severity, Source};

#[derive(Clone, Debug, Serialize)]
pub struct Issue {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub detail: String,
    #[serde(skip)]
    pub prims: Vec<Prim>,
    pub fix: Option<Fix>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

pub fn issue(severity: Severity, code: &'static str, message: &str, detail: String, prims: Vec<Prim>, fix: Option<Fix>) -> Issue {
    Issue { severity, code, message: message.into(), detail, prims, fix, source: None, key: None }
}

impl Issue {
    pub fn from_rule(mut self, pack: &str, rule: &str) -> Issue {
        self.source = Some(Source { pack: pack.to_string(), rule: rule.to_string() });
        self
    }

    pub fn on_key(mut self, key: &str) -> Issue {
        self.key = Some(key.to_string());
        self
    }
}

pub use mapache_packs::{set_tags_fix, set_tags_fix_on};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Changes,
    All,
}

struct Deprecations {
    all: Vec<mapache_presets::Deprecation>,
    by_key: FxHashMap<String, Vec<usize>>,
}

impl Deprecations {
    fn of(idx: &mapache_presets::PresetIndex) -> Deprecations {
        let all: Vec<mapache_presets::Deprecation> = idx.packs().filter(|(_, on)| *on).flat_map(|(p, _)| p.deprecated.iter().cloned()).filter(|d| !d.old.is_empty()).collect();
        let mut by_key: FxHashMap<String, Vec<usize>> = FxHashMap::default();
        for (i, d) in all.iter().enumerate() {
            if let Some(k) = d.old.keys().next() {
                by_key.entry(k.clone()).or_default().push(i);
            }
        }
        Deprecations { all, by_key }
    }
}

fn is_area_tagged(ds: &DataSet, p: Prim) -> bool {
    mapache_presets::area::tag_suggesting_area(ds.tag_pairs(p)).is_some()
}

fn ids(ds: &DataSet, prims: &[Prim]) -> Value {
    json!(ds.id_strings(prims.iter().copied()))
}

pub const CHOOSE_TYPE: &str = "ui.choose_type";

fn choose_type_fix() -> Option<Fix> {
    Some(Fix::new("Choose a type…", CHOOSE_TYPE, Value::Null))
}

fn delete_fix() -> Option<Fix> {
    Some(Fix::new("Delete", "tool.delete", Value::Null))
}

pub fn validate(ds: &DataSet, scope: Scope) -> Vec<Issue> {
    let objects: Vec<Prim> = match scope {
        Scope::Changes => {
            let c = ds.changes();
            let mut v: Vec<Prim> = c.created.into_iter().chain(c.modified).filter(|&p| ds.is_live(p)).collect();
            let mut parents: FxHashSet<Prim> = FxHashSet::default();
            for &p in &v {
                let mut add = |q: Prim| parents.extend(ds.relations_of(q).iter().map(|&r| Prim::Relation(r)));
                add(p);
                if let Prim::Node(n) = p {
                    for w in ds.parent_ways(n) {
                        add(Prim::Way(w));
                    }
                }
            }
            parents.retain(|p| !v.contains(p) && ds.is_live(*p));
            v.extend(parents);
            v
        }
        Scope::All => ds
            .node_indices()
            .map(Prim::Node)
            .chain(ds.way_indices().map(Prim::Way))
            .chain(ds.relation_indices().map(Prim::Relation))
            .filter(|&p| ds.is_live(p))
            .collect(),
    };
    run(ds, objects, scope)
}

pub fn validate_objects(ds: &DataSet, objects: &[Prim]) -> Vec<Issue> {
    run(ds, objects.iter().copied().filter(|&p| ds.is_live(p)).collect(), Scope::All)
}

fn run(ds: &DataSet, objects: Vec<Prim>, scope: Scope) -> Vec<Issue> {
    let timing = std::env::var_os("MAPACHE_TIMING").is_some();
    let t0 = std::time::Instant::now();
    let lap = |what: &str| {
        if timing {
            eprintln!("  validate {what}: {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0);
        }
    };
    lap("objects");
    use rayon::prelude::*;
    let module_checks: Vec<Check> = CHECKS.read().map(|c| c.clone()).unwrap_or_default();
    let wiki = WIKI_GEOMETRY.read().ok().and_then(|g| g.clone());
    let active = active();
    let items = wikidata::lookup();
    let settings = check_settings();
    let mut issues: Vec<Issue> = objects
        .par_iter()
        .flat_map_iter(|&p| {
            let mut out = Vec::new();
            for check in &module_checks {
                check(ds, p, &mut out);
            }
            packs::check(ds, p, &mut out);
            tag_checks(ds, p, &active, &mut out);
            geometry_check(ds, p, &active, &mut out);
            highway_value_check(ds, p, &active, &mut out);
            decimal_comma_check(ds, p, &mut out);
            field_value_check(ds, p, &active.value_fields, &mut out);
            if let Some(wiki) = &wiki {
                wiki_geometry_check(ds, p, wiki, &active, &mut out);
            }
            if let Some(items) = &items
                && edited(ds, p)
            {
                wikidata::check(ds, p, items.as_ref(), &mut out);
            }
            match p {
                Prim::Way(w) => {
                    way_checks(ds, w, &mut out);
                    connection_checks(ds, w, &mut out);
                }
                Prim::Node(n) => node_checks(ds, n, &mut out),
                Prim::Relation(r) => relation_checks(ds, r, &mut out),
            }
            out
        })
        .collect();
    let ways: Vec<WayIdx> = objects.iter().filter_map(|p| p.way()).collect();
    let nodes: Vec<NodeIdx> = objects.iter().filter_map(|p| p.node()).collect();
    let mut crossing_ways: FxHashSet<WayIdx> = ways.iter().copied().collect();
    for &n in &nodes {
        crossing_ways.extend(ds.parent_ways(n));
    }
    lap("tags and shapes");
    crossings(ds, &crossing_ways, &mut issues);
    lap("crossings");
    duplicates(ds, &nodes, &ways, &mut issues);
    lap("duplicates");
    let mut holders: Vec<Prim> = objects.iter().copied().filter(|p| !matches!(p, Prim::Node(_))).collect();
    if scope == Scope::Changes {
        for p in ds.changes().deleted {
            if let Prim::Node(n) = p {
                holders.extend(ds.parent_ways(n).into_iter().map(Prim::Way));
            }
            holders.extend(ds.relations_of(p).iter().map(|&r| Prim::Relation(r)));
        }
        holders.sort_unstable();
        holders.dedup();
    }
    for p in holders {
        deleted_references(ds, p, &mut issues);
    }
    lap("deleted references");
    issues.retain(|i| enabled_with(i.code, &settings));
    for i in issues.iter_mut().filter(|i| i.source.is_none()) {
        if let Some(s) = severity_with(i.code, &settings) {
            i.severity = s;
        }
    }
    for i in issues.iter_mut().filter(|i| i.key.is_none()) {
        i.key = fix_key(ds, i);
    }
    said_once(&mut issues);
    let mut seen = FxHashSet::default();
    issues.retain(|i| seen.insert((i.code, i.message.clone(), i.detail.clone(), i.prims.clone())));
    issues.sort_by_key(|i| i.severity);
    issues
}

fn fix_key(ds: &DataSet, i: &Issue) -> Option<String> {
    let fix = i.fix.as_ref().filter(|f| f.action == "edit.set_tags")?;
    let tags = fix.params.get("tags")?.as_object()?;
    let p = *i.prims.first()?;
    changed_key(tags.iter().map(|(k, v)| (k.as_str(), v.as_str())), |k| ds.tag(p, k)).map(str::to_string)
}

pub(crate) fn changed_key<'a>(changes: impl Iterator<Item = (&'a str, Option<&'a str>)> + Clone, now: impl Fn(&str) -> Option<&'a str>) -> Option<&'a str> {
    let changed = changes.clone().find(|(k, want)| now(k).is_some_and(|v| *want != Some(v)));
    let added = || changes.clone().find(|(k, want)| now(k).is_none() && want.is_some());
    changed.or_else(added).or_else(|| changes.clone().next()).map(|(k, _)| k)
}

fn said_once(issues: &mut Vec<Issue>) {
    let tags_set = |i: &Issue| i.fix.as_ref().filter(|f| f.action == "edit.set_tags" && f.params.get("ids").is_none()).and_then(|f| f.params.get("tags")?.as_object().cloned());
    let ours: Vec<(Vec<Prim>, serde_json::Map<String, Value>)> = issues.iter().filter(|i| i.source.is_none()).filter_map(|i| Some((i.prims.clone(), tags_set(i)?))).collect();
    if !ours.is_empty() {
        issues.retain(|i| i.source.is_none() || !tags_set(i).is_some_and(|t| ours.iter().any(|(p, o)| *p == i.prims && t.iter().all(|(k, v)| o.get(k) == Some(v)))));
    }
}

pub struct Upgrade {
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub changes: serde_json::Map<String, Value>,
}

pub fn upgrade_tags(tags: &BTreeMap<&str, &str>) -> Option<Upgrade> {
    upgrade_with(&active().deprecations, tags)
}

fn upgrade_with(deps: &Deprecations, tags: &BTreeMap<&str, &str>) -> Option<Upgrade> {
    let mut upgraded: BTreeMap<String, String> = tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut any = false;
    for key in tags.keys() {
        for &i in deps.by_key.get(*key).map(Vec::as_slice).unwrap_or(&[]) {
            let d = &deps.all[i];
            let mut wildcard = None;
            let matched = d.old.iter().all(|(k, v)| match upgraded.get(k) {
                Some(val) if v == "*" => {
                    wildcard.get_or_insert(val.clone());
                    true
                }
                Some(val) => val == v,
                None => false,
            });
            if !matched {
                continue;
            }
            any = true;
            for k in d.old.keys() {
                upgraded.remove(k);
            }
            for (k, v) in &d.replace {
                let have = upgraded.get(k).filter(|h| h.as_str() != "no");
                let value = match (v.as_str(), have) {
                    ("*", Some(_)) => continue,
                    ("*", None) => "yes".to_string(),
                    (_, Some(h)) if !v.contains("$1") && h != v => continue,
                    _ => v.replace("$1", wildcard.as_deref().unwrap_or("")),
                };
                upgraded.insert(k.clone(), value);
            }
        }
    }
    if !any {
        return None;
    }
    let mut changes = serde_json::Map::new();
    let mut removed = Vec::new();
    let mut added = Vec::new();
    for (k, v) in tags {
        match upgraded.get(*k) {
            Some(n) if n == v => {}
            Some(_) => removed.push(format!("{k}={v}")),
            None => {
                removed.push(format!("{k}={v}"));
                changes.insert(k.to_string(), Value::Null);
            }
        }
    }
    for (k, v) in &upgraded {
        if tags.get(k.as_str()) != Some(&v.as_str()) {
            added.push(format!("{k}={v}"));
            changes.insert(k.clone(), json!(v));
        }
    }
    (!changes.is_empty()).then_some(Upgrade { removed, added, changes })
}

fn tag_checks(ds: &DataSet, p: Prim, active: &Active, issues: &mut Vec<Issue>) {
    if ds.tags(p).is_empty() {
        return;
    }
    let tags: BTreeMap<&str, &str> = ds.tag_pairs(p).collect();
    if let Some(Upgrade { removed, added, changes }) = upgrade_with(&active.deprecations, &tags) {
        let detail = match (removed.is_empty(), added.is_empty()) {
            (false, false) => format!("{} → {}", removed.join(", "), added.join(", ")),
            (false, true) => format!("remove {}", removed.join(", ")),
            _ => format!("add {}", added.join(", ")),
        };
        issues.push(issue(Severity::Warning, "deprecated_tags", "Outdated tags", detail, vec![p], set_tags_fix(changes, "Upgrade tags")));
    }
    if let Some((k, f)) = ["fixme", "FIXME"].iter().find_map(|k| Some((*k, tags.get(*k)?))) {
        issues.push(issue(Severity::Info, "fixme", "Marked fixme", f.to_string(), vec![p], None).on_key(k));
    }
}

fn way_checks(ds: &DataSet, w: WayIdx, issues: &mut Vec<Issue>) {
    let p = Prim::Way(w);
    let way = ds.way(w);
    let distinct: FxHashSet<NodeIdx> = way.nodes.iter().copied().filter(|&n| ds.node(n).meta.is_live()).collect();
    if distinct.len() < 2 {
        issues.push(issue(Severity::Error, "degenerate_way", "Way with < 2 nodes", String::new(), vec![p], delete_fix()));
        return;
    }
    let in_relation = !ds.relations_of(p).is_empty();
    if ds.tags(p).is_empty() && !in_relation {
        issues.push(issue(Severity::Warning, "untagged_way", "Untagged way", String::new(), vec![p], choose_type_fix()));
    }
    if !way.is_closed() && !in_relation && ds.tag(p, "area") != Some("no") && is_area_tagged(ds, p) && ds.tag(p, "highway").is_none() && ds.tag(p, "barrier").is_none() {
        issues.push(issue(Severity::Warning, "unclosed_area", "Unclosed area", "the first and last node should be the same".into(), vec![p], None));
    }
}

fn known_highways(idx: &mapache_presets::PresetIndex, deps: &Deprecations) -> FxHashSet<String> {
    if !idx.packs().any(|(p, on)| on && !p.presets.is_empty()) {
        return FxHashSet::default();
    }
    let mut k: FxHashSet<String> = ["proposed", "via_ferrata"].into_iter().map(String::from).collect();
    for (pack, _) in idx.packs().filter(|(_, on)| *on) {
        k.extend(pack.presets.iter().filter_map(|p| p.tags.get("highway").cloned()));
    }
    k.extend(deps.all.iter().flat_map(|d| &d.old).filter(|(key, _)| *key == "highway").map(|(_, v)| v.clone()));
    k.remove("*");
    k
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let here = (prev + usize::from(ca != cb)).min(row[j] + 1).min(row[j + 1] + 1);
            prev = row[j + 1];
            row[j + 1] = here;
        }
    }
    row[b.len()]
}

fn highway_value_check(ds: &DataSet, p: Prim, active: &Active, issues: &mut Vec<Issue>) {
    let Some(v) = ds.tag(p, "highway") else { return };
    if !edited(ds, p) {
        return;
    }
    let known = &active.highways;
    if known.is_empty() {
        return;
    }
    if v.split(';').all(|part| known.contains(part.trim())) {
        return;
    }
    let lower = v.trim().to_lowercase();
    let reach = if lower.chars().count() <= 5 { 1 } else { 2 };
    let mut near: Vec<(usize, &String)> = known.iter().map(|k| (edit_distance(&lower, k), k)).filter(|(d, _)| *d <= reach).collect();
    near.sort();
    let meant = match near.as_slice() {
        [(_, k)] => Some(*k),
        [(d0, k), (d1, _), ..] if d0 < d1 => Some(*k),
        _ => None,
    };
    issues.push(match meant {
        Some(m) => issue(Severity::Warning, "unknown_highway", "Unknown highway value", format!("highway={v}, did you mean highway={m}?"), vec![p], set_tags_fix(json!({ "highway": m }), "Use the suggested value")),
        None => issue(Severity::Warning, "unknown_highway", "Unknown highway value", format!("highway={v} isn't a value the presets know"), vec![p], None).on_key("highway"),
    });
}

const MEASURES: &[&str] = &["height", "min_height", "roof:height", "maxheight", "maxlength", "width", "maxwidth", "distance", "ele", "maxweight", "maxaxleload"];

fn with_point(v: &str) -> Option<String> {
    let (whole, rest) = v.split_once(',')?;
    let figures = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let after = rest.bytes().take_while(u8::is_ascii_digit).count();
    let unit = &rest[after..];
    let fits = figures(whole.strip_prefix('-').unwrap_or(whole)) && (1..=2).contains(&after) && !unit.contains(',') && !unit.starts_with('.');
    fits.then(|| format!("{whole}.{rest}"))
}

fn decimal_comma_check(ds: &DataSet, p: Prim, issues: &mut Vec<Issue>) {
    let found: Vec<(&str, &str, String)> = MEASURES.iter().filter_map(|&k| ds.tag(p, k).and_then(|v| with_point(v).map(|f| (k, v, f)))).collect();
    if found.is_empty() {
        return;
    }
    let detail = found.iter().map(|(k, v, f)| format!("{k}={v} → {k}={f}")).collect::<Vec<_>>().join(", ");
    let changes: serde_json::Map<String, Value> = found.into_iter().map(|(k, _, f)| (k.to_string(), Value::String(f))).collect();
    issues.push(issue(Severity::Warning, "decimal_comma", "Decimal comma in a measurement", detail, vec![p], set_tags_fix(changes, "Use a decimal point")));
}

pub struct ValueFields {
    by_key: FxHashMap<String, (mapache_presets::Field, Option<regex::Regex>)>,
    generation: u64,
}

impl ValueFields {
    fn of(idx: &mapache_presets::PresetIndex) -> ValueFields {
        use mapache_presets::FieldKind;
        let address = |f: &mapache_presets::Field| f.url_format.is_none() && matches!(f.kind, FieldKind::Url | FieldKind::Email);
        let by_key = idx
            .value_fields()
            .filter_map(|f| match f.pattern.as_deref() {
                Some(p) => Some((f.key.clone(), (f.clone(), Some(regex::Regex::new(p).ok()?)))),
                None => address(f).then(|| (f.key.clone(), (f.clone(), None))),
            })
            .collect();
        ValueFields { by_key, generation: idx.generation() }
    }

    fn get(&self, key: &str) -> Option<&(mapache_presets::Field, Option<regex::Regex>)> {
        self.by_key.get(key).or_else(|| self.by_key.get(mapache_presets::numbered_base(key)?).filter(|(f, _)| f.numbered))
    }
}

pub struct Active {
    presets: mapache_presets::PresetIndex,
    value_fields: ValueFields,
    deprecations: Deprecations,
    highways: FxHashSet<String>,
}

impl Active {
    fn of(idx: &mapache_presets::PresetIndex) -> Active {
        let deprecations = Deprecations::of(idx);
        Active { presets: idx.clone(), value_fields: ValueFields::of(idx), highways: known_highways(idx, &deprecations), deprecations }
    }
}

static ACTIVE: std::sync::RwLock<Option<std::sync::Arc<Active>>> = std::sync::RwLock::new(None);

pub fn use_presets(idx: &mapache_presets::PresetIndex) {
    if ACTIVE.read().ok().and_then(|v| v.as_ref().map(|v| v.value_fields.generation)) == Some(idx.generation()) {
        return;
    }
    if let Ok(mut v) = ACTIVE.write() {
        *v = Some(std::sync::Arc::new(Active::of(idx)));
    }
}

fn active() -> std::sync::Arc<Active> {
    if let Some(v) = ACTIVE.read().ok().and_then(|v| v.clone()) {
        return v;
    }
    static BUNDLED: std::sync::OnceLock<std::sync::Arc<Active>> = std::sync::OnceLock::new();
    BUNDLED.get_or_init(|| std::sync::Arc::new(Active::of(&mapache_presets::PresetIndex::new(mapache_packs::manage::bundled_presets("en"))))).clone()
}

fn field_value_check(ds: &DataSet, p: Prim, fields: &ValueFields, issues: &mut Vec<Issue>) {
    for (k, v) in ds.tag_pairs(p) {
        let Some((field, re)) = fields.get(k) else { continue };
        let fits = |x: &str| match re {
            Some(re) => re.is_match(x),
            None => field.link(x).is_some(),
        };
        let bad: Vec<&str> = field.values(v).into_iter().filter(|x| !fits(x)).collect();
        if bad.is_empty() {
            continue;
        }
        let ids: Option<Vec<(&str, String)>> = bad.iter().map(|b| Some((*b, field.id_in_url(b).filter(|id| fits(id))?))).collect();
        let fix = ids.and_then(|ids| {
            let fixed = ids.iter().fold(v.to_string(), |acc, (b, id)| acc.replacen(b, id, 1));
            let mut tags = serde_json::Map::new();
            tags.insert(k.to_string(), Value::String(fixed));
            set_tags_fix(tags, "Keep only the id")
        });
        let label = &field.label;
        if bad.len() == 1 && bad[0] == v.trim() {
            issues.push(issue(Severity::Warning, "field_value", "Value that doesn't fit its field", format!("{k}={v} doesn't look like a valid {label}"), vec![p], fix).on_key(k));
        } else {
            let bad = bad.join(", ");
            issues.push(issue(Severity::Warning, "field_value", "Value that doesn't fit its field", format!("{k}: {bad} doesn't look like a valid {label}"), vec![p], fix).on_key(k));
        }
    }
}

fn geometry_check(ds: &DataSet, p: Prim, active: &Active, issues: &mut Vec<Issue>) {
    if ds.tags(p).is_empty() || matches!(p, Prim::Relation(_)) || !edited(ds, p) {
        return;
    }
    if let Prim::Node(n) = p
        && !ds.is_standalone(n)
    {
        return;
    }
    let presets = &active.presets;
    if presets.match_prim(ds, p).is_some() {
        return;
    }
    let Some(r) = presets.geometry_mismatch(ds, p) else { return };
    let preset = presets.get(r);
    use mapache_presets::Geometry as G;
    let here = match mapache_presets::geometry_of(ds, p) {
        G::Point | G::Vertex => "point",
        G::Line => "line",
        G::Area => "area",
        G::Relation => "relation",
    };
    let wanted: Vec<&str> = preset
        .geometry
        .iter()
        .filter_map(|g| match g {
            G::Point => Some("a point"),
            G::Line => Some("a line"),
            G::Area => Some("an area"),
            _ => None,
        })
        .collect();
    if wanted.is_empty() {
        return;
    }
    issues.push(issue(Severity::Warning, "mismatched_geometry", &format!("{} as a {here}", preset.name), format!("usually mapped as {}", wanted.join(" or ")), vec![p], None));
}

fn wiki_geometry_check(ds: &DataSet, p: Prim, wiki: &TagGeometry, active: &Active, issues: &mut Vec<Issue>) {
    if ds.tags(p).is_empty() || !edited(ds, p) {
        return;
    }
    use mapache_presets::Geometry as G;
    let g = mapache_presets::geometry_of(ds, p);
    let presets = &active.presets;
    let covered: Vec<String> = match presets.match_prim(ds, p) {
        Some(_) => Vec::new(),
        None => presets.geometry_mismatch(ds, p).map(|r| presets.get(r).tags.keys().cloned().collect()).unwrap_or_default(),
    };
    let is_way = matches!(p, Prim::Way(_));
    let g = if g == G::Relation && ds.tag(p, "type") == Some("boundary") { G::Area } else { g };
    let unclosed = g == G::Line && is_area_tagged(ds, p);
    for (k, v) in ds.tags(p) {
        let (k, v) = (ds.str(*k), ds.str(*v));
        if covered.iter().any(|c| c == k) || (unclosed && mapache_presets::area::tag_suggesting_area([(k, v)]).is_some()) {
            continue;
        }
        let Some([node, way, area, relation]) = wiki(k, Some(v)) else { continue };
        let fits = match g {
            G::Point | G::Vertex => node,
            G::Line => way,
            G::Area => area || (if is_way { way } else { relation }),
            G::Relation => relation,
        };
        if fits {
            continue;
        }
        let message = match g {
            G::Point | G::Vertex => "Tag the OSM wiki doesn't list for points",
            G::Line => "Tag the OSM wiki doesn't list for lines",
            G::Area => "Tag the OSM wiki doesn't list for areas",
            G::Relation => "Tag the OSM wiki doesn't list for relations",
        };
        let list = [(node, "points"), (way, "lines"), (area, "areas"), (relation, "relations")]
            .iter()
            .filter(|(on, _)| *on)
            .rev()
            .fold(String::new(), |rest, (_, w)| if rest.is_empty() { w.to_string() } else { format!("{w} or {rest}") });
        issues.push(issue(Severity::Info, "wiki_geometry", message, format!("{k}={v} goes on {list}, says the OSM wiki"), vec![p], None));
    }
}

fn edited(ds: &DataSet, p: Prim) -> bool {
    ds.meta(p).is_edited()
}

fn is_vehicle_road(ds: &DataSet, w: WayIdx) -> bool {
    mapache_core::highway::is_car_road(ds, w)
}

fn connection_checks(ds: &DataSet, w: WayIdx, issues: &mut Vec<Issue>) {
    if !mapache_core::highway::is_way(ds, w) || ds.way(w).is_closed() || !edited(ds, Prim::Way(w)) {
        return;
    }
    let nodes = &ds.way(w).nodes;
    const NEAR_M: f64 = 3.0;
    for &end in [nodes[0], *nodes.last().unwrap()].iter().filter(|_| is_vehicle_road(ds, w)) {
        let connected = ds.parent_ways(end).into_iter().any(|o| o != w && mapache_core::highway::is_way(ds, o));
        if connected || ds.tag(Prim::Node(end), "noexit") == Some("yes") {
            continue;
        }
        let level = ds.layer(Prim::Way(w)).unwrap_or(0);
        let near = ds.nearest_segment(ds.coord(end), NEAR_M, |o| o != w && is_vehicle_road(ds, o) && ds.layer(Prim::Way(o)).unwrap_or(0) == level);
        if let Some(mapache_core::SegmentHit { dist, way: o, .. }) = near {
            issues.push(Issue {
                severity: Severity::Warning,
                code: "almost_junction",
                message: "Road ends near another".into(),
                detail: format!("{dist:.1} m from {} without joining it", ds.osm_id(Prim::Way(o))),
                prims: vec![Prim::Node(end), Prim::Way(w)],
                fix: Some(Fix::new("Connect", "tool.connect_ends", json!({ "max": (dist + 0.5).max(NEAR_M) }))),
                source: None,
                key: None,
            });
        }
    }
    if ds.meta(Prim::Way(w)).is_new() && !nodes.iter().any(|&n| ds.parent_ways(n).into_iter().any(|o| o != w && mapache_core::highway::is_way(ds, o))) {
        issues.push(issue(Severity::Warning, "disconnected_way", "Road not connected", "it doesn't touch any other road".into(), vec![Prim::Way(w)], None));
    }
}

fn relation_checks(ds: &DataSet, r: mapache_core::RelIdx, issues: &mut Vec<Issue>) {
    let p = Prim::Relation(r);
    let rel = ds.relation(r);
    if rel.members.is_empty() {
        issues.push(issue(Severity::Error, "empty_relation", "Relation without members", String::new(), vec![p], delete_fix()));
        return;
    }
    if ds.tag(p, "type").is_none() {
        issues.push(issue(Severity::Warning, "relation_type", "Relation without type", "add type=… (e.g. multipolygon, route)".into(), vec![p], None).on_key("type"));
    }
    if ds.tag(p, "type") == Some("multipolygon") {
        if rel.members.iter().any(|m| !ds.is_live(m.prim) || ds.meta(m.prim).is_incomplete()) {
            return;
        }
        let rings = mapache_core::multipolygon::rings(ds, r);
        if !rings.unclosed.is_empty() {
            let mut prims = vec![p];
            prims.extend(rings.unclosed.iter().map(|&w| Prim::Way(w)));
            issues.push(issue(Severity::Error, "multipolygon_unclosed", "Multipolygon ring not closed", format!("{} member ways don't join into closed rings", rings.unclosed.len()), prims, None));
        }
        for inner in &rings.inner {
            if !rings.outer.iter().any(|o| mapache_core::multipolygon::ring_inside(ds, inner, o)) {
                issues.push(issue(Severity::Warning, "multipolygon_inner_outside", "Inner ring outside the area", "an inner ring must lie inside an outer ring".into(), vec![p], None));
                break;
            }
        }
        if ds.tags(p).len() <= 1 {
            issues.push(issue(Severity::Warning, "multipolygon_untagged", "Multipolygon without area tags", "the tags belong on the relation, not on its outer way".into(), vec![p], None));
        }
    }
}

fn deleted_references(ds: &DataSet, p: Prim, issues: &mut Vec<Issue>) {
    if !ds.is_live(p) {
        return;
    }
    let mut gone: Vec<Prim> = match p {
        Prim::Way(w) => ds.way(w).nodes.iter().map(|&n| Prim::Node(n)).collect(),
        Prim::Relation(r) => ds.relation(r).members.iter().map(|m| m.prim).collect(),
        Prim::Node(_) => return,
    };
    gone.retain(|&q| ds.meta(q).is_deleted());
    gone.sort_unstable();
    gone.dedup();
    if gone.is_empty() {
        return;
    }
    let list = ds.id_strings(gone.iter().copied()).join(", ");
    let mut prims = vec![p];
    prims.extend(gone);
    issues.push(issue(Severity::Error, "deleted_reference", "Refers to deleted objects", format!("objects deleted but still listed: {list}"), prims, None));
}

fn node_checks(ds: &DataSet, n: NodeIdx, issues: &mut Vec<Issue>) {
    let p = Prim::Node(n);
    if ds.is_standalone(n) && ds.tags(p).is_empty() && ds.relations_of(p).is_empty() {
        issues.push(issue(Severity::Warning, "untagged_node", "Untagged point", "a node with no tags and no way".into(), vec![p], choose_type_fix()));
    }
}

fn duplicates(ds: &DataSet, nodes: &[NodeIdx], ways: &[WayIdx], issues: &mut Vec<Issue>) {
    let mut check: FxHashSet<NodeIdx> = nodes.iter().copied().collect();
    for &w in ways {
        check.extend(ds.way(w).nodes.iter().copied());
    }
    let mut pairs: Vec<(NodeIdx, NodeIdx)> = Vec::new();
    if check.len() > 5_000 {
        let mut at: FxHashMap<LatLon, NodeIdx> = FxHashMap::default();
        let mut sorted: Vec<NodeIdx> = check.into_iter().filter(|&n| ds.node(n).meta.is_live()).collect();
        sorted.sort_unstable();
        for n in sorted {
            if let Some(&m) = at.get(&ds.coord(n)) {
                pairs.push((m, n));
            } else {
                at.insert(ds.coord(n), n);
            }
        }
    } else {
        let mut seen: FxHashSet<(NodeIdx, NodeIdx)> = FxHashSet::default();
        for &n in &check {
            let c = ds.coord(n);
            for m in ds.nodes_in(&BBox::point(c)) {
                if m != n && ds.coord(m) == c && seen.insert((n.min(m), n.max(m))) {
                    pairs.push((n.min(m), n.max(m)));
                }
            }
        }
    }
    for (a, b) in pairs {
        issues.push(issue(Severity::Warning, "duplicate_nodes", "Duplicate nodes", "two nodes at the same position".into(), vec![Prim::Node(a), Prim::Node(b)], Some(Fix::new("Merge", "tool.merge_nodes", Value::Null))));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Highway,
    Railway,
    Waterway,
    Building,
}

fn class(ds: &DataSet, w: WayIdx) -> Option<Class> {
    let p = Prim::Way(w);
    if mapache_core::highway::is_way(ds, w) {
        Some(Class::Highway)
    } else if ds.tag(p, "railway").is_some_and(|r| !matches!(r, "abandoned" | "razed" | "platform")) {
        Some(Class::Railway)
    } else if ds.tag(p, "waterway").is_some_and(|r| matches!(r, "river" | "stream" | "canal" | "drain" | "ditch")) {
        Some(Class::Waterway)
    } else if mapache_core::building::is_building(ds, p) {
        Some(Class::Building)
    } else {
        None
    }
}

fn elevated(ds: &DataSet, w: WayIdx) -> bool {
    let p = Prim::Way(w);
    mapache_core::filter::is_bridge(ds, p)
        || mapache_core::filter::is_tunnel(ds, p)
        || ds.tag(p, "covered").is_some_and(|v| v == "yes")
        || ds.tag(p, "location").is_some_and(|v| v == "underground")
}

fn join_fix(a: Class, b: Class) -> Option<Fix> {
    use Class::*;
    matches!((a.min_by_key(b), a.max_by_key(b)), (Highway, Highway) | (Highway, Railway) | (Railway, Railway))
        .then(|| Fix::new("Join", "tool.join_crossings", Value::Null))
}

fn crossing_rule(a: Class, b: Class) -> Option<(&'static str, &'static str)> {
    use Class::*;
    const JUNCTION: &str = "add a junction node, or tag a bridge or tunnel";
    Some(match (a.min_by_key(b), a.max_by_key(b)) {
        (Highway, Highway) => ("Roads cross", JUNCTION),
        (Highway, Railway) => ("Road crosses railway", "add a level crossing node, or a bridge or tunnel"),
        (Highway, Waterway) => ("Road crosses water", "needs a bridge, culvert or ford"),
        (Highway, Building) => ("Road crosses building", "tag covered=yes or tunnel=building_passage if it passes through"),
        (Railway, Railway) => ("Railways cross", JUNCTION),
        (Railway, Waterway) => ("Railway crosses water", "needs a bridge or culvert"),
        (Railway, Building) => ("Railway crosses building", "check the geometry or tag a layer"),
        (Waterway, Waterway) => ("Waterways cross", JUNCTION),
        (Waterway, Building) => ("Water crosses building", "tag tunnel=culvert or check the geometry"),
        (Building, Building) => ("Buildings overlap", "check the outlines or tag a layer"),
        _ => return None,
    })
}

trait MinMax: Sized {
    fn min_by_key(self, o: Self) -> Self;
    fn max_by_key(self, o: Self) -> Self;
}
impl MinMax for Class {
    fn min_by_key(self, o: Self) -> Self {
        if (self as u8) <= (o as u8) { self } else { o }
    }
    fn max_by_key(self, o: Self) -> Self {
        if (self as u8) <= (o as u8) { o } else { self }
    }
}

fn seg_cross(a: LatLon, b: LatLon, c: LatLon, d: LatLon) -> bool {
    let p = |q: LatLon| [q.lon as f64, q.lat as f64];
    plane::segments_cross(p(a), p(b), p(c), p(d))
}

fn strictly_inside(r: &[plane::P], p: plane::P) -> bool {
    plane::ring_contains(r, p) && r.windows(2).all(|s| plane::segment_distance(p, s[0], s[1]) > 5e-7)
}

fn buildings_overlap(ds: &DataSet, a: WayIdx, b: WayIdx) -> bool {
    let (na, nb) = (&ds.way(a).nodes, &ds.way(b).nodes);
    if !mapache_core::is_ring(na) || !mapache_core::is_ring(nb) {
        return false;
    }
    let pt = |n: NodeIdx| [ds.coord(n).lon(), ds.coord(n).lat()];
    let into = |x: &[NodeIdx], y: &[NodeIdx]| {
        let ring: Vec<plane::P> = y.iter().map(|&n| pt(n)).collect();
        x.iter().any(|&n| !y.contains(&n) && strictly_inside(&ring, pt(n)))
            || x.windows(2).any(|s| {
                let (p, q) = (pt(s[0]), pt(s[1]));
                strictly_inside(&ring, [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0])
            })
    };
    into(na, nb) || into(nb, na)
}

fn crossing_issue(a: WayIdx, ca: Class, b: WayIdx, cb: Class) -> Option<Issue> {
    let (message, detail) = crossing_rule(ca, cb)?;
    let (x, y) = (a.min(b), a.max(b));
    Some(issue(Severity::Warning, "crossing_ways", message, detail.into(), vec![Prim::Way(x), Prim::Way(y)], join_fix(ca, cb)))
}

fn crossings(ds: &DataSet, ways: &FxHashSet<WayIdx>, issues: &mut Vec<Issue>) {
    use rayon::prelude::*;
    let layer = |w: WayIdx| ds.layer(Prim::Way(w)).unwrap_or(0);
    let seg_box = |a: NodeIdx, b: NodeIdx| {
        let mut bb = BBox::point(ds.coord(a));
        bb.extend(ds.coord(b));
        bb
    };
    let list: Vec<WayIdx> = ways.iter().copied().collect();
    if list.len() > 2_000 {
        return crossings_grid(ds, &list, issues);
    }
    let found: Vec<Issue> = list
        .par_iter()
        .flat_map_iter(|&w| {
            let mut out = Vec::new();
            if !ds.is_live(Prim::Way(w)) || elevated(ds, w) {
                return out;
            }
            let Some(cw) = class(ds, w) else { return out };
            let lw = layer(w);
            let na = &ds.way(w).nodes;
            let mut cands: Vec<WayIdx> = Vec::new();
            for s in na.windows(2) {
                cands.extend(ds.ways_in(&seg_box(s[0], s[1])));
            }
            if cw == Class::Building {
                cands.extend(ds.way_bbox(w).map(|b| ds.ways_in(&b)).unwrap_or_default());
            }
            cands.sort_unstable();
            cands.dedup();
            for o in cands {
                if o == w || (o < w && ways.contains(&o)) || !ds.is_live(Prim::Way(o)) {
                    continue;
                }
                let Some(co) = class(ds, o) else { continue };
                if crossing_rule(cw, co).is_none() || lw != layer(o) || elevated(ds, o) {
                    continue;
                }
                let nb = &ds.way(o).nodes;
                let hit = na.windows(2).any(|s| {
                    let sb = seg_box(s[0], s[1]);
                    nb.windows(2).any(|t| {
                        if s[0] == t[0] || s[0] == t[1] || s[1] == t[0] || s[1] == t[1] {
                            return false;
                        }
                        sb.intersects(&seg_box(t[0], t[1])) && seg_cross(ds.coord(s[0]), ds.coord(s[1]), ds.coord(t[0]), ds.coord(t[1]))
                    })
                }) || (cw == Class::Building && co == Class::Building && buildings_overlap(ds, w, o));
                if hit {
                    out.extend(crossing_issue(w, cw, o, co));
                }
            }
            out
        })
        .collect();
    issues.extend(found);
}

fn crossings_grid(ds: &DataSet, list: &[WayIdx], issues: &mut Vec<Issue>) {
    use rayon::prelude::*;
    const CELL: i32 = 20_000;
    let layer = |w: WayIdx| ds.layer(Prim::Way(w)).unwrap_or(0);
    let info: FxHashMap<WayIdx, (Class, i32)> = list
        .par_iter()
        .filter(|&&w| ds.is_live(Prim::Way(w)) && !elevated(ds, w))
        .filter_map(|&w| class(ds, w).map(|c| (w, (c, layer(w)))))
        .collect();
    let mut grid: FxHashMap<(i32, i32), Vec<(WayIdx, u32)>> = FxHashMap::default();
    for &w in info.keys() {
        let nodes = &ds.way(w).nodes;
        for (i, s) in nodes.windows(2).enumerate() {
            let (a, b) = (ds.coord(s[0]), ds.coord(s[1]));
            let (x0, x1) = (a.lon.min(b.lon).div_euclid(CELL), a.lon.max(b.lon).div_euclid(CELL));
            let (y0, y1) = (a.lat.min(b.lat).div_euclid(CELL), a.lat.max(b.lat).div_euclid(CELL));
            if (x1 - x0 + 1) as i64 * (y1 - y0 + 1) as i64 > 4_096 {
                continue;
            }
            for x in x0..=x1 {
                for y in y0..=y1 {
                    grid.entry((x, y)).or_default().push((w, i as u32));
                }
            }
        }
    }
    let cells: Vec<&Vec<(WayIdx, u32)>> = grid.values().filter(|v| v.len() > 1).collect();
    let mut pairs: Vec<(WayIdx, WayIdx)> = cells
        .par_iter()
        .flat_map_iter(|segs| {
            let mut out = Vec::new();
            for (i, &(w, si)) in segs.iter().enumerate() {
                let (cw, lw) = info[&w];
                let s = &ds.way(w).nodes[si as usize..si as usize + 2];
                for &(o, ti) in &segs[i + 1..] {
                    if o == w {
                        continue;
                    }
                    let (co, lo) = info[&o];
                    if lw != lo || crossing_rule(cw, co).is_none() {
                        continue;
                    }
                    let t = &ds.way(o).nodes[ti as usize..ti as usize + 2];
                    if s[0] == t[0] || s[0] == t[1] || s[1] == t[0] || s[1] == t[1] {
                        continue;
                    }
                    if seg_cross(ds.coord(s[0]), ds.coord(s[1]), ds.coord(t[0]), ds.coord(t[1])) {
                        out.push((w.min(o), w.max(o)));
                    }
                }
            }
            out
        })
        .collect();
    let buildings: Vec<WayIdx> = info.iter().filter(|(_, c)| c.0 == Class::Building).map(|(&w, _)| w).collect();
    let near: Vec<(WayIdx, WayIdx)> = buildings
        .par_iter()
        .flat_map_iter(|&w| {
            let info = &info;
            let lw = info[&w].1;
            let around = ds.way_bbox(w).map(|b| ds.ways_in(&b)).unwrap_or_default();
            around.into_iter().filter(move |&o| o > w && info.get(&o).is_some_and(|&(co, lo)| co == Class::Building && lo == lw)).map(move |o| (w, o))
        })
        .collect();
    pairs.extend(near.into_par_iter().filter(|&(a, b)| buildings_overlap(ds, a, b)).collect::<Vec<_>>());
    pairs.sort_unstable();
    pairs.dedup();
    issues.extend(pairs.into_iter().filter_map(|(a, b)| crossing_issue(a, info[&a].0, b, info[&b].0)));
}

pub fn to_json(ds: &DataSet, issues: &[Issue]) -> Value {
    Value::Array(
        issues
            .iter()
            .map(|i| {
                let mut v = serde_json::to_value(i).unwrap_or(Value::Null);
                v["ids"] = ids(ds, &i.prims);
                v
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_on_off_and_their_severity() {
        set_off_by_default(vec!["test_quiet"]);
        let set = |off: Option<bool>, severity: Option<mapache_packs::pack::Severity>| CheckSetting { off, severity };
        let mut s = BTreeMap::new();
        assert!(!enabled_with("test_quiet", &s) && enabled_with("test_loud", &s));
        s.insert("test_quiet".to_string(), set(Some(false), None));
        s.insert("test_loud".to_string(), set(Some(true), Some(mapache_packs::pack::Severity::Error)));
        assert!(enabled_with("test_quiet", &s) && !enabled_with("test_loud", &s));
        assert_eq!(severity_with("test_loud", &s), Some(Severity::Error));
        s.insert("empty_relation".to_string(), set(Some(true), Some(mapache_packs::pack::Severity::Info)));
        assert!(enabled_with("empty_relation", &s) && severity_with("empty_relation", &s).is_none());
        set_off_by_default(Vec::new());
    }
    use mapache_core::Meta;

    use mapache_core::testkit::Builder as B;

    fn codes(ds: &DataSet) -> Vec<&'static str> {
        validate(ds, Scope::All).into_iter().map(|i| i.code).collect()
    }

    #[test]
    fn deleted_nodes_and_members_still_referenced_are_errors() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = (0..3).map(|i| b.node(0.0, i as f64 * 0.001, &[])).collect();
        let bench = b.node(0.001, 0.0, &[("amenity", "bench")]);
        let w = b.way(&ns, &[("highway", "residential")]);
        let mut ds = b.ds;
        let members = vec![mapache_core::Member { prim: Prim::Node(bench), role: mapache_core::Sym::EMPTY }, mapache_core::Member { prim: Prim::Way(w), role: mapache_core::Sym::EMPTY }];
        let t = ds.make_tags([("type", "route")]);
        let r = ds.load_relation(Meta { id: 100, ..Default::default() }, t, members);
        ds.finish_load();
        assert!(validate(&ds, Scope::Changes).is_empty());
        let edits = vec![ds.delete_edit(Prim::Node(ns[1])), ds.delete_edit(Prim::Node(bench))];
        ds.apply_all(edits);
        let found: Vec<Issue> = validate(&ds, Scope::Changes).into_iter().filter(|i| i.code == "deleted_reference").collect();
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().all(|i| i.severity == Severity::Error));
        assert_eq!(found[0].prims, [Prim::Way(w), Prim::Node(ns[1])]);
        assert_eq!(found[0].detail, "objects deleted but still listed: n2");
        assert_eq!(found[1].prims, [Prim::Relation(r), Prim::Node(bench)]);
        assert_eq!(codes(&ds).iter().filter(|&&c| c == "deleted_reference").count(), 2);
    }

    #[test]
    fn finds_crossings_but_not_bridges_or_junctions() {
        let mut b = B::new();
        let (a, c) = (b.node(0.0, -0.001, &[]), b.node(0.0, 0.001, &[]));
        let (d, e) = (b.node(-0.001, 0.0, &[]), b.node(0.001, 0.0, &[]));
        b.way(&[a, c], &[("highway", "residential")]);
        let w2 = b.way(&[d, e], &[("highway", "residential")]);
        let mut ds = b.ds;
        ds.finish_load();
        assert!(codes(&ds).contains(&"crossing_ways"));
        let t = ds.make_tags([("highway", "residential"), ("bridge", "yes"), ("layer", "1")]);
        ds.apply_all(vec![mapache_core::Edit::Tags { prim: Prim::Way(w2), tags: t }]);
        assert!(!codes(&ds).contains(&"crossing_ways"));
    }

    #[test]
    fn buildings_overlapping_without_crossing_outlines() {
        let mut b = B::new();
        let k = 0.0001;
        let (p00, p10, p20) = (b.node(0.0, 0.0, &[]), b.node(0.0, k, &[]), b.node(0.0, 2.0 * k, &[]));
        let (p01, p11, p21) = (b.node(k, 0.0, &[]), b.node(k, k, &[]), b.node(k, 2.0 * k, &[]));
        let left = b.way(&[p00, p10, p11, p01, p00], &[("building", "house")]);
        let right = b.way(&[p10, p20, p21, p11, p10], &[("building", "house")]);
        let (x, y) = (b.node(0.5 * k, 0.6 * k, &[]), b.node(0.5 * k, 1.4 * k, &[]));
        let mid = b.way(&[p11, x, p10, y, p11], &[("building", "yes")]);
        let mut ds = b.ds;
        ds.finish_load();
        let found: Vec<Vec<Prim>> = validate(&ds, Scope::All).into_iter().filter(|i| i.code == "crossing_ways").map(|i| i.prims).collect();
        assert!(!found.iter().any(|p| p.contains(&Prim::Way(left)) && p.contains(&Prim::Way(right))), "a shared wall isn't an overlap");
        assert!(found.iter().any(|p| p.contains(&Prim::Way(mid)) && p.contains(&Prim::Way(left))), "{found:?}");
        assert!(found.iter().any(|p| p.contains(&Prim::Way(mid)) && p.contains(&Prim::Way(right))), "{found:?}");
    }

    #[test]
    fn a_building_inside_another_on_either_path() {
        let mut b = B::new();
        let sq = |b: &mut B, lo: f64, hi: f64| {
            let n = [b.node(lo, lo, &[]), b.node(lo, hi, &[]), b.node(hi, hi, &[]), b.node(hi, lo, &[])];
            b.way(&[n[0], n[1], n[2], n[3], n[0]], &[("building", "yes")])
        };
        let (outer, inner) = (sq(&mut b, 0.0, 0.01), sq(&mut b, 0.004, 0.005));
        let mut ds = b.ds;
        ds.finish_load();
        let mut few = Vec::new();
        crossings(&ds, &[outer, inner].into_iter().collect(), &mut few);
        let mut grid = Vec::new();
        crossings_grid(&ds, &[outer, inner], &mut grid);
        for found in [few, grid] {
            assert_eq!(found.iter().map(|i| i.prims.clone()).collect::<Vec<_>>(), [vec![Prim::Way(outer.min(inner)), Prim::Way(outer.max(inner))]]);
        }
    }

    #[test]
    fn deprecated_tags_have_an_upgrade_fix() {
        let mut b = B::new();
        b.node(0.0, 0.0, &[("artwork", "statue")]);
        let mut ds = b.ds;
        ds.finish_load();
        let issues = validate(&ds, Scope::All);
        let i = issues.iter().find(|i| i.code == "deprecated_tags").expect("artwork=* is deprecated");
        let fix = i.fix.as_ref().unwrap();
        assert_eq!(fix.params["tags"]["artwork_type"], "statue");
        assert!(fix.params["tags"]["artwork"].is_null());
    }

    #[test]
    fn wildcard_upgrades_keep_the_value_there_is() {
        let up = |tags: &[(&str, &str)]| {
            let t: BTreeMap<&str, &str> = tags.iter().copied().collect();
            let u = upgrade_tags(&t).unwrap();
            let mut c: Vec<String> = u.changes.iter().map(|(k, v)| format!("{k}={}", v.as_str().unwrap_or("-"))).collect();
            c.sort();
            c
        };
        assert_eq!(up(&[("amenity", "shop"), ("shop", "bakery")]), ["amenity=-"]);
        assert_eq!(up(&[("amenity", "shop")]), ["amenity=-", "shop=yes"]);
        assert_eq!(up(&[("aerodrome", "military"), ("military", "base")]), ["aerodrome=-"]);
    }

    #[test]
    fn upgrades_that_change_nothing_are_not_reported() {
        let mut b = B::new();
        b.node(0.0, 0.0, &[("highway", "platform"), ("public_transport", "platform")]);
        let n = b.node(0.0, 0.1, &[("highway", "platform")]);
        let mut ds = b.ds;
        ds.finish_load();
        let issues: Vec<Issue> = validate(&ds, Scope::All).into_iter().filter(|i| i.code == "deprecated_tags").collect();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].prims, vec![Prim::Node(n)]);
        assert_eq!(issues[0].detail, "add public_transport=platform");
    }

    #[test]
    fn untagged_duplicates_and_unclosed() {
        let mut b = B::new();
        let (a, c) = (b.node(0.0, 0.0, &[]), b.node(0.0, 0.001, &[]));
        let d = b.node(0.0, 0.001, &[]);
        let lone = b.node(0.5, 0.5, &[]);
        b.way(&[a, c], &[]);
        b.way(&[c, d, a], &[("building", "yes")]);
        let mut ds = b.ds;
        ds.finish_load();
        let found = codes(&ds);
        for code in ["untagged_way", "duplicate_nodes", "unclosed_area", "untagged_node"] {
            assert!(found.contains(&code), "{code} in {found:?}");
        }
        let _ = lone;
    }

    #[test]
    fn near_misses_geometry_and_relations() {
        let mut b = B::new();
        let (a, c) = (b.node(0.0, -0.001, &[]), b.node(0.0, 0.001, &[]));
        let (d, e) = (b.node(0.000_02, 0.0, &[]), b.node(0.001, 0.0, &[]));
        b.way(&[a, c], &[("highway", "residential")]);
        b.way(&[d, e], &[("highway", "residential")]);
        b.node(0.5, 0.5, &[("landuse", "forest")]);
        let mut ds = b.ds;
        let r = ds.load_relation(mapache_core::Meta { id: 900, ..Default::default() }, Default::default(), Vec::new());
        ds.finish_load();
        let all: Vec<Prim> = ds.node_indices().map(Prim::Node).chain(ds.way_indices().map(Prim::Way)).collect();
        for p in all {
            let flags = ds.meta(p).flags | mapache_core::flags::MODIFIED;
            ds.apply_all(vec![mapache_core::Edit::Flags { prim: p, flags }]);
        }
        let issues = validate(&ds, Scope::All);
        let codes: Vec<&str> = issues.iter().map(|i| i.code).collect();
        assert!(codes.contains(&"almost_junction"), "{codes:?}");
        let fix = issues.iter().find(|i| i.code == "almost_junction").unwrap().fix.as_ref().unwrap();
        assert_eq!(fix.action, "tool.connect_ends");
        assert!(codes.contains(&"mismatched_geometry"), "{codes:?}");
        assert!(issues.iter().any(|i| i.code == "empty_relation" && i.prims == vec![Prim::Relation(r)]));
    }

    #[test]
    fn unclosed_areas_as_id_reads_tags() {
        let mut b = B::new();
        let (x, y) = (b.node(0.0, 0.0, &[]), b.node(0.0, 0.001, &[]));
        let ways: Vec<(WayIdx, bool)> = [(&[("amenity", "parking")][..], true), (&[("power", "substation")], true), (&[("building", "yes")], true), (&[("man_made", "pier")], false), (&[("natural", "cliff")], false), (&[("amenity", "parking"), ("area", "no")], false)]
            .iter()
            .map(|(t, want)| (b.way(&[x, y], t), *want))
            .collect();
        let mut ds = b.ds;
        ds.finish_load();
        let issues = validate(&ds, Scope::All);
        for (w, want) in ways {
            let got = issues.iter().any(|i| i.code == "unclosed_area" && i.prims == [Prim::Way(w)]);
            assert_eq!(got, want, "{:?}", ds.tag_pairs(Prim::Way(w)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn no_layer_is_layer_zero() {
        let mut b = B::new();
        let (a, c) = (b.node(0.0, -0.001, &[]), b.node(0.0, 0.001, &[]));
        let (d, e) = (b.node(0.000_02, 0.0, &[]), b.node(0.001, 0.0, &[]));
        b.way(&[a, c], &[("highway", "residential"), ("layer", "0")]);
        let w = b.way(&[d, e], &[("highway", "residential")]);
        let mut ds = b.ds;
        ds.finish_load();
        let flags = ds.meta(Prim::Way(w)).flags | mapache_core::flags::MODIFIED;
        ds.apply_all(vec![mapache_core::Edit::Flags { prim: Prim::Way(w), flags }]);
        assert!(codes(&ds).contains(&"almost_junction"), "layer=0 and no layer are the same level");
    }

    #[test]
    fn a_rule_making_a_built_in_fix_is_said_once() {
        let mut b = B::new();
        let x = b.node(0.0, 0.0, &[("height", "2,5"), ("width", "0,3")]);
        let mut ds = b.ds;
        ds.finish_load();
        let rules = r#"*[height=~/,/] { throwWarning: "comma"; fixAdd: concat("height=", replace(tag("height"), ",", ".")); }
*[width=~/,/] { throwWarning: "other"; fixAdd: "width=1"; }"#;
        let set = mapcss::RuleSet::parse("dedup-test", rules);
        let mut all: Vec<Issue> = validate(&ds, Scope::All).into_iter().filter(|i| i.prims == [Prim::Node(x)]).collect();
        for h in set.check(&ds, Prim::Node(x)) {
            let (detail, fix) = h.detail_and_fix();
            all.push(issue(h.severity, "pack_rule", &h.message, detail, vec![Prim::Node(x)], fix).from_rule("dedup-test", &h.rule));
        }
        said_once(&mut all);
        let issues: Vec<_> = all.into_iter().map(|i| (i.code, i.message)).collect();
        assert!(issues.contains(&("decimal_comma", "Decimal comma in a measurement".into())), "{issues:?}");
        assert!(!issues.contains(&("pack_rule", "comma".into())), "{issues:?}");
        assert!(issues.contains(&("pack_rule", "other".into())), "{issues:?}");
    }

    #[test]
    fn measurements_with_a_decimal_comma() {
        for (v, point) in [("2,5", Some("2.5")), ("5,5 m", Some("5.5 m")), ("12,5'", Some("12.5'")), ("-1,25", Some("-1.25")), ("3,5 t", Some("3.5 t")), ("2,5m", Some("2.5m"))] {
            assert_eq!(with_point(v).as_deref(), point, "{v}");
        }
        for v in ["12,000", "3,50,5", "2.5", "4", "a,5", ",5", "2,", "2,5.0"] {
            assert_eq!(with_point(v), None, "{v}");
        }
        let mut b = B::new();
        let x = b.node(0.0, 0.0, &[("barrier", "wall"), ("height", "2,5"), ("width", "0,3 m"), ("name", "1,5")]);
        let y = b.node(0.0, 0.001, &[("barrier", "wall"), ("height", "2.5")]);
        let mut ds = b.ds;
        ds.finish_load();
        let issues: Vec<Issue> = validate(&ds, Scope::All).into_iter().filter(|i| i.code == "decimal_comma").collect();
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].prims, [Prim::Node(x)]);
        assert_eq!(issues[0].detail, "height=2,5 → height=2.5, width=0,3 m → width=0.3 m");
        let tags = &issues[0].fix.as_ref().unwrap().params["tags"];
        assert_eq!((tags["height"].as_str(), tags["width"].as_str(), tags.get("name")), (Some("2.5"), Some("0.3 m"), None));
        assert!(!issues.iter().any(|i| i.prims == [Prim::Node(y)]));
    }

    #[test]
    fn an_issues_key_from_its_fix() {
        let mut bb = B::new();
        let n = bb.node(0.0, 0.0, &[("shop", "bakery"), ("hours", "Mo")]);
        let ds = bb.ds;
        let p = Prim::Node(n);
        let with = |tags: Value| issue(Severity::Warning, "x", "x", String::new(), vec![p], set_tags_fix(tags, "x"));
        assert_eq!(fix_key(&ds, &with(json!({ "hours": null, "opening_hours": "Mo" }))).as_deref(), Some("hours"));
        assert_eq!(fix_key(&ds, &with(json!({ "shop": "bakery", "name": "A" }))).as_deref(), Some("name"));
        assert_eq!(fix_key(&ds, &with(json!({ "shop": "bakery", "website": "https://a.example" }))).as_deref(), Some("website"));
        assert_eq!(fix_key(&ds, &issue(Severity::Warning, "x", "x", String::new(), vec![p], None)), None);
    }

    #[test]
    fn addresses_that_arent_one() {
        let mut bb = B::new();
        let ok = bb.node(0.0, 0.0, &[("shop", "bakery"), ("website", "example.com/menu"), ("opening_hours:url", "https://example.com/hours"), ("email", "info@example.com"), ("phone", "abc")]);
        let bad = bb.node(0.0, 0.001, &[("shop", "bakery"), ("website", "asdad"), ("opening_hours:url", "nope"), ("email", "info.example.com")]);
        let mut ds = bb.ds;
        ds.finish_load();
        let fields = ValueFields::of(&mapache_presets::PresetIndex::new(mapache_packs::manage::bundled_presets("en")));
        let mut issues: Vec<Issue> = Vec::new();
        field_value_check(&ds, Prim::Node(ok), &fields, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        field_value_check(&ds, Prim::Node(bad), &fields, &mut issues);
        let mut keys: Vec<&str> = issues.iter().map(|i| i.key.as_deref().unwrap()).collect();
        keys.sort();
        assert_eq!(keys, ["email", "opening_hours:url", "website"], "{issues:?}");
        assert!(issues.iter().any(|i| i.detail.starts_with("website=asdad doesn't look like a valid")), "{issues:?}");
    }

    #[test]
    fn values_that_dont_fit_their_field() {
        let (a, b) = ("0c5a7f3e-1d2b-4c3a-9e8f-7a6b5c4d3e2f", "1d6b8a4f-2e3c-5d4b-af90-8b7c6d5e4f30");
        let two = format!("{a};{b}");
        let address = format!("https://api.panoramax.xyz/#focus=pic&pic={b}");
        let mut bb = B::new();
        let ok = bb.node(0.0, 0.0, &[("amenity", "bench"), ("panoramax", &two), ("panoramax:1", a)]);
        let bad = bb.node(0.0, 0.001, &[("amenity", "bench"), ("panoramax", &format!("{a};nope"))]);
        let numbered = bb.node(0.0, 0.002, &[("amenity", "bench"), ("panoramax:2", "nope")]);
        let pasted = bb.node(0.0, 0.003, &[("amenity", "bench"), ("panoramax", &format!("{a};{address}"))]);
        let mut ds = bb.ds;
        ds.finish_load();
        let mut issues: Vec<Issue> = Vec::new();
        let mut idx = mapache_presets::PresetIndex::new(mapache_packs::manage::bundled_presets("en"));
        let fields = ValueFields::of(&idx);
        for n in [ok, bad, numbered, pasted] {
            field_value_check(&ds, Prim::Node(n), &fields, &mut issues);
        }
        let on = |n| issues.iter().filter(|i| i.prims == [Prim::Node(n)]).collect::<Vec<_>>();
        assert!(on(ok).is_empty(), "{issues:?}");
        assert_eq!(on(bad).len(), 1);
        assert!(on(bad)[0].detail.starts_with("panoramax: nope doesn't look like a valid"), "{}", on(bad)[0].detail);
        assert!(on(bad)[0].fix.is_none());
        assert!(on(numbered)[0].detail.starts_with("panoramax:2=nope"));
        let fix = on(pasted)[0].fix.as_ref().expect("keep the id");
        assert_eq!(fix.params["tags"]["panoramax"].as_str(), Some(two.as_str()));
        idx.set_enabled(mapache_presets::BUILT_IN, false);
        let mut none = Vec::new();
        field_value_check(&ds, Prim::Node(bad), &ValueFields::of(&idx), &mut none);
        assert!(none.is_empty());
    }

    #[test]
    fn unknown_highway_values() {
        let mut b = B::new();
        let (x, y) = (b.node(0.0, 0.0, &[]), b.node(0.0, 0.001, &[]));
        let cases: &[(&str, Option<&str>)] = &[
            ("residental", Some("residential")),
            ("Primary", Some("primary")),
            ("secundary", Some("secondary")),
            ("bogus_kind", None),
            ("residential", None),
            ("proposed", None),
            ("abandoned", None),
            ("crossing;traffic_signals", None),
        ];
        let ways: Vec<WayIdx> = cases.iter().map(|(v, _)| b.way(&[x, y], &[("highway", v)])).collect();
        let untouched = b.way(&[x, y], &[("highway", "residental")]);
        let mut ds = b.ds;
        ds.finish_load();
        for &w in &ways {
            let flags = ds.meta(Prim::Way(w)).flags | mapache_core::flags::MODIFIED;
            ds.apply_all(vec![mapache_core::Edit::Flags { prim: Prim::Way(w), flags }]);
        }
        let issues: Vec<Issue> = validate(&ds, Scope::All).into_iter().filter(|i| i.code == "unknown_highway").collect();
        let of = |w: WayIdx| issues.iter().find(|i| i.prims == [Prim::Way(w)]);
        for ((v, meant), &w) in cases.iter().zip(&ways) {
            let known = ["residential", "proposed", "abandoned", "crossing;traffic_signals"].contains(v);
            assert_eq!(of(w).is_some(), !known, "{v}");
            let fix = of(w).and_then(|i| i.fix.as_ref()).map(|f| f.params["tags"]["highway"].as_str().unwrap().to_string());
            assert_eq!(fix.as_deref(), *meant, "{v}");
        }
        assert!(of(untouched).is_none(), "only what was edited");
        let mut idx = mapache_presets::PresetIndex::new(mapache_packs::manage::bundled_presets("en"));
        idx.set_enabled(mapache_presets::BUILT_IN, false);
        let none = Active::of(&idx);
        let mut out = Vec::new();
        highway_value_check(&ds, Prim::Way(ways[0]), &none, &mut out);
        assert!(none.highways.is_empty() && out.is_empty());
    }

    #[test]
    fn tags_where_the_wiki_says_they_go() {
        let wiki: TagGeometry = std::sync::Arc::new(|k: &str, v: Option<&str>| -> Option<[bool; 4]> {
            match (k, v) {
                ("oneway", _) => Some([false, true, false, true]),
                ("natural", Some("tree")) => Some([true, false, false, false]),
                ("building", _) => Some([true, false, true, false]),
                ("highway", Some("residential")) => Some([false, true, false, false]),
                ("amenity", Some("parking")) => Some([true, false, true, false]),
                _ => None,
            }
        });
        let mut b = B::new();
        let point = b.node(0.0, 0.0, &[("highway", "residential"), ("oneway", "yes"), ("name", "x")]);
        let ns: Vec<NodeIdx> = (0..3).map(|i| b.node(0.001, i as f64 * 0.001, &[])).collect();
        let line = b.way(&ns, &[("natural", "tree"), ("highway", "residential"), ("oneway", "yes")]);
        let ring: Vec<NodeIdx> = [(0.01, 0.0), (0.01, 0.001), (0.011, 0.001)].iter().map(|&(a, o)| b.node(a, o, &[])).collect();
        let area = b.way(&[ring[0], ring[1], ring[2], ring[0]], &[("amenity", "parking"), ("oneway", "yes")]);
        let unclosed = b.way(&ns, &[("building", "yes")]);
        let mut ds = b.ds;
        ds.finish_load();
        let found = |ds: &DataSet, p: Prim| {
            let mut out = Vec::new();
            wiki_geometry_check(ds, p, &wiki, &active(), &mut out);
            out.into_iter().map(|i| i.detail).collect::<Vec<_>>()
        };
        assert!(found(&ds, Prim::Node(point)).is_empty(), "only what was edited");
        for p in [Prim::Node(point), Prim::Way(line), Prim::Way(area), Prim::Way(unclosed)] {
            let flags = ds.meta(p).flags | mapache_core::flags::MODIFIED;
            ds.apply_all(vec![mapache_core::Edit::Flags { prim: p, flags }]);
        }
        assert_eq!(found(&ds, Prim::Node(point)), ["highway=residential goes on lines, says the OSM wiki", "oneway=yes goes on lines or relations, says the OSM wiki"]);
        assert!(found(&ds, Prim::Way(line)).is_empty());
        assert!(found(&ds, Prim::Way(area)).is_empty());
        assert!(found(&ds, Prim::Way(unclosed)).is_empty());
    }

    #[test]
    fn changes_scope_only_checks_edits() {
        let mut b = B::new();
        let (a, c) = (b.node(0.0, 0.0, &[]), b.node(0.0, 0.001, &[]));
        b.way(&[a, c], &[]);
        let mut ds = b.ds;
        ds.finish_load();
        assert!(validate(&ds, Scope::Changes).is_empty(), "nothing edited yet");
        assert!(!validate(&ds, Scope::All).is_empty());
    }
}

#[cfg(test)]
mod catalog_tests {
    #[test]
    fn every_builtin_code_is_in_the_catalog() {
        let src = include_str!("lib.rs");
        let src = src.split("#[cfg(test)]").next().unwrap();
        for part in src.split("code: \"").skip(1) {
            let code = part.split('"').next().unwrap();
            assert!(super::BUILTIN.iter().any(|(c, _)| *c == code), "{code} missing from BUILTIN");
        }
    }
}

#[cfg(test)]
mod rule_toggle_tests {
    use mapache_core::{DataSet, LatLon, Meta, Prim};

    #[test]
    fn rules_have_stable_ids_and_can_be_left_out() {
        let a = "node[amenity=bench][!backrest] { throwWarning: tr(\"bench\"); }\nnode[shop][!name] { throwWarning: tr(\"shop\"); }";
        let b = "node[shop][!name] { throwWarning: tr(\"shop\"); }\nnode[amenity=bench][!backrest] { throwWarning: tr(\"bench\"); }";
        let (sa, sb) = (super::mapcss::RuleSet::parse("a", a), super::mapcss::RuleSet::parse("b", b));
        let ids = |s: &super::mapcss::RuleSet| {
            let mut v: Vec<String> = s.rules().into_iter().map(|r| r.id).collect();
            v.sort();
            v
        };
        assert_eq!(ids(&sa), ids(&sb), "the order of the file doesn't change the ids");
        let mut ds = DataSet::new();
        let t = ds.make_tags([("amenity", "bench"), ("shop", "kiosk")]);
        let n = Prim::Node(ds.load_node(Meta { id: 1, ..Default::default() }, t, LatLon::from_degrees(0.0, 0.0)));
        ds.finish_load();
        assert_eq!(sa.check(&ds, n).len(), 2);
        let bench = sa.rules().into_iter().find(|r| r.message == "bench").unwrap().id;
        let hits = sa.check_some(&ds, n, &|id| id != bench);
        assert_eq!(hits.iter().map(|h| h.message.as_str()).collect::<Vec<_>>(), ["shop"]);
    }
}
