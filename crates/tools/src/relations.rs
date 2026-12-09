use mapache_core::multipolygon::{ends_pair_up, join, ring_inside, rings_only};
use mapache_core::{Command, DataSet, Edit, Member, NodeIdx, Prim, RelIdx, Sym, WayIdx};
use serde_json::Value;

use crate::{Category, Output, Tool, ToolInfo};

const KEEP_ON_WAY: &[&str] = mapache_core::edit::EDIT_NOTE_KEYS;

pub(crate) fn nested_roles(ds: &DataSet, ways: &[WayIdx]) -> Vec<(WayIdx, bool)> {
    let (rings, _) = join(ds, ways);
    let depth: Vec<usize> = rings.iter().map(|r| rings.iter().filter(|o| !std::ptr::eq(*o, r) && ring_inside(ds, r, o)).count()).collect();
    ways.iter()
        .map(|&w| {
            let nodes = &ds.way(w).nodes;
            let ring = rings.iter().position(|r| nodes.windows(2).all(|s| r.windows(2).any(|t| (t[0] == s[0] && t[1] == s[1]) || (t[0] == s[1] && t[1] == s[0]))));
            (w, ring.is_some_and(|i| depth[i] % 2 == 1))
        })
        .collect()
}

pub struct CreateMultipolygon;

impl Tool for CreateMultipolygon {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "create_multipolygon",
            icon: "square-square",
            name: "Create multipolygon",
            description: "An area with holes or several parts from the selected ways. Rings inside others become inner, and the area's tags move to the relation",
            category: Category::Relations,
            shortcut: Some("Shift+M"),
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let ways: Vec<WayIdx> = sel.iter().filter_map(|p| p.way()).collect();
        if ways.is_empty() || ways.len() != sel.len() {
            return Err("Select the ways that outline the area (outer and inner rings)".into());
        }
        if !ends_pair_up(ds, &ways) {
            return Err("The selected ways don't form closed rings".into());
        }
        if let Some(any) = rings_only(ds, &ways) {
            return if any { Ok(()) } else { Err("No closed ring in the selection".into()) };
        }
        let (rings, unclosed) = join(ds, &ways);
        if !unclosed.is_empty() {
            return Err("The selected ways don't form closed rings".into());
        }
        if rings.is_empty() {
            return Err("No closed ring in the selection".into());
        }
        Ok(())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let ways: Vec<WayIdx> = sel.iter().filter_map(|p| p.way()).collect();
        let (outer, inner) = (ds.intern("outer"), ds.intern("inner"));
        let members: Vec<Member> = nested_roles(ds, &ways).into_iter().map(|(w, is_inner)| Member { prim: Prim::Way(w), role: if is_inner { inner } else { outer } }).collect();
        let outer_ways: Vec<WayIdx> = members.iter().filter(|m| m.role == outer).filter_map(|m| if let Prim::Way(w) = m.prim { Some(w) } else { None }).collect();
        let first = outer_ways.first().map(|&w| way_tags(ds, w).0).unwrap_or_default();
        let shared = !first.is_empty() && outer_ways.iter().all(|&w| way_tags(ds, w).0 == first);
        let mut cmd = Command::new("Create multipolygon");
        let r = cmd.add_relation(ds, members);
        let mut tags: Vec<(String, String)> = vec![("type".into(), "multipolygon".into())];
        if shared {
            tags.extend(first.clone());
            for &w in &outer_ways {
                let t = ds.make_tags(way_tags(ds, w).1.iter());
                cmd.push(Edit::Tags { prim: Prim::Way(w), tags: t });
            }
        }
        let t = ds.make_tags(tags.iter());
        cmd.push(Edit::Tags { prim: Prim::Relation(r), tags: t });
        Ok(Output { command: cmd, select: Some(vec![Prim::Relation(r)]) })
    }
}

pub struct UpdateMultipolygon;

impl UpdateMultipolygon {
    fn plan(ds: &DataSet, sel: &[Prim]) -> Result<(mapache_core::RelIdx, Vec<WayIdx>, Vec<WayIdx>), String> {
        let rels: Vec<mapache_core::RelIdx> = sel.iter().filter_map(|p| p.relation()).collect();
        let [r] = rels[..] else { return Err("Select one multipolygon, and the ways to add to it".into()) };
        if !mapache_core::multipolygon::is_multipolygon(ds, r) {
            return Err("The relation isn't a multipolygon".into());
        }
        if sel.iter().any(|p| matches!(p, Prim::Node(_))) {
            return Err("Select one multipolygon, and the ways to add to it".into());
        }
        let current: Vec<WayIdx> = ds.relation(r).members.iter().filter_map(|m| if let Prim::Way(w) = m.prim { ds.is_live(m.prim).then_some(w) } else { None }).collect();
        let members: rustc_hash::FxHashSet<WayIdx> = current.iter().copied().collect();
        let added: Vec<WayIdx> = sel.iter().filter_map(|p| p.way()).filter(|w| !members.contains(w)).collect();
        let mut all = current.clone();
        all.extend(&added);
        let open = || Err(if added.is_empty() { "Its ways don't all close into rings" } else { "The ways don't close into rings with the multipolygon's" }.into());
        if !ends_pair_up(ds, &all) {
            return open();
        }
        let any = match rings_only(ds, &all) {
            Some(any) => any,
            None => {
                let (rings, unclosed) = join(ds, &all);
                if !unclosed.is_empty() {
                    return open();
                }
                !rings.is_empty()
            }
        };
        if !any {
            return Err("No closed ring in the multipolygon".into());
        }
        Ok((r, current, added))
    }
}

impl Tool for UpdateMultipolygon {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "update_multipolygon",
            icon: "square-plus",
            name: "Update multipolygon",
            description: "Add the selected ways to the selected multipolygon and give every ring its role by nesting (outer, inner); with only the multipolygon, fix its roles",
            category: Category::Relations,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let (r, current, added) = Self::plan(ds, sel)?;
        if added.is_empty() {
            let roles = nested_roles(ds, &current);
            let off = ds.relation(r).members.iter().filter_map(|m| if let Prim::Way(w) = m.prim { Some((w, ds.str(m.role))) } else { None }).any(|(w, role)| {
                let inner = roles.iter().any(|&(x, i)| x == w && i);
                role != if inner { "inner" } else { "outer" }
            });
            if !off {
                return Err("Its roles already fit; select ways to add to it".into());
            }
        }
        Ok(())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let (r, current, added) = Self::plan(ds, sel)?;
        let mut all = current;
        all.extend(&added);
        let roles = nested_roles(ds, &all);
        let (outer, inner) = (ds.intern("outer"), ds.intern("inner"));
        let role_of = |w: WayIdx| if roles.iter().any(|&(x, i)| x == w && i) { inner } else { outer };
        let mut members: Vec<Member> = ds
            .relation(r)
            .members
            .iter()
            .map(|m| match m.prim {
                Prim::Way(w) if ds.is_live(m.prim) => Member { prim: m.prim, role: role_of(w) },
                _ => *m,
            })
            .collect();
        members.extend(added.iter().map(|&w| Member { prim: Prim::Way(w), role: role_of(w) }));
        let mut cmd = Command::new(if added.is_empty() { "Fix multipolygon roles".to_string() } else { mapache_core::text::trn("Add {n} way to the multipolygon", "Add {n} ways to the multipolygon", added.len()) });
        cmd.push(Edit::Members { rel: r, members });
        let area: Vec<(String, String)> = ds.tag_pairs(Prim::Relation(r)).filter(|(k, _)| *k != "type").map(|(k, v)| (k.to_string(), v.to_string())).collect();
        for &w in &added {
            let (own, keep) = way_tags(ds, w);
            if !own.is_empty() && own.iter().all(|t| area.contains(t)) {
                let t = ds.make_tags(keep.iter());
                cmd.push(Edit::Tags { prim: Prim::Way(w), tags: t });
            }
        }
        Ok(Output { command: cmd, select: Some(vec![Prim::Relation(r)]) })
    }
}

fn way_tags(ds: &DataSet, w: WayIdx) -> (Vec<(String, String)>, Vec<(String, String)>) {
    ds.tag_vec(Prim::Way(w)).into_iter().partition(|(k, _)| !KEEP_ON_WAY.contains(&k.as_str()))
}

pub struct SortMembers;

pub(crate) fn stop_or_platform(role: &str) -> bool {
    role.starts_with("stop") || role.starts_with("platform")
}

impl SortMembers {
    pub fn sorted(ds: &DataSet, r: mapache_core::RelIdx, from: usize) -> Vec<Member> {
        let all = &ds.relation(r).members;
        let from = from.min(all.len());
        let (above, below) = all.split_at(from);
        let area = mapache_core::multipolygon::is_multipolygon(ds, r);
        let after = chain_tip(ds, above, area);
        let mut out: Vec<Member> = above.to_vec();
        out.extend(below.iter().filter(|m| stop_or_platform(ds.str(m.role))));
        let members: Vec<Member> = below.iter().filter(|m| !stop_or_platform(ds.str(m.role))).copied().collect();
        out.extend(members.iter().filter(|m| matches!(m.prim, Prim::Node(_))));
        let ways: Vec<Member> = members.iter().filter(|m| matches!(m.prim, Prim::Way(_))).copied().collect();
        let groups: Vec<Vec<Member>> = if area {
            let (inner, outer): (Vec<Member>, Vec<Member>) = ways.into_iter().partition(|m| ds.str(m.role) == "inner");
            vec![outer, inner]
        } else {
            vec![ways]
        };
        for g in groups {
            out.extend(chain_members(ds, g, &after, area));
        }
        out.extend(members.iter().filter(|m| matches!(m.prim, Prim::Relation(_))).copied());
        out
    }

    fn relation(sel: &[Prim]) -> Result<mapache_core::RelIdx, String> {
        match sel {
            [Prim::Relation(r)] => Ok(*r),
            _ => Err("Select one relation".into()),
        }
    }
}

struct Piece<'a> {
    m: Member,
    a: NodeIdx,
    b: NodeIdx,
    ring: Option<&'a [NodeIdx]>,
}

impl Piece<'_> {
    fn touches(&self, n: NodeIdx) -> bool {
        self.a == n || self.b == n || self.ring.is_some_and(|r| r.contains(&n))
    }
}

fn piece<'a>(ds: &'a DataSet, m: &Member, area: bool) -> Option<Piece<'a>> {
    let Prim::Way(w) = m.prim else { return None };
    let n = &ds.way(w).nodes;
    if !ds.is_live(m.prim) || n.len() < 2 {
        return None;
    }
    let (a, b) = (n[0], n[n.len() - 1]);
    Some(Piece { m: *m, a, b, ring: (a == b && !area).then_some(&n[..]) })
}

fn exit(rest: &[Piece], p: &Piece, at: NodeIdx) -> NodeIdx {
    match p.ring {
        Some(r) => rest.iter().find_map(|o| r.iter().copied().find(|&x| x != at && o.touches(x))).unwrap_or(at),
        None if p.a == at => p.b,
        None => p.a,
    }
}

fn chain_tip(ds: &DataSet, members: &[Member], area: bool) -> Vec<NodeIdx> {
    let mut ways = members.iter().rev().filter_map(|m| piece(ds, m, area));
    let Some(last) = ways.next() else { return Vec::new() };
    let before = ways.next();
    if let Some(r) = last.ring {
        let out: Vec<NodeIdx> = r.iter().copied().filter(|&x| !before.as_ref().is_some_and(|p| p.touches(x))).collect();
        return if out.is_empty() { r.to_vec() } else { out };
    }
    match before {
        Some(p) if p.touches(last.a) => vec![last.b],
        Some(p) if p.touches(last.b) => vec![last.a],
        _ => vec![last.a, last.b],
    }
}

fn chain_members(ds: &DataSet, ways: Vec<Member>, after: &[NodeIdx], area: bool) -> Vec<Member> {
    let mut rest: Vec<Piece> = ways.iter().filter_map(|m| piece(ds, m, area)).collect();
    let usable: Vec<Member> = rest.iter().map(|p| p.m).collect();
    let mut out = Vec::with_capacity(ways.len());
    let mut go_on = None;
    if let Some(i) = rest.iter().position(|o| after.iter().any(|&n| o.touches(n))) {
        let first = rest.remove(i);
        let at = after.iter().copied().find(|&n| first.touches(n)).expect("touches one");
        go_on = Some(exit(&rest, &first, at));
        out.push(first.m);
    }
    while !rest.is_empty() || go_on.is_some() {
        let mut tip = match go_on.take() {
            Some(t) => t,
            None => {
                let free_end = |p: &Piece| {
                    let touched = |n| rest.iter().any(|o| o.m.prim != p.m.prim && o.touches(n));
                    p.ring.is_none() && (!touched(p.a) || !touched(p.b))
                };
                let start = rest.iter().position(free_end).unwrap_or(0);
                let first = rest.remove(start);
                let touched = |n| rest.iter().any(|o| o.touches(n));
                let tip = match first.ring {
                    Some(_) => exit(&rest, &first, first.a),
                    None if touched(first.a) && !touched(first.b) => first.a,
                    None => first.b,
                };
                out.push(first.m);
                tip
            }
        };
        while let Some(i) = rest.iter().position(|o| o.touches(tip)) {
            let next = rest.remove(i);
            tip = exit(&rest, &next, tip);
            out.push(next.m);
        }
    }
    out.extend(ways.into_iter().filter(|m| !usable.contains(m)));
    out
}

impl Tool for SortMembers {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "sort_members",
            icon: "arrow-down-wide-narrow",
            name: "Sort members",
            description: "Order the selected relation's members with points first, then the ways chained end to end (a multipolygon's outer rings before its inner ones), then relations",
            category: Category::Relations,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let r = Self::relation(sel)?;
        if ds.relation(r).members.len() < 2 {
            return Err("The relation has fewer than two members".into());
        }
        if Self::sorted(ds, r, 0) == ds.relation(r).members {
            return Err("Its members are already in order".into());
        }
        Ok(())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        let r = Self::relation(sel)?;
        let from = if params.get("from").is_some() { crate::u64_param(params, "from")? as usize } else { 0 };
        if from >= ds.relation(r).members.len().max(1) {
            return Err("The relation has no member there (they count from 0)".into());
        }
        let members = Self::sorted(ds, r, from);
        if members == ds.relation(r).members {
            return Err("Its members are already in order".into());
        }
        let mut cmd = Command::new("Sort relation members");
        cmd.push(Edit::Members { rel: r, members });
        Ok(Output { command: cmd, select: Some(vec![Prim::Relation(r)]) })
    }
}

pub fn ways_in_order(ds: &DataSet, r: RelIdx) -> bool {
    matches!(ds.tag(Prim::Relation(r), "type"), Some("route" | "superroute" | "waterway" | "multilinestring"))
}

pub fn connect_at(ds: &DataSet, r: RelIdx, new: &[Prim]) -> (Option<usize>, Vec<Prim>) {
    let given = (None, new.to_vec());
    if !ways_in_order(ds, r) || new.is_empty() {
        return given;
    }
    let members: Vec<Member> = new.iter().map(|&prim| Member { prim, role: Sym::EMPTY }).collect();
    if !members.iter().all(|m| piece(ds, m, false).is_some_and(|p| p.ring.is_none())) {
        return given;
    }
    let chained = chain_members(ds, members, &[], false);
    let ps: Vec<Piece> = chained.iter().filter_map(|m| piece(ds, m, false)).collect();
    let (first, mut last) = match ps.get(1) {
        Some(next) if next.touches(ps[0].b) => (ps[0].a, ps[0].b),
        Some(next) if next.touches(ps[0].a) => (ps[0].b, ps[0].a),
        Some(_) => return given,
        None => (ps[0].a, ps[0].b),
    };
    for p in &ps[1..] {
        last = match last {
            x if x == p.a => p.b,
            x if x == p.b => p.a,
            _ => return given,
        };
    }
    let order: Vec<Prim> = chained.iter().map(|m| m.prim).collect();
    let all = &ds.relation(r).members;
    let ways: Vec<(usize, Piece)> = all.iter().enumerate().filter_map(|(i, m)| piece(ds, m, false).map(|p| (i, p))).collect();
    let Some(&(last_i, _)) = ways.last() else { return (None, order) };
    let mut fits: Vec<(usize, bool)> = Vec::new();
    let tip = chain_tip(ds, all, false);
    let tip: &[NodeIdx] = if tip.len() == 1 || ways.len() == 1 { &tip } else { &[] };
    if tip.contains(&first) {
        fits.push((last_i + 1, false));
    } else if tip.contains(&last) {
        fits.push((last_i + 1, true));
    }
    if ways.len() >= 2 {
        let head = chain_tip(ds, &[ways[1].1.m, ways[0].1.m], false);
        let head: &[NodeIdx] = if head.len() == 1 { &head } else { &[] };
        if head.contains(&last) {
            fits.push((ways[0].0, false));
        } else if head.contains(&first) {
            fits.push((ways[0].0, true));
        }
    }
    let joined = |p: &Piece, q: &Piece| q.touches(p.a) || q.touches(p.b) || p.touches(q.a) || p.touches(q.b);
    for k in 1..ways.len() {
        let ((i, prev), (_, next)) = (&ways[k - 1], &ways[k]);
        if joined(prev, next) {
            continue;
        }
        if prev.touches(first) && next.touches(last) {
            fits.push((i + 1, false));
        } else if prev.touches(last) && next.touches(first) {
            fits.push((i + 1, true));
        }
    }
    match fits[..] {
        [(at, back)] => (Some(at), if back { order.into_iter().rev().collect() } else { order }),
        _ => (None, order),
    }
}

pub struct CreateRelation;

impl Tool for CreateRelation {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "create_relation",
            icon: "network",
            name: "Create relation",
            description: "A new relation with the selection as members (then pick its type, e.g. a route)",
            category: Category::Relations,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if sel.iter().any(|&p| ds.is_live(p)) {
            Ok(())
        } else {
            Err("Select the members first".into())
        }
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let mut cmd = Command::new("Create relation");
        let members = sel.iter().filter(|&&p| ds.is_live(p)).map(|&prim| Member { prim, role: Sym::EMPTY }).collect();
        let r = cmd.add_relation(ds, members);
        Ok(Output { command: cmd, select: Some(vec![Prim::Relation(r)]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{w, B};

    #[test]
    fn update_multipolygon_adds_rings_and_fixes_roles() {
        let mut b = B::new();
        let sq = |b: &mut B, lo: f64, hi: f64, tags: &[(&str, &str)]| {
            let c: Vec<_> = [(lo, lo), (lo, hi), (hi, hi), (hi, lo)].iter().map(|&(a, c)| b.point(a, c)).collect();
            b.way(&[c[0], c[1], c[2], c[3], c[0]], tags)
        };
        let outer = sq(&mut b, 0.0, 1.0, &[]);
        let hole = sq(&mut b, 0.4, 0.6, &[("landuse", "forest")]);
        let island = sq(&mut b, 0.45, 0.55, &[("natural", "water")]);
        let r = b.rel(&[(w(outer), "inner")], &[("type", "multipolygon"), ("landuse", "forest")]);
        let mut ds = b.done();
        let only = [Prim::Relation(r)];
        UpdateMultipolygon.check(&ds, &only).unwrap();
        let out = UpdateMultipolygon.run(&mut ds, &only, &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        assert_eq!(ds.str(ds.relation(r).members[0].role), "outer");
        assert!(UpdateMultipolygon.check(&ds, &only).unwrap_err().contains("already fit"));
        let sel = [Prim::Relation(r), w(hole), w(island)];
        let out = UpdateMultipolygon.run(&mut ds, &sel, &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let roles: Vec<&str> = ds.relation(r).members.iter().map(|m| ds.str(m.role)).collect();
        assert_eq!(roles, ["outer", "inner", "outer"]);
        assert_eq!(ds.tag(w(hole), "landuse"), None, "the hole gave up the multipolygon's tags");
        assert_eq!(ds.tag(w(island), "natural"), Some("water"));
    }

    #[test]
    fn members_sort_into_chains() {
        let mut b = B::new();
        let n: Vec<_> = (0..5).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let post = b.point(0.001, 0.0);
        let w1 = b.way(&[n[0], n[1]], &[]);
        let w2 = b.way(&[n[1], n[2]], &[]);
        let w3 = b.way(&[n[3], n[2]], &[]);
        let w4 = b.way(&[n[3], n[4]], &[]);
        let r = b.rel(&[(w(w3), ""), (w(w1), ""), (w(w4), ""), (Prim::Node(post), "guidepost"), (w(w2), "")], &[("type", "route"), ("route", "hiking")]);
        let mut ds = b.done();
        let out = SortMembers.run(&mut ds, &[Prim::Relation(r)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let order: Vec<Prim> = ds.relation(r).members.iter().map(|m| m.prim).collect();
        assert_eq!(order[0], Prim::Node(post), "points first");
        let ways = &order[1..];
        let fwd = [w(w1), w(w2), w(w3), w(w4)];
        let back = [w(w4), w(w3), w(w2), w(w1)];
        assert!(ways == fwd || ways == back, "{ways:?}");
        assert!(SortMembers.check(&ds, &[Prim::Relation(r)]).unwrap_err().contains("already"));
    }

    #[test]
    fn new_ways_go_where_they_join_the_route() {
        let mut b = B::new();
        let n: Vec<_> = (0..8).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let away = [b.point(0.01, 0.0), b.point(0.01, 0.001)];
        let post = b.point(0.001, 0.0);
        let way = |b: &mut B, i: usize, j: usize| w(b.way(&[n[i], n[j]], &[]));
        let [w12, w23, w45] = [(1, 2), (2, 3), (4, 5)].map(|(i, j)| way(&mut b, i, j));
        let gap = way(&mut b, 4, 3);
        let [after, after2] = [way(&mut b, 6, 5), way(&mut b, 6, 7)];
        let before = way(&mut b, 0, 1);
        let nowhere = w(b.way(&away, &[]));
        let with_gap = b.rel(&[(Prim::Node(post), "stop"), (w12, ""), (w23, ""), (w45, "")], &[("type", "route"), ("route", "bus")]);
        let route = b.rel(&[(Prim::Node(post), "stop"), (w12, ""), (w23, ""), (gap, ""), (w45, "")], &[("type", "route"), ("route", "bus")]);
        let area = b.rel(&[(w12, "outer")], &[("type", "multipolygon")]);
        let ds = b.done();
        assert_eq!(connect_at(&ds, with_gap, &[gap]), (Some(3), vec![gap]), "closes the gap");
        assert_eq!(connect_at(&ds, with_gap, &[after]).0, None);
        assert_eq!(connect_at(&ds, route, &[after2, after]), (Some(5), vec![after, after2]), "after the last way, chained from it");
        assert_eq!(connect_at(&ds, route, &[before]), (Some(1), vec![before]), "before the first way, after the stop");
        assert_eq!(connect_at(&ds, route, &[nowhere]), (None, vec![nowhere]));
        assert_eq!(connect_at(&ds, route, &[before, after]).0, None);
        assert_eq!(connect_at(&ds, area, &[w23]), (None, vec![w23]));
    }

    #[test]
    fn members_sort_through_a_roundabout() {
        let mut b = B::new();
        let [s, p, q, c, t] = [(0.0, 0.0), (0.0, 0.001), (0.001, 0.0015), (0.0, 0.002), (0.0, 0.003)].map(|(lat, lon)| b.point(lat, lon));
        let k = b.point(-0.001, 0.0015);
        let into = w(b.way(&[s, p], &[]));
        let ring = w(b.way(&[k, p, q, c, k], &[("highway", "primary"), ("junction", "roundabout")]));
        let out = w(b.way(&[c, t], &[]));
        let r = b.rel(&[(out, ""), (into, ""), (ring, "")], &[("type", "route"), ("route", "hiking")]);
        let r2 = b.rel(&[(into, ""), (ring, ""), (out, "")], &[("type", "route"), ("route", "hiking")]);
        let mut ds = b.done();
        let run = SortMembers.run(&mut ds, &[Prim::Relation(r)], &Value::Null).unwrap();
        ds.apply_all(run.command.edits);
        let order: Vec<Prim> = ds.relation(r).members.iter().map(|m| m.prim).collect();
        assert!(order == [into, ring, out] || order == [out, ring, into], "{order:?}");
        assert!(SortMembers.check(&ds, &[Prim::Relation(r2)]).unwrap_err().contains("already"));
        assert!(SortMembers.run(&mut ds, &[Prim::Relation(r2)], &serde_json::json!({ "from": 2 })).err().is_some_and(|e| e.contains("already")));
    }

    #[test]
    fn members_sort_from_one_on() {
        let mut b = B::new();
        let [s, x, a, bb, c, d] = [(0.0, -0.002), (0.0, 0.0), (0.001, 0.001), (0.001, 0.002), (-0.001, 0.001), (-0.001, 0.002)].map(|(lat, lon)| b.point(lat, lon));
        let e0 = w(b.way(&[s, x], &[]));
        let e1 = w(b.way(&[x, a], &[]));
        let e2 = w(b.way(&[a, bb], &[]));
        let e3 = w(b.way(&[bb, x], &[]));
        let e4 = w(b.way(&[x, c], &[]));
        let e5 = w(b.way(&[c, d], &[]));
        let e6 = w(b.way(&[d, x], &[]));
        let order = |ds: &DataSet, r| ds.relation(r).members.iter().map(|m| m.prim).collect::<Vec<Prim>>();
        let sort = |ds: &mut DataSet, r, from: usize| {
            let out = SortMembers.run(ds, &[Prim::Relation(r)], &serde_json::json!({ "from": from }))?;
            ds.apply_all(out.command.edits);
            Ok::<(), String>(())
        };
        let route = |list: &[Prim]| list.iter().map(|&p| (p, "")).collect::<Vec<_>>();
        let r1 = b.rel(&route(&[e0, e1, e4, e5, e6, e2, e3]), &[("type", "route"), ("route", "hiking")]);
        let r2 = b.rel(&route(&[e3, e2, e6, e0, e1, e4, e5]), &[("type", "route"), ("route", "hiking")]);
        let mut ds = b.done();
        sort(&mut ds, r1, 2).unwrap();
        assert_eq!(order(&ds, r1), [e0, e1, e2, e3, e4, e5, e6]);
        sort(&mut ds, r2, 2).unwrap();
        assert_eq!(order(&ds, r2), [e3, e2, e1, e6, e5, e4, e0]);
        assert!(sort(&mut ds, r2, 2).unwrap_err().contains("already"));
        assert!(sort(&mut ds, r2, 7).is_err(), "past the last member");
    }

    #[test]
    fn route_stops_and_platforms_stay_in_front() {
        let mut b = B::new();
        let n: Vec<_> = (0..4).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let p: Vec<_> = (0..4).map(|i| b.point(0.0002, i as f64 * 0.001)).collect();
        let w1 = b.way(&[n[0], n[1]], &[("highway", "residential")]);
        let w2 = b.way(&[n[1], n[2]], &[("highway", "residential")]);
        let w3 = b.way(&[n[2], n[3]], &[("highway", "residential")]);
        let plat1 = b.way(&[n[1], p[1]], &[("public_transport", "platform")]);
        let plat2 = b.way(&[n[2], p[2]], &[("public_transport", "platform")]);
        let stop = Prim::Node(n[0]);
        let r = b.rel(
            &[(stop, "stop"), (w(plat1), "platform"), (w(w2), ""), (Prim::Node(n[3]), "stop_exit_only"), (w(plat2), "platform_exit_only"), (w(w1), ""), (w(w3), "")],
            &[("type", "route"), ("route", "bus")],
        );
        let mut ds = b.done();
        let out = SortMembers.run(&mut ds, &[Prim::Relation(r)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let order: Vec<Prim> = ds.relation(r).members.iter().map(|m| m.prim).collect();
        assert_eq!(order[..4], [stop, w(plat1), Prim::Node(n[3]), w(plat2)], "stops and platforms first, in their order");
        let ways = &order[4..];
        assert!(ways == [w(w1), w(w2), w(w3)] || ways == [w(w3), w(w2), w(w1)], "{ways:?}");
    }

    #[test]
    fn multipolygon_roles_and_tags() {
        let mut b = B::new();
        let o: Vec<_> = [(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)].iter().map(|&(a, c)| b.point(a, c)).collect();
        let i: Vec<_> = [(0.4, 0.4), (0.4, 0.6), (0.6, 0.6), (0.6, 0.4)].iter().map(|&(a, c)| b.point(a, c)).collect();
        let outer = b.way(&[o[0], o[1], o[2], o[3], o[0]], &[("landuse", "forest"), ("source", "survey")]);
        let inner = b.way(&[i[0], i[1], i[2], i[3], i[0]], &[]);
        let mut ds = b.done();
        let sel = [w(inner), w(outer)];
        CreateMultipolygon.check(&ds, &sel).unwrap();
        let out = CreateMultipolygon.run(&mut ds, &sel, &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let Some(&[Prim::Relation(r)]) = out.select.as_deref() else { panic!() };
        let rp = Prim::Relation(r);
        assert_eq!(ds.tag(rp, "type"), Some("multipolygon"));
        assert_eq!(ds.tag(rp, "landuse"), Some("forest"));
        assert_eq!(ds.tag(w(outer), "landuse"), None, "area tags moved");
        assert_eq!(ds.tag(w(outer), "source"), Some("survey"));
        let roles: Vec<(Prim, &str)> = ds.relation(r).members.iter().map(|m| (m.prim, ds.str(m.role))).collect();
        assert!(roles.contains(&(w(outer), "outer")) && roles.contains(&(w(inner), "inner")));
    }

    #[test]
    fn open_ways_must_close() {
        let mut b = B::new();
        let (a, c) = (b.point(0.0, 0.0), b.point(0.0, 1.0));
        let x = b.way(&[a, c], &[]);
        let ds = b.done();
        assert!(CreateMultipolygon.check(&ds, &[w(x)]).is_err());
    }
}
