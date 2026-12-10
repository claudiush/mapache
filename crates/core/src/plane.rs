pub type P = [f64; 2];

pub fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn mul(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k]
}

pub fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}

pub fn unit(a: P) -> Option<P> {
    let l = len(a);
    (l > 1e-12).then(|| mul(a, 1.0 / l))
}

pub fn clip_half(poly: &[P], f: impl Fn(P) -> f64) -> Vec<P> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let (fa, fb) = (f(a), f(b));
        if fa <= 1e-9 {
            out.push(a);
        }
        if (fa < -1e-9 && fb > 1e-9) || (fa > 1e-9 && fb < -1e-9) {
            let (p, q, fp, fq) = if (a[0], a[1]) <= (b[0], b[1]) { (a, b, fa, fb) } else { (b, a, fb, fa) };
            let t = fp / (fp - fq);
            out.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
        }
    }
    out
}

pub fn rotate(p: P, about: P, radians: f64) -> P {
    let (s, c) = radians.sin_cos();
    let (x, y) = (p[0] - about[0], p[1] - about[1]);
    [about[0] + x * c - y * s, about[1] + x * s + y * c]
}

pub fn left_of(d: P) -> P {
    [-d[1], d[0]]
}

pub fn right_of(d: P) -> P {
    [d[1], -d[0]]
}

pub fn ring_contains(ring: &[P], p: P) -> bool {
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if p[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

pub fn signed_area(ring: &[P]) -> f64 {
    let n = ring.len();
    (0..n).map(|i| {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        a[0] * b[1] - b[0] * a[1]
    }).sum::<f64>()
        / 2.0
}

pub fn closest_on_segment(p: P, a: P, b: P) -> (f64, P) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (t, [a[0] + dx * t, a[1] + dy * t])
}

pub fn segment_distance(p: P, a: P, b: P) -> f64 {
    let (_, q) = closest_on_segment(p, a, b);
    (p[0] - q[0]).hypot(p[1] - q[1])
}

pub fn line_crossing(a: P, b: P, c: P, d: P) -> Option<(f64, f64)> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() <= 1e-12 * r[0].hypot(r[1]) * s[0].hypot(s[1]) {
        return None;
    }
    let w = [c[0] - a[0], c[1] - a[1]];
    Some(((w[0] * s[1] - w[1] * s[0]) / den, (w[0] * r[1] - w[1] * r[0]) / den))
}

pub fn along(a: P, b: P, t: f64) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

pub fn segment_meets_box(a: P, b: P, lo: P, hi: P) -> bool {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for i in 0..2 {
        let d = b[i] - a[i];
        if d == 0.0 {
            if a[i] < lo[i] || a[i] > hi[i] {
                return false;
            }
            continue;
        }
        let (u, v) = ((lo[i] - a[i]) / d, (hi[i] - a[i]) / d);
        t0 = t0.max(u.min(v));
        t1 = t1.min(u.max(v));
        if t0 > t1 {
            return false;
        }
    }
    true
}

pub fn segments_cross(a: P, b: P, c: P, d: P) -> bool {
    const IN: f64 = 1e-9;
    line_crossing(a, b, c, d).is_some_and(|(t, u)| t > IN && t < 1.0 - IN && u > IN && u < 1.0 - IN)
}

pub fn offset(line: &[P], d: f64, closed: bool, max_miter: f64) -> Vec<P> {
    let n = line.len();
    if n < 2 {
        return line.to_vec();
    }
    let m = if closed { n } else { n - 1 };
    let normals: Vec<Option<P>> = (0..m)
        .map(|j| {
            let (a, b) = (line[j], line[(j + 1) % n]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = dx.hypot(dy);
            (l > 1e-9).then(|| [-dy / l, dx / l])
        })
        .collect();
    (0..n)
        .map(|i| {
            let before = (1..=m).map_while(|k| if closed { Some((i + m - k) % m) } else { i.checked_sub(k) }).find_map(|j| normals[j]);
            let after = (0..m).map_while(|k| if closed { Some((i + k) % m) } else { (i + k < m).then_some(i + k) }).find_map(|j| normals[j]);
            let v = match (before, after) {
                (Some(a), Some(b)) => {
                    let s = [a[0] + b[0], a[1] + b[1]];
                    let l = s[0].hypot(s[1]);
                    if l < 1e-9 {
                        a
                    } else {
                        let k = (2.0 / l).min(max_miter) / l;
                        [s[0] * k, s[1] * k]
                    }
                }
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => [0.0, 0.0],
            };
            [line[i][0] + v[0] * d, line[i][1] + v[1] * d]
        })
        .collect()
}

pub fn simplify(pts: &[P], tol: f64, keep: &mut [bool]) {
    let n = pts.len();
    if n == 0 {
        return;
    }
    keep[0] = true;
    keep[n - 1] = true;
    let anchors: Vec<usize> = (0..n).filter(|&i| keep[i]).collect();
    let mut stack: Vec<(usize, usize)> = anchors.windows(2).map(|w| (w[0], w[1])).collect();
    while let Some((a, b)) = stack.pop() {
        let (mut far, mut at) = (0.0, a);
        for i in a + 1..b {
            let d = segment_distance(pts[i], pts[a], pts[b]);
            if d > far {
                (far, at) = (d, i);
            }
        }
        if far > tol {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnLine {
    pub seg: usize,
    pub t: f64,
    pub at: P,
    pub dist: f64,
    pub along: f64,
    pub past_end: bool,
}

pub fn nearest_on_line(line: &[P], p: P) -> Option<OnLine> {
    let last = line.len().checked_sub(2)?;
    let mut best: Option<OnLine> = None;
    let mut along = 0.0;
    for (i, s) in line.windows(2).enumerate() {
        let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let (l2, len) = (dx * dx + dy * dy, dx.hypot(dy));
        let raw = if l2 > 0.0 { ((p[0] - s[0][0]) * dx + (p[1] - s[0][1]) * dy) / l2 } else { 0.0 };
        let t = raw.clamp(0.0, 1.0);
        let at = [s[0][0] + dx * t, s[0][1] + dy * t];
        let dist = (p[0] - at[0]).hypot(p[1] - at[1]);
        if best.is_none_or(|b| dist < b.dist) {
            best = Some(OnLine { seg: i, t, at, dist, along: along + len * t, past_end: (i == 0 && raw < 0.0) || (i == last && raw > 1.0) });
        }
        along += len;
    }
    best
}

pub fn cumulative(line: &[P]) -> Vec<f64> {
    let mut s = Vec::with_capacity(line.len());
    let mut d = 0.0;
    for (i, &p) in line.iter().enumerate() {
        if i > 0 {
            d += len(sub(p, line[i - 1]));
        }
        s.push(d);
    }
    s
}

pub fn length(line: &[P]) -> f64 {
    line.windows(2).map(|s| len(sub(s[1], s[0]))).sum()
}

pub fn at_distance(line: &[P], cum: &[f64], s: f64) -> (P, P) {
    let n = line.len();
    if n < 2 {
        return (line.first().copied().unwrap_or([0.0, 0.0]), [1.0, 0.0]);
    }
    let mut k = cum.partition_point(|&c| c <= s + 1e-6).clamp(1, n - 1) - 1;
    while k > 0 && cum[k + 1] - cum[k] < 1e-12 {
        k -= 1;
    }
    let v = sub(line[k + 1], line[k]);
    let d = unit(v).unwrap_or([1.0, 0.0]);
    (add(line[k], mul(d, s - cum[k])), d)
}

pub fn bezier2(a: P, c: P, b: P, t: f64) -> P {
    add(add(mul(a, (1.0 - t) * (1.0 - t)), mul(c, 2.0 * t * (1.0 - t))), mul(b, t * t))
}

pub fn fillet_reach(a: P, b: P, c: P, r: f64) -> Option<f64> {
    let (u, v) = (unit(sub(a, b))?, unit(sub(c, b))?);
    let half = dot(u, v).clamp(-1.0, 1.0).acos() / 2.0;
    let degree = 1f64.to_radians();
    (half < std::f64::consts::FRAC_PI_2 - degree / 2.0 && half > degree / 2.0).then(|| r / half.tan())
}

pub fn fillet_radius(a: P, b: P, c: P, d: f64) -> Option<f64> {
    fillet_reach(a, b, c, 1.0)?;
    let (u, v) = (unit(sub(a, b))?, unit(sub(c, b))?);
    let s = (dot(u, v).clamp(-1.0, 1.0).acos() / 2.0).sin();
    Some(d * s / (1.0 - s))
}

pub fn fillet(a: P, b: P, c: P, r: f64, sag: f64) -> Option<Vec<P>> {
    let (u, v) = (unit(sub(a, b))?, unit(sub(c, b))?);
    let sweep = std::f64::consts::PI - dot(u, v).clamp(-1.0, 1.0).acos();
    let step = 2.0 * (1.0 - (sag / r).min(1.0)).acos();
    let n = ((sweep / step.max(1e-6)).ceil() as usize).max(2);
    fillet_steps(a, b, c, r, n + n % 2)
}

pub fn fillet_steps(a: P, b: P, c: P, r: f64, n: usize) -> Option<Vec<P>> {
    let t = fillet_reach(a, b, c, r)?;
    let (u, v) = (unit(sub(a, b))?, unit(sub(c, b))?);
    let (start, end) = (add(b, mul(u, t)), add(b, mul(v, t)));
    let half = dot(u, v).clamp(-1.0, 1.0).acos() / 2.0;
    let centre = add(b, mul(unit(add(u, v))?, r / half.sin()));
    let sweep = std::f64::consts::PI - 2.0 * half;
    let n = n.max(1);
    let turn = if cross(sub(start, centre), sub(end, centre)) >= 0.0 { sweep } else { -sweep };
    Some((0..=n).map(|k| if k == n { end } else { rotate(start, centre, turn * k as f64 / n as f64) }).collect())
}

pub fn centroid(pts: &[P]) -> P {
    let n = pts.len().max(1) as f64;
    [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n]
}

pub fn triangulate<R: AsRef<[P]>>(rings: &[R]) -> Vec<u32> {
    let mut flat: Vec<f64> = Vec::new();
    let mut holes = Vec::new();
    for (k, r) in rings.iter().enumerate() {
        if k > 0 {
            holes.push(flat.len() / 2);
        }
        flat.extend(r.as_ref().iter().flatten());
    }
    earcutr::earcut(&flat, &holes, 2).map(|t| t.into_iter().map(|i| i as u32).collect()).unwrap_or_default()
}

pub fn triangles<R: AsRef<[P]>>(rings: &[R]) -> Vec<[P; 3]> {
    let Some(outer) = rings.first().filter(|r| r.as_ref().len() >= 3) else { return Vec::new() };
    let rings: Vec<&[P]> = std::iter::once(outer.as_ref()).chain(rings[1..].iter().map(AsRef::as_ref).filter(|r| r.len() >= 3)).collect();
    let pts: Vec<P> = rings.concat();
    triangulate(&rings)
        .chunks(3)
        .filter_map(|t| {
            let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            let cr = cross(sub(b, a), sub(c, a));
            if cr.abs() < 1e-9 {
                None
            } else if cr < 0.0 {
                Some([a, c, b])
            } else {
                Some([a, b, c])
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_segment_meets_a_box_through_it_not_past_its_corner() {
        let (lo, hi) = ([0.0, 0.0], [1.0, 1.0]);
        assert!(segment_meets_box([-1.0, 0.5], [2.0, 0.5], lo, hi), "across");
        assert!(segment_meets_box([0.5, 0.5], [0.6, 0.6], lo, hi), "inside");
        assert!(segment_meets_box([-1.0, 1.0], [2.0, 1.0], lo, hi), "along an edge");
        assert!(!segment_meets_box([-1.0, 0.5], [1.0, 2.5], lo, hi), "past the corner, the boxes overlapping");
        assert!(!segment_meets_box([2.0, 0.0], [2.0, 1.0], lo, hi), "beside it");
    }

    #[test]
    fn halves_meet_at_the_same_points() {
        let sq = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let f = |p: P| p[0] + 0.3 * p[1] - 0.7;
        let (left, right) = (clip_half(&sq, f), clip_half(&sq, |p| -f(p)));
        assert!((signed_area(&left) + signed_area(&right) - 1.0).abs() < 1e-12);
        let cuts = |v: &[P]| v.iter().filter(|p| f(**p).abs() < 1e-12).copied().collect::<Vec<_>>();
        let (mut a, mut b) = (cuts(&left), cuts(&right));
        a.sort_by(|x, y| x.partial_cmp(y).unwrap());
        b.sort_by(|x, y| x.partial_cmp(y).unwrap());
        assert_eq!(a.len(), 2);
        assert_eq!(a, b, "bit for bit");
        assert_eq!(clip_half(&sq, |p| p[0] - 1.0).len(), 4);
    }

    #[test]
    fn at_distance_along_and_past_the_ends() {
        let line = [[0.0, 0.0], [10.0, 0.0], [10.0, 0.0], [10.0, 5.0]];
        let cum = cumulative(&line);
        assert_eq!(length(&line), 15.0);
        assert_eq!(at_distance(&line, &cum, 4.0), ([4.0, 0.0], [1.0, 0.0]));
        assert_eq!(at_distance(&line, &cum, 10.0), ([10.0, 0.0], [0.0, 1.0]));
        assert_eq!(at_distance(&line, &cum, -2.0), ([-2.0, 0.0], [1.0, 0.0]));
        assert_eq!(at_distance(&line, &cum, 17.0), ([10.0, 7.0], [0.0, 1.0]));
    }

    #[test]
    fn triangles_of_a_square_with_a_hole() {
        let hole: Vec<P> = [[4.0, 4.0], [4.0, 6.0], [6.0, 6.0], [6.0, 4.0]].to_vec();
        let t = triangles(&[SQUARE.to_vec(), hole.clone()]);
        let area: f64 = t.iter().map(|t| cross(sub(t[1], t[0]), sub(t[2], t[0])) / 2.0).sum();
        assert!(t.iter().all(|t| cross(sub(t[1], t[0]), sub(t[2], t[0])) > 0.0), "counter-clockwise");
        assert!((area - 96.0).abs() < 1e-9, "{area}");
        assert_eq!(triangulate(&[SQUARE]).len(), 6, "two triangles, by index");
        assert!(triangles(&[&SQUARE[..2]]).is_empty());
        let l: [P; 6] = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
        let t = triangles(&[l]);
        assert_eq!(t.len(), 4);
        assert!((t.iter().map(|t| cross(sub(t[1], t[0]), sub(t[2], t[0])) / 2.0).sum::<f64>() - 3.0).abs() < 1e-9);
    }

    const SQUARE: [P; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];

    #[test]
    fn open_and_closed_rings_alike() {
        let closed = [SQUARE.as_slice(), &SQUARE[..1]].concat();
        for ring in [SQUARE.as_slice(), closed.as_slice()] {
            assert!(ring_contains(ring, [5.0, 5.0]) && !ring_contains(ring, [15.0, 5.0]) && !ring_contains(ring, [5.0, -1.0]));
            assert_eq!(signed_area(ring), 100.0, "counter-clockwise, the area itself");
        }
        let cw: Vec<P> = SQUARE.iter().rev().copied().collect();
        assert_eq!(signed_area(&cw), -100.0);
        assert!(!ring_contains(&SQUARE, [-1.0, 5.0]));
    }

    #[test]
    fn segments() {
        assert_eq!(closest_on_segment([5.0, 3.0], [0.0, 0.0], [10.0, 0.0]), (0.5, [5.0, 0.0]));
        assert_eq!(segment_distance([13.0, 4.0], [0.0, 0.0], [10.0, 0.0]), 5.0, "past the end: to the end");
        assert_eq!(segment_distance([3.0, 4.0], [0.0, 0.0], [0.0, 0.0]), 5.0, "no length: to the point");
        assert_eq!(centroid(&SQUARE), [5.0, 5.0]);
    }

    fn near(a: P, b: P) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn nearest_places_on_a_line() {
        let line = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        let n = nearest_on_line(&line, [12.0, 4.0]).unwrap();
        assert_eq!((n.seg, n.at, n.dist, n.along, n.past_end), (1, [10.0, 4.0], 2.0, 14.0, false));
        let n = nearest_on_line(&line, [-3.0, 4.0]).unwrap();
        assert_eq!((n.seg, n.at, n.dist, n.along, n.past_end), (0, [0.0, 0.0], 5.0, 0.0, true), "past the start");
        assert!(nearest_on_line(&line, [10.0, 13.0]).unwrap().past_end, "past the end");
        assert!(nearest_on_line(&line[..1], [0.0, 0.0]).is_none());
    }

    #[test]
    fn crossings() {
        let (a, b) = ([0.0, 0.0], [10.0, 0.0]);
        assert_eq!(line_crossing(a, b, [5.0, -5.0], [5.0, 5.0]), Some((0.5, 0.5)));
        assert_eq!(line_crossing(a, b, [20.0, -5.0], [20.0, 5.0]), Some((2.0, 0.5)), "the lines, past the segment");
        assert_eq!(line_crossing(a, b, [0.0, 1.0], [10.0, 1.0]), None, "parallel");
        assert_eq!(line_crossing(a, a, [5.0, -5.0], [5.0, 5.0]), None, "no length");
        assert!(line_crossing([0.0, 0.0], [1e-6, 0.0], [5e-7, -1e-6], [5e-7, 1e-6]).is_some());
        assert!(segments_cross(a, b, [5.0, -5.0], [5.0, 5.0]));
        assert!(!segments_cross(a, b, [5.0, 0.0], [5.0, 5.0]), "one ends on the other");
        assert!(!segments_cross(a, b, [10.0, 0.0], [10.0, 5.0]), "touching at an end");
        assert!(!segments_cross(a, b, [2.0, 0.0], [8.0, 0.0]), "along each other");
        assert_eq!(along(a, b, 0.25), [2.5, 0.0]);
    }

    #[test]
    fn simplifying() {
        let kept = |pts: &[P], tol: f64, anchors: &[usize]| {
            let mut keep = vec![false; pts.len()];
            anchors.iter().for_each(|&i| keep[i] = true);
            simplify(pts, tol, &mut keep);
            (0..pts.len()).filter(|&i| keep[i]).collect::<Vec<_>>()
        };
        let zigzag = [[0.0, 0.0], [10.0, 0.5], [20.0, 0.0], [30.0, 5.0], [40.0, 0.0]];
        assert_eq!(kept(&zigzag, 1.0, &[]), vec![0, 2, 3, 4], "the small wiggle goes, the big one stays");
        assert_eq!(kept(&zigzag, 1.0, &[1]), vec![0, 1, 2, 3, 4], "an anchor stays");
        assert_eq!(kept(&zigzag, 10.0, &[]), vec![0, 4]);
        assert_eq!(kept(&[[0.0, 0.0], [100.0, 0.0], [10.0, 0.0]], 3.0, &[]), vec![0, 1, 2]);
        assert_eq!(kept(&[[0.0, 0.0], [10.0, 0.0], [10.0, 0.2], [10.0, 10.0], [0.0, 0.0]], 1.0, &[]), vec![0, 1, 3, 4]);
    }

    #[test]
    fn offsets() {
        let o = offset(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], 1.0, false, 3.0);
        assert!(near(o[0], [0.0, 1.0]) && near(o[1], [9.0, 1.0]) && near(o[2], [9.0, 10.0]), "{o:?}");
        let o = offset(&[[0.0, 0.0], [10.0, 0.0], [10.0, 0.0], [10.0, 10.0]], 1.0, false, 3.0);
        assert!(near(o[1], [9.0, 1.0]) && near(o[2], [9.0, 1.0]), "{o:?}");
        let o = offset(&[[0.0, 0.0], [10.0, 0.0], [0.0, 0.1]], 1.0, false, 3.0);
        assert!((o[1][0] - 7.0).abs() < 1e-3 && o[1][1].abs() < 0.05, "{o:?}");
        let o = offset(&[[0.0, 0.0], [10.0, 0.0], [0.0, 0.0]], 1.0, false, 3.0);
        assert!(near(o[1], [10.0, 1.0]), "{o:?}");
        let o = offset(&SQUARE, 1.0, true, 3.0);
        assert_eq!(o.len(), 4);
        assert!(near(o[0], [1.0, 1.0]) && near(o[2], [9.0, 9.0]), "{o:?}");
        assert_eq!(offset(&[[1.0, 2.0]], 1.0, false, 3.0), vec![[1.0, 2.0]]);
    }
    #[test]
    fn fillets() {
        let (a, b, c) = ([0.0, 20.0], [0.0, 0.0], [20.0, 0.0]);
        assert!((fillet_reach(a, b, c, 5.0).unwrap() - 5.0).abs() < 1e-9);
        let arc = fillet(a, b, c, 5.0, 0.1).unwrap();
        assert!(near(arc[0], [0.0, 5.0]) && near(arc[arc.len() - 1], [5.0, 0.0]), "{arc:?}");
        assert!(arc.len() % 2 == 1 && arc.len() >= 5, "an even number of steps: {}", arc.len());
        let mid = arc[arc.len() / 2];
        assert!((mid[0] - mid[1]).abs() < 1e-9, "{mid:?}");
        assert!(arc.iter().all(|&p| (len(sub(p, [5.0, 5.0])) - 5.0).abs() < 1e-9));
        assert!(arc.windows(2).all(|s| 5.0 - len(sub(mul(add(s[0], s[1]), 0.5), [5.0, 5.0])) <= 0.1));
        let back = fillet(c, b, a, 5.0, 0.1).unwrap();
        assert!(near(back[0], arc[arc.len() - 1]) && near(back[back.len() / 2], mid));
        let six = fillet_steps(a, b, c, 5.0, 6).unwrap();
        assert!(six.len() == 7 && near(six[0], arc[0]) && near(six[6], arc[arc.len() - 1]) && near(six[3], mid));
        assert!(fillet_reach([0.0, 20.0], b, [20.0, 10.0], 5.0).unwrap() > 5.0);
        let r = fillet_radius(a, b, c, 2.0).unwrap();
        assert!((r * 2f64.sqrt() - r - 2.0).abs() < 1e-9, "{r}");
        let mid = fillet(a, b, c, r, 0.1).unwrap();
        assert!((len(mid[mid.len() / 2]) - 2.0).abs() < 1e-9);
        assert_eq!(fillet_reach([-10.0, 0.0], b, c, 5.0), None);
        assert_eq!(fillet_reach([10.0, 0.0], b, c, 5.0), None);
    }
}
