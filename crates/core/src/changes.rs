use crate::dataset::{flags, DataSet, NodeIdx, OsmType, Prim, RelIdx, WayIdx};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Changes {
    pub created: Vec<Prim>,
    pub modified: Vec<Prim>,
    pub deleted: Vec<Prim>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.created.is_empty() && self.modified.is_empty() && self.deleted.is_empty()
    }
    pub fn len(&self) -> usize {
        self.created.len() + self.modified.len() + self.deleted.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadResult {
    pub kind: OsmType,
    pub old_id: i64,
    pub new_id: Option<i64>,
    pub new_version: Option<u32>,
    pub changeset: u64,
}

impl DataSet {
    pub fn changes(&self) -> Changes {
        self.with_changes(Changes::clone)
    }

    pub(crate) fn with_changes<R>(&self, f: impl FnOnce(&Changes) -> R) -> R {
        let mut cache = self.changes_cache.lock().unwrap_or_else(|e| e.into_inner());
        match &*cache {
            Some((g, c)) if *g == self.generation() => f(c),
            _ => f(&cache.insert((self.generation(), self.work_out_changes())).1),
        }
    }

    fn work_out_changes(&self) -> Changes {
        let mut c = Changes::default();
        let all = self
            .node_indices()
            .map(Prim::Node)
            .chain(self.way_indices().map(Prim::Way))
            .chain(self.relation_indices().map(Prim::Relation));
        let mut new_rels = Vec::new();
        for p in all {
            let m = self.meta(p);
            if !m.is_to_upload() {
                continue;
            }
            match (m.is_new(), m.is_deleted()) {
                (true, _) => match p {
                    Prim::Relation(r) => new_rels.push(r),
                    _ => c.created.push(p),
                },
                (false, true) => c.deleted.push(p),
                (false, false) => c.modified.push(p),
            }
        }
        c.created.extend(self.children_first(new_rels).into_iter().map(Prim::Relation));
        c.deleted.sort_by_key(|p| match p {
            Prim::Relation(_) => 0,
            Prim::Way(_) => 1,
            Prim::Node(_) => 2,
        });
        let rels = c.deleted.iter().take_while(|p| matches!(p, Prim::Relation(_))).count();
        let deleted_rels: Vec<RelIdx> = c.deleted[..rels].iter().filter_map(|p| p.relation()).collect();
        let mut ordered = self.children_first(deleted_rels);
        ordered.reverse();
        for (slot, r) in c.deleted[..rels].iter_mut().zip(ordered) {
            *slot = Prim::Relation(r);
        }
        c
    }

    pub fn changes_of(&self, prims: impl IntoIterator<Item = Prim>) -> Changes {
        let mut need = std::collections::HashSet::new();
        let mut stack: Vec<Prim> = prims.into_iter().collect();
        while let Some(p) = stack.pop() {
            if !need.insert(p) {
                continue;
            }
            let new = |q: &Prim| self.meta(*q).is_new() && !need.contains(q);
            match p {
                Prim::Way(w) => stack.extend(self.way(w).nodes.iter().map(|&n| Prim::Node(n)).filter(new)),
                Prim::Relation(r) => stack.extend(self.relation(r).members.iter().map(|m| m.prim).filter(new)),
                Prim::Node(_) => {}
            }
        }
        let mut c = self.changes();
        for list in [&mut c.created, &mut c.modified, &mut c.deleted] {
            list.retain(|p| need.contains(p));
        }
        c
    }

    fn children_first(&self, rels: Vec<RelIdx>) -> Vec<RelIdx> {
        let set: std::collections::HashSet<RelIdx> = rels.iter().copied().collect();
        let mut done = std::collections::HashSet::with_capacity(rels.len());
        let mut out: Vec<RelIdx> = Vec::with_capacity(rels.len());
        let mut pending = rels;
        while !pending.is_empty() {
            let before = pending.len();
            pending.retain(|&r| {
                let ready = self.relation(r).members.iter().all(|m| match m.prim {
                    Prim::Relation(child) => child == r || !set.contains(&child) || done.contains(&child),
                    _ => true,
                });
                if ready {
                    out.push(r);
                    done.insert(r);
                }
                !ready
            });
            if pending.len() == before {
                out.append(&mut pending);
            }
        }
        out
    }

    pub fn apply_upload(&mut self, results: &[UploadResult], user: &str) {
        let user = (!user.is_empty()).then(|| self.intern(user));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        for r in results {
            let prim = match r.kind {
                OsmType::Node => self.find_node(r.old_id).map(Prim::Node),
                OsmType::Way => self.find_way(r.old_id).map(Prim::Way),
                OsmType::Relation => self.find_relation(r.old_id).map(Prim::Relation),
            };
            let Some(p) = prim else { continue };
            match r.new_id {
                Some(id) => {
                    if id != r.old_id {
                        self.reassign_id(p, r.old_id, id);
                    }
                    let (version, changeset) = (r.new_version, u32::try_from(r.changeset).unwrap_or(0));
                    self.update_meta(p, |m| {
                        if let Some(v) = version {
                            m.version = v;
                        }
                        if let Some(u) = user {
                            m.user = u;
                        }
                        if changeset != 0 {
                            m.changeset = changeset;
                        }
                        m.timestamp = now;
                        m.flags &= !flags::MODIFIED;
                    });
                }
                None => {
                    self.update_meta(p, |m| m.flags = flags::DELETED);
                }
            }
            self.changed.insert(p);
        }
        self.generation = crate::dataset::Generation::next();
    }

    fn reassign_id(&mut self, p: Prim, old: i64, new: i64) {
        self.update_meta(p, |m| m.id = new);
        match p {
            Prim::Node(NodeIdx(i)) => self.node_ids.rekey(old, new, i, |j| self.nodes[j as usize].meta.id),
            Prim::Way(WayIdx(i)) => self.way_ids.rekey(old, new, i, |j| self.ways[j as usize].meta.id),
            Prim::Relation(RelIdx(i)) => self.rel_ids.rekey(old, new, i, |j| self.relations[j as usize].meta.id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edit, LatLon, Meta, Tags};

    #[test]
    fn changes_follow_edits_and_trials() {
        let mut ds = DataSet::new();
        let m = |id| Meta { id, version: 3, ..Default::default() };
        let a = ds.load_node(m(1), Tags::default(), LatLon::from_degrees(0.0, 0.0));
        let b = ds.load_node(m(2), Tags::default(), LatLon::from_degrees(0.0, 0.001));
        ds.finish_load();
        assert!(ds.changes().is_empty() && !ds.has_changes_to_upload());
        let undo = ds.apply_all(vec![Edit::Coord { node: a, coord: LatLon::from_degrees(0.0, 0.0005) }]);
        assert_eq!(ds.changes().modified, vec![Prim::Node(a)]);
        assert!(ds.has_changes_to_upload());
        ds.apply_all(undo);
        assert!(!ds.has_changes_to_upload(), "undone: nothing to upload");
        let kept = ds.changes_cache.lock().unwrap().as_ref().map(|c| c.0);
        assert_eq!(kept, Some(ds.generation()), "what it found is kept, not searched again next time");
        let t = ds.trial_start();
        let undo = ds.apply_all(vec![Edit::Coord { node: b, coord: LatLon::from_degrees(0.0, 0.002) }]);
        assert!(ds.changes().modified.contains(&Prim::Node(b)));
        ds.apply_all(undo);
        ds.trial_end(t);
        ds.apply_all(vec![Edit::Coord { node: a, coord: LatLon::from_degrees(0.0, 0.0007) }]);
        assert!(!ds.changes().modified.contains(&Prim::Node(b)), "nothing of the trial: {:?}", ds.changes());
    }

    #[test]
    fn changes_are_ordered_and_upload_results_apply() {
        let mut ds = DataSet::new();
        let m = |id| Meta { id, version: 3, ..Default::default() };
        let a = ds.load_node(m(1), Tags::default(), LatLon::from_degrees(0.0, 0.0));
        let bo = ds.intern("bo");
        let b = ds.load_node(Meta { user: bo, changeset: 5, timestamp: 1, ..m(2) }, Tags::default(), LatLon::from_degrees(0.0, 0.001));
        let gone = ds.load_node(m(3), Tags::default(), LatLon::from_degrees(0.0, 0.002));
        let w = ds.load_way(m(10), Tags::default(), vec![a, b]);
        ds.finish_load();

        let c = ds.alloc_node(LatLon::from_degrees(0.001, 0.0));
        let nw = ds.alloc_way();
        ds.apply_all(vec![
            ds.create_edit(Prim::Node(c)),
            ds.create_edit(Prim::Way(nw)),
            Edit::WayNodes { way: nw, nodes: vec![a, c] },
            Edit::Coord { node: b, coord: LatLon::from_degrees(0.0, 0.0015) },
            ds.delete_edit(Prim::Node(gone)),
        ]);
        let ch = ds.changes();
        assert_eq!(ch.created, vec![Prim::Node(c), Prim::Way(nw)]);
        assert_eq!(ch.modified, vec![Prim::Node(b)]);
        assert_eq!(ch.deleted, vec![Prim::Node(gone)]);
        let _ = w;

        let (cid, wid) = (ds.node(c).meta.id, ds.way(nw).meta.id);
        ds.apply_upload(&[
            UploadResult { kind: OsmType::Node, old_id: cid, new_id: Some(500), new_version: Some(1), changeset: 77 },
            UploadResult { kind: OsmType::Way, old_id: wid, new_id: Some(600), new_version: Some(1), changeset: 77 },
            UploadResult { kind: OsmType::Node, old_id: 2, new_id: Some(2), new_version: Some(4), changeset: 77 },
            UploadResult { kind: OsmType::Node, old_id: 3, new_id: None, new_version: None, changeset: 77 },
        ], "ana");
        assert!(ds.changes().is_empty(), "{:?}", ds.changes());
        assert_eq!(ds.find_node(500), Some(c));
        assert_eq!(ds.find_node(cid), None);
        assert_eq!(ds.find_way(600), Some(nw));
        assert_eq!(ds.node(b).meta.version(), 4);
        assert!(ds.node(gone).meta.is_deleted());
        for p in [Prim::Node(c), Prim::Way(nw), Prim::Node(b)] {
            let m = ds.meta(p);
            assert_eq!((ds.str(m.user), m.changeset), ("ana", 77), "{p:?}");
            assert!(m.timestamp > 1_700_000_000, "now: {}", m.timestamp);
        }
    }

    #[test]
    fn new_relations_put_children_first() {
        let mut ds = DataSet::new();
        let parent = ds.alloc_relation();
        let child = ds.alloc_relation();
        let pm = crate::Member { prim: Prim::Relation(child), role: crate::Sym::EMPTY };
        ds.apply_all(vec![
            ds.create_edit(Prim::Relation(parent)),
            ds.create_edit(Prim::Relation(child)),
            Edit::Members { rel: parent, members: vec![pm] },
        ]);
        assert_eq!(ds.changes().created, vec![Prim::Relation(child), Prim::Relation(parent)]);
    }

    #[test]
    fn deleted_relations_put_parents_first() {
        let mut ds = DataSet::new();
        let m = |id| Meta { id, version: 1, ..Default::default() };
        let member = |r| crate::Member { prim: Prim::Relation(r), role: crate::Sym::EMPTY };
        let a = ds.load_node(m(1), Tags::default(), LatLon::from_degrees(0.0, 0.0));
        let w = ds.load_way(m(10), Tags::default(), vec![a]);
        let child = ds.load_relation(m(20), Tags::default(), vec![crate::Member { prim: Prim::Way(w), role: crate::Sym::EMPTY }]);
        let parent = ds.load_relation(m(21), Tags::default(), vec![member(child)]);
        let top = ds.load_relation(m(22), Tags::default(), vec![member(parent), member(child)]);
        ds.finish_load();
        ds.apply_all([Prim::Relation(child), Prim::Relation(parent), Prim::Relation(top), Prim::Way(w), Prim::Node(a)].iter().map(|&p| ds.delete_edit(p)).collect());
        assert_eq!(
            ds.changes().deleted,
            vec![Prim::Relation(top), Prim::Relation(parent), Prim::Relation(child), Prim::Way(w), Prim::Node(a)]
        );
    }

    #[test]
    fn changes_of_a_selection_bring_the_new_objects_they_need() {
        let mut ds = DataSet::new();
        let m = |id| Meta { id, version: 1, ..Default::default() };
        let a = ds.load_node(m(1), Tags::default(), LatLon::from_degrees(0.0, 0.0));
        let b = ds.load_node(m(2), Tags::default(), LatLon::from_degrees(0.0, 0.001));
        let w = ds.load_way(m(10), Tags::default(), vec![a, b]);
        ds.finish_load();

        let c = ds.alloc_node(LatLon::from_degrees(0.001, 0.0));
        let (d, e) = (ds.alloc_node(LatLon::from_degrees(0.002, 0.0)), ds.alloc_node(LatLon::from_degrees(0.002, 0.001)));
        let other = ds.alloc_way();
        ds.apply_all(vec![
            ds.create_edit(Prim::Node(c)),
            Edit::WayNodes { way: w, nodes: vec![a, b, c] },
            Edit::Coord { node: a, coord: LatLon::from_degrees(0.0, 0.0001) },
            ds.create_edit(Prim::Node(d)),
            ds.create_edit(Prim::Node(e)),
            ds.create_edit(Prim::Way(other)),
            Edit::WayNodes { way: other, nodes: vec![d, e] },
        ]);
        let only = ds.changes_of([Prim::Way(w)]);
        assert_eq!(only.created, vec![Prim::Node(c)], "the way's new node comes along, the moved one doesn't");
        assert_eq!(only.modified, vec![Prim::Way(w)]);
        let drawn = ds.changes_of([Prim::Way(other)]);
        assert_eq!(drawn.created, vec![Prim::Node(d), Prim::Node(e), Prim::Way(other)]);
        assert!(ds.changes_of([Prim::Node(b)]).is_empty(), "an unchanged object adds nothing");
    }
}
