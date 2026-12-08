use std::f64::consts::TAU;

use mapache_core::{plane, Command, DataSet, EastNorth, Edit, NodeIdx, Prim, WayIdx};
use serde_json::Value;

use crate::util::{centroid, collect_nodes, dist, is_important, signed_area, ways, xy, Local};
use crate::{param_f64, Category, Output, ParamKind, ParamSpec, Tool, ToolInfo};

fn move_edits(ds: &DataSet, l: &Local, moves: &[(NodeIdx, EastNorth)]) -> Vec<Edit> {
    moves
        .iter()
        .map(|&(node, p)| Edit::Coord { node, coord: l.ll(p) })
        .filter(|e| matches!(e, Edit::Coord { node, coord } if ds.coord(*node) != *coord))
        .collect()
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
        if collect_nodes(ds, sel).is_empty() {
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
        let moves: Vec<_> = nodes
            .iter()
            .map(|&n| {
                let p = l.en(ds, n);
                (n, EastNorth::new(p.x + e, p.y + nth))
            })
            .collect();
        let mut cmd = Command::new(mapache_core::text::trn("Move {n} node", "Move {n} nodes", nodes.len()));
        cmd.edits = move_edits(ds, &l, &moves);
        Ok(Output::new(cmd))
    }
}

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

pub(crate) fn reverse_value(k: &str, v: &str) -> String {
    if k.starts_with("turn") {
        return v.to_string();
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

pub struct AlignLine;

impl Tool for AlignLine {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "align_line",
            icon: "git-commit-horizontal",
            name: "Align in line",
            description: "Place the nodes on their best-fit straight line",
            category: Category::Geometry,
            shortcut: Some("L"),
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if collect_nodes(ds, sel).len() < 3 {
            Err("At least 3 nodes are needed".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let nodes = collect_nodes(ds, sel);
        let l = Local::around(ds, &nodes);
        let ps: Vec<EastNorth> = nodes.iter().map(|&n| l.en(ds, n)).collect();
        let c = centroid(&ps);
        let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
        for p in &ps {
            let (dx, dy) = (p.x - c.x, p.y - c.y);
            sxx += dx * dx;
            sxy += dx * dy;
            syy += dy * dy;
        }
        let a = 0.5 * (2.0 * sxy).atan2(sxx - syy);
        let (dx, dy) = (a.cos(), a.sin());
        let moves: Vec<_> = nodes
            .iter()
            .zip(&ps)
            .map(|(&n, p)| {
                let t = (p.x - c.x) * dx + (p.y - c.y) * dy;
                (n, EastNorth::new(c.x + t * dx, c.y + t * dy))
            })
            .collect();
        let mut cmd = Command::new(format!("Align {} nodes in line", nodes.len()));
        cmd.edits = move_edits(ds, &l, &moves);
        Ok(Output::new(cmd))
    }
}

pub struct Perpendicular;

fn perpendicular_pair(ds: &DataSet, sel: &[Prim]) -> Result<(WayIdx, WayIdx), String> {
    let ws = ways(sel);
    if ws.len() != 2 || sel.len() != 2 {
        return Err("Select two ways. The first stays, the second turns".into());
    }
    let (a, b) = (ws[0], ws[1]);
    if ds.way(a).nodes.len() < 2 || ds.way(b).nodes.len() < 2 {
        return Err("Each way needs two nodes or more".into());
    }
    let shared = ds.way(b).nodes.iter().filter(|n| ds.way(a).nodes.contains(n)).collect::<std::collections::HashSet<_>>().len();
    if shared > 1 {
        return Err("The ways share more than one node, so the second can't turn".into());
    }
    Ok((a, b))
}

impl Tool for Perpendicular {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "perpendicular",
            icon: "angle",
            name: "Make perpendicular",
            description: "Of two ways selected, the first stays and the second turns to stand square to it (around the node they share, else its end nearest the first)",
            category: Category::Geometry,
            shortcut: None,
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        perpendicular_pair(ds, sel).map(|_| ())
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let (a, b) = perpendicular_pair(ds, sel)?;
        let an: Vec<NodeIdx> = ds.way(a).nodes.clone();
        let bn: Vec<NodeIdx> = {
            let mut v = ds.way(b).nodes.clone();
            v.dedup();
            if ds.way(b).is_closed() {
                v.pop();
            }
            v
        };
        let local = Local::around(ds, &[an.as_slice(), bn.as_slice()].concat());
        let en = |ds: &DataSet, n: NodeIdx| local.en(ds, n);
        let pa: Vec<EastNorth> = an.iter().map(|&n| en(ds, n)).collect();
        let near_a = |p: EastNorth| -> (f64, usize) {
            pa.windows(2)
                .enumerate()
                .map(|(k, s)| (plane::segment_distance(xy(p), xy(s[0]), xy(s[1])), k))
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .unwrap_or((0.0, 0))
        };
        let pivot = match bn.iter().copied().find(|n| an.contains(n)) {
            Some(n) => n,
            None => {
                let (f, l) = (bn[0], bn[bn.len() - 1]);
                if near_a(en(ds, f)).0 <= near_a(en(ds, l)).0 { f } else { l }
            }
        };
        let o = en(ds, pivot);
        let k = near_a(o).1;
        let ref_angle = (pa[k + 1].y - pa[k].y).atan2(pa[k + 1].x - pa[k].x);
        let far = bn.iter().map(|&n| en(ds, n)).max_by(|p, q| dist(*p, o).total_cmp(&dist(*q, o))).unwrap_or(o);
        if dist(far, o) < 1e-12 {
            return Err("The second way has no length".into());
        }
        let cur = (far.y - o.y).atan2(far.x - o.x);
        let wrap = |x: f64| (x + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI;
        let turn = [ref_angle + TAU / 4.0, ref_angle - TAU / 4.0].into_iter().map(|t| wrap(t - cur)).min_by(|x, y| x.abs().total_cmp(&y.abs())).unwrap_or(0.0);
        let moves: Vec<(NodeIdx, EastNorth)> = bn
            .iter()
            .filter(|&&n| n != pivot && !an.contains(&n))
            .map(|&n| {
                let [x, y] = plane::rotate(en(ds, n).xy(), o.xy(), turn);
                (n, EastNorth::new(x, y))
            })
            .collect();
        let mut cmd = Command::new("Make perpendicular");
        cmd.edits = move_edits(ds, &local, &moves);
        Ok(Output::new(cmd))
    }
}

pub struct AlignCircle;

impl Tool for AlignCircle {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "align_circle",
            icon: "circle-dashed",
            name: "Align in circle",
            description: "Spread the nodes evenly on a circle",
            category: Category::Geometry,
            shortcut: Some("O"),
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if collect_nodes(ds, sel).len() < 3 {
            Err("At least 3 nodes or a closed way are needed".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let ws = ways(sel);
        let (nodes, ordered) = match ws.as_slice() {
            [w] if sel.len() == 1 && ds.way(*w).is_closed() => (ds.way(*w).ring().to_vec(), true),
            _ => (collect_nodes(ds, sel), false),
        };
        let l = Local::around(ds, &nodes);
        let mut ps: Vec<EastNorth> = nodes.iter().map(|&n| l.en(ds, n)).collect();
        let c = centroid(&ps);
        let mut order: Vec<usize> = (0..nodes.len()).collect();
        if !ordered {
            order.sort_by(|&i, &j| {
                let ai = (ps[i].y - c.y).atan2(ps[i].x - c.x);
                let aj = (ps[j].y - c.y).atan2(ps[j].x - c.x);
                ai.total_cmp(&aj)
            });
        }
        let ring_ps: Vec<EastNorth> = order.iter().map(|&i| ps[i]).collect();
        let dir = if signed_area(&ring_ps) >= 0.0 { 1.0 } else { -1.0 };
        let r = ps.iter().map(|&p| dist(p, c)).sum::<f64>() / ps.len() as f64;
        let a0 = (ring_ps[0].y - c.y).atan2(ring_ps[0].x - c.x);
        let k = order.len() as f64;
        for (step, &i) in order.iter().enumerate() {
            let a = a0 + dir * TAU * step as f64 / k;
            ps[i] = EastNorth::new(c.x + r * a.cos(), c.y + r * a.sin());
        }
        let moves: Vec<_> = nodes.iter().copied().zip(ps).collect();
        let mut cmd = Command::new(format!("Align {} nodes in circle", nodes.len()));
        cmd.edits = move_edits(ds, &l, &moves);
        Ok(Output::new(cmd))
    }
}

pub struct Orthogonalize;

const MAX_DEVIATION_DEG: f64 = 20.0;

fn orthogonalize(ps: &[EastNorth], closed: bool) -> Result<Vec<EastNorth>, String> {
    let n = ps.len();
    let edges = if closed { n } else { n - 1 };
    if edges < 2 {
        return Err("Too few nodes".into());
    }
    let e = |i: usize| (ps[i], ps[(i + 1) % n]);
    let (mut sc, mut ss) = (0.0, 0.0);
    for i in 0..edges {
        let (a, b) = e(i);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = dx.hypot(dy);
        let t = 4.0 * dy.atan2(dx);
        sc += len * t.cos();
        ss += len * t.sin();
    }
    let rot = ss.atan2(sc) / 4.0;
    let c = centroid(ps);
    let (cr, sr) = (rot.cos(), rot.sin());
    let local: Vec<(f64, f64)> = ps
        .iter()
        .map(|p| {
            let (x, y) = (p.x - c.x, p.y - c.y);
            (x * cr + y * sr, -x * sr + y * cr)
        })
        .collect();
    let horizontal: Vec<bool> = (0..edges)
        .map(|i| {
            let (a, b) = (local[i], local[(i + 1) % n]);
            (b.0 - a.0).abs() >= (b.1 - a.1).abs()
        })
        .collect();
    for i in 0..edges {
        let (a, b) = (local[i], local[(i + 1) % n]);
        let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
        let off_axis = dy.min(dx).atan2(dy.max(dx)).to_degrees();
        if off_axis > MAX_DEVIATION_DEG {
            return Err(format!("A side deviates {off_axis:.0}° from straight; this does not look like an orthogonal shape"));
        }
    }
    if horizontal.iter().all(|&h| h) || horizontal.iter().all(|&h| !h) {
        return Err("The shape has no corners to square".into());
    }
    let mut run_of = vec![0usize; edges];
    let start = if closed {
        (0..edges).find(|&i| horizontal[i] != horizontal[(i + edges - 1) % edges]).unwrap_or(0)
    } else {
        0
    };
    let mut runs: Vec<(bool, Vec<usize>)> = Vec::new();
    for k in 0..edges {
        let i = (start + k) % edges;
        if runs.last().is_none_or(|(h, _)| *h != horizontal[i]) {
            runs.push((horizontal[i], Vec::new()));
        }
        let r = runs.len() - 1;
        runs[r].1.push(i);
        run_of[i] = r;
    }
    let value: Vec<f64> = runs
        .iter()
        .map(|(h, es)| {
            let mut verts: Vec<usize> = es.iter().flat_map(|&i| [i, (i + 1) % n]).collect();
            verts.sort_unstable();
            verts.dedup();
            let s: f64 = verts.iter().map(|&v| if *h { local[v].1 } else { local[v].0 }).sum();
            s / verts.len() as f64
        })
        .collect();
    let mut out = Vec::with_capacity(n);
    for (v, &p) in local.iter().enumerate() {
        let (mut x, mut y) = p;
        let incoming = if closed { Some((v + edges - 1) % edges) } else { v.checked_sub(1) };
        let outgoing = (v < edges).then_some(v);
        for ei in [incoming, outgoing].into_iter().flatten() {
            let r = run_of[ei];
            if runs[r].0 {
                y = value[r];
            } else {
                x = value[r];
            }
        }
        out.push(EastNorth::new(c.x + x * cr - y * sr, c.y + x * sr + y * cr));
    }
    Ok(out)
}

impl Tool for Orthogonalize {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "orthogonalize",
            icon: "square-dashed",
            name: "Orthogonalize",
            description: "Square corners to 90°, ideal for buildings",
            category: Category::Geometry,
            shortcut: Some("Q"),
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let ws = ways(sel);
        if ws.is_empty() || ws.iter().any(|&w| ds.way(w).nodes.len() < 3) {
            Err("Select ways with at least 3 nodes".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let ws = ways(sel);
        let l = Local::around(ds, &collect_nodes(ds, sel));
        let mut moves = Vec::new();
        let (mut done, mut skipped, mut last_err) = (0, 0, String::new());
        for &w in &ws {
            let (nodes, closed) = (ds.way(w).ring().to_vec(), ds.way(w).is_closed());
            let ps: Vec<EastNorth> = nodes.iter().map(|&n| l.en(ds, n)).collect();
            match orthogonalize(&ps, closed) {
                Ok(out) => {
                    moves.extend(nodes.into_iter().zip(out));
                    done += 1;
                }
                Err(e) => {
                    skipped += 1;
                    last_err = e;
                }
            }
        }
        if done == 0 {
            return Err(last_err);
        }
        let name = if skipped > 0 {
            let skipped = mapache_core::text::trn("{n} skipped as not orthogonal", "{n} skipped as not orthogonal", skipped);
            mapache_core::text::trnf("Orthogonalize {n} way ({skipped})", "Orthogonalize {n} ways ({skipped})", done, &[("skipped", &skipped)])
        } else {
            mapache_core::text::trn("Orthogonalize {n} way", "Orthogonalize {n} ways", done)
        };
        let mut cmd = Command::new(name);
        cmd.edits = move_edits(ds, &l, &moves);
        Ok(Output::new(cmd))
    }
}

pub struct Simplify;

impl Tool for Simplify {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "simplify_way",
            icon: "spline",
            name: "Simplify way",
            description: "Remove redundant nodes while keeping the shape within a tolerance",
            category: Category::Geometry,
            shortcut: Some("Shift+Y"),
            params: vec![ParamSpec {
                name: "tolerance",
                label: "Tolerance",
                kind: ParamKind::Number { default: 3.0, min: 0.1, max: 100.0, unit: "m" },
            }],
        }
    }
    fn check(&self, _: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if ways(sel).is_empty() {
            Err("Select at least one way".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        let tol_m = param_f64(&self.info(), params, "tolerance");
        let mut cmd = Command::new("Simplify way");
        let mut removed_total = 0;
        for w in ways(sel) {
            let nodes = ds.way(w).nodes.clone();
            if nodes.len() < 3 {
                continue;
            }
            let l = Local::around(ds, &nodes);
            let ps: Vec<[f64; 2]> = nodes.iter().map(|&n| xy(l.en(ds, n))).collect();
            let mut keep: Vec<bool> = nodes.iter().map(|&n| is_important(ds, n, w)).collect();
            plane::simplify(&ps, tol_m, &mut keep);
            let closed = ds.way(w).is_closed();
            if closed && keep.iter().filter(|&&k| k).count() < 4 {
                continue;
            }
            let new_nodes: Vec<NodeIdx> = nodes.iter().zip(&keep).filter(|(_, k)| **k).map(|(n, _)| *n).collect();
            if new_nodes.len() == nodes.len() {
                continue;
            }
            let mut removed: Vec<NodeIdx> = nodes.iter().zip(&keep).filter(|(_, k)| !**k).map(|(n, _)| *n).collect();
            removed.sort_unstable();
            removed.dedup();
            removed_total += removed.len();
            cmd.push(Edit::WayNodes { way: w, nodes: new_nodes });
            for n in removed {
                cmd.push(ds.delete_edit(Prim::Node(n)));
            }
        }
        cmd.name = mapache_core::text::trn("Simplify way: {n} node removed", "Simplify way: {n} nodes removed", removed_total);
        Ok(Output::new(cmd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::ground as en;
    use crate::testutil::*;

    fn apply(ds: &mut DataSet, tool: &dyn Tool, sel: &[Prim]) {
        let out = tool.run(ds, sel, &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
    }

    fn square(ds: &DataSet, a: (NodeIdx, NodeIdx), b: (NodeIdx, NodeIdx)) -> f64 {
        let (p, q, r, t) = (en(ds, a.0), en(ds, a.1), en(ds, b.0), en(ds, b.1));
        let (u, v) = ((q.x - p.x, q.y - p.y), (t.x - r.x, t.y - r.y));
        (u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1))
    }

    #[test]
    fn sizes_and_angles_are_true_on_the_ground() {
        for lat in [0.0, 19.4326, 60.17] {
            let mut b = B::new();
            let p = b.point(lat, 10.0);
            let q: Vec<_> = [(0.0, 0.0), (0.0002, 0.00021), (0.0, 0.0004), (-0.00019, 0.0002)].iter().map(|&(y, x)| b.point(lat + 0.001 + y, 10.0 + x)).collect();
            let house = b.way(&[q[0], q[1], q[2], q[3], q[0]], &[("building", "yes")]);
            let mut ds = b.done();
            let before = ds.coord(p);
            let out = Move.run(&mut ds, &[n(p)], &serde_json::json!({"north": 10.0})).unwrap();
            ds.apply_all(out.command.edits);
            let d = mapache_core::geodesy::distance(before, ds.coord(p));
            assert!((d - 10.0).abs() < 0.01, "{lat}: north {d}");
            let before = ds.coord(p);
            let out = Move.run(&mut ds, &[n(p)], &serde_json::json!({"east": 10.0})).unwrap();
            ds.apply_all(out.command.edits);
            let d = mapache_core::geodesy::distance(before, ds.coord(p));
            assert!((d - 10.0).abs() < 0.01, "{lat}: east {d}");
            apply(&mut ds, &Orthogonalize, &[w(house)]);
            for k in 0..4 {
                let (a, m, c) = (q[(k + 3) % 4], q[k], q[(k + 1) % 4]);
                let cos = square(&ds, (m, a), (m, c));
                assert!(cos.abs() < 1e-3, "{lat}: corner {k} cos {cos}");
            }
        }
    }

    #[test]
    fn perpendicular_turns_the_second_around_the_shared_node() {
        let mut b = B::new();
        let (a, m, c) = (b.point(0.0, 0.0), b.point(0.0, 0.001), b.point(0.0, 0.002));
        let tip = b.point(0.0009, 0.001 + 0.0009 / 70f64.to_radians().tan());
        let w1 = b.way(&[a, m, c], &[("highway", "residential")]);
        let w2 = b.way(&[m, tip], &[("highway", "residential")]);
        let mut ds = b.done();
        let (len, before) = ((en(&ds, tip).x - en(&ds, m).x).hypot(en(&ds, tip).y - en(&ds, m).y), en(&ds, a));
        apply(&mut ds, &Perpendicular, &[w(w1), w(w2)]);
        assert!(square(&ds, (a, c), (m, tip)).abs() < 1e-4);
        assert!(((en(&ds, tip).x - en(&ds, m).x).hypot(en(&ds, tip).y - en(&ds, m).y) - len).abs() < 1e-3 * len, "keeps its length");
        assert_eq!(en(&ds, a), before, "the first stays");
        let r = Perpendicular.run(&mut ds, &[w(w2), w(w1)], &Value::Null).unwrap();
        assert!(r.command.edits.iter().all(|e| matches!(e, Edit::Coord { node, .. } if *node == a || *node == c)), "only the street's own nodes move");
    }

    #[test]
    fn perpendicular_apart_turns_around_the_nearest_end() {
        let mut b = B::new();
        let (a, c) = (b.point(0.0, 0.0), b.point(0.0, 0.002));
        let (p, q) = (b.point(0.0002, 0.001), b.point(0.001, 0.0016));
        let w1 = b.way(&[a, c], &[]);
        let w2 = b.way(&[q, p], &[]);
        let mut ds = b.done();
        let near = en(&ds, p);
        apply(&mut ds, &Perpendicular, &[w(w1), w(w2)]);
        assert!(square(&ds, (a, c), (p, q)).abs() < 1e-4);
        assert_eq!(en(&ds, p), near);
    }

    #[test]
    fn perpendicular_needs_two_ways() {
        let mut b = B::new();
        let (a, c, d) = (b.point(0.0, 0.0), b.point(0.0, 0.001), b.point(0.001, 0.0));
        let w1 = b.way(&[a, c], &[]);
        let w2 = b.way(&[a, c, d], &[]);
        let ds = b.done();
        assert!(Perpendicular.check(&ds, &[w(w1)]).is_err());
        assert!(Perpendicular.check(&ds, &[w(w1), w(w2)]).is_err(), "sharing two nodes");
    }

    #[test]
    fn orthogonalize_squares_a_skewed_box() {
        let mut b = B::new();
        let a = b.point(0.0, 0.0);
        let c = b.point(0.00002, 0.001);
        let d = b.point(0.001, 0.00098);
        let e = b.point(0.00099, -0.00001);
        let w1 = b.way(&[a, c, d, e, a], &[("building", "yes")]);
        let mut ds = b.done();
        apply(&mut ds, &Orthogonalize, &[w(w1)]);
        let ps: Vec<EastNorth> = [a, c, d, e].iter().map(|&n| en(&ds, n)).collect();
        for i in 0..4 {
            let (p, q, r) = (ps[i], ps[(i + 1) % 4], ps[(i + 2) % 4]);
            let dot = (q.x - p.x) * (r.x - q.x) + (q.y - p.y) * (r.y - q.y);
            let l = (q.x - p.x).hypot(q.y - p.y) * (r.x - q.x).hypot(r.y - q.y);
            assert!((dot / l).abs() < 1e-3, "corner {i} not square: {}", dot / l);
        }
    }

    #[test]
    fn orthogonalize_refuses_round_shapes() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = (0..8)
            .map(|i| {
                let a = i as f64 * TAU / 8.0;
                b.point(0.001 * a.sin(), 0.001 * a.cos())
            })
            .collect();
        let mut ring = ns.clone();
        ring.push(ns[0]);
        let w1 = b.way(&ring, &[]);
        let mut ds = b.done();
        assert!(Orthogonalize.run(&mut ds, &[w(w1)], &Value::Null).is_err());
    }

    #[test]
    fn simplify_drops_collinear_nodes() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = (0..5).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let w1 = b.way(&ns, &[]);
        let mut ds = b.done();
        apply(&mut ds, &Simplify, &[w(w1)]);
        assert_eq!(ds.way(w1).nodes, vec![ns[0], ns[4]]);
        assert!(!ds.is_live(n(ns[2])));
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
    }

    #[test]
    fn circle_and_line() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = [(0.0, 0.0), (0.0001, 0.001), (0.0, 0.002)].iter().map(|&(a, o)| b.point(a, o)).collect();
        let mut ds = b.done();
        let sel: Vec<Prim> = ns.iter().map(|&x| n(x)).collect();
        apply(&mut ds, &AlignLine, &sel);
        let ps: Vec<EastNorth> = ns.iter().map(|&x| en(&ds, x)).collect();
        let cross = (ps[1].x - ps[0].x) * (ps[2].y - ps[0].y) - (ps[1].y - ps[0].y) * (ps[2].x - ps[0].x);
        assert!(cross.abs() < 1e-3);
        apply(&mut ds, &AlignCircle, &sel);
        let ps: Vec<EastNorth> = ns.iter().map(|&x| en(&ds, x)).collect();
        let c = centroid(&ps);
        let r: Vec<f64> = ps.iter().map(|p| (p.x - c.x).hypot(p.y - c.y)).collect();
        assert!((r[0] - r[1]).abs() < 0.05 && (r[1] - r[2]).abs() < 0.05);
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
}
