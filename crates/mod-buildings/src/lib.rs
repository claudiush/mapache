pub mod checks;
pub mod draw;
pub mod model;
pub mod parts;
pub mod tools;
pub mod values;

pub use values::{angle, direction, roof_alias, roof_shape, KEY_MISTAKES, ROOF_MATERIALS, WALL_MATERIALS};

use mapache_core::{plane, BBox, DataSet, LatLon, Prim, WayIdx};
use mapache_editor::module::{BuildingField, BuildingForm, Inspector, Item, List, Module, ModuleInfo, Row, Status};

pub struct Buildings;

pub const FIELDS: &[&str] = &[
    "building:levels",
    "height",
    "roof:shape",
    "roof:levels",
    "roof:height",
    "roof:angle",
    "roof:direction",
    "roof:orientation",
    "building:min_level",
    "min_height",
    "building:colour",
    "roof:colour",
    "building:material",
    "roof:material",
    "building:levels:underground",
];

pub const LEVEL_KEYS: &[&str] = &["building:levels", "roof:levels", "building:min_level", "building:levels:underground"];
pub const HEIGHT_KEYS: &[&str] = &["height", "min_height", "roof:height"];

pub const ROOF_SHAPES: &[&str] = &[
    "flat",
    "skillion",
    "gabled",
    "hipped",
    "pyramidal",
    "half-hipped",
    "side_hipped",
    "side_half-hipped",
    "hipped-and-gabled",
    "saltbox",
    "gabled_height_moved",
    "gambrel",
    "mansard",
    "bellcast_gable",
    "crosspitched",
    "sawtooth",
    "butterfly",
    "dome",
    "onion",
    "round",
    "cone",
    "concave",
];

pub const ROOF_GROUPS: &[(&str, usize)] = &[("Common", 5), ("Gables and hips", 10), ("Several slopes", 2), ("Curved and pointed", 5)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Building,
    Part,
}

pub fn kind(ds: &DataSet, p: Prim) -> Option<Kind> {
    if !ds.is_live(p) {
        return None;
    }
    let shape = match p {
        Prim::Way(w) => ds.way(w).is_ring(),
        Prim::Relation(_) => ds.tag(p, "type") == Some("multipolygon"),
        Prim::Node(_) => false,
    };
    if !shape {
        return None;
    }
    let yes = |k: &str| ds.tag(p, k).is_some_and(|v| v != "no");
    if mapache_core::building::is_building(ds, p) {
        Some(Kind::Building)
    } else if yes("building:part") {
        Some(Kind::Part)
    } else {
        None
    }
}

pub use mapache_core::measure::metres as meters;

pub use mapache_core::building::{estimate, height as height_of, levels as whole, LEVEL_HEIGHT};

fn outline(ds: &DataSet, w: WayIdx) -> Vec<LatLon> {
    ds.placed(&ds.way(w).nodes)
}

fn bbox(pts: &[LatLon]) -> BBox {
    BBox::around(pts.iter().copied())
}

pub(crate) use mapache_core::geo::ring_contains as inside;

pub(crate) fn rings_of(ds: &DataSet, b: Prim) -> (Vec<Vec<LatLon>>, Vec<Vec<LatLon>>) {
    let pts = |r: &[mapache_core::NodeIdx]| ds.placed(r);
    match b {
        Prim::Way(w) => (vec![outline(ds, w)], vec![]),
        Prim::Relation(r) => {
            let rr = mapache_core::multipolygon::rings(ds, r);
            (rr.outer.iter().map(|o| pts(o)).collect(), rr.inner.iter().map(|i| pts(i)).collect())
        }
        Prim::Node(_) => (vec![], vec![]),
    }
}

pub(crate) use mapache_core::multipolygon::area_contains as inside_building;

fn area_of(ds: &DataSet, b: Prim) -> f64 {
    let a = |r: &Vec<LatLon>| plane::signed_area(&r.iter().map(|q| [q.lon(), q.lat()]).collect::<Vec<_>>()).abs();
    let (outer, inner) = rings_of(ds, b);
    outer.iter().map(a).sum::<f64>() - inner.iter().map(a).sum::<f64>()
}

pub fn part_in(ds: &DataSet, part: WayIdx, b: Prim) -> bool {
    let (outer, _) = rings_of(ds, b);
    let unique = ds.way(part).ring();
    if unique.is_empty() || outer.is_empty() {
        return false;
    }
    let Some(mid) = ds.mean_of(unique) else { return false };
    let shared = |n: mapache_core::NodeIdx| outer.iter().flatten().any(|q| *q == ds.coord(n));
    inside_building(ds, b, mid) || unique.iter().all(|&n| shared(n) || outer.iter().any(|r| inside(r, ds.coord(n))))
}

pub fn has_parts(ds: &DataSet, ring: &[mapache_core::NodeIdx], b: Prim, body: bool) -> bool {
    let standing = |w: WayIdx| kind(ds, Prim::Way(w)) == Some(Kind::Part) && !(body && (ds.tag(Prim::Way(w), "building:part") == Some("roof") || underground(ds, Prim::Way(w))));
    if let Some(r) = building_relation(ds, b).filter(|&r| ds.relation(r).members.iter().any(|m| m.prim == b && ds.str(m.role) == "outline"))
        && members_as(ds, r, "part").into_iter().any(standing)
    {
        return true;
    }
    let pts = ds.placed(ring);
    ds.ways_in(&bbox(&pts)).into_iter().filter(|&w| Prim::Way(w) != b && standing(w)).any(|w| {
        ds.mean_of(ds.way(w).ring()).is_some_and(|mid| inside(&pts, mid))
    })
}

pub fn building_relation(ds: &DataSet, p: Prim) -> Option<mapache_core::RelIdx> {
    ds.relations_of(p).iter().copied().find(|&r| ds.is_live(Prim::Relation(r)) && ds.tag(Prim::Relation(r), "type") == Some("building"))
}

fn members_as(ds: &DataSet, r: mapache_core::RelIdx, role: &str) -> Vec<WayIdx> {
    ds.way_members(r, role)
}

fn outline_member(ds: &DataSet, r: mapache_core::RelIdx) -> Option<Prim> {
    ds.relation(r).members.iter().find(|m| ds.str(m.role) == "outline" && kind(ds, m.prim) == Some(Kind::Building)).map(|m| m.prim)
}

fn buildings_in(ds: &DataSet, bb: &BBox) -> Vec<Prim> {
    let mut out: Vec<Prim> = Vec::new();
    for w in ds.ways_in(bb) {
        let p = Prim::Way(w);
        if kind(ds, p) == Some(Kind::Building) {
            out.push(p);
        }
        for &r in ds.relations_of(p) {
            let rp = Prim::Relation(r);
            if kind(ds, rp) == Some(Kind::Building) && !out.contains(&rp) {
                out.push(rp);
            }
        }
    }
    out
}

pub fn building_of(ds: &DataSet, part: WayIdx) -> Option<Prim> {
    if let Some(o) = building_relation(ds, Prim::Way(part)).and_then(|r| outline_member(ds, r)) {
        return Some(o);
    }
    let b = bbox(&outline(ds, part));
    buildings_in(ds, &b).into_iter().filter(|&p| p != Prim::Way(part) && part_in(ds, part, p)).min_by(|&a, &c| area_of(ds, a).total_cmp(&area_of(ds, c)))
}

pub fn parts_of(ds: &DataSet, b: Prim) -> Vec<WayIdx> {
    let (outer, _) = rings_of(ds, b);
    let mut bb = BBox::EMPTY;
    outer.iter().flatten().for_each(|&q| bb.extend(q));
    let mut found: Vec<WayIdx> = ds.ways_in(&bb).into_iter().filter(|&w| Prim::Way(w) != b && kind(ds, Prim::Way(w)) == Some(Kind::Part) && building_of(ds, w) == Some(b)).collect();
    if let Some(r) = building_relation(ds, b).filter(|&r| outline_member(ds, r) == Some(b)) {
        for w in members_as(ds, r, "part") {
            if !found.contains(&w) && kind(ds, Prim::Way(w)) == Some(Kind::Part) {
                found.push(w);
            }
        }
    }
    found
}

pub use mapache_core::building::underground;

fn summary_of(ds: &DataSet, p: Prim) -> String {
    let mut parts = Vec::new();
    if let Some(l) = ds.tag(p, "building:levels") {
        parts.push(format!("Levels: {l}"));
    }
    match (ds.tag(p, "height"), drawn_height(ds, p)) {
        (Some(h), _) => parts.push(format!("{} m", h.trim_end_matches('m').trim())),
        (None, Some(h)) => parts.push(format!("≈ {h:.0} m")),
        _ => {}
    }
    parts.join(" · ")
}

fn drawn_height(ds: &DataSet, p: Prim) -> Option<f64> {
    let h = height_of(ds, p);
    if ds.tag(p, "height").is_some() { h } else { h.map(|_| model::placed(ds, p).top) }
}

fn range_of(ds: &DataSet, p: Prim) -> String {
    match (mapache_core::building::base(ds, p), drawn_height(ds, p)) {
        (b, Some(t)) if b > 0.0 => format!("{b} → {t} m"),
        (b, None) if b > 0.0 => format!("from {b} m"),
        _ => summary_of(ds, p),
    }
}

pub fn inspect(ds: &DataSet, sel: &[Prim]) -> Option<Inspector> {
    let kinds: Vec<Kind> = sel.iter().map(|&p| kind(ds, p)).collect::<Option<_>>()?;
    let first = *kinds.first()?;
    let parts = kinds.iter().all(|&k| k == Kind::Part);
    let fields: Vec<BuildingField> = FIELDS
        .iter()
        .map(|&key| {
            let v0 = ds.tag(sel[0], key);
            let mixed = sel.iter().any(|&p| ds.tag(p, key) != v0);
            BuildingField { key, value: if mixed { None } else { v0.map(str::to_string) }, mixed }
        })
        .collect();
    let one = |k: &str| fields.iter().find(|f| f.key == k).and_then(|f| f.value.as_deref());
    let estimated_height = if one("height").is_none() && !fields.iter().any(|f| f.key == "height" && f.mixed) { estimate(one("building:levels"), one("roof:levels"), one("roof:height")) } else { None };
    let splittable = matches!(sel, [Prim::Way(_)]) && first == Kind::Building;
    let one = (sel.len() == 1).then(|| model::placed(ds, sel[0]));
    let drawn = one.as_ref().map(|s| [s.base, s.eaves, s.top]);
    let roof_only = one.as_ref().is_some_and(|s| s.roof_only);
    let host = if sel.len() == 1 { model::host(ds, sel[0]).map(|b| model::placed(ds, b)).map(|s| [s.base, s.eaves, s.top]) } else { None };
    let estimated_height = match (estimated_height, drawn) {
        (Some(_), Some([_, _, top])) => Some(top),
        (e, _) => e,
    };
    let form = BuildingForm { parts, splittable, count: sel.len(), fields, estimated_height, drawn, roof_only, host, action: "tool.building_set".into() };

    let title = match (sel.len(), first) {
        (1, Kind::Part) => "Building part".into(),
        (1, _) => "Building".into(),
        (n, _) if parts => format!("{n} building parts"),
        (n, _) => format!("{n} buildings"),
    };
    let summary = if sel.len() == 1 { summary_of(ds, sel[0]) } else { "Changes apply to all of them".into() };

    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for &p in sel.iter().take(200) {
        if issues.len() >= 8 {
            break;
        }
        checks::check(ds, p, &mut issues);
    }
    for i in issues.iter().take(8) {
        let status = match i.severity {
            mapache_validator::Severity::Error => Status::Error,
            mapache_validator::Severity::Warning => Status::Warning,
            mapache_validator::Severity::Info => Status::Info,
        };
        rows.push(Row { icon: "triangle-alert", text: i.message.clone(), detail: i.detail.clone(), status, prims: i.prims.clone(), indent: false });
    }

    let mut lists = Vec::new();
    if let [one] = sel {
        match first {
            Kind::Building => {
                let found = parts_of(ds, *one);
                if !found.is_empty() {
                    let items = found
                        .iter()
                        .map(|&pw| {
                            let p = Prim::Way(pw);
                            let mut issues = Vec::new();
                            checks::check(ds, p, &mut issues);
                            let worst = issues.iter().map(|i| i.severity).min();
                            let status = match worst {
                                Some(mapache_validator::Severity::Error) => Status::Error,
                                Some(mapache_validator::Severity::Warning) => Status::Warning,
                                Some(mapache_validator::Severity::Info) => Status::Info,
                                None => Status::Ok,
                            };
                            let mut detail = range_of(ds, p);
                            if let Some(i) = issues.iter().find(|i| Some(i.severity) == worst) {
                                detail = format!("{detail} · {}", i.message);
                            }
                            let text = ds.tag(p, "name").map(str::to_string).or_else(|| (ds.tag(p, "building:part") == Some("roof")).then(|| "Roof".into())).unwrap_or_else(|| "Part".into());
                            Item { icon: "layers-2", badge: String::new(), text, detail, status, prims: vec![p], buttons: vec![] }
                        })
                        .collect();
                    lists.push(List { id: "buildings.parts", title: "Parts".into(), count: found.len(), items, opens: true });
                }
            }
            Kind::Part => {
                if let Some(p) = if let Prim::Way(w) = one { building_of(ds, *w) } else { None } {
                    let name = ds.tag(p, "name").map(str::to_string).unwrap_or_else(|| "its building".into());
                    rows.insert(0, Row { icon: "building-2", text: format!("Part of {name}"), detail: summary_of(ds, p), status: Status::Ok, prims: vec![p], indent: false });
                }
            }
        }
    }

    let button = |label: &str, icon: &'static str, action: &str| mapache_editor::module::Button { label: label.into(), icon, action: format!("tool.{action}"), params: serde_json::json!({}), enabled: true, hint: String::new(), new_row: false, marks: Vec::new(), preview: false };
    let mut buttons = Vec::new();
    use mapache_tools::Tool;
    if let [one] = sel {
        if matches!(one, Prim::Way(_)) && first == Kind::Building && parts_of(ds, *one).is_empty() {
            buttons.push(button("Make a part of its outline", "copy-plus", "building_make_part"));
        }
        if first == Kind::Building && parts::HeightFromParts.check(ds, sel).is_ok() {
            let wanted = parts::HeightFromParts::wanted(ds, *one).map(|(h, _)| h);
            if wanted.is_some_and(|h| ds.tag(sel[0], "height").and_then(meters).is_none_or(|have| (have - h).abs() > 0.01)) {
                buttons.push(button("Height from its parts", "arrow-up-to-line", "building_height_from_parts"));
            }
        }
    }
    if sel.len() >= 2 {
        buttons.push(button("Same 3D tags as the first", "copy", "building_copy_3d"));
    }
    if parts::Relation.check(ds, sel).is_ok() {
        buttons.push(button("Group in a building relation", "network", "building_relation"));
    }
    let mut map_modes = Vec::new();
    if matches!(sel, [Prim::Way(_)]) {
        map_modes.push(mapache_editor::module::MapMode {
            label: "Split into parts".into(),
            icon: "split-square-horizontal",
            hint: "Click inside the building where to cut it in two, across its long side (⇧ cuts along it)".into(),
            action: "tool.building_split_parts".into(),
            anywhere: true,
            start: false,
            once: true,
        });
    }
    if sel.len() == 1 {
        map_modes.push(mapache_editor::module::MapMode {
            label: "Paste its 3D tags".into(),
            icon: "paintbrush",
            hint: "Click buildings or parts to give them this one's levels, heights, roof, colors and materials".into(),
            action: "tool.building_paste_3d".into(),
            anywhere: true,
            start: false,
            once: false,
        });
    }
    if parts::FillParts.check(ds, sel).is_ok() {
        buttons.push(button("Make parts of what is left", "square-dashed", "building_fill_parts"));
    }
    if parts::MergeParts.check(ds, sel).is_ok() {
        buttons.push(button("Merge parts", "merge", "building_merge_parts"));
    }

    let mut marks = Vec::new();
    if let [p @ Prim::Way(w)] = sel {
        let ring = ds.way(*w).ring();
        if let (Some(d), Some(mid)) = (ds.tag(*p, "roof:direction").and_then(direction), ds.mean_of(ring)) {
            let flat = mapache_core::geodesy::Flat::new(mid);
            let reach = ring.iter().map(|&x| {
                let [x, y] = flat.to_xy(ds.coord(x));
                x.hypot(y)
            }).fold(f64::MAX, f64::min);
            let half = (reach * 0.6).clamp(1.5, 25.0);
            let (s, c) = d.to_radians().sin_cos();
            let at = |t: f64| {
                let (lat, lon) = flat.to_deg([s * t, c * t]);
                [lat, lon]
            };
            marks.push(mapache_editor::module::Mark::Path { points: vec![at(-half), at(half)] });
        }
    }

    Some(Inspector {
        title,
        summary,
        rows,
        buttons,
        lists,
        marks,
        map_modes,
        building: Some(form),
        ..Default::default()
    })
}

impl Module for Buildings {
    fn info(&self) -> ModuleInfo {
        ModuleInfo { id: "buildings", name: "Buildings", description: "A building's height, levels, roof and parts, with checks for their 3D tags", opt_in: true, early: false }
    }

    fn tools(&self) -> Vec<Box<dyn mapache_tools::Tool>> {
        vec![Box::new(tools::SetBuilding), Box::new(draw::SplitRow), Box::new(draw::AlignStreet), Box::new(parts::MakePart), Box::new(parts::SplitParts), Box::new(parts::RoundPart), Box::new(parts::HeightFromParts), Box::new(parts::CopyFirst), Box::new(parts::Relation), Box::new(parts::FillParts), Box::new(parts::MergeParts), Box::new(parts::PasteTags), Box::new(parts::SplitAlong)]
    }

    fn checks(&self) -> Vec<mapache_validator::Check> {
        vec![checks::check]
    }

    fn check_catalog(&self) -> Vec<(&'static str, &'static str)> {
        checks::CATALOG.to_vec()
    }

    fn inspect(&self, ds: &DataSet, sel: &[Prim]) -> Option<Inspector> {
        inspect(ds, sel)
    }

    fn layers_3d(&self) -> Vec<mapache_editor::module::Layer3d> {
        vec![mapache_editor::module::Layer3d { id: "buildings", name: "Buildings", fallback: false }]
    }

    fn meshes(&self, ds: &DataSet, area: &mapache_editor::module::Area3d, _layers: &[&'static str]) -> Option<mapache_editor::module::MeshJob> {
        let snap = model::snapshot_in(ds, &area.bbox(30.0));
        let area = *area;
        Some(Box::new(move || vec![snap.mesh(&area, model::MAX_SOLIDS)]))
    }
}

#[cfg(test)]
mod tests;
