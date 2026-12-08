use mapache_core::{Command, DataSet, EastNorth, Edit, LatLon, NodeIdx, Prim, WayIdx};
use rustc_hash::FxHashMap;
use serde_json::Value;

use crate::util::{centroid, collect_nodes, has_nodes, nodes, ways, Local};
use crate::{param_f64, Category, Output, ParamKind, ParamSpec, Tool, ToolInfo};

fn new_node(ds: &mut DataSet, cmd: &mut Command, p: LatLon, tags: Option<mapache_core::Tags>) -> NodeIdx {
    let n = cmd.add_node(ds, p);
    if let Some(t) = tags.filter(|t| !t.is_empty()) {
        cmd.push(Edit::Tags { prim: Prim::Node(n), tags: t });
    }
    n
}

pub struct Unglue;

impl Tool for Unglue {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "unglue",
            icon: "unlink",
            name: "Disconnect",
            description: "Separate ways at the selected shared nodes (each way gets its own node)",
            category: Category::Topology,
            shortcut: Some("G"),
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let ns = nodes(sel);
        if !ns.is_empty() && ns.len() == sel.len() && ns.iter().any(|&n| ds.parent_ways(n).len() > 1) {
            Ok(())
        } else {
            Err("Select nodes shared by several ways".into())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let mut cmd = Command::new("Disconnect");
        let mut new_nodes = Vec::new();
        for n in nodes(sel) {
            let parents = ds.parent_ways(n);
            for &w in parents.iter().skip(1) {
                let copy = new_node(ds, &mut cmd, ds.coord(n), None);
                let nodes: Vec<NodeIdx> = ds.way(w).nodes.iter().map(|&x| if x == n { copy } else { x }).collect();
                cmd.push(Edit::WayNodes { way: w, nodes });
                new_nodes.push(Prim::Node(copy));
            }
        }
        let mut select: Vec<Prim> = sel.to_vec();
        select.extend(new_nodes);
        Ok(Output { command: cmd, select: Some(select) })
    }
}

pub struct Parallel;

pub const PARALLEL_MITER: f64 = 3.0;

pub fn offset_line(ps: &[EastNorth], d: f64, closed: bool) -> Vec<EastNorth> {
    let xy: Vec<[f64; 2]> = ps.iter().map(|p| [p.x, p.y]).collect();
    mapache_core::plane::offset(&xy, d, closed, PARALLEL_MITER).into_iter().map(|[x, y]| EastNorth::new(x, y)).collect()
}

impl Tool for Parallel {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "parallel",
            icon: "between-vertical-start",
            name: "Parallel way",
            description: "Copy a way at a distance to its side (a negative one for the other side)",
            category: Category::Geometry,
            shortcut: None,
            params: vec![ParamSpec { name: "distance", label: "Distance", kind: ParamKind::Number { default: 5.0, min: -200.0, max: 200.0, unit: "m" } }],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let ws = ways(sel);
        if ws.len() == 1 && sel.len() == 1 && ds.way(ws[0]).nodes.len() >= 2 {
            Ok(())
        } else {
            Err("Select one way".into())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let w = ways(sel)[0];
        let way = ds.way(w);
        let closed = way.is_closed();
        let distinct: Vec<NodeIdx> = way.ring().to_vec();
        let d = param_f64(&self.info(), params, "distance");
        let l = Local::around(ds, &distinct);
        let ps: Vec<EastNorth> = distinct.iter().map(|&n| l.en(ds, n)).collect();
        let out = offset_line(&ps, d, closed);
        let mut cmd = Command::new("Parallel way");
        let mut new: Vec<NodeIdx> = out.into_iter().map(|p| new_node(ds, &mut cmd, l.ll(p), None)).collect();
        if closed {
            new.push(new[0]);
        }
        let nw = cmd.add_way(ds, new);
        let tags = mapache_core::Tags::from(ds.tags(Prim::Way(w)));
        cmd.push(Edit::Tags { prim: Prim::Way(nw), tags });
        Ok(Output { command: cmd, select: Some(vec![Prim::Way(nw)]) })
    }
}

pub struct Duplicate;

impl Tool for Duplicate {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "duplicate",
            icon: "copy",
            name: "Duplicate",
            description: "Copy the selected points and ways, with their tags, next to the originals",
            category: Category::Edit,
            shortcut: Some("Shift+D"),
            params: vec![
                ParamSpec { name: "east", label: "East", kind: ParamKind::Number { default: 5.0, min: -1000.0, max: 1000.0, unit: "m" } },
                ParamSpec { name: "north", label: "North", kind: ParamKind::Number { default: -5.0, min: -1000.0, max: 1000.0, unit: "m" } },
            ],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if sel.iter().any(|&p| !matches!(p, Prim::Relation(_)) && ds.is_live(p)) {
            Ok(())
        } else {
            Err("Select points or ways".into())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let info = self.info();
        let (e, nth) = (param_f64(&info, params, "east"), param_f64(&info, params, "north"));
        let mut cmd = Command::new("Duplicate");
        let mut copies: FxHashMap<NodeIdx, NodeIdx> = FxHashMap::default();
        let all = collect_nodes(ds, sel);
        let l = Local::around(ds, &all);
        for n in all {
            let p = l.en(ds, n);
            let tags = mapache_core::Tags::from(ds.tags(Prim::Node(n)));
            let keep = sel.contains(&Prim::Node(n)).then_some(tags);
            let c = new_node(ds, &mut cmd, l.ll(EastNorth::new(p.x + e, p.y + nth)), keep);
            copies.insert(n, c);
        }
        let mut select: Vec<Prim> = sel.iter().filter_map(|p| if let Prim::Node(n) = p { copies.get(n).map(|&c| Prim::Node(c)) } else { None }).collect();
        for w in ways(sel) {
            let nodes: Vec<NodeIdx> = ds.way(w).nodes.iter().map(|n| copies[n]).collect();
            let nw = cmd.add_way(ds, nodes);
            let tags = mapache_core::Tags::from(ds.tags(Prim::Way(w)));
            cmd.push(Edit::Tags { prim: Prim::Way(nw), tags });
            select.push(Prim::Way(nw));
        }
        Ok(Output { command: cmd, select: Some(select) })
    }
}

pub struct Rotate;

impl Tool for Rotate {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "rotate",
            icon: "rotate-cw",
            name: "Rotate",
            description: "Turn the selection around its center (clockwise degrees)",
            category: Category::Transform,
            shortcut: None,
            params: vec![ParamSpec { name: "angle", label: "Angle", kind: ParamKind::Number { default: 15.0, min: -180.0, max: 180.0, unit: "°" } }],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if has_nodes(ds, sel, 2) {
            Ok(())
        } else {
            Err("Select a way or several points".into())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let a = -param_f64(&self.info(), params, "angle").to_radians();
        let ns = collect_nodes(ds, sel);
        let l = Local::around(ds, &ns);
        let ps: Vec<EastNorth> = ns.iter().map(|&n| l.en(ds, n)).collect();
        let c = centroid(&ps);
        let mut cmd = Command::new(mapache_core::text::trn("Rotate {n} node", "Rotate {n} nodes", ns.len()));
        for (n, p) in ns.into_iter().zip(ps) {
            let [x, y] = mapache_core::plane::rotate(p.xy(), c.xy(), a);
            cmd.push(Edit::Coord { node: n, coord: l.ll(EastNorth::new(x, y)) });
        }
        Ok(Output::new(cmd))
    }
}

const OUTLINE_KEYS: &[&str] = &["building", "building:levels", "building:part", "roof:shape", "roof:levels", "height", "min_height", "area", "layer", "source", "note", "fixme"];

pub struct ExtractPoint;

impl Tool for ExtractPoint {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "extract_point",
            icon: "map-pin-plus",
            name: "Extract point",
            description: "Move a shop, amenity or other use from an area to a point at its center (the outline keeps building tags)",
            category: Category::Edit,
            shortcut: Some("E"),
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let ws = ways(sel);
        if ws.len() != 1 || sel.len() != 1 || !ds.way(ws[0]).is_closed() {
            return Err("Select one area".into());
        }
        if !ds.tag_pairs(sel[0]).any(|(k, _)| !OUTLINE_KEYS.contains(&k) && !k.starts_with("addr:")) {
            return Err("The area has nothing to extract (only outline tags)".into());
        }
        Ok(())
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let w: WayIdx = ways(sel)[0];
        let ring = ds.way(w).ring();
        let l = Local::around(ds, ring);
        let ps: Vec<EastNorth> = ring.iter().map(|&n| l.en(ds, n)).collect();
        let c = centroid(&ps);
        let pairs: Vec<(String, String)> = ds.tag_vec(sel[0]);
        let is_building = pairs.iter().any(|(k, _)| k == "building");
        let (stay, go): (Vec<_>, Vec<_>) = pairs.into_iter().partition(|(k, _)| OUTLINE_KEYS.contains(&k.as_str()) || (is_building && k.starts_with("addr:")));
        let mut cmd = Command::new("Extract point");
        let go_tags = ds.make_tags(go.iter());
        let n = new_node(ds, &mut cmd, l.ll(c), Some(go_tags));
        let stay_tags = ds.make_tags(stay.iter());
        cmd.push(Edit::Tags { prim: Prim::Way(w), tags: stay_tags });
        Ok(Output { command: cmd, select: Some(vec![Prim::Node(n)]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{n, w, B};

    fn apply(ds: &mut DataSet, out: Output) -> Vec<Prim> {
        ds.apply_all(out.command.edits);
        out.select.unwrap_or_default()
    }

    #[test]
    fn unglue_parallel_duplicate_rotate_extract() {
        let mut b = B::new();
        let (a, c, d) = (b.point(0.0, 0.0), b.point(0.0, 0.001), b.point(0.001, 0.0));
        let w1 = b.way(&[a, c], &[("highway", "residential")]);
        let w2 = b.way(&[a, d], &[("highway", "service")]);
        let q: Vec<_> = [(0.002, 0.0), (0.002, 0.0002), (0.0022, 0.0002), (0.0022, 0.0)].iter().map(|&(x, y)| b.point(x, y)).collect();
        let shop = b.way(&[q[0], q[1], q[2], q[3], q[0]], &[("building", "yes"), ("shop", "bakery"), ("name", "Pan"), ("addr:street", "Main")]);
        let mut ds = b.done();

        let out = Unglue.run(&mut ds, &[n(a)], &Value::Null).unwrap();
        let sel = apply(&mut ds, out);
        assert_eq!(sel.len(), 2);
        assert_ne!(ds.way(w1).nodes[0], ds.way(w2).nodes[0]);

        let out = Parallel.run(&mut ds, &[w(w1)], &serde_json::json!({"distance": 10.0})).unwrap();
        let sel = apply(&mut ds, out);
        let Prim::Way(pw) = sel[0] else { panic!() };
        let (p0, a0) = (ds.coord(ds.way(pw).nodes[0]), ds.coord(ds.way(w1).nodes[0]));
        let gap = mapache_core::geodesy::distance(p0, a0);
        assert!((gap - 10.0).abs() < 0.01 && p0.lat() > a0.lat(), "{gap}");
        assert_eq!(ds.tag(Prim::Way(pw), "highway"), Some("residential"));

        let out = Duplicate.run(&mut ds, &[w(w2)], &Value::Null).unwrap();
        let sel = apply(&mut ds, out);
        let Prim::Way(dw) = sel[0] else { panic!() };
        assert_eq!(ds.tag(Prim::Way(dw), "highway"), Some("service"));
        assert!(ds.way(dw).nodes.iter().all(|x| !ds.way(w2).nodes.contains(x)));

        let (s0, s1) = (ds.coord(ds.way(w1).nodes[0]), ds.coord(ds.way(w1).nodes[1]));
        let out = Rotate.run(&mut ds, &[w(w1)], &serde_json::json!({"angle": 180.0})).unwrap();
        apply(&mut ds, out);
        let r0 = ds.coord(ds.way(w1).nodes[0]);
        assert!((r0.lon() - s1.lon()).abs() < 1e-6 && (r0.lat() - s0.lat()).abs() < 1e-6);

        let out = ExtractPoint.run(&mut ds, &[w(shop)], &Value::Null).unwrap();
        let sel = apply(&mut ds, out);
        let p = sel[0];
        assert_eq!(ds.tag(p, "shop"), Some("bakery"));
        assert_eq!(ds.tag(p, "name"), Some("Pan"));
        assert_eq!(ds.tag(w(shop), "shop"), None);
        assert_eq!(ds.tag(w(shop), "addr:street"), Some("Main"));
        assert!(ExtractPoint.check(&ds, &[w(shop)]).is_err(), "nothing left to extract");
    }
}
