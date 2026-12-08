pub type P = [f64; 2];

#[derive(Clone, Debug, PartialEq)]
pub struct Arm {
    pub line: Vec<P>,
    pub left: f64,
    pub right: f64,
}

pub const KERB_RADIUS: f64 = 1.0;
pub const FORK_ANGLE: f64 = 0.61;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub order: Vec<usize>,
    pub cuts: Vec<f64>,
    pub consumed: Vec<bool>,
    pub outline: Vec<P>,
    pub rims: Vec<Vec<P>>,
    pub patches: Vec<Vec<P>>,
}

use mapache_core::plane::{add, cross, dot, left_of, len, mul, sub};

pub use mapache_core::plane::length;

pub fn along(line: &[P], s: f64) -> (P, P) {
    mapache_core::plane::at_distance(line, &mapache_core::plane::cumulative(line), s)
}

pub fn project(line: &[P], p: P) -> f64 {
    mapache_core::plane::nearest_on_line(line, p).map_or(0.0, |o| o.along)
}

pub fn offset(line: &[P], d: f64) -> Vec<P> {
    mapache_core::plane::offset(line, d, false, 4.0)
}

fn first_cross(a: &[P], b: &[P]) -> Option<(f64, f64, P)> {
    let mut best: Option<(f64, f64, P)> = None;
    let mut sa = 0.0;
    for wa in a.windows(2) {
        let va = sub(wa[1], wa[0]);
        let la = len(va);
        let mut sb = 0.0;
        for wb in b.windows(2) {
            let lb = len(sub(wb[1], wb[0]));
            if let Some((t, u)) = mapache_core::plane::line_crossing(wa[0], wa[1], wb[0], wb[1])
                && (-1e-9..=1.0 + 1e-9).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u)
            {
                let at = sa + t * la;
                if best.is_none_or(|x| at < x.0) {
                    best = Some((at, sb + u * lb, add(wa[0], mul(va, t))));
                }
            }
            sb += lb;
        }
        sa += la;
    }
    best
}

fn self_crossing(pts: &[P]) -> bool {
    let n = pts.len();
    for i in 0..n {
        let (a0, a1) = (pts[i], pts[(i + 1) % n]);
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if mapache_core::plane::segments_cross(a0, a1, pts[j], pts[(j + 1) % n]) {
                return true;
            }
        }
    }
    false
}

fn hull(mut pts: Vec<P>) -> Vec<P> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| len(sub(*a, *b)) < 1e-9);
    if pts.len() < 3 {
        return pts;
    }
    let mut lower: Vec<P> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(sub(lower[lower.len() - 1], lower[lower.len() - 2]), sub(p, lower[lower.len() - 2])) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<P> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(sub(upper[upper.len() - 1], upper[upper.len() - 2]), sub(p, upper[upper.len() - 2])) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

fn on_a_road(arms: &[Arm], cuts: &[f64], p: P) -> bool {
    arms.iter().zip(cuts).any(|(a, &c)| {
        let s = project(&a.line, p);
        if s <= c + 0.1 || s >= length(&a.line) {
            return false;
        }
        let (q, d) = along(&a.line, s);
        let x = cross(d, sub(p, q));
        x < a.left - 0.3 && x > -a.right + 0.3
    })
}

struct Corner {
    at: P,
    a: (P, f64),
    b: (P, f64),
}

pub fn shape(arms: &[Arm]) -> Shape {
    let n = arms.len();
    let mut out = Shape { order: (0..n).collect(), cuts: vec![0.0; n], consumed: vec![false; n], ..Default::default() };
    if n < 3 {
        return out;
    }
    let lens: Vec<f64> = arms.iter().map(|a| length(&a.line)).collect();
    let reach = lens.iter().copied().fold(f64::MAX, f64::min).clamp(0.5, 15.0);
    let mid = mul(arms.iter().fold([0.0, 0.0], |s, a| add(s, a.line[0])), 1.0 / n as f64);
    let angle = |i: usize| {
        let (p, _) = along(&arms[i].line, reach);
        let v = sub(p, mid);
        v[1].atan2(v[0])
    };
    out.order.sort_by(|&i, &j| angle(i).total_cmp(&angle(j)));
    let widest = arms.iter().map(|a| a.left + a.right).fold(0.0, f64::max);
    let max_cut = 2.5 * widest + 5.0;
    let edges: Vec<(Vec<P>, Vec<P>)> = arms.iter().map(|a| (offset(&a.line, a.left), offset(&a.line, -a.right))).collect();
    let dir = |i: usize| along(&arms[i].line, reach).1;
    let near = |a: usize, b: usize| {
        let gap = len(sub(arms[a].line[0], arms[b].line[0]));
        dot(dir(a), dir(b)) > FORK_ANGLE.cos() && gap < (arms[a].left + arms[a].right + arms[b].left + arms[b].right) / 2.0
    };
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for &i in &out.order {
        match groups.last_mut() {
            Some(g) if near(*g.last().unwrap(), i) => g.push(i),
            _ => groups.push(vec![i]),
        }
    }
    if groups.len() > 1 && near(*groups.last().unwrap().last().unwrap(), groups[0][0]) {
        let last = groups.pop().unwrap();
        let first = std::mem::take(&mut groups[0]);
        groups[0] = last.into_iter().chain(first).collect();
    }
    let m = groups.len();
    if m < 2 {
        return out;
    }
    let first_of = |k: usize| groups[k][0];
    let last_of = |k: usize| *groups[k].last().unwrap();
    let corners: Vec<Option<Corner>> = (0..m)
        .map(|k| {
            let (a, b) = (last_of(k), first_of((k + 1) % m));
            let (sa, sb, at) = first_cross(&edges[a].0, &edges[b].1)?;
            if sa > max_cut || sb > max_cut {
                return None;
            }
            let (_, ua) = along(&edges[a].0, sa);
            let (_, ub) = along(&edges[b].1, sb);
            let phi = dot(ua, ub).clamp(-1.0, 1.0).acos();
            let t = (KERB_RADIUS / (phi / 2.0).tan().max(1e-6)).min(2.0 * KERB_RADIUS);
            Some(Corner { at, a: (along(&edges[a].0, sa + t).0, sa + t), b: (along(&edges[b].1, sb + t).0, sb + t) })
        })
        .collect();
    for k in 0..m {
        let mut c: f64 = 0.0;
        if let Some(x) = &corners[k] {
            c = c.max(project(&arms[last_of(k)].line, x.a.0));
        }
        if let Some(x) = &corners[(k + m - 1) % m] {
            c = c.max(project(&arms[first_of(k)].line, x.b.0));
        }
        for &i in &groups[k] {
            out.cuts[i] = c.min(max_cut);
            if out.cuts[i] >= lens[i] - 0.05 {
                out.consumed[i] = true;
            }
        }
    }
    if out.cuts.iter().all(|&c| c < 0.05) {
        return out;
    }
    let ends = |i: usize| {
        let (p, d) = along(&arms[i].line, out.cuts[i]);
        (add(p, mul(left_of(d), -arms[i].right)), add(p, mul(left_of(d), arms[i].left)))
    };
    for (k, c) in corners.iter().enumerate() {
        let (a, b) = (last_of(k), first_of((k + 1) % m));
        let (_, la) = ends(a);
        let (rb, _) = ends(b);
        let rim = match c {
            None if on_a_road(arms, &out.cuts, mul(add(la, rb), 0.5)) => vec![],
            None => vec![la, rb],
            Some(c) => {
                let mut rim = vec![la];
                if out.cuts[a] > project(&arms[a].line, c.a.0) + 0.01 {
                    rim.push(c.a.0);
                }
                for i in 1..8 {
                    let t = i as f64 / 8.0;
                    let p = mapache_core::plane::bezier2(c.a.0, c.at, c.b.0, t);
                    rim.push(p);
                }
                if out.cuts[b] > project(&arms[b].line, c.b.0) + 0.01 {
                    rim.push(c.b.0);
                }
                rim.push(rb);
                rim
            }
        };
        out.rims.push(rim);
    }
    let mut outline: Vec<P> = Vec::new();
    for (k, rim) in out.rims.iter().enumerate() {
        outline.push(ends(first_of(k)).0);
        outline.push(ends(last_of(k)).1);
        if rim.len() > 2 {
            outline.extend_from_slice(&rim[1..rim.len() - 1]);
        }
    }
    outline.dedup_by(|a, b| len(sub(*a, *b)) < 1e-6);
    if outline.len() >= 3 && self_crossing(&outline) {
        outline = hull(out.order.iter().flat_map(|&i| {
            let (r, l) = ends(i);
            [r, l]
        }).collect());
    }
    out.outline = outline;
    for g in groups.iter().filter(|g| g.len() > 1) {
        out.patches.push(hull(g.iter().flat_map(|&i| {
            let (r, l) = ends(i);
            [r, l]
        }).collect()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arm(angle_deg: f64, length: f64, half: f64) -> Arm {
        let a = angle_deg.to_radians();
        Arm { line: vec![[0.0, 0.0], [a.cos() * length, a.sin() * length]], left: half, right: half }
    }

    fn check(arms: &[Arm], s: &Shape) {
        assert!(!self_crossing(&s.outline), "outline crosses itself: {:?}", s.outline);
        let area: f64 = (0..s.outline.len()).map(|i| cross(s.outline[i], s.outline[(i + 1) % s.outline.len()])).sum::<f64>() / 2.0;
        assert!(area > 0.0, "outline not counter-clockwise ({area})");
        for (i, a) in arms.iter().enumerate() {
            let (p, d) = along(&a.line, s.cuts[i]);
            for q in [add(p, mul(left_of(d), a.left)), add(p, mul(left_of(d), -a.right))] {
                assert!(s.outline.iter().any(|o| len(sub(*o, q)) < 1e-6), "arm {i}'s end {q:?} not in the outline");
            }
        }
    }

    #[test]
    fn a_point_on_a_road_past_its_cut() {
        let arms = [arm(0.0, 50.0, 4.0)];
        assert!(on_a_road(&arms, &[5.0], [10.0, 2.0]));
        assert!(!on_a_road(&arms, &[5.0], [3.0, 2.0]));
        assert!(!on_a_road(&arms, &[5.0], [10.0, 5.0]));
        assert!(!on_a_road(&arms, &[5.0], [10.0, -3.9]));
    }

    #[test]
    fn along_a_vertex_goes_on_the_next_way() {
        let line = [[0.0, 0.0], [3.0, 0.0], [3.0, 4.0]];
        let (p, d) = along(&line, 3.0);
        assert!(len(sub(p, [3.0, 0.0])) < 1e-9 && len(sub(d, [0.0, 1.0])) < 1e-9, "{p:?} {d:?}");
        let (_, d) = along(&line, 2.5);
        assert!(len(sub(d, [1.0, 0.0])) < 1e-9);
        let (p, _) = along(&line, 9.0);
        assert!(len(sub(p, [3.0, 6.0])) < 1e-9);
    }

    #[test]
    fn a_cross_of_equal_roads() {
        let arms: Vec<Arm> = [0.0, 90.0, 180.0, 270.0].iter().map(|&a| arm(a, 50.0, 3.0)).collect();
        let s = shape(&arms);
        check(&arms, &s);
        for c in &s.cuts {
            assert!((c - (3.0 + KERB_RADIUS)).abs() < 1e-6, "{c}");
        }
        assert_eq!(s.rims.iter().filter(|r| r.len() > 2).count(), 4);
    }

    #[test]
    fn a_tee_cuts_the_road_going_on_too() {
        let arms = vec![arm(0.0, 50.0, 4.0), arm(180.0, 50.0, 4.0), arm(90.0, 50.0, 3.0)];
        let s = shape(&arms);
        check(&arms, &s);
        assert!((s.cuts[0] - (3.0 + KERB_RADIUS)).abs() < 1e-6);
        assert!((s.cuts[2] - (4.0 + KERB_RADIUS)).abs() < 1e-6);
        let k = s.order.iter().position(|&i| i == 1).unwrap();
        assert_eq!(s.rims[k].len(), 2);
    }

    #[test]
    fn the_order_holds_by_a_kink_at_the_node() {
        let mut arms: Vec<Arm> = [0.0, 90.0, 180.0, 270.0].iter().map(|&a| arm(a, 50.0, 3.0)).collect();
        let before = shape(&arms).order;
        arms[1].line.insert(1, [0.3, 0.1]);
        assert_eq!(shape(&arms).order, before);
    }

    #[test]
    fn a_slanted_meet_stays_small() {
        let arms = vec![arm(0.0, 60.0, 3.5), arm(180.0, 60.0, 3.5), arm(40.0, 60.0, 3.0)];
        let s = shape(&arms);
        check(&arms, &s);
        assert!(s.cuts.iter().all(|&c| c <= 2.5 * 7.0 + 5.0 + 1e-9));
    }

    #[test]
    fn a_fork_has_no_corner_between_its_branches() {
        let arms = vec![arm(180.0, 60.0, 4.8), arm(7.5, 60.0, 3.2), arm(-7.5, 60.0, 1.6)];
        let s = shape(&arms);
        assert!(s.cuts.iter().all(|&c| c < 0.05), "{:?}", s.cuts);
        assert!(s.outline.is_empty());
    }

    #[test]
    fn a_fork_at_a_junction_is_one_direction() {
        let arms = vec![arm(270.0, 60.0, 4.8), arm(97.5, 60.0, 3.2), arm(82.5, 60.0, 1.6), arm(0.0, 60.0, 3.0)];
        let s = shape(&arms);
        assert!((s.cuts[1] - s.cuts[2]).abs() < 1e-9);
        assert_eq!(s.rims.len(), 3);
        assert!(!self_crossing(&s.outline));
    }

    #[test]
    fn a_short_road_between_two_close_junctions_is_consumed() {
        let arms = vec![arm(0.0, 4.0, 3.0), arm(90.0, 50.0, 3.0), arm(180.0, 50.0, 3.0), arm(270.0, 50.0, 3.0)];
        let s = shape(&arms);
        assert!(s.consumed[0]);
        assert!(!s.consumed[1]);
    }

    #[test]
    fn arms_need_not_start_together() {
        let at = |x: f64, a: f64| {
            let r = a.to_radians();
            Arm { line: vec![[x, 0.0], [x + r.cos() * 50.0, r.sin() * 50.0]], left: 3.0, right: 3.0 }
        };
        let arms = vec![at(0.0, 180.0), at(0.0, 90.0), at(0.0, 270.0), at(10.0, 0.0), at(10.0, 90.0), at(10.0, 270.0)];
        let s = shape(&arms);
        check(&arms, &s);
    }

    #[test]
    fn offsets_and_projections() {
        let l = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        let o = offset(&l, 1.0);
        assert!((o[1][0] - 9.0).abs() < 1e-9 && (o[1][1] - 1.0).abs() < 1e-9);
        assert!((project(&l, [10.5, 4.0]) - 14.0).abs() < 1e-9);
        assert!((along(&l, 15.0).0[1] - 5.0).abs() < 1e-9);
    }
}
