use mapache_core::{Command, DataSet, EastNorth, Edit, NodeIdx, Prim, WayIdx};
use rustc_hash::FxHashMap;
use serde_json::Value;

use crate::util::{centroid, collect_nodes, new_node, ways, Local};
use crate::{param_f64, Category, Output, ParamKind, ParamSpec, Tool, ToolInfo};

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
    use crate::testutil::{w, B};

    #[test]
    fn duplicate_copies_a_way_with_new_nodes() {
        let mut b = B::new();
        let (a, d) = (b.point(0.0, 0.0), b.point(0.001, 0.0));
        let w2 = b.way(&[a, d], &[("highway", "service")]);
        let mut ds = b.done();
        let out = Duplicate.run(&mut ds, &[w(w2)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let Prim::Way(dw) = out.select.unwrap()[0] else { panic!() };
        assert_eq!(ds.tag(Prim::Way(dw), "highway"), Some("service"));
        assert!(ds.way(dw).nodes.iter().all(|x| !ds.way(w2).nodes.contains(x)));
    }

    #[test]
    fn extract_point_leaves_the_building_and_address() {
        let mut b = B::new();
        let q: Vec<_> = [(0.002, 0.0), (0.002, 0.0002), (0.0022, 0.0002), (0.0022, 0.0)].iter().map(|&(x, y)| b.point(x, y)).collect();
        let shop = b.way(&[q[0], q[1], q[2], q[3], q[0]], &[("building", "yes"), ("shop", "bakery"), ("name", "Pan"), ("addr:street", "Main")]);
        let mut ds = b.done();
        let out = ExtractPoint.run(&mut ds, &[w(shop)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let p = out.select.unwrap()[0];
        assert_eq!(ds.tag(p, "shop"), Some("bakery"));
        assert_eq!(ds.tag(p, "name"), Some("Pan"));
        assert_eq!(ds.tag(w(shop), "shop"), None);
        assert_eq!(ds.tag(w(shop), "addr:street"), Some("Main"));
        assert!(ExtractPoint.check(&ds, &[w(shop)]).is_err(), "nothing left to extract");
    }
}
