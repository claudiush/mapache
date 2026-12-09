use mapache_core::{Command, DataSet, Edit, LatLon, Member, NodeIdx, OsmId, Prim, WayIdx};
use mapache_tools::{Category, Output, Tool, ToolInfo};
use serde_json::Value;

use crate::place::{from_map, new_objects, new_ring, to_map};
use crate::{Design, Ring, Shape};

const STILL_M: f64 = 0.005;

pub fn ring_ways(ds: &DataSet, p: Prim) -> Result<Vec<WayIdx>, String> {
    if !ds.is_live(p) {
        return Err("it was deleted".into());
    }
    match p {
        Prim::Way(w) if ds.way(w).is_ring() => Ok(vec![w]),
        Prim::Relation(r) if ds.tag(p, "type") == Some("multipolygon") => {
            let (mut outer, mut inner) = (Vec::new(), Vec::new());
            for m in &ds.relation(r).members {
                let Prim::Way(w) = m.prim else { continue };
                if !ds.is_live(m.prim) {
                    continue;
                }
                if !ds.way(w).is_closed() {
                    return Err("its rings must each be one closed way".into());
                }
                if ds.str(m.role) == "inner" { inner.push(w) } else { outer.push(w) }
            }
            if outer.len() != 1 {
                return Err("only a multipolygon with one outline opens".into());
            }
            Ok(outer.into_iter().chain(inner).collect())
        }
        _ => Err("not a closed way nor a multipolygon".into()),
    }
}

pub fn areas_of(ds: &DataSet, sel: &[Prim]) -> Vec<Prim> {
    let mut seen = rustc_hash::FxHashSet::default();
    let mut opens = Opens::default();
    sel.iter().filter_map(|&p| area_of(ds, p, &mut opens)).filter(|&a| seen.insert(a)).collect()
}

type Opens = rustc_hash::FxHashMap<Prim, bool>;

fn area_of(ds: &DataSet, p: Prim, opens: &mut Opens) -> Option<Prim> {
    let mut opens_rel = |r: Prim| *opens.entry(r).or_insert_with(|| ring_ways(ds, r).is_ok());
    match p {
        Prim::Way(_) => ds.relations_of(p).iter().map(|&r| Prim::Relation(r)).find(|&r| opens_rel(r)).or_else(|| ring_ways(ds, p).is_ok().then_some(p)),
        Prim::Relation(_) => opens_rel(p).then_some(p),
        Prim::Node(_) => None,
    }
}

pub fn openable(ds: &DataSet, sel: &[Prim]) -> bool {
    let mut opens = Opens::default();
    sel.iter().any(|&p| area_of(ds, p, &mut opens).is_some())
}

fn ring_nodes(ds: &DataSet, w: WayIdx) -> Vec<NodeIdx> {
    ds.way(w).ring().to_vec()
}

pub fn open(ds: &DataSet, sel: &[Prim]) -> Result<(Design, LatLon, f64), String> {
    open_in(ds, sel, None)
}

pub fn open_in(ds: &DataSet, sel: &[Prim], axes: Option<(LatLon, f64)>) -> Result<(Design, LatLon, f64), String> {
    let sel = areas_of(ds, sel);
    if sel.is_empty() {
        return Err("Select closed ways or multipolygons".into());
    }
    let mut areas = Vec::new();
    for &p in &sel {
        let ways = ring_ways(ds, p).map_err(|e| format!("{}: {e}", ds.osm_id(p)))?;
        areas.push((p, ways));
    }
    let outline = ring_nodes(ds, areas[0].1[0]);
    let metres = |a: NodeIdx, b: NodeIdx| {
        let d = from_map(ds.coord(a), 0.0, ds.coord(b));
        d[0].hypot(d[1])
    };
    let (mut a, mut b) = (outline[0], outline[1 % outline.len()]);
    for i in 0..outline.len() {
        let (p, q) = (outline[i], outline[(i + 1) % outline.len()]);
        if metres(p, q) > metres(a, b) + 0.01 {
            (a, b) = (p, q);
        }
    }
    let (at, rotation) = axes.unwrap_or_else(|| {
        let at = ds.coord(a);
        let d = from_map(at, 0.0, ds.coord(b));
        (at, -d[1].atan2(d[0]).to_degrees())
    });
    let shapes = areas
        .into_iter()
        .map(|(p, ways)| Shape {
            source: Some(ds.osm_id(p).to_string()),
            rings: ways
                .into_iter()
                .map(|w| {
                    let nodes = ring_nodes(ds, w);
                    Ring {
                        pts: nodes.iter().map(|&n| from_map(at, rotation, ds.coord(n))).collect(),
                        ids: nodes.iter().map(|&n| Some(ds.osm_id(Prim::Node(n)).to_string())).collect(),
                        way: Some(ds.osm_id(Prim::Way(w)).to_string()),
                    }
                })
                .collect(),
        })
        .collect();
    Ok((Design { shapes }, at, rotation))
}

fn find(ds: &DataSet, id: &str) -> Result<Prim, String> {
    let osm: OsmId = id.parse().map_err(|_| format!("not an id: {id}"))?;
    ds.find(osm).filter(|&p| ds.is_live(p)).ok_or_else(|| format!("{id} is gone from the map: open it again"))
}

fn unused(ds: &DataSet, n: NodeIdx, w: WayIdx) -> bool {
    ds.node_free(n, |x| x == w)
}

fn write_ring(ds: &mut DataSet, cmd: &mut Command, w: WayIdx, ring: &Ring, at: LatLon, rotation: f64) -> Result<(), String> {
    let old = ring_nodes(ds, w);
    let mut nodes = Vec::with_capacity(ring.pts.len() + 1);
    for (i, &p) in ring.pts.iter().enumerate() {
        let n = match ring.id(i) {
            Some(id) => {
                let Prim::Node(n) = find(ds, id)? else { return Err(format!("not a node: {id}")) };
                let was = from_map(at, rotation, ds.coord(n));
                if (was[0] - p[0]).hypot(was[1] - p[1]) > STILL_M {
                    cmd.push(Edit::Coord { node: n, coord: to_map(at, rotation, p) });
                }
                n
            }
            None => {
                cmd.add_node(ds, to_map(at, rotation, p))
            }
        };
        nodes.push(n);
    }
    nodes.push(nodes[0]);
    if nodes != ds.way(w).nodes {
        cmd.push(Edit::WayNodes { way: w, nodes: nodes.clone() });
    }
    for n in old {
        if !nodes.contains(&n) && unused(ds, n, w) {
            cmd.push(ds.delete_edit(Prim::Node(n)));
        }
    }
    Ok(())
}

pub struct ApplyShape;

impl Tool for ApplyShape {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "shape_apply",
            icon: "drafting-compass",
            name: "Put precise shapes back",
            description: "Write a design opened from the map (shapes.edit) back to its objects (params: design, as opened: each shape's source, each ring's way and each point's node; at and rotation as opened). Nodes are moved, added and taken out, tags kept; a shape without a source is placed as new, a ring without a way becomes a hole of its multipolygon",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, _: &DataSet, _: &[Prim]) -> Result<(), String> {
        Ok(())
    }

    fn run(&self, ds: &mut DataSet, _sel: &[Prim], params: &Value) -> Result<Output, String> {
        let design: Design = serde_json::from_value(params.get("design").cloned().ok_or("missing \"design\"")?).map_err(|e| format!("\"design\": {e}"))?;
        if let Some(p) = design.problem() {
            return Err(p);
        }
        let at = mapache_tools::latlon_param(params, "at")?.ok_or("missing \"at\": [lat, lon]")?;
        let rotation = params.get("rotation").and_then(Value::as_f64).filter(|r| r.is_finite()).ok_or("missing \"rotation\"")?;
        let mut cmd = Command::new("Precise shapes");
        let mut done = Vec::new();
        let (outer, inner) = (ds.intern("outer"), ds.intern("inner"));
        for shape in &design.shapes {
            let Some(source) = &shape.source else {
                done.push(new_objects(ds, &mut cmd, shape, at, rotation));
                continue;
            };
            let p = find(ds, source)?;
            let had = ring_ways(ds, p).map_err(|e| format!("{source}: {e}"))?;
            let mut rings = Vec::new();
            for ring in &shape.rings {
                let w = match &ring.way {
                    Some(id) => match find(ds, id)? {
                        Prim::Way(w) => w,
                        _ => return Err(format!("not a way: {id}")),
                    },
                    None if matches!(p, Prim::Way(_)) => return Err(format!("{source}: a hole can't be added to an area drawn as one way: make it a multipolygon first (Create multipolygon)")),
                    None => new_ring(ds, &mut cmd, &ring.pts, at, rotation),
                };
                if ring.way.is_some() {
                    write_ring(ds, &mut cmd, w, ring, at, rotation)?;
                }
                rings.push(w);
            }
            if let Prim::Relation(r) = p {
                let mut members: Vec<Member> = ds.relation(r).members.iter().filter(|m| !matches!(m.prim, Prim::Way(w) if had.contains(&w))).copied().collect();
                members.splice(0..0, rings.iter().enumerate().map(|(k, &w)| Member { prim: Prim::Way(w), role: if k == 0 { outer } else { inner } }));
                if members != ds.relation(r).members {
                    cmd.push(Edit::Members { rel: r, members });
                }
                for &w in had.iter().filter(|w| !rings.contains(w)) {
                    if ds.tags(Prim::Way(w)).is_empty() && ds.relations_of(Prim::Way(w)).iter().all(|&x| x == r) {
                        let nodes = ring_nodes(ds, w);
                        cmd.push(ds.delete_edit(Prim::Way(w)));
                        for n in nodes {
                            if unused(ds, n, w) {
                                cmd.push(ds.delete_edit(Prim::Node(n)));
                            }
                        }
                    }
                }
            }
            done.push(p);
        }
        Ok(Output { command: cmd, select: Some(done) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapache_core::{History, Meta};
    use serde_json::json;

    fn data() -> (DataSet, Prim, Prim, NodeIdx) {
        let mut ds = DataSet::new();
        let at = LatLon::from_degrees(19.4443, -99.1668);
        let mut id = 0;
        let mut node = |ds: &mut DataSet, p: [f64; 2]| {
            id += 1;
            ds.load_node(Meta { id, version: 1, ..Default::default() }, Default::default(), to_map(at, -30.0, p))
        };
        let b: Vec<NodeIdx> = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]].iter().map(|&p| node(&mut ds, p)).collect();
        let shed: Vec<NodeIdx> = [[25.0, 0.0], [25.0, 4.0]].iter().map(|&p| node(&mut ds, p)).collect();
        let outer: Vec<NodeIdx> = [[0.0, 30.0], [30.0, 30.0], [30.0, 50.0], [0.0, 50.0]].iter().map(|&p| node(&mut ds, p)).collect();
        let hole: Vec<NodeIdx> = [[10.0, 35.0], [10.0, 45.0], [20.0, 45.0], [20.0, 35.0]].iter().map(|&p| node(&mut ds, p)).collect();
        let t = ds.make_tags([("building", "yes")]);
        let w = ds.load_way(Meta { id: 100, version: 1, ..Default::default() }, t.clone(), vec![b[0], b[1], b[2], b[3], b[0]]);
        ds.load_way(Meta { id: 101, version: 1, ..Default::default() }, t, vec![b[1], shed[0], shed[1], b[1]]);
        let wo = ds.load_way(Meta { id: 102, version: 1, ..Default::default() }, Default::default(), outer.iter().chain(&outer[..1]).copied().collect());
        let wi = ds.load_way(Meta { id: 103, version: 1, ..Default::default() }, Default::default(), hole.iter().chain(&hole[..1]).copied().collect());
        let (o, i) = (ds.intern("outer"), ds.intern("inner"));
        let t = ds.make_tags([("type", "multipolygon"), ("building", "yes")]);
        let r = ds.load_relation(Meta { id: 200, version: 1, ..Default::default() }, t, vec![Member { prim: Prim::Way(wo), role: o }, Member { prim: Prim::Way(wi), role: i }]);
        ds.finish_load();
        (ds, Prim::Way(w), Prim::Relation(r), b[1])
    }

    #[test]
    fn an_area_opens_in_its_own_axes() {
        let (ds, w, _, _) = data();
        let (d, _, rotation) = open(&ds, &[w]).unwrap();
        assert!((rotation - (-30.0)).abs() < 0.01, "{rotation}");
        let r = &d.shapes[0].rings[0];
        let near = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.02;
        assert!(near(r.pts[0], [0.0, 0.0]) && near(r.pts[1], [20.0, 0.0]) && near(r.pts[2], [20.0, 10.0]), "{:?}", r.pts);
        assert_eq!(r.ids.len(), 4);
        assert_eq!(d.shapes[0].source.as_deref(), Some("w100"));
    }

    #[test]
    fn put_back_keeps_shared_nodes_tags_and_what_wasnt_moved() {
        let (mut ds, w, _, shared) = data();
        let (mut d, at, rotation) = open(&ds, &[w]).unwrap();
        let r = &mut d.shapes[0].rings[0];
        r.pts[2][1] += 2.0;
        r.pts[3][1] += 2.0;
        r.insert(4, [0.0, 6.0]);
        let was = ds.coord(shared);
        let out = ApplyShape.run(&mut ds, &[], &json!({ "design": d, "at": [at.lat(), at.lon()], "rotation": rotation })).unwrap();
        History::default().commit(&mut ds, out.command);
        let Prim::Way(wi) = w else { unreachable!() };
        assert_eq!(ds.way(wi).nodes.len(), 6, "a node added");
        assert_eq!(ds.coord(shared), was, "the shared corner, not moved, untouched");
        assert!(ds.way(wi).nodes.contains(&shared));
        assert_eq!(ds.tag(w, "building"), Some("yes"));
        let back = open(&ds, &[w]).unwrap().0;
        let p = &back.shapes[0].rings[0].pts;
        assert!(p.iter().any(|q| (q[1] - 12.0).abs() < 0.02), "{p:?}");
    }

    #[test]
    fn a_point_taken_out_goes_unless_something_holds_it() {
        let (mut ds, w, _, shared) = data();
        let (mut d, at, rotation) = open(&ds, &[w]).unwrap();
        let r = &mut d.shapes[0].rings[0];
        r.insert(4, [0.0, 5.0]);
        r.remove(3);
        r.remove(1);
        let free = ds.find_node(4).unwrap();
        let out = ApplyShape.run(&mut ds, &[], &json!({ "design": d, "at": [at.lat(), at.lon()], "rotation": rotation })).unwrap();
        History::default().commit(&mut ds, out.command);
        assert!(ds.is_live(Prim::Node(shared)), "the shed still holds it");
        assert!(!ds.is_live(Prim::Node(free)), "nothing holds it");
    }

    #[test]
    fn a_multipolygon_and_its_holes() {
        let (mut ds, _, r, _) = data();
        let (mut d, at, rotation) = open(&ds, &[r]).unwrap();
        assert_eq!(d.shapes[0].rings.len(), 2);
        d.shapes[0].rings.push(Ring::new(vec![[2.0, 2.0], [2.0, 4.0], [4.0, 4.0]]));
        d.shapes[0].rings.remove(1);
        let hole = ds.find_way(103).unwrap();
        let out = ApplyShape.run(&mut ds, &[], &json!({ "design": d, "at": [at.lat(), at.lon()], "rotation": rotation })).unwrap();
        History::default().commit(&mut ds, out.command);
        let Prim::Relation(ri) = r else { unreachable!() };
        let roles: Vec<&str> = ds.relation(ri).members.iter().map(|m| ds.str(m.role)).collect();
        assert_eq!(roles, ["outer", "inner"]);
        assert!(!ds.is_live(Prim::Way(hole)), "the old hole's way went");
        assert_eq!(ds.tag(r, "building"), Some("yes"));
    }

    #[test]
    fn a_selection_opens_its_areas() {
        let (ds, w, r, shared) = data();
        let wo = Prim::Way(ds.find_way(102).unwrap());
        assert_eq!(areas_of(&ds, &[Prim::Node(shared), w, wo, r]), [w, r]);
        assert!(openable(&ds, &[Prim::Node(shared), w]));
        assert!(!openable(&ds, &[Prim::Node(shared)]));
        let (d, ..) = open(&ds, &[Prim::Node(shared), wo]).unwrap();
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(d.shapes[0].source.as_deref(), Some("r200"));
        assert_eq!(d.shapes[0].rings.len(), 2, "with its hole");
    }

    #[test]
    fn opened_again_in_the_same_axes() {
        let (mut ds, w, _, _) = data();
        let (mut d, at, rotation) = open(&ds, &[w]).unwrap();
        let r = &mut d.shapes[0].rings[0];
        r.pts[1][0] = 6.0;
        r.pts[2][0] = 6.0;
        let out = ApplyShape.run(&mut ds, &[], &json!({ "design": d, "at": [at.lat(), at.lon()], "rotation": rotation })).unwrap();
        History::default().commit(&mut ds, out.command);
        let (again, a2, r2) = open_in(&ds, &[w], Some((at, rotation))).unwrap();
        assert_eq!((a2, r2), (at, rotation));
        let p = &again.shapes[0].rings[0].pts;
        assert!((p[1][0] - 6.0).abs() < 0.02 && p[1][1].abs() < 0.02, "as it was drawn: {p:?}");
        let (_, _, own) = open(&ds, &[w]).unwrap();
        assert!((own - rotation).abs() > 1.0);
    }

    #[test]
    fn a_hole_in_a_one_way_area_is_refused() {
        let (mut ds, w, _, _) = data();
        let (mut d, at, rotation) = open(&ds, &[w]).unwrap();
        d.shapes[0].rings.push(Ring::new(vec![[2.0, 2.0], [2.0, 4.0], [4.0, 4.0]]));
        let Err(e) = ApplyShape.run(&mut ds, &[], &json!({ "design": d, "at": [at.lat(), at.lon()], "rotation": rotation })) else { panic!("refused") };
        assert!(e.contains("multipolygon"), "{e}");
    }
}
