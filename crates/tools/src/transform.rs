use mapache_core::{DataSet, EastNorth, Prim};
use serde_json::Value;

use crate::util::{centroid, collect_nodes, has_nodes, moved, Local};
use crate::{param_f64, Category, Output, ParamKind, ParamSpec, Tool, ToolInfo};

fn two_nodes(ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
    if has_nodes(ds, sel, 2) {
        Ok(())
    } else {
        Err("Select a way or several points".into())
    }
}

pub struct Move;

impl Tool for Move {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "move",
            icon: "move",
            name: "Move",
            description: "Move the selection by a distance in meters",
            category: Category::Transform,
            shortcut: None,
            params: vec![
                ParamSpec { name: "east", label: "East", kind: ParamKind::Number { default: 0.0, min: -10_000.0, max: 10_000.0, unit: "m" } },
                ParamSpec { name: "north", label: "North", kind: ParamKind::Number { default: 0.0, min: -10_000.0, max: 10_000.0, unit: "m" } },
            ],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if !has_nodes(ds, sel, 1) {
            Err("Select nodes or ways".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        let info = self.info();
        let (e, nth) = (param_f64(&info, params, "east"), param_f64(&info, params, "north"));
        let nodes = collect_nodes(ds, sel);
        let l = Local::around(ds, &nodes);
        let name = mapache_core::text::trn("Move {n} node", "Move {n} nodes", nodes.len());
        Ok(Output::new(moved(ds, &l, name, &nodes, |p| EastNorth::new(p.x + e, p.y + nth))))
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
        two_nodes(ds, sel)
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let a = -param_f64(&self.info(), params, "angle").to_radians();
        let ns = collect_nodes(ds, sel);
        let l = Local::around(ds, &ns);
        let c = centroid(&ns.iter().map(|&n| l.en(ds, n)).collect::<Vec<_>>());
        let name = mapache_core::text::trn("Rotate {n} node", "Rotate {n} nodes", ns.len());
        Ok(Output::new(moved(ds, &l, name, &ns, |p| {
            let [x, y] = mapache_core::plane::rotate(p.xy(), c.xy(), a);
            EastNorth::new(x, y)
        })))
    }
}

pub struct Scale;

impl Tool for Scale {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "scale",
            icon: "scaling",
            name: "Scale",
            description: "Make the selection larger or smaller around its center (100% keeps its size)",
            category: Category::Transform,
            shortcut: None,
            params: vec![ParamSpec { name: "percent", label: "Size", kind: ParamKind::Number { default: 110.0, min: 1.0, max: 1000.0, unit: "%" } }],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        two_nodes(ds, sel)
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let k = param_f64(&self.info(), params, "percent") / 100.0;
        if k <= 0.0 {
            return Err("The size must be above 0%".into());
        }
        let ns = collect_nodes(ds, sel);
        let l = Local::around(ds, &ns);
        let c = centroid(&ns.iter().map(|&n| l.en(ds, n)).collect::<Vec<_>>());
        let name = mapache_core::text::trn("Scale {n} node", "Scale {n} nodes", ns.len());
        Ok(Output::new(moved(ds, &l, name, &ns, |p| EastNorth::new(c.x + (p.x - c.x) * k, c.y + (p.y - c.y) * k))))
    }
}

pub struct Mirror;

impl Tool for Mirror {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "mirror",
            icon: "flip-vertical-2",
            name: "Mirror horizontally",
            description: "Flip the selection around its center, east to west (or north to south)",
            category: Category::Transform,
            shortcut: None,
            params: vec![ParamSpec { name: "north_south", label: "North to south", kind: ParamKind::Bool { default: false } }],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        two_nodes(ds, sel)
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let ns_flip = params.get("north_south").and_then(Value::as_bool).unwrap_or(false);
        let ns = collect_nodes(ds, sel);
        let l = Local::around(ds, &ns);
        let c = centroid(&ns.iter().map(|&n| l.en(ds, n)).collect::<Vec<_>>());
        let name = mapache_core::text::trn("Mirror {n} node", "Mirror {n} nodes", ns.len());
        Ok(Output::new(moved(ds, &l, name, &ns, |p| if ns_flip { EastNorth::new(p.x, 2.0 * c.y - p.y) } else { EastNorth::new(2.0 * c.x - p.x, p.y) })))
    }
}

pub struct MirrorVertical;

impl Tool for MirrorVertical {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "mirror_vertical",
            icon: "flip-horizontal-2",
            name: "Mirror vertically",
            description: "Flip the selection around its center, north to south",
            category: Category::Transform,
            shortcut: None,
            params: Vec::new(),
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Mirror.check(ds, sel)
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _params: &Value) -> Result<Output, String> {
        Mirror.run(ds, sel, &serde_json::json!({ "north_south": true }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{n, w, B};
    use mapache_core::NodeIdx;

    fn apply(ds: &mut DataSet, out: Output) {
        ds.apply_all(out.command.edits);
    }

    fn lat_lon(ds: &DataSet, x: NodeIdx) -> (f64, f64) {
        let c = ds.coord(x);
        (c.lat(), c.lon())
    }

    #[test]
    fn scale_and_mirror_around_the_center() {
        let mut b = B::new();
        let (p, q) = (b.point(0.0, 0.0), b.point(0.0, 0.002));
        let line = b.way(&[p, q], &[]);
        let mut ds = b.done();
        let out = Scale.run(&mut ds, &[w(line)], &serde_json::json!({"percent": 200.0})).unwrap();
        apply(&mut ds, out);
        let ((_, lo0), (_, lo1)) = (lat_lon(&ds, p), lat_lon(&ds, q));
        assert!((lo0 + 0.001).abs() < 1e-6 && (lo1 - 0.003).abs() < 1e-6, "{lo0} {lo1}");
        assert!(Scale.run(&mut ds, &[w(line)], &serde_json::json!({"percent": 0.0})).is_err());

        let out = Mirror.run(&mut ds, &[w(line)], &Value::Null).unwrap();
        apply(&mut ds, out);
        assert!((lat_lon(&ds, p).1 - 0.003).abs() < 1e-6, "east and west swap");
        let out = Mirror.run(&mut ds, &[w(line)], &serde_json::json!({"north_south": true})).unwrap();
        assert!(out.command.edits.is_empty(), "an east–west line flipped north to south stays put");
        let out = MirrorVertical.run(&mut ds, &[w(line)], &Value::Null).unwrap();
        assert!(out.command.edits.is_empty(), "the vertical mirror is the same flip");
    }

    #[test]
    fn move_by_meters() {
        let mut b = B::new();
        let a = b.point(40.0, -3.0);
        let mut ds = b.done();
        let out = Move.run(&mut ds, &[n(a)], &serde_json::json!({"north": 111.0})).unwrap();
        ds.apply_all(out.command.edits);
        assert!((ds.coord(a).lat() - 40.001).abs() < 2e-5, "{}", ds.coord(a).lat());
    }
    #[test]
    fn rotate_half_a_turn_swaps_the_ends() {
        let mut b = B::new();
        let (p, q) = (b.point(0.0, 0.0), b.point(0.0, 0.001));
        let line = b.way(&[p, q], &[]);
        let mut ds = b.done();
        let (s0, s1) = (ds.coord(p), ds.coord(q));
        let out = Rotate.run(&mut ds, &[w(line)], &serde_json::json!({"angle": 180.0})).unwrap();
        apply(&mut ds, out);
        let r0 = ds.coord(p);
        assert!((r0.lon() - s1.lon()).abs() < 1e-6 && (r0.lat() - s0.lat()).abs() < 1e-6);
    }
}
