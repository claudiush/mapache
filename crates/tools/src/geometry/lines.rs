use mapache_core::{Command, DataSet, EastNorth, Edit, NodeIdx, Prim};
use serde_json::Value;

use crate::util::{new_node, ways, Local};
use crate::{param_f64, Category, Output, ParamKind, ParamSpec, Tool, ToolInfo};

pub struct Reverse;

fn opposite(word: &str) -> Option<&'static str> {
    Some(match word {
        "left" => "right",
        "right" => "left",
        "forward" => "backward",
        "backward" => "forward",
        _ => return None,
    })
}

pub(crate) fn reverse_key(k: &str) -> String {
    k.split(':').map(|part| opposite(part).unwrap_or(part)).collect::<Vec<_>>().join(":")
}

pub(crate) fn oneway_key(k: &str) -> bool {
    k == "oneway" || k.starts_with("oneway:") || k.ends_with(":oneway")
}

pub(crate) fn reverse_value(k: &str, v: &str) -> String {
    if k.starts_with("turn") {
        return v.to_string();
    }
    if oneway_key(k) && v == "-1" {
        return "yes".into();
    }
    if k == "incline" || k.ends_with(":incline") {
        return match v {
            "up" => "down".into(),
            "down" => "up".into(),
            _ => match v.strip_prefix('-') {
                Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => rest.to_string(),
                None if v.starts_with(|c: char| c.is_ascii_digit()) => format!("-{v}"),
                _ => v.to_string(),
            },
        };
    }
    opposite(v).map_or_else(|| v.to_string(), str::to_string)
}

impl Tool for Reverse {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "reverse_way",
            icon: "arrow-left-right",
            name: "Reverse way",
            description: "Reverse the direction of ways and fix left/right and forward/backward tags",
            category: Category::Geometry,
            shortcut: Some("R"),
            params: vec![],
        }
    }
    fn check(&self, _: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if ways(sel).is_empty() {
            Err("Select at least one way".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let ws = ways(sel);
        let mut cmd = Command::new(mapache_core::text::trn("Reverse {n} way", "Reverse {n} ways", ws.len()));
        for &w in &ws {
            let mut nodes = ds.way(w).nodes.clone();
            nodes.reverse();
            cmd.push(Edit::WayNodes { way: w, nodes });
            let pairs: Vec<(String, String)> = ds
                .tag_pairs(Prim::Way(w))
                .map(|(k, v)| (reverse_key(k), reverse_value(k, v)))
                .collect();
            let tags = ds.make_tags(pairs.iter());
            cmd.push(Edit::Tags { prim: Prim::Way(w), tags });
        }
        let mut rels: Vec<_> = ws.iter().flat_map(|&w| ds.relations_of(Prim::Way(w)).to_vec()).collect();
        rels.sort_unstable();
        rels.dedup();
        for r in rels {
            let mut members = ds.relation(r).members.clone();
            let mut changed = false;
            for m in members.iter_mut() {
                let Prim::Way(w) = m.prim else { continue };
                if let (true, Some(role)) = (ws.contains(&w), opposite(ds.str(m.role))) {
                    m.role = ds.intern(role);
                    changed = true;
                }
            }
            if changed {
                cmd.push(Edit::Members { rel: r, members });
            }
        }
        Ok(Output::new(cmd))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;

    fn apply(ds: &mut DataSet, tool: &dyn Tool, sel: &[Prim]) {
        let out = tool.run(ds, sel, &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
    }

    #[test]
    fn reverse_swaps_tags() {
        let mut b = B::new();
        let (a, c) = (b.point(0.0, 0.0), b.point(0.0, 0.001));
        let tags = [
            ("sidewalk:left", "yes"),
            ("turn:lanes:forward", "left|through"),
            ("cycleway:right:oneway", "no"),
            ("parking", "left"),
            ("incline", "8%"),
            ("name", "Bright Street"),
            ("note", "turn left at the end"),
            ("brightness", "forwarded"),
        ];
        let w1 = b.way(&[a, c], &tags);
        let w2 = b.way(&[a, c], &[("highway", "residential"), ("oneway", "-1"), ("oneway:bicycle", "-1"), ("cycleway:left:oneway", "-1")]);
        let w3 = b.way(&[a, c], &[("highway", "residential"), ("oneway", "yes")]);
        let route = b.rel(&[(w(w1), "forward")], &[("type", "route")]);
        let mut ds = b.done();
        apply(&mut ds, &Reverse, &[w(w1)]);
        assert_eq!(ds.way(w1).nodes, vec![c, a]);
        assert_eq!(ds.tag(w(w1), "sidewalk:right"), Some("yes"));
        assert_eq!(ds.tag(w(w1), "turn:lanes:backward"), Some("left|through"));
        assert_eq!(ds.tag(w(w1), "cycleway:left:oneway"), Some("no"));
        assert_eq!(ds.tag(w(w1), "parking"), Some("right"));
        assert_eq!(ds.tag(w(w1), "incline"), Some("-8%"));
        assert_eq!(ds.tag(w(w1), "name"), Some("Bright Street"));
        assert_eq!(ds.tag(w(w1), "note"), Some("turn left at the end"));
        assert_eq!(ds.tag(w(w1), "brightness"), Some("forwarded"));
        assert_eq!(ds.str(ds.relation(route).members[0].role), "backward");
        apply(&mut ds, &Reverse, &[w(w2), w(w3)]);
        assert_eq!(ds.tag(w(w2), "oneway"), Some("yes"));
        assert_eq!(ds.tag(w(w2), "oneway:bicycle"), Some("yes"));
        assert_eq!(ds.tag(w(w2), "cycleway:right:oneway"), Some("yes"));
        assert_eq!(ds.tag(w(w3), "oneway"), Some("yes"));
    }
    #[test]
    fn parallel_is_its_distance_away_on_the_ground() {
        let mut b = B::new();
        let (a, c) = (b.point(0.0, 0.0), b.point(0.0, 0.001));
        let w1 = b.way(&[a, c], &[("highway", "residential")]);
        let mut ds = b.done();
        let out = Parallel.run(&mut ds, &[w(w1)], &serde_json::json!({"distance": 10.0})).unwrap();
        ds.apply_all(out.command.edits);
        let Prim::Way(pw) = out.select.unwrap()[0] else { panic!() };
        let (p0, a0) = (ds.coord(ds.way(pw).nodes[0]), ds.coord(a));
        let gap = mapache_core::geodesy::distance(p0, a0);
        assert!((gap - 10.0).abs() < 0.01 && p0.lat() > a0.lat(), "{gap}");
        assert_eq!(ds.tag(Prim::Way(pw), "highway"), Some("residential"));
    }
}
