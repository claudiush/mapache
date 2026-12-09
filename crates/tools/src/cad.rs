use mapache_core::geo::ground_scale;
use mapache_core::{plane, BBox, Command, DataSet, EastNorth, Edit, NodeIdx, Prim, WayIdx};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use crate::util::{dist, en, is_important, to_ll, ways, xy, PendingWays};
use crate::{param_f64, Category, Output, ParamKind, ParamSpec, Tool, ToolInfo};

const SAME_POINT_M: f64 = 0.3;

fn seg_intersection(a: EastNorth, b: EastNorth, c: EastNorth, d: EastNorth) -> Option<(f64, f64, EastNorth)> {
    let (t, u) = plane::line_crossing(xy(a), xy(b), xy(c), xy(d)).filter(|(_, u)| (-1e-9..=1.0 + 1e-9).contains(u))?;
    let [x, y] = plane::along(xy(a), xy(b), t);
    Some((t, u, EastNorth::new(x, y)))
}

fn proj_m(ds: &DataSet, n: NodeIdx, m: f64) -> f64 {
    m / ground_scale(ds.coord(n).lat())
}

fn bbox_around(points: &[EastNorth], pad: f64) -> BBox {
    let mut b = BBox::EMPTY;
    for p in points {
        b.extend(to_ll(EastNorth::new(p.x - pad, p.y - pad)));
        b.extend(to_ll(EastNorth::new(p.x + pad, p.y + pad)));
    }
    b
}

fn free_ends<'a>(ds: &'a DataSet, sel: &'a [Prim]) -> impl Iterator<Item = (NodeIdx, WayIdx, bool)> + 'a {
    let only_way = move |n: NodeIdx| {
        let mut ws = ds.ways_of(n);
        let w = ws.next()?;
        ws.all(|o| o == w).then_some(w)
    };
    let of_ways = sel.iter().filter_map(|p| p.way()).flat_map(move |w| {
        let ns = &ds.way(w).nodes;
        let open = ns.len() >= 2 && !ds.way(w).is_closed();
        open.then(|| [(ns[0], w, true), (ns[ns.len() - 1], w, false)]).into_iter().flatten()
    });
    let mut chosen: Option<FxHashSet<WayIdx>> = None;
    let of_nodes = sel.iter().filter_map(|p| p.node()).filter_map(move |n| {
        let w = only_way(n)?;
        let ns = &ds.way(w).nodes;
        if ns.len() < 2 || ds.way(w).is_closed() {
            return None;
        }
        let first = if ns[0] == n {
            true
        } else if ns[ns.len() - 1] == n {
            false
        } else {
            return None;
        };
        (!chosen.get_or_insert_with(|| sel.iter().filter_map(|p| p.way()).collect()).contains(&w)).then_some((n, w, first))
    });
    of_ways.filter(move |e| only_way(e.0).is_some()).chain(of_nodes)
}

fn junction_on(ds: &mut DataSet, cmd: &mut Command, pend: &mut PendingWays, o: WayIdx, a: NodeIdx, b: NodeIdx, at: EastNorth) -> NodeIdx {
    let same = proj_m(ds, a, SAME_POINT_M);
    for v in [a, b] {
        if dist(en(ds, v), at) <= same {
            return v;
        }
    }
    let n = cmd.add_node(ds, to_ll(at));
    pend.insert_between(ds, o, a, b, n);
    n
}

fn first_hit(ds: &DataSet, from: EastNorth, to: EastNorth, skip: WayIdx, end: NodeIdx) -> Option<(WayIdx, NodeIdx, NodeIdx, f64, EastNorth)> {
    let bb = bbox_around(&[from, to], 1.0);
    let mut best: Option<(WayIdx, NodeIdx, NodeIdx, f64, EastNorth)> = None;
    for o in ds.ways_in(&bb) {
        if o == skip || !ds.is_live(Prim::Way(o)) {
            continue;
        }
        for s in ds.way(o).nodes.windows(2) {
            if s[0] == end || s[1] == end {
                continue;
            }
            if let Some((t, _, p)) = seg_intersection(from, to, en(ds, s[0]), en(ds, s[1]))
                && t > 1e-9 && t <= 1.0 && best.is_none_or(|b| t < b.3)
            {
                best = Some((o, s[0], s[1], t, p));
            }
        }
    }
    best
}

fn passed_through(ds: &DataSet, n: NodeIdx, w: WayIdx) -> bool {
    ds.ways_of(n).any(|o| {
        let ns = &ds.way(o).nodes;
        o != w && ds.is_live(Prim::Way(o)) && (ds.way(o).is_closed() || (ns[0] != n && ns[ns.len() - 1] != n))
    })
}

pub struct JoinCrossings;

impl Tool for JoinCrossings {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "join_crossings",
            icon: "cross",
            name: "Join at crossings",
            description: "Add a shared node wherever the selected ways cross (with one way, wherever it crosses any other)",
            category: Category::Topology,
            shortcut: Some("Shift+J"),
            params: vec![],
        }
    }
    fn check(&self, _: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if ways(sel).is_empty() {
            Err("Select one or more ways".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let selected = ways(sel);
        let chosen: FxHashSet<WayIdx> = selected.iter().copied().collect();
        let mut pairs: Vec<(WayIdx, WayIdx)> = Vec::new();
        for &w in &selected {
            let pts: Vec<EastNorth> = ds.way(w).nodes.iter().map(|&n| en(ds, n)).collect();
            for o in ds.ways_in(&bbox_around(&pts, 1.0)) {
                if o == w || !ds.is_live(Prim::Way(o)) || (selected.len() > 1 && !chosen.contains(&o)) {
                    continue;
                }
                pairs.push((w.min(o), w.max(o)));
            }
        }
        pairs.sort_unstable();
        pairs.dedup();
        struct Cross {
            p: EastNorth,
            on: [(WayIdx, usize, f64); 2],
        }
        let mut crosses: Vec<Cross> = Vec::new();
        for (w, o) in pairs {
            let (wn, on) = (&ds.way(w).nodes, &ds.way(o).nodes);
            for (i, s) in wn.windows(2).enumerate() {
                for (j, q) in on.windows(2).enumerate() {
                    if s.iter().any(|n| q.contains(n)) {
                        continue;
                    }
                    if let Some((t, u, p)) = seg_intersection(en(ds, s[0]), en(ds, s[1]), en(ds, q[0]), en(ds, q[1]))
                        && (0.0..=1.0).contains(&t)
                    {
                        crosses.push(Cross { p, on: [(w, i, t), (o, j, u)] });
                    }
                }
            }
        }
        if crosses.is_empty() {
            return Err("No crossings without a shared node".into());
        }
        let mut cmd = Command::new(format!("Join {} crossings", crosses.len()));
        let mut inserts: FxHashMap<(WayIdx, usize), Vec<(f64, NodeIdx)>> = FxHashMap::default();
        let mut joined = Vec::new();
        for c in &crosses {
            let existing = c.on.iter().find_map(|&(w, i, _)| {
                let ns = &ds.way(w).nodes;
                [ns[i], ns[i + 1]].into_iter().find(|&v| dist(en(ds, v), c.p) <= proj_m(ds, v, SAME_POINT_M))
            });
            let node = match existing {
                Some(v) => v,
                None => {
                    cmd.add_node(ds, to_ll(c.p))
                }
            };
            joined.push(Prim::Node(node));
            for &(w, i, t) in &c.on {
                let ns = &ds.way(w).nodes;
                if ns[i] != node && ns[i + 1] != node {
                    inserts.entry((w, i)).or_default().push((t, node));
                }
            }
        }
        let mut by_way: FxHashMap<WayIdx, Vec<(usize, Vec<(f64, NodeIdx)>)>> = FxHashMap::default();
        for ((w, i), v) in inserts {
            by_way.entry(w).or_default().push((i, v));
        }
        let mut changed: Vec<_> = by_way.into_iter().collect();
        changed.sort_unstable_by_key(|(w, _)| *w);
        for (w, mut segs) in changed {
            segs.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
            let mut list = ds.way(w).nodes.clone();
            for (i, mut v) in segs {
                v.sort_by(|a, b| a.0.total_cmp(&b.0));
                v.dedup_by_key(|x| x.1);
                for (k, (_, n)) in v.into_iter().enumerate() {
                    list.insert(i + 1 + k, n);
                }
            }
            cmd.push(Edit::WayNodes { way: w, nodes: list });
        }
        joined.dedup();
        Ok(Output { command: cmd, select: Some(joined) })
    }
}

pub struct Extend;

impl Tool for Extend {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "extend_way",
            icon: "move-right",
            name: "Extend to next way",
            description: "Continue loose ends of the selected ways (or selected end nodes) in their direction until they meet a way, and join it there",
            category: Category::Topology,
            shortcut: Some("X"),
            params: vec![ParamSpec { name: "max", label: "At most", kind: ParamKind::Number { default: 30.0, min: 1.0, max: 500.0, unit: "m" } }],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if free_ends(ds, sel).next().is_none() {
            Err("Select a way with a loose end (or its end node)".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let max = param_f64(&self.info(), params, "max");
        let mut cmd = Command::new("Extend to next way");
        let mut pend = PendingWays::default();
        let mut moved: FxHashMap<NodeIdx, EastNorth> = FxHashMap::default();
        let mut done = Vec::new();
        for (e, w, first) in free_ends(ds, sel).collect::<Vec<_>>() {
            let ns = &ds.way(w).nodes;
            let prev = if first { ns[1] } else { ns[ns.len() - 2] };
            let (pe, pp) = (en(ds, e), en(ds, prev));
            let len = dist(pe, pp);
            if len <= 0.0 {
                continue;
            }
            let reach = proj_m(ds, e, max);
            let to = EastNorth::new(pe.x + (pe.x - pp.x) / len * reach, pe.y + (pe.y - pp.y) / len * reach);
            let Some((o, a, b, _, at)) = first_hit(ds, pe, to, w, e) else { continue };
            let bare = !is_important(ds, e, w);
            if bare {
                moved.insert(e, at);
                let near = [a, b].into_iter().find(|&v| dist(en(ds, v), at) <= proj_m(ds, v, SAME_POINT_M));
                match near {
                    Some(v) => {
                        moved.remove(&e);
                        for x in pend.nodes(ds, w).iter_mut() {
                            if *x == e {
                                *x = v;
                            }
                        }
                        cmd.push(ds.delete_edit(Prim::Node(e)));
                    }
                    None => {
                        pend.insert_between(ds, o, a, b, e);
                    }
                }
            } else {
                let j = junction_on(ds, &mut cmd, &mut pend, o, a, b, at);
                let own = pend.nodes(ds, w);
                if first {
                    own.insert(0, j);
                } else {
                    own.push(j);
                }
            }
            done.push(Prim::Way(w));
        }
        if done.is_empty() {
            return Err(format!("No way ahead within {max:.0} m"));
        }
        for (n, p) in moved {
            cmd.push(Edit::Coord { node: n, coord: to_ll(p) });
        }
        pend.finish(&mut cmd);
        done.dedup();
        Ok(Output { command: cmd, select: Some(done) })
    }
}

pub struct Trim;

impl Tool for Trim {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "trim_way",
            icon: "scissors-line-dashed",
            name: "Trim overshoot",
            description: "Cut loose ends of the selected ways back to the last way they cross, and join it there",
            category: Category::Topology,
            shortcut: Some("Shift+T"),
            params: vec![ParamSpec { name: "max", label: "Overshoot at most", kind: ParamKind::Number { default: 30.0, min: 1.0, max: 500.0, unit: "m" } }],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if free_ends(ds, sel).next().is_none() {
            Err("Select a way with a loose end (or its end node)".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let max = param_f64(&self.info(), params, "max");
        let mut cmd = Command::new("Trim overshoot");
        let mut pend = PendingWays::default();
        let mut drop: Vec<NodeIdx> = Vec::new();
        let mut done = Vec::new();
        for (e, w, first) in free_ends(ds, sel).collect::<Vec<_>>() {
            let mut list = pend.get(w).cloned().unwrap_or_else(|| ds.way(w).nodes.clone());
            if first {
                list.reverse();
            }
            let reach = proj_m(ds, e, max);
            let mut walked = 0.0;
            let mut cut: Option<(usize, Option<(WayIdx, NodeIdx, NodeIdx, EastNorth)>)> = None;
            let k_end = list.len() - 1;
            for k in (1..=k_end).rev() {
                let (p, q) = (en(ds, list[k]), en(ds, list[k - 1]));
                if let Some((o, a, b, t, at)) = first_hit(ds, p, q, w, list[k])
                    && walked + t * dist(p, q) <= reach
                {
                    if list[k - 1] != a && list[k - 1] != b {
                        cut = Some((k, Some((o, a, b, at))));
                        break;
                    }
                    if passed_through(ds, list[k - 1], w) {
                        cut = Some((k, None));
                        break;
                    }
                }
                walked += dist(p, q);
                if walked > reach {
                    break;
                }
            }
            let Some((k, crossing)) = cut else { continue };
            let removed: Vec<NodeIdx> = list[k..].to_vec();
            list.truncate(k);
            let j = match crossing {
                Some((o, a, b, at)) => {
                    let j = junction_on(ds, &mut cmd, &mut pend, o, a, b, at);
                    list.push(j);
                    j
                }
                None => list[k - 1],
            };
            if list.len() < 2 {
                continue;
            }
            if first {
                list.reverse();
            }
            pend.set(w, list);
            drop.extend(removed.into_iter().filter(|&n| n != j && !is_important(ds, n, w)));
            done.push(Prim::Way(w));
            let _ = e;
        }
        if done.is_empty() {
            return Err(format!("No crossing within {max:.0} m of a loose end"));
        }
        pend.finish(&mut cmd);
        drop.sort_unstable();
        drop.dedup();
        for n in drop {
            cmd.push(ds.delete_edit(Prim::Node(n)));
        }
        done.dedup();
        Ok(Output { command: cmd, select: Some(done) })
    }
}

pub struct ConnectEnds;

impl Tool for ConnectEnds {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "connect_ends",
            icon: "plug",
            name: "Connect loose ends",
            description: "Join loose ends to the nearest node or way within the distance, moving each end onto it as a junction",
            category: Category::Topology,
            shortcut: None,
            params: vec![ParamSpec { name: "max", label: "Within", kind: ParamKind::Number { default: 3.0, min: 0.1, max: 50.0, unit: "m" } }],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if free_ends(ds, sel).next().is_none() {
            Err("Select a way with a loose end (or its end node)".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let max = param_f64(&self.info(), params, "max");
        let mut cmd = Command::new("Connect loose ends");
        let mut pend = PendingWays::default();
        let mut moves: Vec<(NodeIdx, EastNorth)> = Vec::new();
        let mut delete: Vec<NodeIdx> = Vec::new();
        let mut done = Vec::new();
        let mut kept: FxHashSet<NodeIdx> = FxHashSet::default();
        let ends: Vec<_> = free_ends(ds, sel).collect();
        for &(e, w, _) in &ends {
            if kept.contains(&e) {
                done.push(Prim::Way(w));
                continue;
            }
            let pe = en(ds, e);
            let r = proj_m(ds, e, max);
            let bb = bbox_around(&[pe], r);
            let near_node = ds
                .nodes_in(&bb)
                .into_iter()
                .filter(|&v| v != e && ds.node(v).meta.is_live() && !delete.contains(&v) && !ds.parent_ways(v).contains(&w) && !ds.parent_ways(v).is_empty())
                .map(|v| (dist(en(ds, v), pe), v))
                .filter(|(d, _)| *d <= r)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, v)) = near_node {
                kept.insert(v);
                let own = pend.nodes(ds, w);
                for x in own.iter_mut() {
                    if *x == e {
                        *x = v;
                    }
                }
                if !is_important(ds, e, w) {
                    delete.push(e);
                }
                done.push(Prim::Way(w));
                continue;
            }
            let mut best: Option<(f64, WayIdx, NodeIdx, NodeIdx, EastNorth)> = None;
            for o in ds.ways_in(&bb) {
                if o == w || !ds.is_live(Prim::Way(o)) {
                    continue;
                }
                for s in ds.way(o).nodes.windows(2) {
                    let (_, [qx, qy]) = plane::closest_on_segment(xy(pe), xy(en(ds, s[0])), xy(en(ds, s[1])));
                    let q = EastNorth::new(qx, qy);
                    let d = dist(q, pe);
                    if d <= r && best.is_none_or(|b| d < b.0) {
                        best = Some((d, o, s[0], s[1], q));
                    }
                }
            }
            if let Some((_, o, a, b, q)) = best {
                moves.push((e, q));
                pend.insert_between(ds, o, a, b, e);
                done.push(Prim::Way(w));
            }
        }
        if done.is_empty() {
            return Err(format!("Nothing to connect within {max:.1} m"));
        }
        for (n, p) in moves {
            cmd.push(Edit::Coord { node: n, coord: to_ll(p) });
        }
        pend.finish(&mut cmd);
        for n in delete {
            cmd.push(ds.delete_edit(Prim::Node(n)));
        }
        done.dedup();
        Ok(Output { command: cmd, select: Some(done) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;

    const D: f64 = 0.0001;

    fn apply(ds: &mut DataSet, out: Output) {
        ds.apply_all(out.command.edits);
    }

    fn shared(ds: &DataSet, a: WayIdx, b: WayIdx) -> Vec<NodeIdx> {
        ds.way(a).nodes.iter().copied().filter(|n| ds.way(b).nodes.contains(n)).collect()
    }

    #[test]
    fn crossing_ways_get_a_shared_node() {
        let mut b = B::new();
        let (a0, a1) = (b.point(0.0, -D), b.point(0.0, D));
        let (b0, b1) = (b.point(-D, 0.0), b.point(D, 0.0));
        let wa = b.way(&[a0, a1], &[("highway", "residential")]);
        let wb = b.way(&[b0, b1], &[("highway", "residential")]);
        let mut ds = b.done();
        let out = JoinCrossings.run(&mut ds, &[w(wa)], &Value::Null).unwrap();
        apply(&mut ds, out);
        let s = shared(&ds, wa, wb);
        assert_eq!(s.len(), 1);
        assert_eq!(ds.way(wa).nodes.len(), 3);
        assert_eq!(ds.way(wb).nodes.len(), 3);
        let c = ds.coord(s[0]);
        assert!(c.lat().abs() < 1e-7 && c.lon().abs() < 1e-7);
        assert!(JoinCrossings.run(&mut ds, &[w(wa)], &Value::Null).is_err());
    }

    #[test]
    fn a_way_of_one_node_has_no_loose_end() {
        let mut b = B::new();
        let a = b.point(0.0, 0.0);
        b.way(&[a], &[("highway", "residential")]);
        let ds = b.done();
        assert!(free_ends(&ds, &[n(a)]).next().is_none());
        assert!(Extend.check(&ds, &[n(a)]).is_err());
    }

    #[test]
    fn extend_reaches_the_next_way() {
        let mut b = B::new();
        let (a0, a1) = (b.point(0.0, -3.0 * D), b.point(0.0, -D));
        let (b0, b1) = (b.point(-D, 0.0), b.point(D, 0.0));
        let wa = b.way(&[a0, a1], &[("highway", "residential")]);
        let wb = b.way(&[b0, b1], &[("highway", "residential")]);
        let mut ds = b.done();
        let out = Extend.run(&mut ds, &[w(wa)], &Value::Null).unwrap();
        apply(&mut ds, out);
        assert_eq!(shared(&ds, wa, wb), vec![a1], "the bare end moved onto the road");
        assert!(ds.coord(a1).lon().abs() < 1e-7);
        assert_eq!(ds.way(wb).nodes, vec![b0, a1, b1]);
        let mut b = B::new();
        let (a0, a1) = (b.point(0.0, -3.0 * D), b.point(0.0, -D));
        let (b0, b1) = (b.point(-D, 0.0), b.point(D, 0.0));
        let wa = b.way(&[a0, a1], &[]);
        b.way(&[b0, b1], &[]);
        let mut ds = b.done();
        assert!(Extend.run(&mut ds, &[w(wa)], &serde_json::json!({"max": 1.0})).is_err());
    }

    #[test]
    fn trim_cuts_the_overshoot() {
        let mut b = B::new();
        let (a0, a1, a2) = (b.point(0.0, -3.0 * D), b.point(0.0, -D), b.point(0.0, D));
        let (b0, b1) = (b.point(-D, 0.0), b.point(D, 0.0));
        let wa = b.way(&[a0, a1, a2], &[("highway", "residential")]);
        let wb = b.way(&[b0, b1], &[("highway", "residential")]);
        let mut ds = b.done();
        let out = Trim.run(&mut ds, &[n(a2)], &Value::Null).unwrap();
        apply(&mut ds, out);
        let nodes = ds.way(wa).nodes.clone();
        assert_eq!(nodes.len(), 3);
        assert_eq!(&nodes[..2], &[a0, a1]);
        assert_eq!(shared(&ds, wa, wb), vec![nodes[2]]);
        assert!(!ds.node(a2).meta.is_live(), "the overshooting end is gone");
    }

    #[test]
    fn trim_cuts_the_overshoot_past_a_shared_node() {
        let mut b = B::new();
        let (a0, a1, a2) = (b.point(0.0, -3.0 * D), b.point(0.0, 0.0), b.point(0.0, D));
        let (b0, b1) = (b.point(-D, 0.0), b.point(D, 0.0));
        let wa = b.way(&[a0, a1, a2], &[("highway", "service")]);
        let wb = b.way(&[b0, a1, b1], &[("highway", "residential")]);
        let mut ds = b.done();
        let out = Trim.run(&mut ds, &[w(wa)], &Value::Null).unwrap();
        apply(&mut ds, out);
        assert_eq!(ds.way(wa).nodes, vec![a0, a1]);
        assert_eq!(ds.way(wb).nodes, vec![b0, a1, b1], "the road is left as it was");
        assert!(!ds.node(a2).meta.is_live(), "the overshooting end is gone");
        let mut b = B::new();
        let (a0, a1, a2) = (b.point(0.0, -3.0 * D), b.point(0.0, 0.0), b.point(0.0, D));
        let b0 = b.point(-D, 0.0);
        let wa = b.way(&[a0, a1, a2], &[("highway", "residential")]);
        b.way(&[b0, a1], &[("highway", "residential")]);
        let mut ds = b.done();
        assert!(Trim.run(&mut ds, &[w(wa)], &Value::Null).is_err());
    }

    #[test]
    fn connect_ends_moves_onto_the_way() {
        let mut b = B::new();
        let (a0, a1) = (b.point(0.0, -3.0 * D), b.point(0.0, -0.1 * D));
        let (b0, b1) = (b.point(-D, 0.0), b.point(D, 0.0));
        let wa = b.way(&[a0, a1], &[("highway", "residential")]);
        let wb = b.way(&[b0, b1], &[("highway", "residential")]);
        let mut ds = b.done();
        let out = ConnectEnds.run(&mut ds, &[w(wa)], &Value::Null).unwrap();
        apply(&mut ds, out);
        assert_eq!(ds.way(wb).nodes, vec![b0, a1, b1]);
        assert!(ds.coord(a1).lon().abs() < 1e-7, "moved onto the road, which stays straight");
        let mut b = B::new();
        let (a0, a1) = (b.point(0.0, -3.0 * D), b.point(0.0, -0.1 * D));
        let (b0, b1, b2) = (b.point(-D, 0.0), b.point(0.0, 0.0), b.point(D, 0.0));
        let wa = b.way(&[a0, a1], &[]);
        b.way(&[b0, b1, b2], &[]);
        let mut ds = b.done();
        let out = ConnectEnds.run(&mut ds, &[w(wa)], &Value::Null).unwrap();
        apply(&mut ds, out);
        assert_eq!(ds.way(wa).nodes, vec![a0, b1]);
        assert!(!ds.node(a1).meta.is_live());
    }

    #[test]
    fn connect_two_ends_facing_each_other() {
        let mut b = B::new();
        let (a0, a1) = (b.point(0.0, -3.0 * D), b.point(0.0, -0.05 * D));
        let (b0, b1) = (b.point(0.0, 3.0 * D), b.point(0.0, 0.05 * D));
        let wa = b.way(&[a0, a1], &[("highway", "path")]);
        let wb = b.way(&[b0, b1], &[("highway", "path")]);
        let mut ds = b.done();
        let out = ConnectEnds.run(&mut ds, &[w(wa), w(wb)], &Value::Null).unwrap();
        apply(&mut ds, out);
        let (ea, eb) = (*ds.way(wa).nodes.last().unwrap(), *ds.way(wb).nodes.last().unwrap());
        assert_eq!(ea, eb, "joined");
        assert!(ds.node(ea).meta.is_live());
    }
}
