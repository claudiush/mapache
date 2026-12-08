use mapache_core::{plane, Command, DataSet, Edit, LatLon, NodeIdx, Prim, WayIdx};
use mapache_tools::{Category, Output, Tool, ToolInfo};
use serde_json::Value;

use crate::crossings::{local, meters, offset, road_width};
use crate::tags::{self, Presence, LEFT, RIGHT};

pub const BEYOND_KERB: f64 = 1.5;

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub beyond: f64,
    pub buildings: f64,
    pub dead_end: f64,
    pub snap: f64,
}

impl Default for Shape {
    fn default() -> Self {
        Shape { beyond: BEYOND_KERB, buildings: BUILDING_CLEARANCE, dead_end: 0.0, snap: 0.0 }
    }
}

impl Shape {
    pub fn from_params(params: &Value) -> Shape {
        let num = |k: &str, d: f64, lo: f64, hi: f64| params.get(k).and_then(Value::as_f64).map_or(d, |v| v.clamp(lo, hi));
        Shape {
            beyond: num("beyond_kerb", BEYOND_KERB, 0.3, 20.0),
            buildings: num("building_clearance", BUILDING_CLEARANCE, 0.0, 10.0),
            dead_end: num("min_dead_end", 0.0, 0.0, 500.0),
            snap: 0.0,
        }
    }

    pub fn cuts(&self, ds: &DataSet, w: WayIdx) -> bool {
        crate::cuts(ds, w) && !(self.dead_end > 0.0 && crate::generate::short_dead_end(ds, w, self.dead_end))
    }
}

pub fn offset_line(pts: &[LatLon], d: f64) -> Vec<LatLon> {
    if pts.len() < 2 {
        return Vec::new();
    }
    let o = pts[0];
    let xy: Vec<[f64; 2]> = pts.iter().map(|&p| local(o, p).into()).collect();
    mapache_core::plane::offset(&xy, d, false, 2.0).into_iter().map(|[x, y]| offset(o, x, y)).collect()
}

fn clearance(ds: &DataSet, w: WayIdx, n: NodeIdx, toward: NodeIdx, left: bool, own: f64, shape: &Shape) -> f64 {
    let out = crate::crossings::bearing(ds.coord(n), ds.coord(toward));
    if let Some((angle, x)) = crate::crossings::beside(ds, n, out, w, left, shape) {
        if angle > crate::crossings::WIDE {
            return 0.0;
        }
        if let Some(along) = crate::crossings::corner_along(angle, own, road_width(ds, x) / 2.0 + shape.beyond) {
            return along;
        }
    }
    let others = ds.parent_ways(n).into_iter().filter(|&o| o != w && shape.cuts(ds, o)).map(|o| road_width(ds, o) / 2.0).fold(0.0f64, f64::max);
    if others == 0.0 {
        0.0
    } else {
        others + shape.beyond
    }
}

pub struct DrawSidewalk;

impl Tool for DrawSidewalk {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "sidewalk_draw",
            icon: "footprints",
            name: "Draw a street's sidewalk apart",
            description: "Draw the sidewalk of a side of a street as its own way (highway=footway, footway=sidewalk), with crossings over the streets it meets, joined at the corners to sidewalks already there, and mark the street sidewalk:<side>=separate (params: way, side: left, right or both, offset: meters from the street's axis, default half its width + 1.5; crossings: false for none; building_clearance: meters kept from buildings, default 0.5; crossing_setback: meters from the crossed street's curb to the crossing, default 2)",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, _: &DataSet, _: &[Prim]) -> Result<(), String> {
        Ok(())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        let w = mapache_tools::way_param(ds, sel, params, "way", "Select a street")?;
        if !crate::is_street(ds, w) {
            return Err("Not a street that can have sidewalks".into());
        }
        let which: Vec<usize> = match params.get("side").and_then(Value::as_str).unwrap_or("both") {
            "left" => vec![LEFT],
            "right" => vec![RIGHT],
            "both" => vec![LEFT, RIGHT],
            s => return Err(format!("side must be left, right or both, not {s}")),
        };
        let offset = params.get("offset").and_then(Value::as_f64).map(|o| o.clamp(road_width(ds, w) / 2.0 + 0.3, 40.0));
        let with_crossings = params.get("crossings").and_then(Value::as_bool).unwrap_or(true);
        let shape = Shape { snap: 3.0, ..Shape::from_params(params) };
        let setback = params.get("crossing_setback").and_then(Value::as_f64).map_or(crate::crossings::SETBACK, |v| v.clamp(0.5, 20.0));
        if ds.way(w).nodes.len() < 2 || ds.way(w).is_closed() {
            return Err("Only open streets can get a sidewalk drawn apart".into());
        }
        let mut all = Command::new("Draw a sidewalk apart");
        let mut steps: Vec<Vec<Edit>> = Vec::new();
        let trial = ds.trial_start();
        if with_crossings {
            let sides_now = tags::read(ds, w);
            let drawn: Vec<usize> = which.iter().copied().filter(|&i| sides_now[i].presence != Presence::Separate).collect();
            crossings_on_sides(ds, &mut all, &mut steps, w, &drawn, &shape, setback, offset);
        }
        let mut cmd = Command::new("Draw a sidewalk apart");
        let mut sides = tags::read(ds, w);
        let mut made = Vec::new();
        let mut pending = Pending::default();
        for i in which {
            if sides[i].presence == Presence::Separate {
                continue;
            }
            match draw_side(ds, &mut cmd, &mut pending, w, i, &sides[i], offset, &shape) {
                Ok(ways) => made.extend(ways.into_iter().map(Prim::Way)),
                Err(e) => {
                    crate::generate::rollback(ds, steps, trial);
                    return Err(e);
                }
            }
            sides[i] = tags::Side { presence: Presence::Separate, ..Default::default() };
        }
        pending.finish(&mut cmd);
        let changes = tags::write(ds, w, &sides);
        if !changes.is_empty() {
            let t = ds.tags_with(Prim::Way(w), changes.iter());
            cmd.push(Edit::Tags { prim: Prim::Way(w), tags: t });
        }
        if made.is_empty() {
            for inv in steps.into_iter().rev() {
                ds.apply_all(inv);
            }
            ds.trial_end(trial);
            return Ok(Output { command: cmd, select: Some(vec![Prim::Way(w)]) });
        }
        all.name = if made.len() > 1 { "Draw sidewalks apart".into() } else { "Draw a sidewalk apart".into() };
        crate::generate::apply(ds, &mut all, &mut steps, cmd);
        let made_ways: Vec<WayIdx> = made.iter().filter_map(|p| p.way()).collect();
        let mut corners_made = Vec::new();
        let junctions: Vec<NodeIdx> = ds.way(w).nodes.iter().copied().filter(|&n| ds.parent_ways(n).into_iter().any(|o| o != w && shape.cuts(ds, o))).collect();
        for j in junctions {
            let mut c = Command::new("");
            corners_made.extend(crate::generate::join_corners(ds, &mut c, j, &shape));
            crate::generate::apply(ds, &mut all, &mut steps, c);
        }
        let mut new_ways = made_ways.clone();
        new_ways.extend(corners_made);
        crate::generate::join_pedestrian(ds, &mut all, &mut steps, &[w], &new_ways);
        for inv in steps.into_iter().rev() {
            ds.apply_all(inv);
        }
        ds.trial_end(trial);
        Ok(Output { command: all, select: Some(vec![Prim::Way(w)]) })
    }
}

#[allow(clippy::too_many_arguments)]
fn crossings_on_sides(ds: &mut DataSet, all: &mut Command, steps: &mut Vec<Vec<Edit>>, w: WayIdx, sides: &[usize], shape: &Shape, setback: f64, offset: Option<f64>) {
    let offs: Vec<Vec<f64>> = [LEFT, RIGHT].iter().map(|&sd| if sides.contains(&sd) { side_offsets(ds, w, sd, offset, shape) } else { Vec::new() }).collect();
    if sides.is_empty() {
        return;
    }
    let ns = ds.way(w).nodes.clone();
    let mut todo: Vec<(NodeIdx, WayIdx, f64, [Option<f64>; 2])> = Vec::new();
    for (i, &j) in ns.iter().enumerate() {
        if !ds.parent_ways(j).into_iter().any(|o| o != w && shape.cuts(ds, o)) {
            continue;
        }
        let (a, b) = (ds.coord(ns[i.saturating_sub(1)]), ds.coord(ns[(i + 1).min(ns.len() - 1)]));
        let (dx, dy) = local(a, b);
        let dl = (dx * dx + dy * dy).sqrt().max(1e-9);
        for arm in mapache_mod_turns::junction::arms(ds, j) {
            if arm.way == w || !shape.cuts(ds, arm.way) {
                continue;
            }
            let r = arm.bearing.to_radians();
            let (vx, vy) = (r.sin(), r.cos());
            let cross = (dx * vy - dy * vx) / dl;
            if cross.abs() < 0.3 {
                continue;
            }
            let side = if cross > 0.0 { LEFT } else { RIGHT };
            if sides.contains(&side) {
                let mut ends = [None, None];
                let seg_offs = &offs[side];
                for (seg, other) in [(i.checked_sub(1), i.checked_sub(1)), (Some(i).filter(|&k| k + 1 < ns.len()), Some(i + 1))] {
                    let (Some(seg), Some(other)) = (seg, other) else { continue };
                    let Some(&d) = seg_offs.get(seg) else { continue };
                    let (bx, by) = local(ds.coord(j), ds.coord(ns[other]));
                    let left = vx * by - vy * bx > 0.0;
                    ends[if left { 0 } else { 1 }] = Some(d);
                }
                todo.push((j, arm.way, arm.bearing, ends));
            }
        }
    }
    for (j, way, bearing, ends) in todo {
        let arms = mapache_mod_turns::junction::arms(ds, j);
        let Some(arm) = arms.iter().find(|a| a.way == way && (a.bearing - bearing).abs() < 1.0) else { continue };
        if crate::crossings::find(ds, j, arm).is_some() {
            continue;
        }
        let mut c = Command::new("");
        crate::crossings::draw_unreviewed_at(ds, &mut c, j, &arms, arm, setback, shape, ends);
        crate::generate::apply(ds, all, steps, c);
    }
}

pub use mapache_tools::PendingWays as Pending;

pub const BUILDING_CLEARANCE: f64 = 0.5;

fn buildings_near(ds: &DataSet, line: &[LatLon], o: LatLon) -> Vec<Vec<plane::P>> {
    let b = mapache_core::BBox::around(line.iter().copied());
    let b = mapache_core::geodesy::grown(&b, 11.0);
    let plane = mapache_core::geodesy::Plane::new(o);
    ds.ways_in(&b).into_iter().filter(|&w| mapache_core::building::is_outline(ds, w)).map(|w| ds.way(w).nodes.iter().map(|&n| plane.to_plane(ds.coord(n))).collect()).collect()
}

fn dist_to_ring(ring: &[plane::P], p: plane::P) -> f64 {
    ring.windows(2).map(|s| plane::segment_distance(p, s[0], s[1])).fold(f64::MAX, f64::min)
}

fn offset_segments(street: &[LatLon], offs: &[f64], side: usize) -> Vec<LatLon> {
    if street.len() < 2 {
        return Vec::new();
    }
    let o = street[0];
    let xy: Vec<(f64, f64)> = street.iter().map(|&p| local(o, p)).collect();
    let sgn = if side == LEFT { 1.0 } else { -1.0 };
    let segs: Vec<((f64, f64), (f64, f64), (f64, f64))> = (0..xy.len() - 1)
        .map(|k| {
            let (a, b) = (xy[k], xy[k + 1]);
            let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(1e-9);
            let u = ((b.0 - a.0) / len, (b.1 - a.1) / len);
            let n = (-u.1 * sgn, u.0 * sgn);
            let d = offs[k];
            ((a.0 + n.0 * d, a.1 + n.1 * d), (b.0 + n.0 * d, b.1 + n.1 * d), u)
        })
        .collect();
    let mut out = vec![segs[0].0];
    for k in 1..segs.len() {
        let (prev, next) = (segs[k - 1], segs[k]);
        let cross = prev.2 .0 * next.2 .1 - prev.2 .1 * next.2 .0;
        if cross.abs() > 0.09 {
            let (dx, dy) = (next.0 .0 - prev.1 .0, next.0 .1 - prev.1 .1);
            let t = (dx * next.2 .1 - dy * next.2 .0) / cross;
            let p = (prev.1 .0 + prev.2 .0 * t, prev.1 .1 + prev.2 .1 * t);
            if t.abs() < 3.0 * offs[k - 1].max(offs[k]) {
                out.push(p);
                continue;
            }
        }
        if (offs[k - 1] - offs[k]).abs() < 0.05 {
            out.push(((prev.1 .0 + next.0 .0) / 2.0, (prev.1 .1 + next.0 .1) / 2.0));
        } else {
            out.push(prev.1);
            out.push(next.0);
        }
    }
    out.push(segs[segs.len() - 1].1);
    out.into_iter().map(|(x, y)| offset(o, x, y)).collect()
}

fn point_at(line: &[LatLon], along: f64) -> LatLon {
    let mut left = along.max(0.0);
    for k in 1..line.len() {
        let seg = meters(line[k - 1], line[k]);
        if seg >= left {
            let t = left / seg.max(1e-9);
            let (dx, dy) = local(line[k - 1], line[k]);
            return offset(line[k - 1], dx * t, dy * t);
        }
        left -= seg;
    }
    *line.last().unwrap()
}

struct Hit {
    along: f64,
    way: WayIdx,
    seg: usize,
    at: LatLon,
}

fn hits(ds: &DataSet, line: &[LatLon], street: WayIdx) -> Vec<Hit> {
    let b = mapache_core::BBox::around(line.iter().copied());
    let o = line[0];
    let xy: Vec<(f64, f64)> = line.iter().map(|&p| local(o, p)).collect();
    let mut cum = vec![0.0];
    for k in 1..line.len() {
        cum.push(cum[k - 1] + meters(line[k - 1], line[k]));
    }
    let mut out = Vec::new();
    for h in ds.ways_in(&b) {
        let hp = Prim::Way(h);
        if h == street || !ds.is_live(hp) || ds.tag(hp, "highway").is_none() || ds.tag(hp, "footway") == Some("crossing") || ds.tag(hp, "area") == Some("yes") {
            continue;
        }
        if mapache_core::filter::is_bridge(ds, hp) || mapache_core::filter::is_tunnel(ds, hp) {
            continue;
        }
        let hn = &ds.way(h).nodes;
        for j in 0..hn.len().saturating_sub(1) {
            let (p, q) = (local(o, ds.coord(hn[j])), local(o, ds.coord(hn[j + 1])));
            for k in 1..xy.len() {
                let (a, c) = (xy[k - 1], xy[k]);
                let r = (c.0 - a.0, c.1 - a.1);
                let Some((t, u)) = plane::line_crossing([a.0, a.1], [c.0, c.1], [p.0, p.1], [q.0, q.1]) else { continue };
                if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                    let seg = cum[k] - cum[k - 1];
                    out.push(Hit { along: cum[k - 1] + seg * t, way: h, seg: j, at: offset(o, a.0 + r.0 * t, a.1 + r.1 * t) });
                }
            }
        }
    }
    out.sort_by(|a, b| a.along.total_cmp(&b.along));
    out
}

fn hit_gap(ds: &DataSet, street: &[LatLon], h: &Hit, side: usize, shape: &Shape) -> (f64, f64, (f64, f64)) {
    let unit = |(x, y): (f64, f64)| {
        let l = (x * x + y * y).sqrt().max(1e-9);
        (x / l, y / l)
    };
    let o = h.at;
    let near = (1..street.len())
        .map(|k| {
            let (a, b) = (local(o, street[k - 1]), local(o, street[k]));
            let d = (b.0 - a.0, b.1 - a.1);
            let t = (-(a.0 * d.0 + a.1 * d.1) / (d.0 * d.0 + d.1 * d.1).max(1e-12)).clamp(0.0, 1.0);
            ((a.0 + d.0 * t).hypot(a.1 + d.1 * t), d)
        })
        .min_by(|x, y| x.0.total_cmp(&y.0));
    let Some((_, d)) = near else { return (0.0, 0.0, (1.0, 0.0)) };
    let u = unit(d);
    let hn = &ds.way(h.way).nodes;
    let mut v = unit(local(ds.coord(hn[h.seg]), ds.coord(hn[h.seg + 1])));
    let n_side = if side == LEFT { (-u.1, u.0) } else { (u.1, -u.0) };
    if v.0 * n_side.0 + v.1 * n_side.1 < 0.0 {
        v = (-v.0, -v.1);
    }
    let sin = (u.0 * v.1 - u.1 * v.0).abs().max(0.17);
    let reach = (road_width(ds, h.way) / 2.0 + shape.beyond) / sin;
    (reach, reach, u)
}

fn along_in(line: &[LatLon], from: f64, dist: f64, u: (f64, f64), back: bool) -> f64 {
    let cum = mapache_core::geodesy::cumulative(line);
    let total = cum.last().copied().unwrap_or(0.0);
    let (mut at, mut left) = (from.clamp(0.0, total), dist);
    let corners: Vec<f64> = if back { cum.iter().rev().copied().filter(|&c| c < at).collect() } else { cum.iter().copied().filter(|&c| c > at).collect() };
    for c in corners {
        let (a, b) = (point_at(line, at), point_at(line, c));
        let (dx, dy) = local(a, b);
        let gain = (dx * u.0 + dy * u.1) * if back { -1.0 } else { 1.0 };
        if gain > 1e-6 && left <= gain {
            return at + (c - at) * left / gain;
        }
        left -= gain.max(0.0);
        at = c;
    }
    if back { at - left } else { at + left }
}

#[allow(clippy::too_many_arguments)]
fn stretches_of(ds: &DataSet, w: WayIdx, ns: &[NodeIdx], line: &[LatLon], side: usize, d0: f64, d1: f64, shape: &Shape) -> Vec<(f64, f64)> {
    let total = mapache_core::geodesy::line_length(line);
    let (first, last) = (ns[0], ns[ns.len() - 1]);
    let ends = crossing_ends_near(ds, line);
    let over = |e: NodeIdx| -> Vec<WayIdx> {
        ds.ways_of(e)
            .filter(|&c| ds.tag(Prim::Way(c), "footway") == Some("crossing"))
            .flat_map(|c| ds.way(c).nodes.iter().flat_map(|&m| ds.ways_of(m)).filter(|&x| x != c && crate::is_street(ds, x)).collect::<Vec<_>>())
            .collect()
    };
    let nearest = |lo: f64, hi: f64, last: bool, cut: &dyn Fn(WayIdx) -> bool| -> Option<f64> {
        let c = ends.iter().filter(|(a, e)| *a > lo && *a < hi && over(*e).into_iter().any(|x| x != w && cut(x))).map(|e| e.0);
        if last { c.max_by(|a, b| a.total_cmp(b)) } else { c.min_by(|a, b| a.total_cmp(b)) }
    };
    let at_end = |n: NodeIdx| move |x: WayIdx| ds.way(x).nodes.contains(&n);
    let start_gap = clearance(ds, w, first, ns[1], side == LEFT, d0, shape);
    let end_gap = clearance(ds, w, last, ns[ns.len() - 2], side == RIGHT, d1, shape);
    let slack = shape.snap;
    let start_gap = if start_gap > 0.0 { nearest(0.0, start_gap + slack, true, &at_end(first)).unwrap_or(start_gap) } else { start_gap };
    let end_gap = if end_gap > 0.0 { nearest(total - end_gap - slack, total, false, &at_end(last)).map_or(end_gap, |a| total - a) } else { end_gap };
    let mut gaps: Vec<(f64, f64)> = vec![(f64::MIN, start_gap), (total - end_gap, f64::MAX)];
    let street: Vec<LatLon> = ns.iter().map(|&n| ds.coord(n)).collect();
    for h in hits(ds, line, w) {
        if shape.cuts(ds, h.way) {
            let (before, after, u) = hit_gap(ds, &street, &h, side, shape);
            let (b, a) = (along_in(line, h.along, before, u, true), along_in(line, h.along, after, u, false));
            let this = |x: WayIdx| x == h.way;
            let g0 = nearest(b - slack, h.along, true, &this).unwrap_or(b);
            let g1 = nearest(h.along, a + slack, false, &this).unwrap_or(a);
            gaps.push((g0, g1));
        }
    }
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut stretches: Vec<(f64, f64)> = Vec::new();
    let mut at = f64::MIN;
    for (g0, g1) in gaps {
        if g0 > at {
            stretches.push((at.max(0.0), g0.min(total)));
        }
        at = at.max(g1);
    }
    if at < total {
        stretches.push((at.max(0.0), total));
    }
    stretches
}

#[allow(clippy::too_many_arguments)]
fn stretch_offsets(ds: &DataSet, street: &[LatLon], asked_line: &[LatLon], side: usize, d: f64, min_off: f64, clearance: f64, stretches: &[(f64, f64)]) -> Vec<f64> {
    let segs = street.len().saturating_sub(1);
    if asked_line.len() != street.len() || segs == 0 {
        return vec![d; segs];
    }
    let o = street[0];
    let rings = buildings_near(ds, asked_line, o);
    if rings.is_empty() {
        return vec![d; segs];
    }
    let blocked = |q: (f64, f64)| rings.iter().any(|r| plane::ring_contains(r, q.into()) || dist_to_ring(r, q.into()) < clearance);
    let xy: Vec<(f64, f64)> = street.iter().map(|&p| local(o, p)).collect();
    let mut cum = vec![0.0];
    for k in 1..asked_line.len() {
        cum.push(cum[k - 1] + meters(asked_line[k - 1], asked_line[k]));
    }
    let clear = |k: usize, off: f64, a: f64, b: f64| {
        let (p, q) = (xy[k], xy[k + 1]);
        let len = ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt();
        if len < 1e-6 {
            return true;
        }
        let n = if side == LEFT { (-(q.1 - p.1) / len, (q.0 - p.0) / len) } else { ((q.1 - p.1) / len, -(q.0 - p.0) / len) };
        let steps = (len / 0.5).ceil().max(1.0) as usize;
        (0..=steps).all(|i| {
            let t = i as f64 / steps as f64;
            let here = cum[k] + (cum[k + 1] - cum[k]) * t;
            here < a || here > b || !blocked((p.0 + (q.0 - p.0) * t + n.0 * off, p.1 + (q.1 - p.1) * t + n.1 * off))
        })
    };
    let mut offs: Vec<Option<f64>> = vec![None; segs];
    for &(a, b) in stretches {
        let ks: Vec<usize> = (0..segs).filter(|&k| cum[k + 1] > a && cum[k] < b).collect();
        let mut off = d;
        while off > min_off && !ks.iter().all(|&k| clear(k, off, a, b)) {
            off -= 0.25;
        }
        let off = off.max(min_off).min(d);
        for k in ks {
            offs[k] = Some(offs[k].map_or(off, |o| o.min(off)));
        }
    }
    let mut out: Vec<f64> = Vec::with_capacity(segs);
    for k in 0..segs {
        let near = offs[k].or_else(|| (1..segs).find_map(|i| k.checked_sub(i).and_then(|j| offs[j]).or_else(|| offs.get(k + i).copied().flatten())));
        out.push(near.unwrap_or(d));
    }
    out
}

pub(crate) fn side_offsets(ds: &DataSet, w: WayIdx, side: usize, offset: Option<f64>, shape: &Shape) -> Vec<f64> {
    let ns = ds.way(w).nodes.clone();
    let pts: Vec<LatLon> = ns.iter().map(|&n| ds.coord(n)).collect();
    let asked = offset.unwrap_or(road_width(ds, w) / 2.0 + shape.beyond);
    if ns.len() < 2 {
        return Vec::new();
    }
    let asked_line = offset_line(&pts, if side == LEFT { asked } else { -asked });
    let asked_stretches = stretches_of(ds, w, &ns, &asked_line, side, asked, asked, shape);
    stretch_offsets(ds, &pts, &asked_line, side, asked, road_width(ds, w) / 2.0 + 0.5, shape.buildings, &asked_stretches)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_side(ds: &mut DataSet, cmd: &mut Command, pending: &mut Pending, w: WayIdx, side: usize, attrs: &tags::Side, offset: Option<f64>, shape: &Shape) -> Result<Vec<WayIdx>, String> {
    draw_side_except(ds, cmd, pending, w, side, attrs, offset, shape, &[])
}

#[allow(clippy::too_many_arguments)]
pub fn draw_side_except(ds: &mut DataSet, cmd: &mut Command, pending: &mut Pending, w: WayIdx, side: usize, attrs: &tags::Side, offset: Option<f64>, shape: &Shape, covered: &[(f64, f64)]) -> Result<Vec<WayIdx>, String> {
    let ns = ds.way(w).nodes.clone();
    if ns.len() < 2 || ds.way(w).is_closed() {
        return Err("Only open streets can get a sidewalk drawn apart".into());
    }
    let pts: Vec<LatLon> = ns.iter().map(|&n| ds.coord(n)).collect();
    let offs = side_offsets(ds, w, side, offset, shape);
    let line = offset_segments(&pts, &offs, side);
    let mut stretches = stretches_of(ds, w, &ns, &line, side, offs[0], offs[offs.len() - 1], shape);
    if !covered.is_empty() {
        stretches.retain(|&(a, b)| {
            let (x, y) = (crate::along_road(ds, w, point_at(&line, a)), crate::along_road(ds, w, point_at(&line, b)));
            let (x, y) = (x.min(y), x.max(y));
            let mut spans: Vec<(f64, f64)> = covered.iter().map(|&(c, d)| (c.max(x), d.min(y))).filter(|(c, d)| d > c).collect();
            spans.sort_by(|p, q| p.0.total_cmp(&q.0));
            let (mut sum, mut end) = (0.0, f64::MIN);
            for (c, d) in spans {
                sum += (d - c.max(end)).max(0.0);
                end = end.max(d);
            }
            sum < 0.5 * (y - x)
        });
    }
    let all = hits(ds, &line, w);
    let shared: Vec<&Hit> = all.iter().filter(|h| !shape.cuts(ds, h.way)).collect();
    let mut ends = crossing_ends_near(ds, &line);
    absorb(ds, cmd, &line, &mut ends);
    let mut cum = vec![0.0];
    for k in 1..line.len() {
        cum.push(cum[k - 1] + meters(line[k - 1], line[k]));
    }
    let mut made = Vec::new();
    for (a, b) in stretches {
        if b - a < 3.0 {
            continue;
        }
        enum St {
            At(LatLon),
            Node(NodeIdx),
            Share(usize, Option<NodeIdx>),
        }
        let mut st: Vec<(f64, St)> = vec![(a, St::At(point_at(&line, a))), (b, St::At(point_at(&line, b)))];
        for k in 0..line.len() {
            if cum[k] > a && cum[k] < b {
                st.push((cum[k], St::At(line[k])));
            }
        }
        for &(along, n) in &ends {
            if along >= a - 0.5 && along <= b + 0.5 {
                st.push((along.clamp(a, b), St::Node(n)));
            }
        }
        for (i, h) in shared.iter().enumerate() {
            if h.along > a - 0.3 && h.along < b + 0.3 {
                st.push((h.along.clamp(a, b), St::Share(i, None)));
            }
        }
        st.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut kept: Vec<(f64, St)> = Vec::new();
        for (along, s) in st {
            if let Some(last) = kept.last_mut() {
                let gap = (along - last.0).abs();
                if gap < 1.0 {
                    match (&last.1, &s) {
                        (_, St::At(_)) => continue,
                        (St::At(_), _) => {
                            *last = (along, s);
                            continue;
                        }
                        (St::Node(n), St::Share(i, None)) | (St::Share(i, None), St::Node(n)) if gap < 0.3 => {
                            let (n, i) = (*n, *i);
                            *last = (along, St::Share(i, Some(n)));
                            continue;
                        }
                        _ => {}
                    }
                }
            }
            kept.push((along, s));
        }
        let mut nodes: Vec<NodeIdx> = Vec::new();
        for (_, s) in kept {
            let n = match s {
                St::Node(n) => n,
                St::At(p) => {
                    cmd.add_node(ds, p)
                }
                St::Share(i, given) => {
                    let h = shared[i];
                    let list = pending.nodes(ds, h.way);
                    let near = list.iter().copied().find(|&x| meters(ds.coord(x), h.at) < 0.7);
                    match near {
                        Some(x) => x,
                        None => {
                            let n = given.unwrap_or_else(|| {
                                cmd.add_node(ds, h.at)
                            });
                            let orig = &ds.way(h.way).nodes;
                            let (p, q) = (orig[h.seg], orig[h.seg + 1]);
                            pending.insert_between(ds, h.way, p, q, n);
                            n
                        }
                    }
                }
            };
            if nodes.last() != Some(&n) {
                nodes.push(n);
            }
        }
        if nodes.len() < 2 {
            continue;
        }
        let sw = cmd.add_way(ds, nodes);
        let t: Vec<(&str, Option<&str>)> = vec![
            ("highway", Some("footway")),
            ("footway", Some("sidewalk")),
            ("surface", attrs.surface.as_deref()),
            ("width", attrs.width.as_deref()),
            ("smoothness", attrs.smoothness.as_deref()),
        ];
        let tags = ds.tags_with(Prim::Way(sw), &t);
        cmd.push(Edit::Tags { prim: Prim::Way(sw), tags });
        made.push(sw);
    }
    Ok(made)
}

fn on_line(line: &[LatLon], p: LatLon) -> Option<(f64, f64)> {
    let mut cum = 0.0;
    let mut best: Option<(f64, f64)> = None;
    for k in 1..line.len() {
        let (a, c): (plane::P, plane::P) = (local(p, line[k - 1]).into(), local(p, line[k]).into());
        let (t, [x, y]) = plane::closest_on_segment([0.0; 2], a, c);
        let (dist, seg) = (x.hypot(y), (c[0] - a[0]).hypot(c[1] - a[1]));
        if best.is_none_or(|b| dist < b.0) {
            best = Some((dist, cum + seg * t));
        }
        cum += seg;
    }
    best
}

fn absorb(ds: &DataSet, cmd: &mut Command, line: &[LatLon], ends: &mut Vec<(f64, NodeIdx)>) {
    let b = mapache_core::BBox::around(line.iter().copied());
    for o in ds.ways_in(&b) {
        let op = Prim::Way(o);
        if !ds.is_live(op) || ds.tag(op, "footway") != Some("sidewalk") || ds.osm_id(op).id >= 0 {
            continue;
        }
        let ns = ds.way(o).nodes.clone();
        let joined = |n: NodeIdx| ds.ways_of(n).count() >= 2;
        if ns.len() < 2 || !joined(ns[0]) || !joined(ns[ns.len() - 1]) || !ns.iter().all(|&n| on_line(line, ds.coord(n)).is_some_and(|(d, _)| d < 1.0)) {
            continue;
        }
        cmd.push(ds.delete_edit(op));
        for (i, &n) in ns.iter().enumerate() {
            let end = i == 0 || i == ns.len() - 1;
            if end {
                if let Some((_, along)) = on_line(line, ds.coord(n)) {
                    ends.push((along, n));
                }
            } else if ds.ways_of(n).count() == 1 && ds.node(n).tags.is_empty() {
                cmd.push(ds.delete_edit(Prim::Node(n)));
            }
        }
    }
}

fn crossing_ends_near(ds: &DataSet, line: &[LatLon]) -> Vec<(f64, NodeIdx)> {
    let b = mapache_core::BBox::around(line.iter().copied());
    let b = mapache_core::geodesy::grown(&b, 5.0);
    let mut out = Vec::new();
    for cw in ds.ways_in(&b) {
        let cp = Prim::Way(cw);
        if !ds.is_live(cp) || ds.tag(cp, "footway") != Some("crossing") {
            continue;
        }
        let cn = &ds.way(cw).nodes;
        for &e in [cn[0], *cn.last().unwrap()].iter() {
            let on_sidewalk = ds.ways_of(e).into_iter().any(|o| o != cw && ds.tag(Prim::Way(o), "footway") == Some("sidewalk"));
            if on_sidewalk {
                continue;
            }
            if let Some((dist, along)) = on_line(line, ds.coord(e))
                && dist < 3.0
            {
                out.push((along, e));
            }
        }
    }
    out
}
