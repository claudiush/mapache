use mapache_core::geo::ground_scale;
use mapache_core::plane;
use mapache_core::{Command, DataSet, EastNorth, Edit, Member, NodeIdx, Prim, RelIdx, WayIdx};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use crate::util::{dist, en, nodes, signed_area, to_ll, ways, xy};
use crate::{Category, Output, Tool, ToolInfo};

fn crossing(a: EastNorth, b: EastNorth, c: EastNorth, d: EastNorth) -> Option<(f64, f64, EastNorth)> {
    let (t, u) = plane::line_crossing(xy(a), xy(b), xy(c), xy(d)).filter(|(t, u)| (0.0..=1.0).contains(t) && (0.0..=1.0).contains(u))?;
    let [x, y] = plane::along(xy(a), xy(b), t);
    Some((t, u, EastNorth::new(x, y)))
}

fn orphans(ds: &DataSet, gone_ways: &FxHashSet<WayIdx>, candidates: impl IntoIterator<Item = NodeIdx>, kept: &FxHashSet<NodeIdx>) -> Vec<NodeIdx> {
    let mut out: Vec<NodeIdx> = candidates
        .into_iter()
        .filter(|n| !kept.contains(n))
        .filter(|&n| ds.node_free(n, |w| gone_ways.contains(&w)))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

pub struct JoinAreas;

impl JoinAreas {
    fn areas(ds: &DataSet, sel: &[Prim]) -> Result<(Vec<WayIdx>, Option<RelIdx>), String> {
        let ws = ways(sel);
        if ws.len() < 2 || ws.len() != sel.len() || ws.iter().any(|&w| !ds.way(w).is_closed() || ds.way(w).nodes.len() < 4) {
            return Err("Select two areas or more (closed ways)".into());
        }
        let mp_of = |w: WayIdx| -> Option<RelIdx> { ds.relations_of(Prim::Way(w)).iter().copied().find(|&r| mapache_core::multipolygon::is_multipolygon(ds, r)) };
        let mps: Vec<Option<RelIdx>> = ws.iter().map(|&w| mp_of(w)).collect();
        let mp = match mps[0] {
            Some(r) if mps.iter().all(|m| *m == Some(r)) => {
                let outer = |w: WayIdx| ds.relation(r).members.iter().any(|m| m.prim == Prim::Way(w) && ds.str(m.role) != "inner");
                if !ws.iter().all(|&w| outer(w)) {
                    return Err("Only a multipolygon's outer rings join (its inner ones are holes)".into());
                }
                Some(r)
            }
            None if mps.iter().all(Option::is_none) => None,
            _ => return Err("Join the outer rings of one multipolygon, or areas outside any".into()),
        };
        Ok((ws, mp))
    }
}

impl Tool for JoinAreas {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "join_areas",
            icon: "squares-unite",
            name: "Join areas",
            description: "Join areas that overlap or touch into one outline, with nodes where their edges cross (holes left between them make a multipolygon); a multipolygon's outer rings join within it",
            category: Category::Topology,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Self::areas(ds, sel).map(|_| ())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let (ws, mp) = Self::areas(ds, sel)?;
        let prims: Vec<Prim> = ws.iter().map(|&w| Prim::Way(w)).collect();
        let tags = crate::topology::merge_tags(ds, &prims)?;
        let mut cmd = Command::new(format!("Join {} areas", ws.len()));
        let mut rings: Vec<Vec<NodeIdx>> = ws.iter().map(|&w| ds.way(w).ring().to_vec()).collect();
        let mut pos: FxHashMap<NodeIdx, EastNorth> = rings.iter().flatten().map(|&n| (n, en(ds, n))).collect();
        let near = 0.05 / ground_scale(ds.coord(rings[0][0]).lat());

        let mut alias: FxHashMap<NodeIdx, NodeIdx> = FxHashMap::default();
        for i in 0..rings.len() {
            for j in i + 1..rings.len() {
                for &a in &rings[i] {
                    let a = *alias.get(&a).unwrap_or(&a);
                    for &b in &rings[j] {
                        if a != b && !alias.contains_key(&b) && dist(pos[&a], pos[&b]) < near {
                            alias.insert(b, a);
                        }
                    }
                }
            }
        }
        for r in rings.iter_mut() {
            for n in r.iter_mut() {
                if let Some(&a) = alias.get(n) {
                    *n = a;
                }
            }
            r.dedup();
            while r.len() > 1 && r.first() == r.last() {
                r.pop();
            }
        }
        let mut add: FxHashMap<(usize, usize), Vec<(f64, NodeIdx)>> = FxHashMap::default();
        for (i, ri) in rings.iter().enumerate() {
            for (j, rj) in rings.iter().enumerate() {
                if i == j {
                    continue;
                }
                for &n in ri.iter().filter(|n| !rj.contains(n)) {
                    let p = pos[&n];
                    for e in 0..rj.len() {
                        let (a, b) = (pos[&rj[e]], pos[&rj[(e + 1) % rj.len()]]);
                        let (dx, dy) = (b.x - a.x, b.y - a.y);
                        let l2 = dx * dx + dy * dy;
                        if l2 == 0.0 {
                            continue;
                        }
                        let t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / l2;
                        let q = EastNorth::new(a.x + dx * t, a.y + dy * t);
                        if t > 0.0 && t < 1.0 && dist(p, q) < near && dist(p, a) > near && dist(p, b) > near {
                            add.entry((j, e)).or_default().push((t, n));
                        }
                    }
                }
            }
        }
        for i in 0..rings.len() {
            for j in i + 1..rings.len() {
                let (ri, rj) = (&rings[i], &rings[j]);
                for e in 0..ri.len() {
                    let (a, b) = (ri[e], ri[(e + 1) % ri.len()]);
                    for f in 0..rj.len() {
                        let (c, d) = (rj[f], rj[(f + 1) % rj.len()]);
                        if [a, b].iter().any(|n| *n == c || *n == d) {
                            continue;
                        }
                        let (pa, pb, pc, pd) = (pos[&a], pos[&b], pos[&c], pos[&d]);
                        let Some((t, u, p)) = crossing(pa, pb, pc, pd) else { continue };
                        if [pa, pb, pc, pd].iter().any(|&q| dist(p, q) <= near) {
                            continue;
                        }
                        let n = cmd.add_node(ds, to_ll(p));
                        pos.insert(n, p);
                        add.entry((i, e)).or_default().push((t, n));
                        add.entry((j, f)).or_default().push((u, n));
                    }
                }
            }
        }
        for (i, r) in rings.iter_mut().enumerate() {
            let mut out = Vec::with_capacity(r.len());
            for (e, &n) in r.iter().enumerate() {
                out.push(n);
                if let Some(list) = add.get_mut(&(i, e)) {
                    list.sort_by(|x, y| x.0.total_cmp(&y.0));
                    out.extend(list.iter().map(|x| x.1));
                }
            }
            out.dedup();
            *r = out;
        }

        let shapes: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|n| xy(pos[n])).collect()).collect();
        let covered = |p: EastNorth| shapes.iter().any(|s| plane::ring_contains(s, xy(p)));
        let step = near.min(0.02);
        let mut seen = FxHashSet::default();
        let mut next: FxHashMap<NodeIdx, Vec<NodeIdx>> = FxHashMap::default();
        for r in &rings {
            for e in 0..r.len() {
                let (a, b) = (r[e], r[(e + 1) % r.len()]);
                if a == b || !seen.insert((a.min(b), a.max(b))) {
                    continue;
                }
                let (pa, pb) = (pos[&a], pos[&b]);
                let len = dist(pa, pb).max(1e-12);
                let (nx, ny) = (-(pb.y - pa.y) / len * step, (pb.x - pa.x) / len * step);
                let m = EastNorth::new((pa.x + pb.x) / 2.0, (pa.y + pb.y) / 2.0);
                let (left, right) = (covered(EastNorth::new(m.x + nx, m.y + ny)), covered(EastNorth::new(m.x - nx, m.y - ny)));
                match (left, right) {
                    (true, false) => next.entry(a).or_default().push(b),
                    (false, true) => next.entry(b).or_default().push(a),
                    _ => {}
                }
            }
        }
        let mut cycles: Vec<Vec<NodeIdx>> = Vec::new();
        while let Some(&start) = next.keys().min() {
            let mut cycle = vec![start];
            let mut at = start;
            loop {
                let Some(list) = next.get_mut(&at) else { return Err("The outline doesn't close; check the areas for overlapping edges".into()) };
                let to = list.pop().expect("listed nodes have an edge");
                if list.is_empty() {
                    next.remove(&at);
                }
                if to == start {
                    break;
                }
                cycle.push(to);
                at = to;
            }
            cycles.push(cycle);
        }
        let area = |c: &Vec<NodeIdx>| signed_area(&c.iter().map(|n| pos[n]).collect::<Vec<_>>());
        let (outer, holes): (Vec<Vec<NodeIdx>>, Vec<Vec<NodeIdx>>) = cycles.into_iter().partition(|c| area(c) > 0.0);
        let [outer] = &outer[..] else {
            return Err("The areas don't overlap or touch".into());
        };

        let kept = ws.iter().copied().min_by_key(|&w| (ds.way(w).meta.id <= 0, ds.way(w).meta.id.abs())).unwrap_or(ws[0]);
        let mut closed = outer.clone();
        closed.push(outer[0]);
        cmd.push(Edit::WayNodes { way: kept, nodes: closed });
        let mut select = vec![Prim::Way(kept)];
        let tag_set = ds.make_tags(tags.iter());
        let gone: FxHashSet<WayIdx> = ws.iter().copied().filter(|&w| w != kept).collect();
        let inner_role = ds.intern("inner");
        let mut rels: Vec<RelIdx> = gone.iter().flat_map(|&w| ds.relations_of(Prim::Way(w)).to_vec()).collect();
        rels.extend(mp);
        rels.sort_unstable();
        rels.dedup();
        let mut new_holes: Vec<Member> = Vec::new();
        if let (Some(_), false) = (mp, holes.is_empty()) {
            for h in &holes {
                let mut c = h.clone();
                c.reverse();
                c.push(c[0]);
                let hw = cmd.add_way(ds, c);
                new_holes.push(Member { prim: Prim::Way(hw), role: inner_role });
            }
        }
        for r in rels {
            let mut members: Vec<Member> = Vec::new();
            for m in &ds.relation(r).members {
                let prim = match m.prim {
                    Prim::Way(w) if gone.contains(&w) => Prim::Way(kept),
                    p => p,
                };
                if prim == Prim::Way(kept) && members.iter().any(|x| x.prim == prim) {
                    continue;
                }
                members.push(Member { prim, role: m.role });
            }
            if Some(r) == mp {
                members.extend(new_holes.iter().copied());
            }
            cmd.push(Edit::Members { rel: r, members });
        }
        if let Some(r) = mp {
            cmd.push(Edit::Tags { prim: Prim::Way(kept), tags: tag_set });
            select = vec![Prim::Relation(r)];
        } else if holes.is_empty() {
            cmd.push(Edit::Tags { prim: Prim::Way(kept), tags: tag_set });
        } else {
            cmd.push(Edit::Tags { prim: Prim::Way(kept), tags: mapache_core::Tags::default() });
            let (outer_role, inner_role) = (ds.intern("outer"), ds.intern("inner"));
            let mut members = vec![Member { prim: Prim::Way(kept), role: outer_role }];
            for h in &holes {
                let mut c = h.clone();
                c.reverse();
                c.push(c[0]);
                let hw = cmd.add_way(ds, c);
                members.push(Member { prim: Prim::Way(hw), role: inner_role });
            }
            let mut with_type = tags.clone();
            with_type.retain(|(k, _)| k != "type");
            with_type.insert(0, ("type".into(), "multipolygon".into()));
            let mp_tags = ds.make_tags(with_type.iter());
            let r = cmd.add_relation_tagged(ds, mp_tags, members);
            select = vec![Prim::Relation(r)];
        }
        for &w in &gone {
            cmd.push(ds.delete_edit(Prim::Way(w)));
        }
        let used: FxHashSet<NodeIdx> = outer.iter().chain(holes.iter().flatten()).copied().collect();
        let mut all_gone = gone.clone();
        all_gone.insert(kept);
        for n in orphans(ds, &all_gone, rings.iter().flatten().copied().filter(|n| ds.meta(Prim::Node(*n)).is_live()), &used) {
            cmd.push(ds.delete_edit(Prim::Node(n)));
        }
        Ok(Output { command: cmd, select: Some(select) })
    }
}

pub struct SplitArea;

struct Cut {
    area: WayIdx,
    from: NodeIdx,
    to: NodeIdx,
    between: Vec<NodeIdx>,
    line: Option<WayIdx>,
}

impl SplitArea {
    fn plan(ds: &DataSet, sel: &[Prim]) -> Result<Cut, String> {
        let ws = ways(sel);
        let areas: Vec<WayIdx> = ws.iter().copied().filter(|&w| ds.way(w).is_closed()).collect();
        let lines: Vec<WayIdx> = ws.iter().copied().filter(|&w| !ds.way(w).is_closed()).collect();
        let [area] = areas[..] else {
            return Err("Select one area and two of its nodes, or a way across it".into());
        };
        if !ds.relations_of(Prim::Way(area)).is_empty() {
            return Err("The area is part of a relation (a multipolygon…), so it isn't split".into());
        }
        let r = ds.way(area).ring().to_vec();
        let cut = match (&lines[..], &nodes(sel)[..]) {
            ([], [a, b]) => {
                if !r.contains(a) || !r.contains(b) {
                    return Err("Both nodes must be on the area's outline".into());
                }
                Cut { area, from: *a, to: *b, between: Vec::new(), line: None }
            }
            ([l], []) => {
                let ln = &ds.way(*l).nodes;
                let (first, last) = (ln[0], ln[ln.len() - 1]);
                if !r.contains(&first) || !r.contains(&last) || first == last {
                    return Err("The way must start and end on the area's outline".into());
                }
                if ln[1..ln.len() - 1].iter().any(|n| r.contains(n)) {
                    return Err("The way touches the outline in between. Split along a way that only meets it at its ends".into());
                }
                Cut { area, from: first, to: last, between: ln[1..ln.len() - 1].to_vec(), line: Some(*l) }
            }
            _ => return Err("Select one area and two of its nodes, or a way across it".into()),
        };
        let (i, j) = (r.iter().position(|&n| n == cut.from).unwrap(), r.iter().position(|&n| n == cut.to).unwrap());
        let gap = (i as isize - j as isize).unsigned_abs();
        if cut.between.is_empty() && (gap == 1 || gap == r.len() - 1) {
            return Err("The two nodes are next to each other, so there's nothing to cut".into());
        }
        Ok(cut)
    }
}

impl Tool for SplitArea {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "split_area",
            icon: "split-square-horizontal",
            name: "Split area",
            description: "Split an area in two, along the line between two of its nodes or along a way drawn across it (dropped if it has no tags)",
            category: Category::Topology,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Self::plan(ds, sel).map(|_| ())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let cut = Self::plan(ds, sel)?;
        let r = ds.way(cut.area).ring().to_vec();
        let (i, j) = (r.iter().position(|&n| n == cut.from).unwrap(), r.iter().position(|&n| n == cut.to).unwrap());
        let walk = |s: usize, e: usize| -> Vec<NodeIdx> {
            let mut v = vec![r[s]];
            let mut k = s;
            while k != e {
                k = (k + 1) % r.len();
                v.push(r[k]);
            }
            v
        };
        let mut one = walk(i, j);
        one.extend(cut.between.iter().rev());
        one.push(cut.from);
        let mut two = walk(j, i);
        two.extend(cut.between.iter());
        two.push(cut.to);
        let area = |c: &[NodeIdx]| signed_area(&c.iter().map(|&n| en(ds, n)).collect::<Vec<_>>()).abs();
        let (big, small) = if area(&one) >= area(&two) { (one, two) } else { (two, one) };
        let mut cmd = Command::new("Split area");
        cmd.push(Edit::WayNodes { way: cut.area, nodes: big });
        let nw = cmd.add_way(ds, small);
        cmd.push(Edit::Tags { prim: Prim::Way(nw), tags: mapache_core::Tags::from(ds.tags(Prim::Way(cut.area))) });
        if let Some(l) = cut.line.filter(|&l| ds.tags(Prim::Way(l)).is_empty() && ds.relations_of(Prim::Way(l)).is_empty()) {
            cmd.push(ds.delete_edit(Prim::Way(l)));
        }
        Ok(Output { command: cmd, select: Some(vec![Prim::Way(cut.area), Prim::Way(nw)]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{n, w, B};

    fn run_on(tool: &dyn Tool, ds: &mut DataSet, sel: &[Prim]) -> Vec<Prim> {
        let out = tool.run(ds, sel, &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        out.select.unwrap_or_default()
    }

    fn fails(tool: &dyn Tool, ds: &mut DataSet, sel: &[Prim]) -> String {
        match tool.run(ds, sel, &Value::Null) {
            Ok(_) => panic!("ran"),
            Err(e) => e,
        }
    }

    fn square(b: &mut B, lat: f64, lon: f64, s: f64, tags: &[(&str, &str)]) -> WayIdx {
        let c = [b.point(lat, lon), b.point(lat, lon + s), b.point(lat + s, lon + s), b.point(lat + s, lon)];
        b.way(&[c[0], c[1], c[2], c[3], c[0]], tags)
    }

    #[test]
    fn overlapping_areas_join_into_one_outline() {
        let mut b = B::new();
        let a = square(&mut b, 0.0, 0.0, 0.001, &[("landuse", "grass")]);
        let c = square(&mut b, 0.0005, 0.0005, 0.001, &[("landuse", "grass"), ("name", "Parque")]);
        let mut ds = b.done();
        let sel = run_on(&JoinAreas, &mut ds, &[w(a), w(c)]);
        let Prim::Way(kept) = sel[0] else { panic!() };
        assert_eq!(ds.way(kept).nodes.len(), 9, "{:?}", ds.way(kept).nodes);
        assert!(ds.way(kept).is_closed());
        assert_eq!(ds.tag(Prim::Way(kept), "name"), Some("Parque"));
        let other = if kept == a { c } else { a };
        assert!(!ds.is_live(Prim::Way(other)));
        let ps: Vec<EastNorth> = ds.way(kept).nodes[..8].iter().map(|&x| en(&ds, x)).collect();
        let one: Vec<EastNorth> = [(0.0, 0.0), (0.0, 0.001), (0.001, 0.001), (0.001, 0.0)].iter().map(|&(la, lo)| mapache_core::LatLon::from_degrees(la, lo).project()).collect();
        let ratio = signed_area(&ps).abs() / signed_area(&one).abs();
        assert!((ratio - 1.75).abs() < 0.01, "{ratio}");
    }

    #[test]
    fn areas_sharing_an_edge_lose_it_and_conflicts_stop_the_join() {
        let mut b = B::new();
        let p: Vec<NodeIdx> = [(0.0, 0.0), (0.0, 0.001), (0.0, 0.002), (0.001, 0.002), (0.001, 0.001), (0.001, 0.0)].iter().map(|&(la, lo)| b.point(la, lo)).collect();
        let left = b.way(&[p[0], p[1], p[4], p[5], p[0]], &[("building", "yes")]);
        let right = b.way(&[p[1], p[2], p[3], p[4], p[1]], &[("building", "yes")]);
        let far = square(&mut b, 0.01, 0.01, 0.001, &[("building", "yes")]);
        let other = square(&mut b, 0.0002, 0.0002, 0.0002, &[("building", "house")]);
        let mut ds = b.done();
        let sel = run_on(&JoinAreas, &mut ds, &[w(left), w(right)]);
        let Prim::Way(kept) = sel[0] else { panic!() };
        assert_eq!(ds.way(kept).nodes.len(), 7, "the shared wall goes, its ends stay as corners");
        assert!(fails(&JoinAreas, &mut ds, &[w(kept), w(far)]).contains("don't overlap"));
        assert!(fails(&JoinAreas, &mut ds, &[w(kept), w(other)]).contains("building"));
    }

    #[test]
    fn a_ring_of_areas_makes_a_multipolygon_with_the_hole() {
        let mut b = B::new();
        let bars = [
            square_bar(&mut b, 0.0, 0.0, 0.0003, 0.001),
            square_bar(&mut b, 0.0007, 0.0, 0.0003, 0.001),
            square_bar(&mut b, 0.0, 0.0, 0.001, 0.0003),
            square_bar(&mut b, 0.0, 0.0007, 0.001, 0.0003),
        ];
        let mut ds = b.done();
        let sel: Vec<Prim> = bars.iter().map(|&x| w(x)).collect();
        let out = run_on(&JoinAreas, &mut ds, &sel);
        let Prim::Relation(r) = out[0] else { panic!("a multipolygon: {out:?}") };
        assert_eq!(ds.tag(Prim::Relation(r), "type"), Some("multipolygon"));
        assert_eq!(ds.tag(Prim::Relation(r), "landuse"), Some("forest"));
        let roles: Vec<&str> = ds.relation(r).members.iter().map(|m| ds.str(m.role)).collect();
        assert_eq!(roles, ["outer", "inner"]);
    }

    #[test]
    fn outer_rings_of_a_multipolygon_join_within_it() {
        let mut b = B::new();
        let a = square(&mut b, 0.0, 0.0, 0.001, &[]);
        let c = square(&mut b, 0.0005, 0.0005, 0.001, &[]);
        let hole = square(&mut b, 0.0002, 0.0002, 0.0001, &[]);
        let lone = square(&mut b, 0.01, 0.01, 0.001, &[("landuse", "forest")]);
        let r = b.rel(&[(w(a), "outer"), (w(c), "outer"), (w(hole), "inner")], &[("type", "multipolygon"), ("landuse", "forest")]);
        let mut ds = b.done();
        assert!(JoinAreas.check(&ds, &[w(a), w(hole)]).unwrap_err().contains("outer rings"));
        assert!(JoinAreas.check(&ds, &[w(a), w(lone)]).unwrap_err().contains("one multipolygon"));
        let out = run_on(&JoinAreas, &mut ds, &[w(a), w(c)]);
        assert_eq!(out, [Prim::Relation(r)]);
        let members: Vec<(Prim, &str)> = ds.relation(r).members.iter().map(|m| (m.prim, ds.str(m.role))).collect();
        assert_eq!(members.len(), 2, "one outer now, and the hole: {members:?}");
        assert_eq!(members[1], (w(hole), "inner"));
        let Prim::Way(kept) = members[0].0 else { panic!() };
        assert!(ds.is_live(Prim::Way(kept)) && ds.way(kept).nodes.len() == 9);
        assert_eq!(ds.tag(Prim::Way(kept), "landuse"), None, "the tags stay on the relation");
    }

    fn square_bar(b: &mut B, lat: f64, lon: f64, h: f64, wd: f64) -> WayIdx {
        let c = [b.point(lat, lon), b.point(lat, lon + wd), b.point(lat + h, lon + wd), b.point(lat + h, lon)];
        b.way(&[c[0], c[1], c[2], c[3], c[0]], &[("landuse", "forest")])
    }

    #[test]
    fn split_an_area_by_two_nodes_or_a_way() {
        let mut b = B::new();
        let c: Vec<NodeIdx> = [(0.0, 0.0), (0.0, 0.002), (0.001, 0.002), (0.001, 0.0)].iter().map(|&(la, lo)| b.point(la, lo)).collect();
        let mid = [b.point(0.0, 0.0005), b.point(0.001, 0.0005)];
        let field = b.way(&[c[0], mid[0], c[1], c[2], mid[1], c[3], c[0]], &[("landuse", "farmland")]);
        let mut ds = b.done();
        assert!(SplitArea.check(&ds, &[w(field), n(c[0]), n(mid[0])]).unwrap_err().contains("next to each other"));
        let sel = run_on(&SplitArea, &mut ds, &[w(field), n(mid[0]), n(mid[1])]);
        let [Prim::Way(big), Prim::Way(small)] = sel[..] else { panic!() };
        assert!(ds.way(big).is_closed() && ds.way(small).is_closed());
        assert_eq!(ds.tag(Prim::Way(small), "landuse"), Some("farmland"));
        assert_eq!((ds.way(big).nodes.len(), ds.way(small).nodes.len()), (5, 5));
        assert!(ds.way(big).nodes.contains(&c[1]), "the bigger part (east of the cut) keeps the way");
        let shared: FxHashSet<_> = ds.way(big).nodes.iter().filter(|x| ds.way(small).nodes.contains(x)).collect();
        assert_eq!(shared.len(), 2, "they share the cut");

        let mut b2 = B::new();
        let c: Vec<NodeIdx> = [(0.0, 0.0), (0.0, 0.002), (0.001, 0.002), (0.001, 0.0)].iter().map(|&(la, lo)| b2.point(la, lo)).collect();
        let (top, bottom, inner) = (b2.point(0.001, 0.001), b2.point(0.0, 0.001), b2.point(0.0005, 0.0012));
        let area = b2.way(&[c[0], bottom, c[1], c[2], top, c[3], c[0]], &[("landuse", "meadow")]);
        let line = b2.way(&[bottom, inner, top], &[]);
        let mut ds = b2.done();
        let sel = run_on(&SplitArea, &mut ds, &[w(area), w(line)]);
        let [Prim::Way(a1), Prim::Way(a2)] = sel[..] else { panic!() };
        assert!(ds.way(a1).nodes.contains(&inner) && ds.way(a2).nodes.contains(&inner), "both follow the drawn way");
        assert!(!ds.is_live(Prim::Way(line)), "the plain cutting way goes");
    }
}
