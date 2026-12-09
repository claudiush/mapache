use crate::dataset::{flags, DataSet, Member, NodeIdx, Prim, RelIdx, Tags, WayIdx};
use crate::geo::LatLon;

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Coord { node: NodeIdx, coord: LatLon },
    Tags { prim: Prim, tags: Tags },
    WayNodes { way: WayIdx, nodes: Vec<NodeIdx> },
    Members { rel: RelIdx, members: Vec<Member> },
    Flags { prim: Prim, flags: u8 },
    Version { prim: Prim, version: u32 },
}

pub fn remove_nodes_from_way(nodes: &[NodeIdx], removed: &dyn Fn(NodeIdx) -> bool) -> Option<Vec<NodeIdx>> {
    let closed = nodes.len() > 2 && nodes.first() == nodes.last();
    let mut v: Vec<NodeIdx> = nodes.iter().copied().filter(|&n| !removed(n)).collect();
    v.dedup();
    if closed {
        if v.first() != v.last()
            && let Some(&f) = v.first()
        {
            v.push(f);
        }
        if v.len() < 4 {
            return None;
        }
    } else if v.len() < 2 {
        return None;
    }
    Some(v)
}

pub const EDIT_NOTE_KEYS: &[&str] = &["source", "created_by", "note", "fixme", "FIXME"];

pub fn node_removal(ds: &DataSet, w: WayIdx, n: NodeIdx) -> Result<(Vec<NodeIdx>, bool), &'static str> {
    let nodes = remove_nodes_from_way(&ds.way(w).nodes, &|x| x == n).ok_or("the way would be left with too few nodes")?;
    let goes = !ds.ways_of(n).any(|o| o != w);
    if goes && ds.tag_pairs(Prim::Node(n)).any(|(k, _)| !EDIT_NOTE_KEYS.contains(&k)) {
        return Err("it has tags of its own");
    }
    if goes && !ds.relations_of(Prim::Node(n)).is_empty() {
        return Err("it is in a relation");
    }
    Ok((nodes, goes))
}

impl Edit {
    pub fn prim(&self) -> Prim {
        match self {
            Edit::Coord { node, .. } => Prim::Node(*node),
            Edit::Tags { prim, .. } | Edit::Flags { prim, .. } | Edit::Version { prim, .. } => *prim,
            Edit::WayNodes { way, .. } => Prim::Way(*way),
            Edit::Members { rel, .. } => Prim::Relation(*rel),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Command {
    pub name: String,
    pub edits: Vec<Edit>,
}

impl Command {
    pub fn new(name: impl Into<String>) -> Self {
        Command {
            name: name.into(),
            edits: Vec::new(),
        }
    }
    pub fn push(&mut self, e: Edit) -> &mut Self {
        self.edits.push(e);
        self
    }

    pub fn add_node(&mut self, ds: &mut DataSet, at: LatLon) -> NodeIdx {
        let n = ds.alloc_node(at);
        self.push(ds.create_edit(Prim::Node(n)));
        n
    }

    pub fn add_way(&mut self, ds: &mut DataSet, nodes: Vec<NodeIdx>) -> WayIdx {
        let w = ds.alloc_way();
        self.push(ds.create_edit(Prim::Way(w)));
        self.push(Edit::WayNodes { way: w, nodes });
        w
    }

    pub fn add_relation(&mut self, ds: &mut DataSet, members: Vec<Member>) -> RelIdx {
        let r = ds.alloc_relation();
        self.push(ds.create_edit(Prim::Relation(r)));
        self.push(Edit::Members { rel: r, members });
        r
    }

    pub fn add_relation_tagged(&mut self, ds: &mut DataSet, tags: Tags, members: Vec<Member>) -> RelIdx {
        let r = self.add_relation(ds, members);
        self.push(Edit::Tags { prim: Prim::Relation(r), tags });
        r
    }
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }
    pub fn touched(&self) -> Vec<Prim> {
        let mut v: Vec<Prim> = self
            .edits
            .iter()
            .map(|e| match e {
                Edit::Coord { node, .. } => Prim::Node(*node),
                Edit::Tags { prim, .. } | Edit::Flags { prim, .. } | Edit::Version { prim, .. } => *prim,
                Edit::WayNodes { way, .. } => Prim::Way(*way),
                Edit::Members { rel, .. } => Prim::Relation(*rel),
            })
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

impl DataSet {
    pub fn apply_all(&mut self, edits: Vec<Edit>) -> Vec<Edit> {
        let mut inv = Vec::with_capacity(edits.len() + 4);
        for e in edits {
            self.apply(e, &mut inv);
        }
        inv.reverse();
        inv
    }

    fn mark_modified(&mut self, p: Prim, inverse: &mut Vec<Edit>) {
        let old = self.meta(p).flags;
        if old & flags::MODIFIED == 0 {
            self.update_meta(p, |m| m.flags |= flags::MODIFIED);
            inverse.push(Edit::Flags { prim: p, flags: old });
        }
    }

    pub(crate) fn reindex_way(&mut self, w: WayIdx) {
        let b = self
            .ways
            .get(w.0 as usize)
            .filter(|way| way.meta.is_live())
            .map(|_| self.compute_way_bbox(w));
        self.index.set_way(w, b);
        self.changed.insert(Prim::Way(w));
    }

    fn reindex_parents(&mut self, n: NodeIdx) {
        for w in self.parent_ways(n) {
            self.reindex_way(w);
        }
    }

    pub fn apply(&mut self, e: Edit, inverse: &mut Vec<Edit>) {
        self.generation = crate::dataset::Generation::next();
        match e {
            Edit::Coord { node, coord } => {
                let i = node.0 as usize;
                let old = self.nodes[i].coord;
                if old == coord {
                    return;
                }
                self.nodes[i].coord = coord;
                if self.nodes[i].meta.is_live() {
                    if self.node_in_index(node) {
                        self.index.move_node(node, old, coord);
                    }
                    self.reindex_parents(node);
                }
                self.changed.insert(Prim::Node(node));
                self.mark_modified(Prim::Node(node), inverse);
                inverse.push(Edit::Coord { node, coord: old });
            }
            Edit::Tags { prim, tags } => {
                if *self.tags(prim) == *tags {
                    return;
                }
                let old = self.replace_tags(prim, &tags);
                if let Prim::Node(n) = prim {
                    self.sync_node_index(n);
                }
                self.changed.insert(prim);
                self.mark_modified(prim, inverse);
                inverse.push(Edit::Tags { prim, tags: old });
            }
            Edit::WayNodes { way, nodes } => {
                let i = way.0 as usize;
                if self.ways[i].nodes == nodes {
                    return;
                }
                let old = std::mem::replace(&mut self.ways[i].nodes, nodes);
                if self.ways[i].meta.is_live() {
                    for &n in &old {
                        self.node_ways.remove(n, way);
                        self.changed.insert(Prim::Node(n));
                    }
                    for k in 0..self.ways[i].nodes.len() {
                        let n = self.ways[i].nodes[k];
                        self.node_ways.add(n, way);
                        self.changed.insert(Prim::Node(n));
                    }
                    for &n in old.iter().chain(self.ways[i].nodes.clone().iter()) {
                        self.sync_node_index(n);
                    }
                    self.reindex_way(way);
                }
                self.changed.insert(Prim::Way(way));
                self.mark_modified(Prim::Way(way), inverse);
                inverse.push(Edit::WayNodes { way, nodes: old });
            }
            Edit::Members { rel, members } => {
                let i = rel.0 as usize;
                if self.relations[i].members == members {
                    return;
                }
                let old = std::mem::replace(&mut self.relations[i].members, members);
                if self.relations[i].meta.is_live() {
                    for m in &old {
                        self.remove_rel_ref(m.prim, rel);
                    }
                    for m in self.relations[i].members.clone() {
                        self.rel_refs.entry(m.prim).or_default().push(rel);
                    }
                }
                let now: rustc_hash::FxHashSet<Prim> = self.relations[i].members.iter().map(|m| m.prim).collect();
                let before: rustc_hash::FxHashSet<Prim> = old.iter().map(|m| m.prim).collect();
                self.changed.extend(now.symmetric_difference(&before).copied());
                self.changed.insert(Prim::Relation(rel));
                self.mark_modified(Prim::Relation(rel), inverse);
                inverse.push(Edit::Members { rel, members: old });
            }
            Edit::Flags { prim, flags: new } => {
                let old = self.meta(prim).flags;
                if old == new {
                    return;
                }
                let was_live = self.meta(prim).is_live();
                self.update_meta(prim, |m| m.flags = new);
                let now_live = self.meta(prim).is_live();
                if was_live != now_live {
                    self.on_liveness_change(prim, now_live);
                }
                self.changed.insert(prim);
                inverse.push(Edit::Flags { prim, flags: old });
            }
            Edit::Version { prim, version: new } => {
                let old = self.meta(prim).version;
                if old == new {
                    return;
                }
                self.update_meta(prim, |m| m.version = new);
                self.changed.insert(prim);
                inverse.push(Edit::Version { prim, version: old });
            }
        }
    }

    pub(crate) fn remove_rel_ref(&mut self, p: Prim, rel: RelIdx) {
        if let Some(v) = self.rel_refs.get_mut(&p) {
            if let Some(j) = v.iter().position(|&r| r == rel) {
                v.swap_remove(j);
            }
            if v.is_empty() {
                self.rel_refs.remove(&p);
            }
        }
    }

    fn on_liveness_change(&mut self, prim: Prim, live: bool) {
        match prim {
            Prim::Node(n) => {
                let _ = live;
                self.sync_node_index(n);
                self.reindex_parents(n);
            }
            Prim::Way(w) => {
                let nodes = self.ways[w.0 as usize].nodes.clone();
                for &n in &nodes {
                    if live {
                        self.node_ways.add(n, w);
                    } else {
                        self.node_ways.remove(n, w);
                    }
                    self.changed.insert(Prim::Node(n));
                }
                for &n in &nodes {
                    self.sync_node_index(n);
                }
                self.reindex_way(w);
            }
            Prim::Relation(r) => {
                let members = self.relations[r.0 as usize].members.clone();
                for m in members {
                    if live {
                        self.rel_refs.entry(m.prim).or_default().push(r);
                    } else {
                        self.remove_rel_ref(m.prim, r);
                    }
                }
            }
        }
    }

    pub fn tags_with(&mut self, p: Prim, changes: impl IntoIterator<Item = impl crate::dataset::TagChange>) -> Tags {
        let mut v: Vec<(String, String)> = self
            .tag_pairs(p)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        for c in changes {
            let (k, val) = c.change();
            v.retain(|(kk, _)| kk != k);
            if let Some(val) = val
                && !k.is_empty() && !val.is_empty()
            {
                v.push((k.to_string(), val.to_string()));
            }
        }
        self.make_tags(v.iter())
    }

    pub fn delete_edit(&self, p: Prim) -> Edit {
        Edit::Flags {
            prim: p,
            flags: self.meta(p).flags | flags::DELETED | flags::MODIFIED,
        }
    }

    pub fn create_edit(&self, p: Prim) -> Edit {
        Edit::Flags {
            prim: p,
            flags: (self.meta(p).flags & !flags::DELETED) | flags::MODIFIED,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataset::{Meta, OsmId, OsmType};
    use crate::geo::BBox;

    #[test]
    fn a_node_leaves_its_way_and_goes_unless_something_goes_with_it() {
        let mut b = crate::testkit::Builder::new();
        let [a, m, c, d] = [b.point(0.0, 0.0), b.point(0.0, 0.001), b.point(0.0, 0.002), b.point(0.001, 0.001)];
        let crossing = b.node(0.0, 0.0015, &[("highway", "crossing")]);
        let noted = b.node(0.0, 0.0017, &[("source", "survey"), ("fixme", "check")]);
        let w = b.way(&[a, m, crossing, noted, c], &[("highway", "residential")]);
        let other = b.way(&[m, d], &[("highway", "service")]);
        let short = b.way(&[a, d], &[]);
        let ds = b.done();
        let (nodes, goes) = node_removal(&ds, w, m).unwrap();
        assert_eq!((nodes, goes), (vec![a, crossing, noted, c], false), "shared: only out of this way");
        assert_eq!(node_removal(&ds, w, noted).map(|(_, g)| g), Ok(true), "notes about the edit don't hold it");
        assert_eq!(node_removal(&ds, w, crossing), Err("it has tags of its own"));
        assert_eq!(node_removal(&ds, short, a), Err("the way would be left with too few nodes"));
        assert!(node_removal(&ds, other, d).is_err());
    }

    fn sample() -> (DataSet, NodeIdx, NodeIdx, WayIdx) {
        let mut ds = DataSet::new();
        let meta = |id| Meta { id, version: 1, ..Default::default() };
        let a = ds.load_node(meta(1), Tags::default(), LatLon::from_degrees(1.0, 1.0));
        let b = ds.load_node(meta(2), Tags::default(), LatLon::from_degrees(1.0, 2.0));
        let tags = ds.make_tags([("highway", "residential")]);
        let w = ds.load_way(meta(10), tags, vec![a, b]);
        ds.finish_load();
        (ds, a, b, w)
    }

    #[test]
    fn coord_edit_updates_index_and_undoes() {
        let (mut ds, a, _, w) = sample();
        let far = LatLon::from_degrees(5.0, 5.0);
        let inv = ds.apply_all(vec![Edit::Coord { node: a, coord: far }]);
        assert!(ds.meta(Prim::Node(a)).is_modified());
        assert_eq!(ds.way_bbox(w).unwrap().max, far);
        assert_eq!(ds.nodes_in(&BBox::point(far)), vec![a]);

        let redo = ds.apply_all(inv);
        assert_eq!(ds.coord(a), LatLon::from_degrees(1.0, 1.0));
        assert!(!ds.meta(Prim::Node(a)).is_modified());
        assert!(ds.nodes_in(&BBox::point(far)).is_empty());
        ds.apply_all(redo);
        assert_eq!(ds.coord(a), far);
    }

    #[test]
    fn create_and_delete_are_undoable() {
        let (mut ds, _, b, w) = sample();
        let c = ds.alloc_node(LatLon::from_degrees(2.0, 2.0));
        assert!(!ds.is_live(Prim::Node(c)));
        let mut cmd = Command::new("extend");
        cmd.push(ds.create_edit(Prim::Node(c)));
        let mut nodes = ds.way(w).nodes.clone();
        nodes.push(c);
        cmd.push(Edit::WayNodes { way: w, nodes });
        let inv = ds.apply_all(cmd.edits);
        assert!(ds.is_live(Prim::Node(c)));
        assert_eq!(ds.parent_ways(c), vec![w]);
        assert!(ds.meta(Prim::Node(c)).is_new());

        ds.apply_all(inv);
        assert!(!ds.is_live(Prim::Node(c)));
        assert!(ds.parent_ways(c).is_empty());
        assert_eq!(ds.way(w).nodes.len(), 2);

        let inv = ds.apply_all(vec![ds.delete_edit(Prim::Way(w))]);
        assert!(ds.parent_ways(b).is_empty());
        assert!(ds.ways_in(&ds.data_bbox()).is_empty());
        ds.apply_all(inv);
        assert_eq!(ds.parent_ways(b), vec![w]);
        assert_eq!(ds.find(OsmId { kind: OsmType::Way, id: 10 }), Some(Prim::Way(w)));
    }

    #[test]
    fn vertices_are_found_through_ways_and_index_follows_edits() {
        let (mut ds, a, b, w) = sample();
        let bb = ds.data_bbox();
        assert!(!ds.node_in_index(a));
        let mut found = ds.nodes_in(&bb);
        found.sort();
        assert_eq!(found, vec![a, b]);
        assert!(ds.points_in(&bb).is_empty(), "plain vertices aren't points");
        let inv = ds.apply_all(vec![ds.delete_edit(Prim::Way(w))]);
        assert!(ds.node_in_index(a) && ds.node_in_index(b));
        assert_eq!(ds.nodes_in(&bb).len(), 2);
        assert_eq!(ds.points_in(&bb).len(), 2);
        ds.apply_all(inv);
        assert!(!ds.node_in_index(a));
        assert!(ds.points_in(&bb).is_empty());
        let t = ds.make_tags([("highway", "crossing")]);
        let untag = ds.apply_all(vec![Edit::Tags { prim: Prim::Node(a), tags: t }]);
        assert!(ds.node_in_index(a));
        assert_eq!(ds.points_in(&bb), vec![a]);
        let far = LatLon::from_degrees(3.0, 3.0);
        let back = ds.apply_all(vec![Edit::Coord { node: a, coord: far }]);
        assert_eq!(ds.nodes_in(&BBox::point(far)), vec![a]);
        assert_eq!(ds.points_in(&BBox::point(far)), vec![a]);
        ds.apply_all(back);
        ds.apply_all(untag);
        assert!(ds.points_in(&bb).is_empty(), "untagged again, a vertex again");
    }

    #[test]
    fn members_that_join_or_leave_are_changed() {
        let (mut ds, a, b, w) = sample();
        let r = ds.alloc_relation();
        let role = ds.intern("");
        let e = ds.create_edit(Prim::Relation(r));
        ds.apply_all(vec![e, Edit::Members { rel: r, members: vec![Member { prim: Prim::Way(w), role }, Member { prim: Prim::Node(a), role }] }]);
        ds.take_changes();
        ds.apply_all(vec![Edit::Members { rel: r, members: vec![Member { prim: Prim::Node(a), role }, Member { prim: Prim::Node(b), role }] }]);
        let ch = ds.take_changes();
        assert!(ch.contains(&Prim::Way(w)), "left");
        assert!(ch.contains(&Prim::Node(b)), "joined");
        assert!(!ch.contains(&Prim::Node(a)), "stayed");
    }

    #[test]
    fn tags_with_changes() {
        let (mut ds, _, _, w) = sample();
        let t = ds.tags_with(Prim::Way(w), [("name", Some("Main Street")), ("highway", None)]);
        ds.apply_all(vec![Edit::Tags { prim: Prim::Way(w), tags: t }]);
        assert_eq!(ds.tag(Prim::Way(w), "name"), Some("Main Street"));
        assert_eq!(ds.tag(Prim::Way(w), "highway"), None);
    }
}
