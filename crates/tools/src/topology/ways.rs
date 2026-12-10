use mapache_core::{Command, DataSet, Edit, Member, NodeIdx, Prim, RelIdx, WayIdx};
use rustc_hash::FxHashSet;
use serde_json::Value;

use crate::util::{new_node, nodes, remove_nodes_from_way, ways};
use crate::{Category, Output, Tool, ToolInfo};

pub(crate) fn merge_tags(ds: &DataSet, prims: &[Prim]) -> Result<Vec<(String, String)>, String> {
    merge_tag_lists(prims.iter().map(|&p| ds.tag_vec(p)))
}

fn merge_tag_lists(lists: impl IntoIterator<Item = Vec<(String, String)>>) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut conflicts = Vec::new();
    for list in lists {
        for (k, v) in list {
            match out.iter().find(|(kk, _)| *kk == k) {
                Some((_, vv)) if *vv != v => conflicts.push(k),
                Some(_) => {}
                None => out.push((k, v)),
            }
        }
    }
    if conflicts.is_empty() {
        Ok(out)
    } else {
        conflicts.sort();
        conflicts.dedup();
        Err(format!("Conflicting tags: {}", conflicts.join(", ")))
    }
}

fn oldest(ds: &DataSet, prims: &[Prim]) -> Prim {
    prims
        .iter()
        .copied()
        .filter(|&p| ds.meta(p).id > 0)
        .min_by_key(|&p| ds.meta(p).id)
        .unwrap_or(prims[0])
}

fn replace_members(ds: &DataSet, removed: &[(Prim, Option<Prim>)]) -> Vec<Edit> {
    let mut rels: Vec<RelIdx> = removed.iter().flat_map(|(p, _)| ds.relations_of(*p).iter().copied()).collect();
    rels.sort_unstable();
    rels.dedup();
    rels.into_iter()
        .map(|r| {
            let old = &ds.relation(r).members;
            let mut placed: FxHashSet<Prim> = FxHashSet::default();
            let members = old
                .iter()
                .filter_map(|m| match removed.iter().find(|(p, _)| *p == m.prim) {
                    None => Some(*m),
                    Some((_, None)) => None,
                    Some((_, Some(to))) => {
                        let already = old.iter().any(|o| o.prim == *to) || !placed.insert(*to);
                        (!already).then_some(Member { prim: *to, role: m.role })
                    }
                })
                .collect();
            Edit::Members { rel: r, members }
        })
        .collect()
}

pub struct Split;

fn split_plan(ds: &DataSet, w: WayIdx, at: &FxHashSet<NodeIdx>) -> Option<(Vec<NodeIdx>, Vec<usize>)> {
    let way = ds.way(w);
    if way.is_closed() {
        let ring = way.ring();
        let s = ring.iter().position(|n| at.contains(n))?;
        let mut seq: Vec<NodeIdx> = ring[s..].iter().chain(&ring[..s]).copied().collect();
        seq.push(seq[0]);
        let cuts: Vec<usize> = (1..seq.len() - 1).filter(|&i| at.contains(&seq[i])).collect();
        (!cuts.is_empty()).then_some((seq, cuts))
    } else {
        let cuts: Vec<usize> = (1..way.nodes.len().saturating_sub(1)).filter(|&i| at.contains(&way.nodes[i])).collect();
        (!cuts.is_empty()).then(|| (way.nodes.clone(), cuts))
    }
}

impl Tool for Split {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "split_way",
            icon: "scissors",
            name: "Split way",
            description: "Split ways at the selected nodes",
            category: Category::Topology,
            shortcut: Some("P"),
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let at: FxHashSet<NodeIdx> = nodes(sel).into_iter().collect();
        if at.is_empty() {
            return Err("Select the node to split at".into());
        }
        let any = at.iter().any(|&n| ds.parent_ways(n).into_iter().any(|w| split_plan(ds, w, &at).is_some()));
        if any {
            Ok(())
        } else {
            Err("The node is not in the middle of any way (closed ways need two)".into())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let at: FxHashSet<NodeIdx> = nodes(sel).into_iter().collect();
        let selected_ways = ways(sel);
        let mut targets: Vec<WayIdx> = if selected_ways.is_empty() {
            at.iter().flat_map(|&n| ds.parent_ways(n)).collect()
        } else {
            selected_ways
        };
        targets.sort_unstable();
        targets.dedup();

        let mut cmd = Command::new("Split way");
        let mut result = Vec::new();
        let mut splitter = super::split::Splitter::new();
        for w in targets {
            let Some((seq, cuts)) = split_plan(ds, w, &at) else { continue };
            if !ds.way(w).is_closed() {
                result.extend(splitter.split(ds, &mut cmd, w, &at).into_iter().map(|p| Prim::Way(p.0)));
                continue;
            }
            let mut bounds = vec![0];
            bounds.extend(&cuts);
            bounds.push(seq.len() - 1);
            let pieces: Vec<Vec<NodeIdx>> = bounds.windows(2).map(|b| seq[b[0]..=b[1]].to_vec()).collect();
            let tags = mapache_core::Tags::from(ds.tags(Prim::Way(w)));
            cmd.push(Edit::WayNodes { way: w, nodes: pieces[0].clone() });
            result.push(Prim::Way(w));
            let mut new_ways = Vec::new();
            for piece in &pieces[1..] {
                let nw = cmd.add_way(ds, piece.clone());
                cmd.push(Edit::Tags { prim: Prim::Way(nw), tags: tags.clone() });
                new_ways.push(nw);
                result.push(Prim::Way(nw));
            }
            let placed: Vec<(WayIdx, Vec<NodeIdx>)> = std::iter::once(w).chain(new_ways.iter().copied()).zip(pieces.iter().cloned()).collect();
            for &r in ds.relations_of(Prim::Way(w)).to_vec().iter() {
                splitter.place(ds, r, w, &placed);
            }
        }
        splitter.finish(ds, &mut cmd);
        cmd.name = format!("Split way into {} parts", result.len());
        Ok(Output { command: cmd, select: Some(result) })
    }
}

pub struct Combine;

fn chain(ds: &DataSet, ws: &[WayIdx]) -> Result<(Vec<NodeIdx>, Vec<WayIdx>), String> {
    let mut seq = ds.way(ws[0]).nodes.clone();
    let mut rest: Vec<WayIdx> = ws[1..].to_vec();
    let mut reversed = Vec::new();
    while !rest.is_empty() {
        let (first, last) = (seq[0], *seq.last().unwrap());
        let found = rest.iter().position(|&w| {
            let n = &ds.way(w).nodes;
            [n[0], *n.last().unwrap()].iter().any(|&x| x == first || x == last)
        });
        let Some(i) = found else {
            return Err("The ways do not form a continuous chain".into());
        };
        let w = rest.remove(i);
        let mut n = ds.way(w).nodes.clone();
        if n[0] == last {
            seq.extend_from_slice(&n[1..]);
        } else if *n.last().unwrap() == last {
            n.reverse();
            seq.extend_from_slice(&n[1..]);
            reversed.push(w);
        } else if *n.last().unwrap() == first {
            n.extend_from_slice(&seq[1..]);
            seq = n;
        } else {
            n.reverse();
            n.extend_from_slice(&seq[1..]);
            seq = n;
            reversed.push(w);
        }
    }
    if reversed.len() * 2 > ws.len() {
        seq.reverse();
        reversed = ws.iter().copied().filter(|w| !reversed.contains(w)).collect();
    }
    Ok((seq, reversed))
}

fn reversed_tags(ds: &DataSet, w: WayIdx) -> Vec<(String, String)> {
    use crate::geometry::{oneway_key, reverse_key, reverse_value};
    ds.tag_pairs(Prim::Way(w))
        .map(|(k, v)| {
            let v = match v {
                "yes" | "true" | "1" if oneway_key(k) => "-1".to_string(),
                _ => reverse_value(k, v),
            };
            (reverse_key(k), v)
        })
        .collect()
}

impl Tool for Combine {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "combine_ways",
            icon: "git-merge",
            name: "Combine ways",
            description: "Join ways that share end nodes into one",
            category: Category::Topology,
            shortcut: Some("C"),
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let ws = ways(sel);
        if ws.len() < 2 {
            return Err("Select at least two ways".into());
        }
        chain(ds, &ws).map(|_| ())
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let ws = ways(sel);
        self.check(ds, sel)?;
        let (seq, reversed) = chain(ds, &ws)?;
        let prims: Vec<Prim> = ws.iter().map(|&w| Prim::Way(w)).collect();
        let tags = merge_tag_lists(ws.iter().map(|&w| {
            if reversed.contains(&w) { reversed_tags(ds, w) } else { ds.tag_vec(Prim::Way(w)) }
        }))?;
        let keep = oldest(ds, &prims);
        let Prim::Way(kw) = keep else { unreachable!() };
        let mut cmd = Command::new(format!("Combine {} ways", ws.len()));
        let tags = ds.make_tags(tags.iter());
        cmd.push(Edit::Tags { prim: keep, tags });
        let removed: Vec<(Prim, Option<Prim>)> = prims.iter().filter(|&&p| p != keep).map(|&p| (p, Some(keep))).collect();
        cmd.edits.extend(replace_members(ds, &removed));
        for &p in &prims {
            if p != keep {
                cmd.push(ds.delete_edit(p));
            }
        }
        cmd.push(Edit::WayNodes { way: kw, nodes: seq });
        Ok(Output { command: cmd, select: Some(vec![keep]) })
    }
}

pub struct Merge;

impl Tool for Merge {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "merge_nodes",
            icon: "combine",
            name: "Merge nodes",
            description: "Merge the nodes into one, at the position of the last selected",
            category: Category::Topology,
            shortcut: Some("M"),
            params: vec![],
        }
    }
    fn check(&self, _: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if nodes(sel).len() < 2 {
            Err("Select at least two nodes".into())
        } else {
            Ok(())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let ns = nodes(sel);
        let prims: Vec<Prim> = ns.iter().map(|&n| Prim::Node(n)).collect();
        let tags = merge_tags(ds, &prims)?;
        let keep = oldest(ds, &prims);
        let Prim::Node(kn) = keep else { unreachable!() };
        let others: FxHashSet<NodeIdx> = ns.iter().copied().filter(|&n| n != kn).collect();
        let pos = ds.coord(*ns.last().unwrap());

        let mut cmd = Command::new(format!("Merge {} nodes", ns.len()));
        cmd.push(Edit::Coord { node: kn, coord: pos });
        let tags = ds.make_tags(tags.iter());
        cmd.push(Edit::Tags { prim: keep, tags });

        let mut parent_ways: Vec<WayIdx> = others.iter().flat_map(|&n| ds.parent_ways(n)).collect();
        parent_ways.sort_unstable();
        parent_ways.dedup();
        let mut delete = Vec::new();
        for w in parent_ways {
            let replaced: Vec<NodeIdx> = ds.way(w).nodes.iter().map(|n| if others.contains(n) { kn } else { *n }).collect();
            match remove_nodes_from_way(&replaced, &|_| false) {
                Some(nodes) => {
                    cmd.push(Edit::WayNodes { way: w, nodes });
                }
                None => delete.push(Prim::Way(w)),
            }
        }
        let mut removed: Vec<(Prim, Option<Prim>)> = delete.iter().map(|&p| (p, None)).collect();
        for &n in &others {
            removed.push((Prim::Node(n), Some(keep)));
            delete.push(Prim::Node(n));
        }
        cmd.edits.extend(replace_members(ds, &removed));
        for p in delete {
            cmd.push(ds.delete_edit(p));
        }
        Ok(Output { command: cmd, select: Some(vec![keep]) })
    }
}

pub struct Unglue;

impl Tool for Unglue {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "unglue",
            icon: "unlink",
            name: "Disconnect",
            description: "Separate ways at the selected shared nodes (each way gets its own node)",
            category: Category::Topology,
            shortcut: Some("G"),
            params: vec![],
        }
    }
    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        let ns = nodes(sel);
        if !ns.is_empty() && ns.len() == sel.len() && ns.iter().any(|&n| ds.parent_ways(n).len() > 1) {
            Ok(())
        } else {
            Err("Select nodes shared by several ways".into())
        }
    }
    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let mut cmd = Command::new("Disconnect");
        let mut new_nodes = Vec::new();
        for n in nodes(sel) {
            let parents = ds.parent_ways(n);
            for &w in parents.iter().skip(1) {
                let copy = new_node(ds, &mut cmd, ds.coord(n), None);
                let nodes: Vec<NodeIdx> = ds.way(w).nodes.iter().map(|&x| if x == n { copy } else { x }).collect();
                cmd.push(Edit::WayNodes { way: w, nodes });
                new_nodes.push(Prim::Node(copy));
            }
        }
        let mut select: Vec<Prim> = sel.to_vec();
        select.extend(new_nodes);
        Ok(Output { command: cmd, select: Some(select) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;

    #[test]
    fn split_open_way_in_two() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = (0..4).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let w1 = b.way(&ns, &[("highway", "residential")]);
        let mut ds = b.done();
        let out = Split.run(&mut ds, &[n(ns[2])], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let sel = out.select.unwrap();
        assert_eq!(sel.len(), 2);
        assert_eq!(ds.way(w1).nodes, ns[..3].to_vec());
        let Prim::Way(w2) = sel[1] else { panic!() };
        assert_eq!(ds.way(w2).nodes, ns[2..].to_vec());
        assert_eq!(ds.tag(Prim::Way(w2), "highway"), Some("residential"));
        assert!(ds.meta(Prim::Way(w2)).is_new());
    }

    #[test]
    fn split_keeps_restrictions_valid() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = (0..5).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let a = b.way(&ns[..4], &[("highway", "residential")]);
        let c = b.way(&ns[3..], &[("highway", "residential")]);
        let turn = b.rel(&[(w(a), "from"), (n(ns[3]), "via"), (w(c), "to")], &[("type", "restriction"), ("restriction", "no_u_turn")]);
        let bus = b.rel(&[(w(a), ""), (w(c), "")], &[("type", "route"), ("route", "bus")]);
        let mut ds = b.done();
        let out = Split.run(&mut ds, &[n(ns[1])], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let Prim::Way(a2) = out.select.unwrap()[1] else { panic!() };
        let from: Vec<Prim> = ds.relation(turn).members.iter().map(|m| m.prim).collect();
        assert_eq!(from, vec![w(a2), n(ns[3]), w(c)]);
        assert_eq!(ds.relation(bus).members.len(), 3);
    }

    #[test]
    fn split_follows_the_route_s_direction() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = (0..5).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let a = b.way(&ns[..4], &[("highway", "residential")]);
        let c = b.way(&ns[3..], &[("highway", "residential")]);
        let back = b.rel(&[(w(c), ""), (w(a), "")], &[("type", "route"), ("route", "bus")]);
        let fwd = b.rel(&[(w(a), ""), (w(c), "")], &[("type", "route"), ("route", "bus")]);
        let lanes = b.rel(&[(w(a), "from"), (n(ns[3]), "via"), (w(c), "to")], &[("type", "connectivity"), ("connectivity", "1:1")]);
        let mut ds = b.done();
        let out = Split.run(&mut ds, &[n(ns[1])], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let Prim::Way(a2) = out.select.unwrap()[1] else { panic!() };
        let members = |r| ds.relation(r).members.iter().map(|m| m.prim).collect::<Vec<_>>();
        assert_eq!(members(back), vec![w(c), w(a2), w(a)]);
        assert_eq!(members(fwd), vec![w(a), w(a2), w(c)]);
        assert_eq!(members(lanes), vec![w(a2), n(ns[3]), w(c)]);
    }

    #[test]
    fn combine_reverses_as_needed_and_detects_conflicts() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = (0..5).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let w1 = b.way(&ns[..3], &[("highway", "path")]);
        let w2 = b.way(&[ns[4], ns[3], ns[2]], &[("highway", "path"), ("name", "A")]);
        let w3 = b.way(&[ns[4], ns[0]], &[("highway", "track")]);
        let mut ds = b.done();
        let out = Combine.run(&mut ds, &[w(w2), w(w1)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        assert_eq!(out.select, Some(vec![w(w1)]), "oldest kept");
        assert!(!ds.is_live(w(w2)));
        assert_eq!(ds.way(w1).nodes.len(), 5);
        assert_eq!(ds.tag(w(w1), "name"), Some("A"));
        let err = Combine.check(&ds, &[w(w1), w(w3)]);
        assert!(err.is_ok());
        assert!(Combine.run(&mut ds, &[w(w1), w(w3)], &Value::Null).is_err(), "highway conflict");
    }

    #[test]
    fn combine_turns_the_tags_of_reversed_ways() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = (0..5).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let a = b.way(&ns[..3], &[("highway", "residential"), ("oneway", "yes")]);
        let c = b.way(&[ns[4], ns[3], ns[2]], &[("highway", "residential"), ("oneway", "yes")]);
        let d = b.way(&[ns[4], ns[3], ns[2]], &[("highway", "residential"), ("oneway", "-1"), ("sidewalk", "left"), ("cycleway:right", "lane")]);
        let mut ds = b.done();
        let err = Combine.run(&mut ds, &[w(a), w(c)], &Value::Null).err().unwrap();
        assert!(err.contains("oneway"), "{err}");
        let out = Combine.run(&mut ds, &[w(a), w(d)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        assert_eq!(ds.way(a).nodes, ns);
        assert_eq!(ds.tag(w(a), "oneway"), Some("yes"));
        assert_eq!(ds.tag(w(a), "sidewalk"), Some("right"));
        assert_eq!(ds.tag(w(a), "cycleway:left"), Some("lane"));
        assert_eq!(ds.tag(w(a), "cycleway:right"), None);
    }

    #[test]
    fn combine_three_ways_of_one_route() {
        let mut b = B::new();
        let ns: Vec<NodeIdx> = (0..4).map(|i| b.point(0.0, i as f64 * 0.001)).collect();
        let w1 = b.way(&ns[..2], &[("highway", "path")]);
        let w2 = b.way(&ns[1..3], &[("highway", "path")]);
        let w3 = b.way(&ns[2..], &[("highway", "path")]);
        let route = b.rel(&[(w(w1), ""), (w(w2), ""), (w(w3), "")], &[("type", "route")]);
        let other = b.rel(&[(w(w2), "a"), (w(w3), "b")], &[("type", "route")]);
        let mut ds = b.done();
        let out = Combine.run(&mut ds, &[w(w1), w(w2), w(w3)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        let members = |ds: &DataSet, r| ds.relation(r).members.iter().map(|m| (m.prim, ds.str(m.role).to_string())).collect::<Vec<_>>();
        assert_eq!(members(&ds, route), vec![(w(w1), String::new())]);
        assert_eq!(members(&ds, other), vec![(w(w1), "a".to_string())]);
    }

    #[test]
    fn merge_three_nodes_of_one_relation() {
        let mut b = B::new();
        let (a, c, d, e) = (b.point(0.0, 0.0), b.point(0.0, 0.001), b.point(0.0, 0.002), b.point(0.0, 0.003));
        let short = b.way(&[c, d], &[]);
        let r = b.rel(&[(n(c), "stop"), (n(d), "stop"), (n(e), "stop"), (w(short), "")], &[("type", "route")]);
        let mut ds = b.done();
        let out = Merge.run(&mut ds, &[n(c), n(d), n(e), n(a)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        assert!(!ds.is_live(w(short)));
        let Some(keep) = out.select.as_ref().map(|s| s[0]) else { panic!() };
        assert_eq!(ds.relation(r).members.iter().map(|m| m.prim).collect::<Vec<_>>(), vec![keep]);
    }

    #[test]
    fn merge_nodes_rewires_ways() {
        let mut b = B::new();
        let (a, c, d, e) = (b.point(0.0, 0.0), b.point(0.0, 0.001), b.point(0.0, 0.0011), b.point(0.0, 0.002));
        let w1 = b.way(&[a, c], &[]);
        let w2 = b.way(&[d, e], &[]);
        let mut ds = b.done();
        let out = Merge.run(&mut ds, &[n(d), n(c)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        assert!(!ds.is_live(n(d)));
        assert_eq!(ds.way(w2).nodes, vec![c, e]);
        assert_eq!(ds.way(w1).nodes, vec![a, c]);
        let mut pw = ds.parent_ways(c);
        pw.sort();
        assert_eq!(pw, vec![w1, w2]);
    }
    #[test]
    fn unglue_gives_the_second_way_its_own_node() {
        let mut b = B::new();
        let (a, c, d) = (b.point(0.0, 0.0), b.point(0.0, 0.001), b.point(0.001, 0.0));
        let w1 = b.way(&[a, c], &[("highway", "residential")]);
        let w2 = b.way(&[a, d], &[("highway", "service")]);
        let mut ds = b.done();
        let out = Unglue.run(&mut ds, &[n(a)], &Value::Null).unwrap();
        ds.apply_all(out.command.edits);
        assert_eq!(out.select.unwrap().len(), 2);
        assert_ne!(ds.way(w1).nodes[0], ds.way(w2).nodes[0]);
    }
}
