use mapache_core::geodesy::Plane;
use mapache_core::plane;
use mapache_core::{Command, DataSet, EastNorth, Edit, LatLon, NodeIdx, Prim, WayIdx};

fn id_param(params: &serde_json::Value, key: &str, letter: char, kind: &str) -> Result<Option<(i64, String)>, String> {
    use serde_json::Value;
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_i64().map(|i| Some((i, i.to_string()))).ok_or_else(|| format!("bad {kind} id {n}")),
        Some(Value::String(s)) => s.strip_prefix(letter).unwrap_or(s).parse().map(|i| Some((i, s.clone()))).map_err(|_| format!("bad {kind} id {s}")),
        Some(other) => Err(format!("bad {kind} id {other}")),
    }
}

fn required<'a, T>(params: &'a serde_json::Value, key: &str, read: impl Fn(&'a serde_json::Value) -> Option<T>, what: &str) -> Result<T, String> {
    match params.get(key).filter(|v| !v.is_null()) {
        None => Err(format!("missing \"{key}\"")),
        Some(v) => read(v).ok_or_else(|| format!("\"{key}\" must be {what}")),
    }
}

pub fn str_param<'a>(params: &'a serde_json::Value, key: &str) -> Result<&'a str, String> {
    required(params, key, serde_json::Value::as_str, "text")
}

pub fn num_param(params: &serde_json::Value, key: &str) -> Result<f64, String> {
    required(params, key, serde_json::Value::as_f64, "a number")
}

pub fn u64_param(params: &serde_json::Value, key: &str) -> Result<u64, String> {
    required(params, key, serde_json::Value::as_u64, "a whole number, 0 or more")
}

pub fn bool_param(params: &serde_json::Value, key: &str) -> Result<bool, String> {
    required(params, key, serde_json::Value::as_bool, "true or false")
}

pub fn latlon(v: &serde_json::Value) -> Result<LatLon, String> {
    let bad = || "expected a coordinate: [lat, lon]".to_string();
    let a = v.as_array().filter(|a| a.len() == 2).ok_or_else(bad)?;
    a[0].as_f64().zip(a[1].as_f64()).and_then(|(lat, lon)| LatLon::checked(lat, lon)).ok_or_else(bad)
}

pub fn latlon_param(params: &serde_json::Value, key: &str) -> Result<Option<LatLon>, String> {
    match params.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => latlon(v).map(Some).map_err(|_| format!("\"{key}\" must be [lat, lon]")),
    }
}

pub fn lat_lon_params(params: &serde_json::Value) -> Result<LatLon, String> {
    latlon(&serde_json::json!([num_param(params, "lat")?, num_param(params, "lon")?])).map_err(|_| "\"lat\" is -90…90 and \"lon\" -180…180".to_string())
}

pub fn bbox(v: &serde_json::Value) -> Result<mapache_core::BBox, String> {
    let bad = || "a box is [min_lat, min_lon, max_lat, max_lon] in degrees".to_string();
    let a: Vec<f64> = v.as_array().filter(|a| a.len() == 4).ok_or_else(bad)?.iter().map(serde_json::Value::as_f64).collect::<Option<_>>().ok_or_else(bad)?;
    let (lo, hi) = (latlon(&serde_json::json!([a[0], a[1]])).map_err(|_| bad())?, latlon(&serde_json::json!([a[2], a[3]])).map_err(|_| bad())?);
    if lo.lat() > hi.lat() || lo.lon() > hi.lon() {
        return Err("a box's min is below and left of its max, as in [min_lat, min_lon, max_lat, max_lon]".into());
    }
    Ok(mapache_core::BBox::from_degrees(a[0], a[1], a[2], a[3]))
}

pub fn bbox_param(params: &serde_json::Value, key: &str) -> Result<Option<mapache_core::BBox>, String> {
    params.get(key).filter(|v| !v.is_null()).map(bbox).transpose()
}

pub fn prim_param(ds: &DataSet, params: &serde_json::Value, key: &str) -> Result<Option<Prim>, String> {
    let Some(v) = params.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    live_prim(ds, v, key).map(Some)
}

fn live_prim(ds: &DataSet, v: &serde_json::Value, key: &str) -> Result<Prim, String> {
    let s = v.as_str().ok_or_else(|| format!("\"{key}\" takes ids like \"w12\""))?;
    let id: mapache_core::OsmId = s.parse()?;
    ds.find_live(id).ok_or_else(|| format!("{s} isn't on the map"))
}

pub fn prims_param(ds: &DataSet, sel: &[Prim], params: &serde_json::Value, key: &str) -> Result<Vec<Prim>, String> {
    let out: Vec<Prim> = match params.get(key).filter(|v| !v.is_null()) {
        Some(v) => {
            let list = v.as_array().filter(|l| !l.is_empty()).ok_or_else(|| format!("\"{key}\" is a list of ids like [\"w12\"]"))?;
            list.iter().map(|v| live_prim(ds, v, key)).collect::<Result<_, _>>()?
        }
        None => sel.to_vec(),
    };
    if out.is_empty() {
        return Err("The selection is empty".into());
    }
    Ok(out)
}

pub fn way_param(ds: &DataSet, sel: &[Prim], params: &serde_json::Value, key: &str, select: &str) -> Result<WayIdx, String> {
    match id_param(params, key, 'w', "way")? {
        Some((id, s)) => ds.find_way(id).filter(|&w| ds.is_live(Prim::Way(w))).ok_or_else(|| format!("no way {s}")),
        None => sel.iter().find_map(|p| p.way()).ok_or_else(|| select.to_string()),
    }
}

pub fn node_param(ds: &DataSet, sel: &[Prim], params: &serde_json::Value, key: &str, select: &str) -> Result<NodeIdx, String> {
    match id_param(params, key, 'n', "node")? {
        Some((id, s)) => ds.find_node(id).filter(|&n| ds.is_live(Prim::Node(n))).ok_or_else(|| format!("no node {s}")),
        None => sel.iter().find_map(|p| p.node()).ok_or_else(|| select.to_string()),
    }
}

pub fn collect_nodes(ds: &DataSet, sel: &[Prim]) -> Vec<NodeIdx> {
    let mut out = Vec::new();
    let mut seen = rustc_hash::FxHashSet::default();
    for &p in sel {
        let mut push = |n: NodeIdx| {
            if ds.node(n).meta.is_live() && seen.insert(n) {
                out.push(n);
            }
        };
        match p {
            Prim::Node(n) => push(n),
            Prim::Way(w) => ds.way(w).nodes.iter().for_each(|&n| push(n)),
            Prim::Relation(_) => {}
        }
    }
    out
}

pub fn has_nodes(ds: &DataSet, sel: &[Prim], k: usize) -> bool {
    let mut seen = rustc_hash::FxHashSet::default();
    for &p in sel {
        let one;
        let nodes: &[NodeIdx] = match p {
            Prim::Node(n) => {
                one = [n];
                &one
            }
            Prim::Way(w) => &ds.way(w).nodes,
            Prim::Relation(_) => continue,
        };
        for &n in nodes {
            if ds.node(n).meta.is_live() && seen.insert(n) && seen.len() >= k {
                return true;
            }
        }
    }
    seen.len() >= k
}

pub fn ways(sel: &[Prim]) -> Vec<WayIdx> {
    sel.iter()
        .filter_map(|p| p.way())
        .collect()
}

pub fn nodes(sel: &[Prim]) -> Vec<NodeIdx> {
    sel.iter()
        .filter_map(|p| p.node())
        .collect()
}

pub use mapache_core::edit::remove_nodes_from_way;

pub struct Local(Plane);

impl Local {
    pub fn around(ds: &DataSet, nodes: &[NodeIdx]) -> Self {
        let b = mapache_core::BBox::around(ds.placed(nodes));
        if b.is_empty() {
            return Local(Plane::at(0.0, 0.0));
        }
        Local(Plane::new(b.center()))
    }

    pub fn en(&self, ds: &DataSet, n: NodeIdx) -> EastNorth {
        self.0.en(ds.coord(n))
    }

    pub fn ll(&self, p: EastNorth) -> LatLon {
        self.0.ll(p)
    }
}

pub(crate) fn move_edits(ds: &DataSet, l: &Local, moves: &[(NodeIdx, EastNorth)]) -> Vec<Edit> {
    moves
        .iter()
        .map(|&(node, p)| Edit::Coord { node, coord: l.ll(p) })
        .filter(|e| matches!(e, Edit::Coord { node, coord } if ds.coord(*node) != *coord))
        .collect()
}

pub(crate) fn moved(ds: &DataSet, l: &Local, name: String, nodes: &[NodeIdx], f: impl Fn(EastNorth) -> EastNorth) -> Command {
    let moves: Vec<_> = nodes.iter().map(|&n| (n, f(l.en(ds, n)))).collect();
    let mut cmd = Command::new(name);
    cmd.edits = move_edits(ds, l, &moves);
    cmd
}

pub(crate) fn new_node(ds: &mut DataSet, cmd: &mut Command, p: LatLon, tags: Option<mapache_core::Tags>) -> NodeIdx {
    let n = cmd.add_node(ds, p);
    if let Some(t) = tags.filter(|t| !t.is_empty()) {
        cmd.push(Edit::Tags { prim: Prim::Node(n), tags: t });
    }
    n
}

pub fn en(ds: &DataSet, n: NodeIdx) -> EastNorth {
    ds.coord(n).project()
}

pub fn dist(a: EastNorth, b: EastNorth) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

pub fn xy(p: EastNorth) -> [f64; 2] {
    p.xy()
}

pub fn centroid(ps: &[EastNorth]) -> EastNorth {
    let [x, y] = plane::centroid(&ps.iter().map(|&p| xy(p)).collect::<Vec<_>>());
    EastNorth::new(x, y)
}

pub fn signed_area(ps: &[EastNorth]) -> f64 {
    plane::signed_area(&ps.iter().map(|&p| xy(p)).collect::<Vec<_>>())
}

pub fn to_ll(p: EastNorth) -> LatLon {
    LatLon::from_en(p)
}

pub fn is_important(ds: &DataSet, n: NodeIdx, owner: WayIdx) -> bool {
    !ds.node_free(n, |w| w == owner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::B;
    use serde_json::json;

    #[test]
    fn required_params_say_missing_or_what_they_must_be() {
        let p = serde_json::json!({ "name": "x", "n": 3, "on": "yes", "gone": null });
        assert_eq!(str_param(&p, "name"), Ok("x"));
        assert_eq!(u64_param(&p, "n"), Ok(3));
        assert_eq!(num_param(&p, "n"), Ok(3.0));
        assert_eq!(bool_param(&p, "on"), Err("\"on\" must be true or false".into()));
        assert_eq!(str_param(&p, "gone"), Err("missing \"gone\"".into()));
        assert_eq!(u64_param(&p, "name"), Err("\"name\" must be a whole number, 0 or more".into()));
    }

    #[test]
    fn boxes_and_separate_lat_lon() {
        assert!(bbox(&json!([40.0, -3.8, 40.5, -3.5])).is_ok());
        for bad in [json!([40.5, -3.5, 40.0, -3.8]), json!([0, 0, 95, 1]), json!([0, 0, 1]), json!([0, "x", 1, 1])] {
            assert!(bbox(&bad).is_err(), "{bad}");
        }
        assert_eq!(bbox_param(&json!({}), "bbox"), Ok(None));
        assert!(lat_lon_params(&json!({ "lat": 95, "lon": 0 })).is_err() && lat_lon_params(&json!({ "lat": 1 })).is_err());
        assert!(lat_lon_params(&json!({ "lat": 40.4, "lon": -3.7 })).is_ok());
    }

    #[test]
    fn places_as_lat_lon() {
        assert_eq!(latlon_param(&json!({ "at": [40.4, -3.7] }), "at").unwrap().map(|p| (p.lat(), p.lon())), Some((40.4, -3.7)));
        assert_eq!(latlon_param(&json!({}), "at"), Ok(None));
        for bad in [json!([95, 0]), json!([40]), json!(["x", 40, -3]), json!("40,-3")] {
            assert!(latlon_param(&json!({ "at": bad }), "at").is_err(), "{bad}: an error, not missing");
        }
    }

    #[test]
    fn the_object_a_tool_works_on() {
        let mut b = B::new();
        let (x, y) = (b.point(0.0, 0.0), b.point(0.0, 0.001));
        let (w, gone) = (b.way(&[x, y], &[]), b.way(&[x, y], &[]));
        let mut ds = b.done();
        let (id, gone_id) = (ds.way(w).meta.id, ds.way(gone).meta.id);
        let del = ds.delete_edit(Prim::Way(gone));
        ds.apply_all(vec![del]);
        let sel = [Prim::Way(w)];
        for p in [json!({ "way": format!("w{id}") }), json!({ "way": id.to_string() }), json!({ "way": id }), json!({})] {
            assert_eq!(way_param(&ds, &sel, &p, "way", "Select a road"), Ok(w), "{p}");
        }
        assert_eq!(way_param(&ds, &[], &json!({}), "way", "Select a road"), Err("Select a road".into()));
        assert!(way_param(&ds, &sel, &json!({ "way": gone_id }), "way", "").unwrap_err().starts_with("no way"), "a deleted way isn't found");
        assert!(way_param(&ds, &sel, &json!({ "way": "n3" }), "way", "").unwrap_err().starts_with("bad way id"));
        assert_eq!(node_param(&ds, &[Prim::Node(y)], &json!({ "node": null }), "node", ""), Ok(y));
        assert_eq!(prim_param(&ds, &json!({ "target": format!("w{id}") }), "target"), Ok(Some(Prim::Way(w))));
        assert_eq!(prim_param(&ds, &json!({}), "target"), Ok(None));
        assert!(prim_param(&ds, &json!({ "target": "r999" }), "target").is_err());
        assert!(prim_param(&ds, &json!({ "target": format!("w{gone_id}") }), "target").is_err());
        assert_eq!(prims_param(&ds, &sel, &json!({}), "ids"), Ok(sel.to_vec()));
        assert!(prims_param(&ds, &[], &json!({}), "ids").is_err(), "nothing at all");
        assert!(prims_param(&ds, &sel, &json!({ "ids": ["w1", "nope"] }), "ids").is_err());
    }

    #[test]
    fn has_nodes_counts_as_collect_nodes() {
        let mut b = B::new();
        let (x, y, z) = (b.point(0.0, 0.0), b.point(0.0, 0.001), b.point(0.001, 0.0));
        let ring = b.way(&[x, y, z, x], &[]);
        let gone = b.point(0.002, 0.0);
        let mut ds = b.done();
        ds.apply(mapache_core::edit::Edit::Flags { prim: Prim::Node(gone), flags: mapache_core::flags::DELETED }, &mut Vec::new());
        let sels: [&[Prim]; 5] = [&[Prim::Way(ring)], &[Prim::Node(x), Prim::Way(ring)], &[Prim::Node(x), Prim::Node(x)], &[Prim::Node(gone), Prim::Node(x)], &[]];
        for sel in sels {
            let n = collect_nodes(&ds, sel).len();
            for k in 0..=4 {
                assert_eq!(has_nodes(&ds, sel, k), n >= k, "{sel:?}, {k}");
            }
        }
    }
}

pub fn insert_between(nodes: &mut Vec<NodeIdx>, a: NodeIdx, b: NodeIdx, n: NodeIdx) -> bool {
    match nodes.windows(2).position(|s| (s[0] == a && s[1] == b) || (s[0] == b && s[1] == a)) {
        Some(i) => {
            nodes.insert(i + 1, n);
            true
        }
        None => false,
    }
}

#[derive(Default)]
pub struct PendingWays(rustc_hash::FxHashMap<WayIdx, Vec<NodeIdx>>);

impl PendingWays {
    pub fn nodes(&mut self, ds: &DataSet, w: WayIdx) -> &mut Vec<NodeIdx> {
        self.0.entry(w).or_insert_with(|| ds.way(w).nodes.clone())
    }
    pub fn get(&self, w: WayIdx) -> Option<&Vec<NodeIdx>> {
        self.0.get(&w)
    }
    pub fn set(&mut self, w: WayIdx, nodes: Vec<NodeIdx>) {
        self.0.insert(w, nodes);
    }
    pub fn insert_between(&mut self, ds: &DataSet, w: WayIdx, a: NodeIdx, b: NodeIdx, n: NodeIdx) -> bool {
        insert_between(self.nodes(ds, w), a, b, n)
    }
    pub fn finish(self, cmd: &mut mapache_core::edit::Command) {
        let mut ws: Vec<_> = self.0.into_iter().collect();
        ws.sort_unstable_by_key(|(w, _)| *w);
        for (way, nodes) in ws {
            cmd.push(mapache_core::edit::Edit::WayNodes { way, nodes });
        }
    }
}
