use mapache_core::{Command, DataSet, Edit, Member, NodeIdx, Prim, Tags, WayIdx};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use crate::{Category, Output, Tool, ToolInfo};

pub struct MergeInto;

impl Tool for MergeInto {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "merge_into",
            icon: "merge",
            name: "Merge into…",
            description: "Put the selected object's tags onto another one, which takes its place in its relations; the selected object goes (a point on the server becomes one of a new outline's corners, keeping its history)",
            category: Category::Edit,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        match sel {
            [p] => source_ok(ds, *p),
            _ => Err("Select one object to merge into another".into()),
        }
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        Err("Pick the object to merge into (edit.merge_into with \"target\")".into())
    }
}

pub fn source_ok(ds: &DataSet, p: Prim) -> Result<(), String> {
    if !ds.is_live(p) {
        return Err("That object isn't there".into());
    }
    match p {
        Prim::Node(n) if !ds.parent_ways(n).is_empty() => Err("A node of a way can't be merged into another object".into()),
        Prim::Relation(_) => Err("A relation can't be merged into another object".into()),
        _ => Ok(()),
    }
}

pub fn tag_collisions(ds: &DataSet, source: Prim, target: Prim) -> Vec<(String, String, String)> {
    ds.tag_pairs(source)
        .filter_map(|(k, v)| ds.tag(target, k).filter(|&t| t != v).map(|t| (k.to_string(), t.to_string(), v.to_string())))
        .collect()
}

fn vertex_to_take(ds: &DataSet, n: NodeIdx, target: Prim) -> Option<(WayIdx, NodeIdx)> {
    if ds.meta(Prim::Node(n)).is_new() {
        return None;
    }
    let rings: Vec<Vec<WayIdx>> = match target {
        Prim::Way(w) => vec![vec![w]],
        Prim::Relation(r) if mapache_core::multipolygon::is_multipolygon(ds, r) => {
            let (inner, outer): (Vec<&Member>, Vec<&Member>) = ds.relation(r).members.iter().partition(|m| ds.str(m.role) == "inner");
            [outer, inner].into_iter().map(|ms| ms.iter().filter_map(|m| m.prim.way()).collect()).collect()
        }
        _ => return None,
    };
    let at = ds.coord(n);
    let free = |w: WayIdx, v: NodeIdx| {
        let p = Prim::Node(v);
        v != n && ds.is_live(p) && ds.meta(p).is_new() && ds.tag_pairs(p).next().is_none() && ds.parent_ways(v) == [w] && ds.relations_of(p).is_empty()
    };
    rings.iter().find_map(|ways| {
        ways.iter()
            .filter(|&&w| ds.is_live(Prim::Way(w)))
            .flat_map(|&w| ds.way(w).nodes.iter().map(move |&v| (w, v)))
            .filter(|&(w, v)| free(w, v))
            .min_by(|a, b| mapache_core::geodesy::distance(at, ds.coord(a.1)).total_cmp(&mapache_core::geodesy::distance(at, ds.coord(b.1))))
    })
}

pub fn merge_into(ds: &mut DataSet, source: Prim, target: Prim) -> Result<Command, String> {
    source_ok(ds, source)?;
    if !ds.is_live(target) {
        return Err("The object to merge into isn't there".into());
    }
    if target == source {
        return Err("Pick another object to merge into".into());
    }
    if let (Prim::Way(w), Prim::Node(n)) = (source, target)
        && ds.way(w).nodes.contains(&n)
    {
        return Err("A way can't be merged into one of its own nodes".into());
    }
    let mut cmd = Command::new("Merge into");
    let tags: Vec<(String, Option<String>)> = ds.tag_pairs(source).map(|(k, v)| (k.to_string(), Some(v.to_string()))).collect();
    let tags = ds.tags_with(target, tags.iter());
    cmd.push(Edit::Tags { prim: target, tags });
    let mut lists: FxHashMap<mapache_core::RelIdx, Vec<Member>> = FxHashMap::default();
    for &r in ds.relations_of(source) {
        let members = &ds.relation(r).members;
        let has_target = Prim::Relation(r) == target || members.iter().any(|m| m.prim == target);
        let mut put = has_target;
        let list = members
            .iter()
            .filter_map(|m| match m.prim == source {
                false => Some(*m),
                true if put => None,
                true => {
                    put = true;
                    Some(Member { prim: target, role: m.role })
                }
            })
            .collect();
        lists.insert(r, list);
    }
    let taken = source.node().and_then(|n| Some((n, vertex_to_take(ds, n, target)?)));
    if let Some((n, (way, v))) = taken {
        let nodes = ds.way(way).nodes.iter().map(|&x| if x == v { n } else { x }).collect();
        cmd.push(Edit::WayNodes { way, nodes });
        cmd.push(Edit::Coord { node: n, coord: ds.coord(v) });
        cmd.push(Edit::Tags { prim: source, tags: Tags::default() });
        cmd.push(ds.delete_edit(Prim::Node(v)));
        for (rel, members) in lists {
            cmd.push(Edit::Members { rel, members });
        }
        return Ok(cmd);
    }
    let deleted = super::delete::Delete.run(ds, &[source], &Value::Null)?.command;
    for e in deleted.edits {
        match e {
            Edit::Members { rel, members: left } if lists.contains_key(&rel) => {
                let kept: FxHashSet<Prim> = left.iter().map(|m| m.prim).collect();
                let gone: FxHashSet<Prim> = ds.relation(rel).members.iter().map(|m| m.prim).filter(|p| !kept.contains(p) && *p != source).collect();
                let list = lists.remove(&rel).unwrap_or_default().into_iter().filter(|m| !gone.contains(&m.prim)).collect();
                cmd.push(Edit::Members { rel, members: list });
            }
            e => {
                cmd.push(e);
            }
        }
    }
    for (rel, members) in lists {
        cmd.push(Edit::Members { rel, members });
    }
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{n, w, B};

    fn tags(ds: &DataSet, p: Prim) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = ds.tag_pairs(p).map(|(k, v)| (k.to_string(), v.to_string())).collect();
        v.sort();
        v
    }

    #[test]
    fn a_point_goes_onto_its_outline() {
        let mut b = B::new();
        let shelter = b.node(0.00005, 0.00005, &[("amenity", "shelter"), ("name", "Collado")]);
        let c: Vec<_> = [(0.0, 0.0), (0.0, 0.0001), (0.0001, 0.0001), (0.0001, 0.0)].iter().map(|&(a, o)| b.point(a, o)).collect();
        let outline = b.way(&[c[0], c[1], c[2], c[3], c[0]], &[("building", "yes")]);
        let stop = b.node(0.001, 0.001, &[]);
        let route = b.rel(&[(n(stop), "stop"), (n(shelter), "platform")], &[("type", "route")]);
        let mut ds = b.done();
        assert!(tag_collisions(&ds, n(shelter), w(outline)).is_empty());
        let cmd = merge_into(&mut ds, n(shelter), w(outline)).unwrap();
        let undo = ds.apply_all(cmd.edits);
        assert_eq!(tags(&ds, w(outline)), [("amenity".into(), "shelter".into()), ("building".into(), "yes".into()), ("name".into(), "Collado".into())]);
        assert!(!ds.is_live(n(shelter)));
        let members: Vec<(Prim, &str)> = ds.relation(route).members.iter().map(|m| (m.prim, ds.str(m.role))).collect();
        assert_eq!(members, [(n(stop), "stop"), (w(outline), "platform")], "the outline in the shelter's place");
        ds.apply_all(undo);
        assert!(ds.is_live(n(shelter)) && tags(&ds, w(outline)) == [("building".into(), "yes".into())]);
    }

    fn new_outline(ds: &mut DataSet, corners: &[(f64, f64)], tags: &[(&str, &str)]) -> (WayIdx, Vec<NodeIdx>) {
        let mut cmd = Command::new("Draw");
        let nodes: Vec<NodeIdx> = corners.iter().map(|&(a, o)| cmd.add_node(ds, mapache_core::LatLon::from_degrees(a, o))).collect();
        let w = cmd.add_way(ds, nodes.iter().copied().chain([nodes[0]]).collect());
        let tags: Vec<(String, Option<String>)> = tags.iter().map(|(k, v)| (k.to_string(), Some(v.to_string()))).collect();
        let tags = ds.tags_with(Prim::Way(w), tags.iter());
        cmd.push(Edit::Tags { prim: Prim::Way(w), tags });
        ds.apply_all(cmd.edits);
        (w, nodes)
    }

    #[test]
    fn a_point_with_history_becomes_a_corner() {
        let mut b = B::new();
        let shelter = b.node(0.00009, 0.00001, &[("amenity", "shelter"), ("name", "Collado")]);
        let stop = b.node(0.001, 0.001, &[]);
        let route = b.rel(&[(n(stop), "stop"), (n(shelter), "platform")], &[("type", "route")]);
        let mut ds = b.done();
        let (outline, corners) = new_outline(&mut ds, &[(0.0001, 0.0), (0.0001, 0.0001), (0.0, 0.0001), (0.0, 0.0)], &[("building", "yes")]);
        let cmd = merge_into(&mut ds, n(shelter), w(outline)).unwrap();
        let undo = ds.apply_all(cmd.edits);
        assert!(ds.is_live(n(shelter)) && tags(&ds, n(shelter)).is_empty(), "kept, its tags on the outline");
        assert_eq!(tags(&ds, w(outline)), [("amenity".into(), "shelter".into()), ("building".into(), "yes".into()), ("name".into(), "Collado".into())]);
        assert_eq!(ds.way(outline).nodes, [shelter, corners[1], corners[2], corners[3], shelter], "in the first corner's place, still closed");
        assert_eq!(ds.coord(shelter), ds.coord(corners[0]), "moved to it");
        assert!(!ds.is_live(n(corners[0])));
        let members: Vec<Prim> = ds.relation(route).members.iter().map(|m| m.prim).collect();
        assert_eq!(members, [n(stop), w(outline)]);
        ds.apply_all(undo);
        assert!(ds.is_live(n(corners[0])) && ds.way(outline).nodes[0] == corners[0] && tags(&ds, n(shelter)).len() == 2);
        let mut cmd = Command::new("Draw");
        let new_point = cmd.add_node(&mut ds, mapache_core::LatLon::from_degrees(0.00005, 0.00005));
        ds.apply_all(cmd.edits);
        let cmd = merge_into(&mut ds, n(new_point), w(outline)).unwrap();
        ds.apply_all(cmd.edits);
        assert!(!ds.is_live(n(new_point)) && ds.way(outline).nodes[0] == corners[0]);
    }

    #[test]
    fn a_point_with_history_onto_a_multipolygon() {
        let mut b = B::new();
        let shelter = b.node(0.00041, 0.00041, &[("amenity", "shelter")]);
        let mut ds = b.done();
        let mut cmd = Command::new("Draw");
        let mut at = |a: f64, o: f64| cmd.add_node(&mut ds, mapache_core::LatLon::from_degrees(a, o));
        let (s1, s2, c1, c2) = (at(0.0, 0.0), at(0.0005, 0.0005), at(0.0, 0.0005), at(0.0005, 0.0));
        let (h1, h2, h3) = (at(0.0004, 0.0004), at(0.0004, 0.0003), at(0.0003, 0.0004));
        let east = cmd.add_way(&mut ds, vec![s1, c1, s2]);
        let west = cmd.add_way(&mut ds, vec![s2, c2, s1]);
        let hole = cmd.add_way(&mut ds, vec![h1, h2, h3, h1]);
        let role = |ds: &mut DataSet, r: &str| ds.intern(r);
        let (outer, inner) = (role(&mut ds, "outer"), role(&mut ds, "inner"));
        let mp_tags = ds.make_tags([("type".to_string(), "multipolygon".to_string()), ("building".to_string(), "yes".to_string())].iter());
        let mp = cmd.add_relation_tagged(&mut ds, mp_tags, vec![Member { prim: w(east), role: outer }, Member { prim: w(west), role: outer }, Member { prim: w(hole), role: inner }]);
        ds.apply_all(cmd.edits);
        let cmd = merge_into(&mut ds, n(shelter), Prim::Relation(mp)).unwrap();
        ds.apply_all(cmd.edits);
        let took = [c1, c2].into_iter().find(|&c| !ds.is_live(n(c))).expect("an outline corner taken");
        assert!(ds.is_live(n(s1)) && ds.is_live(n(s2)) && ds.is_live(n(h1)), "shared ends and the hole left");
        assert_eq!(ds.coord(shelter), mapache_core::LatLon::from_degrees(if took == c1 { 0.0 } else { 0.0005 }, if took == c1 { 0.0005 } else { 0.0 }));
        assert!(ds.parent_ways(shelter).len() == 1 && tags(&ds, Prim::Relation(mp)).contains(&("amenity".into(), "shelter".into())));
    }

    #[test]
    fn collisions_and_what_cant_be_merged() {
        let mut b = B::new();
        let a = b.node(0.0, 0.0, &[("name", "A"), ("amenity", "bench")]);
        let p = b.point(0.0, 0.001);
        let q = b.point(0.0, 0.002);
        let road = b.way(&[p, q], &[("name", "B")]);
        let r = b.rel(&[(n(a), ""), (w(road), "")], &[("type", "site")]);
        let mut ds = b.done();
        assert_eq!(tag_collisions(&ds, n(a), w(road)), [("name".to_string(), "B".to_string(), "A".to_string())]);
        assert!(source_ok(&ds, n(p)).is_err(), "a way's node");
        assert!(source_ok(&ds, Prim::Relation(r)).is_err());
        assert!(merge_into(&mut ds, n(a), n(a)).is_err());
        assert!(merge_into(&mut ds, w(road), n(p)).is_err(), "into its own node");
        let cmd = merge_into(&mut ds, n(a), w(road)).unwrap();
        ds.apply_all(cmd.edits);
        assert_eq!(ds.relation(r).members.iter().map(|m| m.prim).collect::<Vec<_>>(), [w(road)]);
        assert_eq!(ds.tag(w(road), "name"), Some("A"), "the source's value wins");
    }

    #[test]
    fn a_way_goes_with_its_nodes_nothing_else_uses() {
        let mut b = B::new();
        let c: Vec<_> = (0..3).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let old = b.way(&[c[0], c[1]], &[("highway", "path")]);
        let new = b.way(&[c[1], c[2]], &[]);
        let mut ds = b.done();
        let cmd = merge_into(&mut ds, w(old), w(new)).unwrap();
        ds.apply_all(cmd.edits);
        assert!(!ds.is_live(w(old)) && !ds.is_live(n(c[0])) && ds.is_live(n(c[1])));
        assert_eq!(ds.tag(w(new), "highway"), Some("path"));
    }
}
