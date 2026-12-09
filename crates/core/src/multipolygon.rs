use crate::dataset::{DataSet, NodeIdx, Prim, RelIdx, WayIdx};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Rings {
    pub outer: Vec<Vec<NodeIdx>>,
    pub inner: Vec<Vec<NodeIdx>>,
    pub unclosed: Vec<WayIdx>,
}

pub fn is_multipolygon(ds: &DataSet, r: RelIdx) -> bool {
    matches!(ds.tag(Prim::Relation(r), "type"), Some("multipolygon" | "boundary"))
}

pub fn join(ds: &DataSet, ways: &[WayIdx]) -> (Vec<Vec<NodeIdx>>, Vec<WayIdx>) {
    let mut rings = Vec::new();
    let mut open: Vec<(WayIdx, Vec<NodeIdx>)> = Vec::new();
    for &w in ways {
        let nodes = ds.way(w).nodes.clone();
        if nodes.len() < 2 {
            continue;
        }
        if crate::is_ring(&nodes) {
            rings.push(nodes);
        } else {
            open.push((w, nodes));
        }
    }
    let mut unclosed = Vec::new();
    while let Some((w0, mut cur)) = open.pop() {
        let mut used = vec![w0];
        loop {
            if crate::is_ring(&cur) {
                rings.push(cur);
                break;
            }
            let end = *cur.last().unwrap();
            let start = cur[0];
            if let Some(i) = open.iter().position(|(_, n)| n[0] == end || *n.last().unwrap() == end) {
                let (w, mut n) = open.swap_remove(i);
                if n[0] != end {
                    n.reverse();
                }
                cur.extend_from_slice(&n[1..]);
                used.push(w);
            } else if let Some(i) = open.iter().position(|(_, n)| n[0] == start || *n.last().unwrap() == start) {
                let (w, mut n) = open.swap_remove(i);
                if *n.last().unwrap() != start {
                    n.reverse();
                }
                n.extend_from_slice(&cur[1..]);
                cur = n;
                used.push(w);
            } else {
                unclosed.extend(used);
                break;
            }
        }
    }
    let rings = rings.into_iter().flat_map(split_touching).collect();
    (rings, unclosed)
}

pub fn ends_pair_up(ds: &DataSet, ways: &[WayIdx]) -> bool {
    let mut odd: rustc_hash::FxHashSet<NodeIdx> = rustc_hash::FxHashSet::default();
    for &w in ways {
        let n = &ds.way(w).nodes;
        if n.len() < 2 || crate::is_ring(n) {
            continue;
        }
        for e in [n[0], n[n.len() - 1]] {
            if !odd.insert(e) {
                odd.remove(&e);
            }
        }
    }
    odd.is_empty()
}

pub fn rings_only(ds: &DataSet, ways: &[WayIdx]) -> Option<bool> {
    if !ways.iter().all(|&w| crate::is_ring(&ds.way(w).nodes)) {
        return None;
    }
    Some(ways.iter().any(|&w| !split_touching(ds.way(w).nodes.clone()).is_empty()))
}

fn split_touching(ring: Vec<NodeIdx>) -> Vec<Vec<NodeIdx>> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeIdx> = Vec::with_capacity(ring.len());
    let mut at: rustc_hash::FxHashMap<NodeIdx, usize> = rustc_hash::FxHashMap::default();
    for &n in &ring {
        if let Some(&j) = at.get(&n) {
            let mut piece = stack[j..].to_vec();
            piece.push(n);
            for m in &stack[j + 1..] {
                at.remove(m);
            }
            stack.truncate(j + 1);
            if piece.len() >= 4 {
                out.push(piece);
            }
        } else {
            at.insert(n, stack.len());
            stack.push(n);
        }
    }
    out
}

pub fn rings(ds: &DataSet, r: RelIdx) -> Rings {
    let mut outer_w = Vec::new();
    let mut inner_w = Vec::new();
    let mut unknown = Vec::new();
    for m in &ds.relation(r).members {
        let Prim::Way(w) = m.prim else { continue };
        if !ds.is_live(m.prim) {
            continue;
        }
        match ds.str(m.role) {
            "outer" => outer_w.push(w),
            "inner" => inner_w.push(w),
            _ => unknown.push(w),
        }
    }
    let (mut outer, mut un1) = join(ds, &outer_w);
    let (mut inner, un2) = join(ds, &inner_w);
    let (other, un3) = join(ds, &unknown);
    for ring in other {
        let inside = outer.iter().any(|o| ring_contains(ds, o, ds.coord(ring[0])));
        if inside {
            inner.push(ring);
        } else {
            outer.push(ring);
        }
    }
    un1.extend(un2);
    un1.extend(un3);
    Rings { outer, inner, unclosed: un1 }
}

pub fn ring_contains(ds: &DataSet, ring: &[NodeIdx], p: crate::LatLon) -> bool {
    crate::geo::ring_contains(&ds.placed(ring), p)
}

pub fn area_contains(ds: &DataSet, area: Prim, q: crate::LatLon) -> bool {
    match area {
        Prim::Way(w) => ds.way(w).is_closed() && ring_contains(ds, &ds.way(w).nodes, q),
        Prim::Relation(r) => {
            let rs = rings(ds, r);
            rs.outer.iter().any(|o| ring_contains(ds, o, q)) && !rs.inner.iter().any(|i| ring_contains(ds, i, q))
        }
        Prim::Node(_) => false,
    }
}

pub fn ring_inside(ds: &DataSet, a: &[NodeIdx], b: &[NodeIdx]) -> bool {
    let mut any = false;
    for &n in a {
        if b.contains(&n) || !ds.is_placed(n) {
            continue;
        }
        if !ring_contains(ds, b, ds.coord(n)) {
            return false;
        }
        any = true;
    }
    any
}

pub fn polygons(ds: &DataSet, rings: &Rings) -> Vec<(Vec<NodeIdx>, Vec<Vec<NodeIdx>>)> {
    let mut out: Vec<(Vec<NodeIdx>, Vec<Vec<NodeIdx>>)> = rings.outer.iter().map(|o| (o.clone(), Vec::new())).collect();
    let areas: Vec<f64> = rings.outer.iter().map(|o| crate::measure::ring_area(ds, o).abs()).collect();
    for inner in &rings.inner {
        let holder = (0..out.len()).filter(|&i| ring_inside(ds, inner, &rings.outer[i])).min_by(|&a, &b| areas[a].total_cmp(&areas[b]));
        if let Some(i) = holder {
            out[i].1.push(inner.clone());
        }
    }
    out
}

pub fn area_polygons(ds: &DataSet, p: Prim) -> Vec<(Vec<NodeIdx>, Vec<Vec<NodeIdx>>)> {
    match p {
        Prim::Way(w) if ds.way(w).is_ring() => vec![(ds.way(w).nodes.clone(), Vec::new())],
        Prim::Relation(r) => polygons(ds, &rings(ds, r)),
        _ => Vec::new(),
    }
}

pub fn placed_polygons(ds: &DataSet, r: RelIdx) -> Vec<(Vec<NodeIdx>, Vec<Vec<NodeIdx>>)> {
    let mut rings = rings(ds, r);
    let whole = |ring: &Vec<NodeIdx>| ring.iter().all(|&n| ds.is_placed(n));
    rings.outer.retain(whole);
    rings.inner.retain(whole);
    polygons(ds, &rings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LatLon, Member, Meta};

    #[test]
    fn rings_touching_at_a_node_stay_two() {
        let mut ds = DataSet::new();
        let mut id = 0;
        let mut node = |ds: &mut DataSet, lat, lon| {
            id += 1;
            ds.load_node(Meta { id, ..Default::default() }, Default::default(), LatLon::from_degrees(lat, lon))
        };
        let n = node(&mut ds, 0.001, 0.001);
        let [a, b, c, d, e, f] = [(0.001, 0.002), (0.002, 0.002), (0.002, 0.001), (0.0, 0.001), (0.0, 0.0), (0.001, 0.0)].map(|(la, lo)| node(&mut ds, la, lo));
        let way = |ds: &mut DataSet, id, nodes| ds.load_way(Meta { id, ..Default::default() }, Default::default(), nodes);
        let ws = [way(&mut ds, 100, vec![n, a, b]), way(&mut ds, 101, vec![b, c, n]), way(&mut ds, 102, vec![n, d, e]), way(&mut ds, 103, vec![e, f, n])];
        let outer = ds.intern("outer");
        let t = ds.make_tags([("type", "multipolygon")]);
        let r = ds.load_relation(Meta { id: 200, ..Default::default() }, t, ws.iter().map(|&w| Member { prim: Prim::Way(w), role: outer }).collect());
        ds.finish_load();
        let rr = rings(&ds, r);
        assert_eq!(rr.outer.len(), 2, "{:?}", rr.outer);
        assert!(rr.outer.iter().all(|o| o.len() == 5 && o.first() == o.last()));
        let area = crate::measure::measure(&ds, &[Prim::Relation(r)]).area;
        assert!((area - 2.0 * 110.574 * 111.319).abs() < 2.0, "{area}");
        let eight = way(&mut ds, 104, vec![n, a, b, c, n, d, e, f, n]);
        let (r8, _) = join(&ds, &[eight]);
        assert_eq!(r8.len(), 2);
        assert!(ends_pair_up(&ds, &ws));
        assert!(!ends_pair_up(&ds, &ws[..3]));
        assert!(!join(&ds, &ws[..3]).1.is_empty());
        assert_eq!(rings_only(&ds, &[eight]), Some(true));
        assert_eq!(rings_only(&ds, &ws), None);
    }

    #[test]
    fn placeholders_are_not_in_the_ring() {
        let mut ds = DataSet::new();
        let m = |id| Meta { id, version: 1, ..Default::default() };
        let c: Vec<_> = [(9.0, 9.0), (9.0, 11.0), (11.0, 11.0), (11.0, 9.0)].iter().enumerate().map(|(i, &(la, lo))| ds.load_node(m(i as i64 + 1), Default::default(), LatLon::from_degrees(la, lo))).collect();
        let gone = ds.load_node_ref(99);
        let ring = vec![c[0], c[1], c[2], gone, c[3], c[0]];
        assert!(ring_contains(&ds, &ring, LatLon::from_degrees(10.0, 10.0)));
        assert!(!ring_contains(&ds, &ring, LatLon::from_degrees(5.0, 4.5)), "not inside through the detour to (0, 0)");
    }

    #[test]
    fn joins_split_outer_and_finds_inner() {
        let mut ds = DataSet::new();
        let mut id = 0;
        let mut node = |ds: &mut DataSet, lat, lon| {
            id += 1;
            ds.load_node(Meta { id, ..Default::default() }, Default::default(), LatLon::from_degrees(lat, lon))
        };
        let a = node(&mut ds, 0.0, 0.0);
        let b = node(&mut ds, 0.0, 1.0);
        let c = node(&mut ds, 1.0, 1.0);
        let d = node(&mut ds, 1.0, 0.0);
        let i: Vec<_> = [(0.4, 0.4), (0.4, 0.6), (0.6, 0.6), (0.6, 0.4)].iter().map(|&(la, lo)| node(&mut ds, la, lo)).collect();
        let w1 = ds.load_way(Meta { id: 100, ..Default::default() }, Default::default(), vec![a, b, c]);
        let w2 = ds.load_way(Meta { id: 101, ..Default::default() }, Default::default(), vec![a, d, c]);
        let w3 = ds.load_way(Meta { id: 102, ..Default::default() }, Default::default(), vec![i[0], i[1], i[2], i[3], i[0]]);
        let t = ds.make_tags([("type", "multipolygon"), ("landuse", "forest")]);
        let outer = ds.intern("outer");
        let r = ds.load_relation(
            Meta { id: 200, ..Default::default() },
            t,
            vec![Member { prim: Prim::Way(w1), role: outer }, Member { prim: Prim::Way(w2), role: outer }, Member { prim: Prim::Way(w3), role: crate::Sym::EMPTY }],
        );
        ds.finish_load();
        assert!(is_multipolygon(&ds, r));
        let rr = rings(&ds, r);
        assert_eq!(rr.outer.len(), 1);
        assert_eq!(rr.outer[0].len(), 5);
        assert_eq!(rr.inner.len(), 1, "the role-less ring inside is an inner");
        assert!(rr.unclosed.is_empty());
        assert!(ring_inside(&ds, &rr.inner[0], &rr.outer[0]));
    }

    #[test]
    fn each_hole_goes_to_the_smallest_outer_around_it() {
        let mut ds = DataSet::new();
        let mut id = 0;
        let mut square = |ds: &mut DataSet, s: f64, n: f64, w: f64, e: f64| {
            let mut ring: Vec<NodeIdx> = [(s, w), (s, e), (n, e), (n, w)]
                .iter()
                .map(|&(la, lo)| {
                    id += 1;
                    ds.load_node(Meta { id, ..Default::default() }, Default::default(), LatLon::from_degrees(la, lo))
                })
                .collect();
            ring.push(ring[0]);
            ring
        };
        let land = square(&mut ds, 0.0, 1.0, 0.0, 1.0);
        let lake = square(&mut ds, 0.2, 0.8, 0.2, 0.8);
        let island = square(&mut ds, 0.4, 0.6, 0.4, 0.6);
        let pond = square(&mut ds, 0.45, 0.55, 0.45, 0.55);
        let mut bay = square(&mut ds, 0.05, 0.15, 0.9, 0.95);
        bay[1] = land[1];
        bay.rotate_left(1);
        *bay.last_mut().unwrap() = bay[0];
        ds.finish_load();
        let rings = Rings { outer: vec![land.clone(), island.clone()], inner: vec![lake.clone(), pond.clone(), bay.clone()], unclosed: vec![] };
        let got = polygons(&ds, &rings);
        assert_eq!(got[0], (land, vec![lake, bay]), "the bay touches the land and is still its hole");
        assert_eq!(got[1], (island, vec![pond]), "the pond is the island's, not the land's");
    }
}
