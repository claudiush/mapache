use std::f64::consts::TAU;

use mapache_core::{plane, Command, DataSet, EastNorth, NodeIdx, Prim, WayIdx};
use serde_json::Value;

use crate::util::{centroid, collect_nodes, dist, has_nodes, move_edits, signed_area, ways, xy, Local};
use crate::{Category, Output, Tool, ToolInfo};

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
        if !has_nodes(ds, sel, 3) {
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
        if !has_nodes(ds, sel, 3) {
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
        let moves: Vec<_> = ns
            .iter()
            .enumerate()
            .take(ns.len() - 1)
            .skip(1)
            .map(|(i, &n)| {
                let t = i as f64 / last;
                (n, EastNorth::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t))
            })
            .collect();
        let mut cmd = Command::new(format!("Distribute {} nodes", ns.len()));
        cmd.edits = move_edits(ds, &l, &moves);
        Ok(Output::new(cmd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::ground as en;
    use crate::testutil::*;
    use mapache_core::Edit;

    fn apply(ds: &mut DataSet, tool: &dyn Tool, sel: &[Prim]) {
        let out = tool.run(ds, sel, &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
    }

    fn square(ds: &DataSet, a: (NodeIdx, NodeIdx), b: (NodeIdx, NodeIdx)) -> f64 {
        let (p, q, r, t) = (en(ds, a.0), en(ds, a.1), en(ds, b.0), en(ds, b.1));
        let (u, v) = ((q.x - p.x, q.y - p.y), (t.x - r.x, t.y - r.y));
        (u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1))
    }

    fn lat_lon(ds: &DataSet, x: NodeIdx) -> (f64, f64) {
        let c = ds.coord(x);
        (c.lat(), c.lon())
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
    fn distribute_spaces_nodes_evenly() {
        let mut b = B::new();
        let ps: Vec<NodeIdx> = [0.0, 0.0001, 0.0009, 0.001].iter().map(|&lon| b.point(0.0, lon)).collect();
        let line = b.way(&ps, &[]);
        let loose: Vec<NodeIdx> = [(0.01, 0.0), (0.0102, 0.0003), (0.01, 0.003)].iter().map(|&(la, lo)| b.point(la, lo)).collect();
        let mut ds = b.done();
        let out = Distribute.run(&mut ds, &[w(line)], &Value::Null).unwrap();
        assert_eq!(out.command.edits.len(), 2, "the ends stay");
        ds.apply_all(out.command.edits);
        let lons: Vec<f64> = ps.iter().map(|&x| lat_lon(&ds, x).1).collect();
        assert!((lons[1] - 0.001 / 3.0).abs() < 1e-6 && (lons[2] - 0.002 / 3.0).abs() < 1e-6, "{lons:?}");

        let sel: Vec<Prim> = loose.iter().map(|&x| n(x)).collect();
        let out = Distribute.run(&mut ds, &sel, &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let (la, lo) = lat_lon(&ds, loose[1]);
        assert!((la - 0.01).abs() < 1e-6 && (lo - 0.0015).abs() < 1e-6, "{la} {lo}");
        assert!(Distribute.check(&ds, &sel[..2]).is_err());
    }
}
