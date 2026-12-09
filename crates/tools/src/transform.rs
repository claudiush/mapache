use mapache_core::{Command, DataSet, EastNorth, Edit, NodeIdx, Prim, WayIdx};
use serde_json::Value;

use crate::util::{centroid, collect_nodes, dist, has_nodes, signed_area, ways, Local};
use crate::{param_f64, Category, Output, ParamKind, ParamSpec, Tool, ToolInfo};

fn moved(ds: &DataSet, l: &Local, name: String, nodes: &[NodeIdx], f: impl Fn(EastNorth) -> EastNorth) -> Command {
    let mut cmd = Command::new(name);
    for &n in nodes {
        let c = l.ll(f(l.en(ds, n)));
        if c != ds.coord(n) {
            cmd.push(Edit::Coord { node: n, coord: c });
        }
    }
    cmd
}

fn two_nodes(ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
    if has_nodes(ds, sel, 2) {
        Ok(())
    } else {
        Err("Select a way or several points".into())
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

pub struct Distribute;

impl Distribute {
    fn given(ds: &DataSet, sel: &[Prim]) -> Result<Option<WayIdx>, String> {
        let ws = ways(sel);
        if let [w] = ws[..] {
            let way = ds.way(w);
            if way.is_closed() {
                return Err("Select an open way (not a closed one) or some points".into());
            }
            if way.nodes.len() < 3 {
                return Err("The way has no middle nodes to space".into());
            }
            return Ok(Some(w));
        }
        if !ws.is_empty() {
            return Err("Select one way, or the points to space".into());
        }
        if !has_nodes(ds, sel, 3) {
            return Err("Select three points or more, or an open way".into());
        }
        Ok(None)
    }

    fn ordered(ds: &DataSet, sel: &[Prim]) -> Result<Vec<NodeIdx>, String> {
        if let Some(w) = Self::given(ds, sel)? {
            return Ok(ds.way(w).nodes.clone());
        }
        let ns = collect_nodes(ds, sel);
        let l = Local::around(ds, &ns);
        let ps: Vec<EastNorth> = ns.iter().map(|&n| l.en(ds, n)).collect();
        let (mut a, mut b, mut best) = (0, 1, -1.0);
        for i in 0..ps.len() {
            for j in i + 1..ps.len() {
                let d = (ps[i].x - ps[j].x).powi(2) + (ps[i].y - ps[j].y).powi(2);
                if d > best {
                    (a, b, best) = (i, j, d);
                }
            }
        }
        let (dx, dy) = (ps[b].x - ps[a].x, ps[b].y - ps[a].y);
        let mut order: Vec<usize> = (0..ps.len()).collect();
        order.sort_by(|&i, &j| {
            let t = |k: usize| (ps[k].x - ps[a].x) * dx + (ps[k].y - ps[a].y) * dy;
            t(i).total_cmp(&t(j))
        });
        Ok(order.into_iter().map(|i| ns[i]).collect())
    }
}

impl Tool for Distribute {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "distribute",
            icon: "align-horizontal-distribute-center",
            name: "Distribute nodes",
            description: "Space nodes evenly on the line between the two at its ends (an open way's, or three points or more)",
            category: Category::Geometry,
            shortcut: None,
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Self::given(ds, sel).map(|_| ())
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let ns = Self::ordered(ds, sel)?;
        let l = Local::around(ds, &ns);
        let (a, b) = (l.en(ds, ns[0]), l.en(ds, ns[ns.len() - 1]));
        let last = (ns.len() - 1) as f64;
        let mut cmd = Command::new(format!("Distribute {} nodes", ns.len()));
        for (i, &n) in ns.iter().enumerate().take(ns.len() - 1).skip(1) {
            let t = i as f64 / last;
            let c = l.ll(EastNorth::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
            if c != ds.coord(n) {
                cmd.push(Edit::Coord { node: n, coord: c });
            }
        }
        Ok(Output::new(cmd))
    }
}

pub struct CreateCircle;

impl CreateCircle {
    fn center_radius(ps: &[EastNorth]) -> Option<(EastNorth, f64)> {
        match ps {
            [a, b] => {
                let c = EastNorth::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                Some((c, dist(*a, c)))
            }
            [a, b, c] => {
                let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
                let side = [(a, b), (b, c), (c, a)].iter().map(|(p, q)| dist(**p, **q)).fold(0.0, f64::max);
                if d.abs() < 2.0 * 1e-3 * side {
                    return None;
                }
                let (a2, b2, c2) = (a.x * a.x + a.y * a.y, b.x * b.x + b.y * b.y, c.x * c.x + c.y * c.y);
                let ux = (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d;
                let uy = (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d;
                let o = EastNorth::new(ux, uy);
                Some((o, dist(*a, o)))
            }
            _ => None,
        }
    }

    fn points(sel: &[Prim]) -> Result<Vec<NodeIdx>, String> {
        let ns: Vec<NodeIdx> = sel.iter().filter_map(|p| p.node()).collect();
        if ns.len() != sel.len() || !(2..=3).contains(&ns.len()) {
            return Err("Select two points (across the circle) or three (on it)".into());
        }
        Ok(ns)
    }
}

impl Tool for CreateCircle {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "create_circle",
            icon: "circle-plus",
            name: "Create circle",
            description: "A round area through the selected points (two across it, or three on it); they stay where they are",
            category: Category::Geometry,
            shortcut: None,
            params: vec![ParamSpec { name: "nodes", label: "Nodes", kind: ParamKind::Number { default: 16.0, min: 6.0, max: 100.0, unit: "" } }],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let ns = Self::points(sel)?;
        let l = Local::around(ds, &ns);
        let ps: Vec<EastNorth> = ns.iter().map(|&n| l.en(ds, n)).collect();
        match Self::center_radius(&ps) {
            Some((_, r)) if r > 0.0 => Ok(()),
            _ => Err("No circle goes through the points, as they are in a line (or one spot)".into()),
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let ns = Self::points(sel)?;
        let l = Local::around(ds, &ns);
        let ps: Vec<EastNorth> = ns.iter().map(|&n| l.en(ds, n)).collect();
        let (c, r) = Self::center_radius(&ps).expect("checked");
        let count = (param_f64(&self.info(), params, "nodes").round() as usize).max(ns.len() * 2);
        let angle = |p: EastNorth| (p.y - c.y).atan2(p.x - c.x);
        let step = std::f64::consts::TAU / count as f64;
        let base = angle(ps[0]);
        let mut slots: Vec<Option<NodeIdx>> = vec![None; count];
        for (&n, &p) in ns.iter().zip(&ps) {
            let k = (((angle(p) - base) / step).round() as i64).rem_euclid(count as i64) as usize;
            let mut k = k;
            while slots[k].is_some() {
                k = (k + 1) % count;
            }
            slots[k] = Some(n);
        }
        let mut cmd = Command::new("Create circle");
        let mut ring = Vec::with_capacity(count + 1);
        for (k, slot) in slots.into_iter().enumerate() {
            let n = match slot {
                Some(n) => n,
                None => {
                    let a = base + step * k as f64;

                    cmd.add_node(ds, l.ll(EastNorth::new(c.x + r * a.cos(), c.y + r * a.sin())))
                }
            };
            ring.push(n);
        }
        ring.push(ring[0]);
        let w = cmd.add_way(ds, ring);
        Ok(Output { command: cmd, select: Some(vec![Prim::Way(w)]) })
    }
}

pub struct Extrude;

impl Extrude {
    fn segment(ds: &DataSet, sel: &[Prim]) -> Result<(mapache_core::WayIdx, usize, usize), String> {
        let ns: Vec<NodeIdx> = sel.iter().filter_map(|p| p.node()).collect();
        let [a, b] = ns[..] else { return Err("Select two nodes in a row of a way (a wall to pull out)".into()) };
        let ws = ways(sel);
        let candidates: Vec<mapache_core::WayIdx> = if ws.is_empty() { ds.parent_ways(a).into_iter().filter(|w| ds.way(*w).nodes.contains(&b)).collect() } else { ws };
        for w in candidates {
            let nodes = &ds.way(w).nodes;
            for i in 0..nodes.len() - 1 {
                if (nodes[i] == a && nodes[i + 1] == b) || (nodes[i] == b && nodes[i + 1] == a) {
                    return Ok((w, i, i + 1));
                }
            }
        }
        Err("The two nodes aren't next to each other on a way".into())
    }
}

impl Tool for Extrude {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "extrude",
            icon: "move-diagonal",
            name: "Extrude",
            description: "Pull out the segment between two selected nodes of a way, square to it. An area grows outward (a negative distance pulls it in)",
            category: Category::Geometry,
            shortcut: None,
            params: vec![ParamSpec { name: "distance", label: "Distance", kind: ParamKind::Number { default: 5.0, min: -500.0, max: 500.0, unit: "m" } }],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Self::segment(ds, sel).map(|_| ())
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        let (w, i, j) = Self::segment(ds, sel)?;
        let nodes = ds.way(w).nodes.clone();
        let (a, b) = (nodes[i], nodes[j]);
        let l = Local::around(ds, &nodes);
        let (pa, pb) = (l.en(ds, a), l.en(ds, b));
        let Some(u) = mapache_core::plane::unit(mapache_core::plane::sub(pb.xy(), pa.xy())) else {
            return Err("The two nodes are on the same spot".into());
        };
        let d = param_f64(&self.info(), params, "distance");
        let [mut nx, mut ny] = mapache_core::plane::left_of(u);
        if ds.way(w).is_closed() {
            let ring: Vec<EastNorth> = ds.way(w).ring().iter().map(|&n| l.en(ds, n)).collect();
            if signed_area(&ring) > 0.0 {
                (nx, ny) = (-nx, -ny);
            }
        }
        let mut cmd = Command::new("Extrude");
        let a2 = cmd.add_node(ds, l.ll(EastNorth::new(pa.x + nx * d, pa.y + ny * d)));
        let b2 = cmd.add_node(ds, l.ll(EastNorth::new(pb.x + nx * d, pb.y + ny * d)));
        let mut out = nodes[..=i].to_vec();
        out.extend([a2, b2]);
        out.extend(&nodes[j..]);
        cmd.push(Edit::WayNodes { way: w, nodes: out });
        Ok(Output { command: cmd, select: Some(vec![Prim::Node(a2), Prim::Node(b2)]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{ground as en, n, w, B};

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
    fn distribute_spaces_nodes_evenly() {
        let mut b = B::new();
        let ps: Vec<NodeIdx> = [0.0, 0.0001, 0.0009, 0.001].iter().map(|&lon| b.point(0.0, lon)).collect();
        let line = b.way(&ps, &[]);
        let loose: Vec<NodeIdx> = [(0.01, 0.0), (0.0102, 0.0003), (0.01, 0.003)].iter().map(|&(la, lo)| b.point(la, lo)).collect();
        let mut ds = b.done();
        let out = Distribute.run(&mut ds, &[w(line)], &Value::Null).unwrap();
        assert_eq!(out.command.edits.len(), 2, "the ends stay");
        apply(&mut ds, out);
        let lons: Vec<f64> = ps.iter().map(|&x| lat_lon(&ds, x).1).collect();
        assert!((lons[1] - 0.001 / 3.0).abs() < 1e-6 && (lons[2] - 0.002 / 3.0).abs() < 1e-6, "{lons:?}");

        let sel: Vec<Prim> = loose.iter().map(|&x| n(x)).collect();
        let out = Distribute.run(&mut ds, &sel, &Value::Null).unwrap();
        apply(&mut ds, out);
        let (la, lo) = lat_lon(&ds, loose[1]);
        assert!((la - 0.01).abs() < 1e-6 && (lo - 0.0015).abs() < 1e-6, "{la} {lo}");
        assert!(Distribute.check(&ds, &sel[..2]).is_err());
    }

    #[test]
    fn circles_through_two_or_three_points() {
        let mut b = B::new();
        let (p, q) = (b.point(0.0, 0.0), b.point(0.0, 0.002));
        let r = b.point(0.001, 0.001);
        let line = [b.point(0.01, 0.0), b.point(0.01, 0.001), b.point(0.01, 0.002)];
        let mut ds = b.done();
        let out = CreateCircle.run(&mut ds, &[n(p), n(q)], &serde_json::json!({"nodes": 12})).unwrap();
        let Prim::Way(c) = out.select.clone().unwrap()[0] else { panic!() };
        ds.apply_all(out.command.edits);
        let ring = &ds.way(c).nodes;
        assert_eq!(ring.len(), 13);
        assert!(ring.contains(&p) && ring.contains(&q), "the points stay on it");
        let mid = crate::util::Local::around(&ds, &[mapache_core::NodeIdx(0)]).en(&ds, p);
        let mid = EastNorth::new((mid.x + en(&ds, q).x) / 2.0, (mid.y + en(&ds, q).y) / 2.0);
        let rad: Vec<f64> = ring.iter().map(|&x| { let e = en(&ds, x); ((e.x - mid.x).powi(2) + (e.y - mid.y).powi(2)).sqrt() }).collect();
        assert!(rad.iter().all(|d| (d - rad[0]).abs() < 0.05), "{rad:?}");
        assert!(CreateCircle.check(&ds, &[n(p), n(q), n(r)]).is_ok());
        assert!(CreateCircle.check(&ds, &line.map(n)).unwrap_err().contains("in a line"));
    }

    #[test]
    fn extrude_grows_an_area_outward() {
        let mut b = B::new();
        let c: Vec<NodeIdx> = [(0.0, 0.0), (0.0, 0.001), (0.001, 0.001), (0.001, 0.0)].iter().map(|&(la, lo)| b.point(la, lo)).collect();
        let house = b.way(&[c[0], c[1], c[2], c[3], c[0]], &[("building", "yes")]);
        let mut ds = b.done();
        let out = Extrude.run(&mut ds, &[n(c[1]), n(c[2])], &serde_json::json!({"distance": 10.0})).unwrap();
        ds.apply_all(out.command.edits);
        let nodes = &ds.way(house).nodes;
        assert_eq!(nodes.len(), 7);
        let new_e: Vec<f64> = nodes[2..4].iter().map(|&x| ds.coord(x).lon()).collect();
        assert!(new_e.iter().all(|&lon| lon > 0.001), "outward is east: {new_e:?}");
        assert!(Extrude.check(&ds, &[n(c[0]), n(c[2])]).is_err(), "not in a row");
    }
}
