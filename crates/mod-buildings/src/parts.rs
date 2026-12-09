use mapache_core::{plane, Command, DataSet, EastNorth, Edit, LatLon, Member, NodeIdx, Prim, WayIdx};
use mapache_tools::{param_f64, Category, Output, ParamKind, ParamSpec, Tool, ToolInfo};
use serde_json::Value;

use crate::draw::{area, cut_across, ring_area, ring_m, share_new_nodes};
use crate::{building_of, kind, parts_of, Kind, FIELDS};

fn tags_3d(ds: &DataSet, p: Prim) -> Vec<(&'static str, String)> {
    FIELDS.iter().filter_map(|&k| ds.tag(p, k).map(|v| (k, v.to_string()))).collect()
}

fn part_tags(ds: &mut DataSet, tags: &[(&str, String)]) -> mapache_core::Tags {
    let pairs: Vec<(&str, &str)> = std::iter::once(("building:part", "yes")).chain(tags.iter().map(|(k, v)| (*k, v.as_str()))).collect();
    ds.make_tags(pairs)
}

fn ways_of(ds: &DataSet, sel: &[Prim], want: Kind) -> Vec<WayIdx> {
    sel.iter().filter_map(|&p| if let Prim::Way(w) = p { (kind(ds, p) == Some(want)).then_some(w) } else { None }).collect()
}

fn at_param(params: &Value) -> Result<Option<LatLon>, String> {
    mapache_tools::latlon_param(params, "at")
}

fn inside_way(ds: &DataSet, w: WayIdx, p: LatLon) -> bool {
    mapache_core::multipolygon::area_contains(ds, Prim::Way(w), p)
}

pub struct MakePart;

impl Tool for MakePart {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_make_part",
            icon: "copy-plus",
            name: "Make a part of its outline",
            description: "A building part over the whole outline (same nodes), with the building's 3D tags, as the first part to split or raise later",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if ways_of(ds, sel, Kind::Building).is_empty() { Err("Select a building drawn as a way".into()) } else { Ok(()) }
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let mut cmd = Command::new("Make a building part");
        let mut select = Vec::new();
        for w in ways_of(ds, sel, Kind::Building) {
            let nodes = ds.way(w).nodes.clone();
            let tags = tags_3d(ds, Prim::Way(w));
            let tags = part_tags(ds, &tags);
            let nw = cmd.add_way(ds, nodes);
            cmd.push(Edit::Tags { prim: Prim::Way(nw), tags });
            select.push(Prim::Way(nw));
        }
        Ok(Output { command: cmd, select: Some(select) })
    }
}

pub struct SplitParts;

impl SplitParts {
    fn target(ds: &DataSet, sel: &[Prim], at: Option<LatLon>) -> Result<WayIdx, String> {
        let wrong = || Err("Select one building or building part".to_string());
        let [p] = sel else { return wrong() };
        let building = match kind(ds, *p) {
            Some(Kind::Building) => Some(*p),
            Some(Kind::Part) => match p {
                Prim::Way(w) => building_of(ds, *w),
                _ => None,
            },
            None => return wrong(),
        };
        let parts: Vec<WayIdx> = building.map(|b| parts_of(ds, b)).unwrap_or_default();
        let Some(at) = at else {
            return match p {
                Prim::Way(w) => Ok(*w),
                _ => Err("This building is drawn as a multipolygon, so click on one of its parts".into()),
            };
        };
        let under = parts.iter().copied().filter(|&q| ds.tag(Prim::Way(q), "building:part") != Some("roof") && inside_way(ds, q, at)).min_by(|&a, &b| area(ds, a).total_cmp(&area(ds, b)));
        if let Some(q) = under {
            return Ok(q);
        }
        if let Prim::Way(w) = p
            && kind(ds, *p) == Some(Kind::Part) && inside_way(ds, *w, at)
        {
            return Ok(*w);
        }
        match building {
            Some(_) if !parts.is_empty() => Err("No part here: click on one of its parts".into()),
            Some(b @ Prim::Way(bw)) if crate::inside_building(ds, b, at) => Ok(bw),
            Some(Prim::Relation(_)) => Err("This building is drawn as a multipolygon, so click on one of its parts".into()),
            _ => Err("Click inside the building".into()),
        }
    }
}

impl Tool for SplitParts {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_split_parts",
            icon: "split-square-horizontal",
            name: "Split into parts",
            description: "Cut a building (into two parts; the outline stays) or one of its parts in two, across its long side through a point (params: at [lat, lon], default its middle; along (or shift, ⇧ on the map): cut along the long side instead)",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Self::target(ds, sel, None).map(|_| ())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        let at = at_param(params)?;
        let w = Self::target(ds, sel, at)?;
        let (plane, pts) = ring_m(ds, w);
        let (c, u, a, b) = crate::model::frame(&pts);
        let along = ["along", "shift"].iter().any(|k| params.get(*k).and_then(Value::as_bool).unwrap_or(false));
        let (u, half) = if along { ([-u[1], u[0]], b) } else { (u, a) };
        let x = match at {
            Some(p) => {
                let e = plane.to_plane(p);
                (e[0] - c[0]) * u[0] + (e[1] - c[1]) * u[1]
            }
            None => 0.0,
        };
        if x.abs() > half - 0.3 {
            return Err("Too near its end: click further in".into());
        }
        let mut cmd = Command::new("Split into building parts");
        let cut = cut_across(ds, &mut cmd, w, &plane, c, u, &[x]).map_err(|e| if e.is_empty() { "Too near its end: click further in".to_string() } else { e })?;
        let p = Prim::Way(w);
        let tags = tags_3d(ds, p);
        if kind(ds, p) == Some(Kind::Building) {
            cmd.push(Edit::WayNodes { way: w, nodes: cut.ring.clone() });
            let tags = part_tags(ds, &tags);
            for piece in &cut.pieces {
                let nw = cmd.add_way(ds, piece.clone());
                cmd.push(Edit::Tags { prim: Prim::Way(nw), tags: tags.clone() });
            }
        } else {
            cmd.push(Edit::WayNodes { way: w, nodes: cut.pieces[0].clone() });
            let keep: Vec<(mapache_core::Sym, mapache_core::Sym)> = ds.tags(p).iter().copied().filter(|(k, _)| !matches!(ds.str(*k), "name" | "ref" | "wikidata" | "wikipedia" | "website" | "description")).collect();
            let nw = cmd.add_way(ds, cut.pieces[1].clone());
            cmd.push(Edit::Tags { prim: Prim::Way(nw), tags: mapache_core::Tags::from(keep.as_slice()) });
            for r in ds.relations_of(p).to_vec() {
                let mut members = ds.relation(r).members.clone();
                if let Some(i) = members.iter().position(|m| m.prim == p) {
                    let m = Member { prim: Prim::Way(nw), role: members[i].role };
                    members.insert(i + 1, m);
                    cmd.push(Edit::Members { rel: r, members });
                }
            }
        }
        share_new_nodes(ds, &mut cmd, &[w], &cut);
        Ok(Output { command: cmd, select: None })
    }
}

pub struct RoundPart;

impl Tool for RoundPart {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_round_part",
            icon: "circle-dot",
            name: "Add a round part",
            description: "A round building part (a tower, a column) centered on the selected point, at: [lat, lon], or the selected building's middle; inside a building it is one of its parts, a level taller (a building without parts gets one of its whole outline too, so it still shows)",
            category: Category::Panel,
            shortcut: None,
            params: vec![
                ParamSpec { name: "radius", label: "Radius", kind: ParamKind::Number { default: 3.0, min: 0.3, max: 50.0, unit: "m" } },
                ParamSpec { name: "sides", label: "Sides", kind: ParamKind::Number { default: 16.0, min: 6.0, max: 64.0, unit: "" } },
            ],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        match sel {
            [Prim::Node(_)] => Ok(()),
            _ if sel.len() == 1 && kind(ds, sel[0]).is_some() => Ok(()),
            _ => Err("Select a point (its middle), or a building and click where".into()),
        }
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        let (center, node) = match (at_param(params)?, sel) {
            (Some(at), _) => (at, None),
            (None, [Prim::Node(n)]) => (ds.coord(*n), Some(*n)),
            (None, [Prim::Way(w)]) => {
                (ds.mean_of(ds.way(*w).ring()).unwrap_or_default(), None)
            }
            _ => return Err("Select a point (its middle), or a building and click where".into()),
        };
        let r = param_f64(&self.info(), params, "radius");
        let sides = param_f64(&self.info(), params, "sides").round() as usize;
        let host = ds
            .ways_in(&mapache_core::BBox::from_degrees(center.lat(), center.lon(), center.lat(), center.lon()))
            .into_iter()
            .filter(|&w| kind(ds, Prim::Way(w)) == Some(Kind::Building) && inside_way(ds, w, center))
            .min_by(|&a, &b| area(ds, a).total_cmp(&area(ds, b)));
        let mut cmd = Command::new("Add a round part");
        let plane = mapache_core::geodesy::Plane::new(center);
        let mut ring: Vec<NodeIdx> = (0..sides)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / sides as f64;

                cmd.add_node(ds, plane.to_map([r * a.cos(), r * a.sin()]))
            })
            .collect();
        ring.push(ring[0]);
        let tags: Vec<(String, String)> = match host {
            Some(b) => {
                let p = Prim::Way(b);
                let mut t = vec![("building:part".to_string(), "yes".to_string())];
                if let Some(l) = ds.tag(p, "building:levels").and_then(crate::whole) {
                    t.push(("building:levels".into(), (l + 1).to_string()));
                } else if let Some(h) = crate::height_of(ds, p) {
                    t.push(("height".into(), format!("{}", ((h + crate::LEVEL_HEIGHT) * 10.0).round() / 10.0)));
                }
                t
            }
            None => vec![("building".into(), "yes".into())],
        };
        if let Some(b) = host.filter(|&b| parts_of(ds, Prim::Way(b)).is_empty()) {
            let out = MakePart.run(ds, &[Prim::Way(b)], &Value::Null)?;
            cmd.edits.extend(out.command.edits);
        }
        let tags = ds.make_tags(tags.iter());
        let w = cmd.add_way(ds, ring);
        cmd.push(Edit::Tags { prim: Prim::Way(w), tags });
        if let Some(n) = node.filter(|&n| ds.node_free(n, |_| false)) {
            cmd.push(ds.delete_edit(Prim::Node(n)));
        }
        Ok(Output { command: cmd, select: Some(vec![Prim::Way(w)]) })
    }
}

pub struct HeightFromParts;

impl HeightFromParts {
    pub fn wanted(ds: &DataSet, b: Prim) -> Option<(f64, Option<u32>)> {
        let parts: Vec<Prim> = parts_of(ds, b).into_iter().map(Prim::Way).filter(|&p| !crate::underground(ds, p)).collect();
        let roof = |p: Prim| ds.tag(p, "building:part") == Some("roof");
        let body = parts.iter().filter(|&&p| !roof(p)).map(|&p| crate::model::shape_of(ds, p).top).fold(0.0f64, f64::max);
        let roofs = parts.iter().filter(|&&p| roof(p)).map(|&p| {
            let s = crate::model::shape_of(ds, p);
            let starts = ds.tag(p, "min_height").is_some() || ds.tag(p, "building:min_level").is_some();
            if starts { s.top } else { body + (s.top - s.base) }
        });
        let top = roofs.fold(body, f64::max);
        if parts.is_empty() || top <= 0.0 {
            return None;
        }
        let levels = parts.iter().filter(|&&p| !roof(p)).filter_map(|&p| ds.tag(p, "building:levels").and_then(crate::whole)).max();
        Some(((top * 100.0).round() / 100.0, levels))
    }
}

impl Tool for HeightFromParts {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_height_from_parts",
            icon: "arrow-up-to-line",
            name: "Height from its parts",
            description: "Set the building's height to the top of its tallest part (and its levels to the highest part count), since the outline represents the entire building",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        match sel {
            [b] if kind(ds, *b) == Some(Kind::Building) => Self::wanted(ds, *b).map(|_| ()).ok_or_else(|| "Its parts don't say how tall they are".into()),
            _ => Err("Select one building with parts".into()),
        }
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let p = sel[0];
        let (h, levels) = Self::wanted(ds, p).expect("checked");
        let h = format!("{h}");
        let l = levels.map(|l| l.to_string());
        let mut changes: Vec<(&str, Option<&str>)> = vec![("height", Some(h.as_str()))];
        if let Some(l) = &l {
            changes.push(("building:levels", Some(l.as_str())));
        }
        let tags = ds.tags_with(p, &changes);
        let mut cmd = Command::new("Height from its parts");
        cmd.push(Edit::Tags { prim: p, tags });
        Ok(Output { command: cmd, select: None })
    }
}

pub struct CopyFirst;

impl Tool for CopyFirst {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_copy_3d",
            icon: "copy",
            name: "Same 3D tags as the first",
            description: "Give the selected buildings and parts the first one's 3D tags (levels, heights, roof, colors, materials), replacing the others'",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        if sel.len() >= 2 && sel.iter().all(|&p| kind(ds, p).is_some()) { Ok(()) } else { Err("Select two or more buildings or parts".into()) }
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let from: Vec<(&str, Option<String>)> = FIELDS.iter().map(|&k| (k, ds.tag(sel[0], k).map(str::to_string))).collect();
        let mut cmd = Command::new("Copy 3D tags");
        for &p in &sel[1..] {
            let changes: Vec<(&str, Option<&str>)> = from.iter().filter(|(k, v)| ds.tag(p, k) != v.as_deref()).map(|(k, v)| (*k, v.as_deref())).collect();
            if !changes.is_empty() {
                let tags = ds.tags_with(p, &changes);
                cmd.push(Edit::Tags { prim: p, tags });
            }
        }
        Ok(Output { command: cmd, select: None })
    }
}

pub struct Relation;

impl Relation {
    fn split(ds: &DataSet, sel: &[Prim]) -> Result<(Prim, Vec<Prim>), String> {
        let buildings: Vec<Prim> = sel.iter().copied().filter(|&p| kind(ds, p) == Some(Kind::Building)).collect();
        let parts: Vec<Prim> = sel.iter().copied().filter(|&p| kind(ds, p) == Some(Kind::Part)).collect();
        match (buildings.as_slice(), parts.is_empty()) {
            ([b], false) if buildings.len() + parts.len() == sel.len() => Ok((*b, parts)),
            _ => Err("Select one building and its parts".into()),
        }
    }
}

impl Tool for Relation {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_relation",
            icon: "network",
            name: "Group in a building relation",
            description: "A type=building relation with the selected building as its outline and the selected parts as its parts (for parts outside the outline, such as overhangs or levels below ground); added to the building's relation if it has one",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Self::split(ds, sel).map(|_| ())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let (b, parts) = Self::split(ds, sel)?;
        let mut cmd = Command::new("Building relation");
        let part = ds.intern("part");
        let (r, mut members) = match crate::building_relation(ds, b) {
            Some(r) => (r, ds.relation(r).members.clone()),
            None => {
                let tags = ds.make_tags([("type", "building")]);
                let r = cmd.add_relation_tagged(ds, tags, Vec::new());
                let outline = ds.intern("outline");
                (r, vec![Member { prim: b, role: outline }])
            }
        };
        for p in parts {
            if !members.iter().any(|m| m.prim == p) {
                members.push(Member { prim: p, role: part });
            }
        }
        cmd.push(Edit::Members { rel: r, members });
        Ok(Output { command: cmd, select: Some(vec![Prim::Relation(r)]) })
    }
}

type Edge = (NodeIdx, NodeIdx);

fn key(a: NodeIdx, b: NodeIdx) -> Edge {
    (a.min(b), a.max(b))
}

fn odd_edges(rings: &[&[NodeIdx]]) -> Vec<Edge> {
    let mut count: rustc_hash::FxHashMap<Edge, usize> = Default::default();
    let mut order = Vec::new();
    for r in rings {
        for e in r.windows(2) {
            let k = key(e[0], e[1]);
            let c = count.entry(k).or_insert(0);
            if *c == 0 {
                order.push(k);
            }
            *c += 1;
        }
    }
    order.into_iter().filter(|k| count[k] % 2 == 1).collect()
}

fn cycles(edges: &[Edge]) -> Vec<Vec<NodeIdx>> {
    let mut next: rustc_hash::FxHashMap<NodeIdx, Vec<NodeIdx>> = Default::default();
    for &(a, b) in edges {
        next.entry(a).or_default().push(b);
        next.entry(b).or_default().push(a);
    }
    let mut used: rustc_hash::FxHashSet<Edge> = Default::default();
    let mut out = Vec::new();
    for &(a, b) in edges {
        if used.contains(&key(a, b)) {
            continue;
        }
        used.insert(key(a, b));
        let mut ring = vec![a, b];
        let mut at = b;
        while at != a {
            let Some(&n) = next[&at].iter().find(|&&n| !used.contains(&key(at, n))) else { break };
            used.insert(key(at, n));
            ring.push(n);
            at = n;
        }
        if at == a && ring.len() >= 4 {
            out.push(ring);
        }
    }
    out
}

fn edge_set(r: &[NodeIdx]) -> rustc_hash::FxHashSet<Edge> {
    r.windows(2).map(|e| key(e[0], e[1])).collect()
}

fn body_parts(ds: &DataSet, b: Prim) -> Vec<WayIdx> {
    parts_of(ds, b).into_iter().filter(|&w| ds.tag(Prim::Way(w), "building:part") != Some("roof") && !crate::underground(ds, Prim::Way(w))).collect()
}

pub struct FillParts;

impl FillParts {
    fn gaps(ds: &DataSet, sel: &[Prim]) -> Result<(WayIdx, Vec<Vec<NodeIdx>>), String> {
        let [Prim::Way(b)] = sel else { return Err("Select one building with parts".into()) };
        if kind(ds, sel[0]) != Some(Kind::Building) {
            return Err("Select one building with parts".into());
        }
        let parts = body_parts(ds, sel[0]);
        if parts.is_empty() {
            return Err("Select one building with parts".into());
        }
        let outline = ds.way(*b).nodes.clone();
        let mut rings: Vec<&[NodeIdx]> = vec![&outline];
        rings.extend(parts.iter().map(|&w| ds.way(w).nodes.as_slice()));
        let odd = odd_edges(&rings);
        if odd.is_empty() {
            return Err("Its parts cover all of it".into());
        }
        let found = cycles(&odd);
        let whole: Vec<rustc_hash::FxHashSet<Edge>> = rings.iter().map(|r| edge_set(r)).collect();
        if found.is_empty() || found.iter().any(|c| whole.contains(&edge_set(c))) {
            return Err("Its parts don't share nodes with the outline, so what is left can't be worked out".into());
        }
        let gaps: Vec<Vec<NodeIdx>> = found.into_iter().filter(|c| ring_area(ds, c) > 1e-3).collect();
        if gaps.is_empty() {
            return Err("Its parts cover all of it".into());
        }
        Ok((*b, gaps))
    }
}

impl Tool for FillParts {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_fill_parts",
            icon: "square-dashed",
            name: "Make parts of what is left",
            description: "A building part (with the building's 3D tags) for each piece of the building its parts don't cover (they must share its nodes)",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Self::gaps(ds, sel).map(|_| ())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let (b, gaps) = Self::gaps(ds, sel)?;
        let tags = tags_3d(ds, Prim::Way(b));
        let tags = part_tags(ds, &tags);
        let mut cmd = Command::new("Make parts of what is left");
        let mut select = Vec::new();
        for g in gaps {
            let w = cmd.add_way(ds, g);
            cmd.push(Edit::Tags { prim: Prim::Way(w), tags: tags.clone() });
            select.push(Prim::Way(w));
        }
        Ok(Output { command: cmd, select: Some(select) })
    }
}

pub struct MergeParts;

impl MergeParts {
    fn merged(ds: &DataSet, sel: &[Prim]) -> Result<(Vec<WayIdx>, Vec<NodeIdx>), String> {
        let parts: Vec<WayIdx> = sel.iter().filter_map(|&p| if let Prim::Way(w) = p { (kind(ds, p) == Some(Kind::Part)).then_some(w) } else { None }).collect();
        if parts.len() < 2 || parts.len() != sel.len() {
            return Err("Select two or more building parts".into());
        }
        let rings: Vec<&[NodeIdx]> = parts.iter().map(|&w| ds.way(w).nodes.as_slice()).collect();
        let found = cycles(&odd_edges(&rings));
        match found.as_slice() {
            [one] if !rings.iter().any(|r| edge_set(r) == edge_set(one)) => Ok((parts, one.clone())),
            _ => Err("They don't make one shape. Parts to merge share walls (their nodes)".into()),
        }
    }
}

impl Tool for MergeParts {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_merge_parts",
            icon: "merge",
            name: "Merge parts",
            description: "One building part of the selected ones (they share walls). The first keeps its tags and history, the others go",
            category: Category::Geometry,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Self::merged(ds, sel).map(|_| ())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let (parts, ring) = Self::merged(ds, sel)?;
        let keep = parts[0];
        let mut cmd = Command::new("Merge building parts");
        cmd.push(Edit::WayNodes { way: keep, nodes: ring.clone() });
        let gone: Vec<WayIdx> = parts[1..].to_vec();
        for &w in &gone {
            let p = Prim::Way(w);
            for r in ds.relations_of(p).to_vec() {
                let members: Vec<Member> = ds.relation(r).members.iter().filter(|m| m.prim != p).cloned().collect();
                cmd.push(Edit::Members { rel: r, members });
            }
            cmd.push(ds.delete_edit(p));
        }
        let mut inner: Vec<NodeIdx> = parts.iter().flat_map(|&w| ds.way(w).nodes.iter().copied()).filter(|n| !ring.contains(n)).collect();
        inner.sort();
        inner.dedup();
        for n in inner {
            let free = ds.node_free(n, |w| parts.contains(&w));
            if free {
                cmd.push(ds.delete_edit(Prim::Node(n)));
            }
        }
        Ok(Output { command: cmd, select: Some(vec![Prim::Way(keep)]) })
    }
}

pub struct PasteTags;

impl Tool for PasteTags {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_paste_3d",
            icon: "paintbrush",
            name: "Paste 3D tags",
            description: "Give the building or part under at: [lat, lon] (or target) the selected one's 3D tags (levels, heights, roof, colors, materials); the selection stays, to paste on more",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        match sel {
            [p] if kind(ds, *p).is_some() => Ok(()),
            _ => Err("Select the building or part to copy from".into()),
        }
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        self.check(ds, sel)?;
        let from = sel[0];
        let target = match at_param(params)? {
            Some(at) => ds
                .ways_in(&mapache_core::BBox::from_degrees(at.lat(), at.lon(), at.lat(), at.lon()))
                .into_iter()
                .filter(|&w| Prim::Way(w) != from && kind(ds, Prim::Way(w)).is_some() && inside_way(ds, w, at))
                .min_by(|&a, &b| area(ds, a).total_cmp(&area(ds, b)))
                .map(Prim::Way),
            None => mapache_tools::prim_param(ds, params, "target")?.filter(|&p| kind(ds, p).is_some()),
        };
        let target = target.ok_or("Click a building or a part")?;
        let tags = tags_3d(ds, from);
        let changes: Vec<(&str, Option<&str>)> = FIELDS.iter().map(|&k| (k, tags.iter().find(|(t, _)| *t == k).map(|(_, v)| v.as_str()))).filter(|(k, v)| ds.tag(target, k) != *v).collect();
        if changes.is_empty() {
            return Err("It has these 3D tags already".into());
        }
        let new = ds.tags_with(target, &changes);
        let mut cmd = Command::new("Paste 3D tags");
        cmd.push(Edit::Tags { prim: target, tags: new });
        Ok(Output { command: cmd, select: None })
    }
}

pub struct SplitAlong;

#[derive(Clone, Copy, Debug)]
struct Crossing {
    s: f64,
    edge: usize,
    u: f64,
    node: Option<NodeIdx>,
    at: EastNorth,
}

fn crossings(ds: &DataSet, line: &[NodeIdx], ring: &[NodeIdx]) -> Vec<Crossing> {
    let en = |n: NodeIdx| ds.coord(n).project();
    let unique = &ring[..ring.len() - 1];
    let mut out: Vec<Crossing> = Vec::new();
    for (i, &n) in line.iter().enumerate() {
        if let Some(j) = unique.iter().position(|&r| r == n) {
            out.push(Crossing { s: i as f64, edge: j, u: 0.0, node: Some(n), at: en(n) });
        }
    }
    for i in 0..line.len() - 1 {
        let (a, b) = (en(line[i]), en(line[i + 1]));
        for j in 0..unique.len() {
            let (c, d) = (en(ring[j]), en(ring[j + 1]));
            let Some((t, u)) = plane::line_crossing([a.x, a.y], [b.x, b.y], [c.x, c.y], [d.x, d.y]) else { continue };
            if t > 1e-9 && t < 1.0 - 1e-9 && u > 1e-9 && u < 1.0 - 1e-9 {
                out.push(Crossing { s: i as f64 + t, edge: j, u, node: None, at: EastNorth::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t) });
            }
        }
    }
    out.sort_by(|x, y| x.s.total_cmp(&y.s));
    out.dedup_by(|x, y| (x.s - y.s).abs() < 1e-9);
    out
}

fn cut_through(ds: &DataSet, line: &[NodeIdx], w: WayIdx) -> Option<(Crossing, Crossing)> {
    let ring = &ds.way(w).nodes;
    let xs = crossings(ds, line, ring);
    let en = |n: NodeIdx| ds.coord(n).project();
    let point_at = |s: f64| {
        let i = (s.floor() as usize).min(line.len() - 2);
        let t = s - i as f64;
        let (a, b) = (en(line[i]), en(line[i + 1]));
        EastNorth::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
    };
    xs.windows(2).find(|p| {
        let mid = point_at((p[0].s + p[1].s) / 2.0);
        inside_way(ds, w, LatLon::from_en(mid))
    }).map(|p| (p[0], p[1]))
}

impl SplitAlong {
    fn plan(ds: &DataSet, sel: &[Prim]) -> Result<(WayIdx, WayIdx, Crossing, Crossing), String> {
        let line = sel.iter().find_map(|&p| match p {
            Prim::Way(w) if !ds.way(w).is_closed() && ds.way(w).nodes.len() >= 2 => Some(w),
            _ => None,
        });
        let Some(line) = line else { return Err("Select a line drawn across the building (and the building or part)".into()) };
        let nodes = ds.way(line).nodes.clone();
        let given: Vec<Prim> = sel.iter().copied().filter(|&p| p != Prim::Way(line) && kind(ds, p).is_some()).collect();
        let segs: Vec<(EastNorth, EastNorth, mapache_core::BBox)> = nodes.windows(2).map(|s| (ds.coord(s[0]).project(), ds.coord(s[1]).project(), mapache_core::BBox::around(ds.placed(s)))).collect();
        let meets = |a: EastNorth, b: EastNorth, bb: &mapache_core::BBox| {
            let (lo, hi) = (bb.min.project(), bb.max.project());
            plane::segment_meets_box([a.x, a.y], [b.x, b.y], [lo.x, lo.y], [hi.x, hi.y])
        };
        let mut met: rustc_hash::FxHashSet<WayIdx> = rustc_hash::FxHashSet::default();
        let mut near: Vec<WayIdx> = Vec::new();
        for &(a, b, sb) in &segs {
            for w in ds.ways_in(&sb) {
                if !met.contains(&w) && kind(ds, Prim::Way(w)).is_some() && ds.way_bbox(w).is_some_and(|bb| meets(a, b, &bb)) {
                    met.insert(w);
                    near.push(w);
                }
            }
        }
        let mut candidates: Vec<WayIdx> = Vec::new();
        for &p in &given {
            let reached = match p {
                Prim::Way(w) => met.contains(&w),
                _ => {
                    let bb = ds.bbox_of(&[p]);
                    segs.iter().any(|&(a, b, sb)| sb.intersects(&bb) && meets(a, b, &bb))
                }
            };
            if !reached {
                continue;
            }
            match (p, kind(ds, p)) {
                (Prim::Way(w), Some(Kind::Part)) => candidates.push(w),
                (_, Some(Kind::Building)) => {
                    let parts = body_parts(ds, p);
                    match p {
                        Prim::Way(w) if parts.is_empty() => candidates.push(w),
                        _ => candidates.extend(parts),
                    }
                }
                _ => {}
            }
        }
        let found_near = given.is_empty();
        if found_near {
            candidates.extend(near);
        }
        let mut candidates: Vec<(f64, WayIdx)> = candidates.into_iter().map(|w| (area(ds, w), w)).collect();
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        candidates.dedup_by_key(|c| c.1);
        candidates
            .into_iter()
            .map(|(_, w)| w)
            .filter(|&w| w != line)
            .find_map(|w| {
                let cut = cut_through(ds, &nodes, w)?;
                if found_near && kind(ds, Prim::Way(w)) == Some(Kind::Building) && !body_parts(ds, Prim::Way(w)).is_empty() {
                    return None;
                }
                Some((line, w, cut.0, cut.1))
            })
            .ok_or_else(|| "The line doesn't go through a building or part (in on one side, out on another)".into())
    }
}

impl Tool for SplitAlong {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "building_split_line",
            icon: "slice",
            name: "Split into parts along a line",
            description: "Cut a building (into two parts; the outline stays) or a part in two along a line drawn across it; the line's nodes inside become the cut, the line goes",
            category: Category::Geometry,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        Self::plan(ds, sel).map(|_| ())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], _: &Value) -> Result<Output, String> {
        let (line, w, c1, c2) = Self::plan(ds, sel)?;
        let lnodes = ds.way(line).nodes.clone();
        let ring = ds.way(w).nodes.clone();
        let unique = &ring[..ring.len() - 1];
        let mut cmd = Command::new("Split into parts along a line");
        let made = |c: &Crossing, cmd: &mut Command, ds: &mut DataSet| match c.node {
            Some(n) => n,
            None => {
                cmd.add_node(ds, LatLon::from_en(c.at))
            }
        };
        let (n1, n2) = (made(&c1, &mut cmd, ds), made(&c2, &mut cmd, ds));
        let mut on_edge: Vec<(usize, f64, NodeIdx)> = [(c1, n1), (c2, n2)].iter().filter(|(c, _)| c.node.is_none()).map(|(c, n)| (c.edge, c.u, *n)).collect();
        on_edge.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap());
        let mut full: Vec<NodeIdx> = Vec::new();
        for (j, &n) in unique.iter().enumerate() {
            full.push(n);
            full.extend(on_edge.iter().filter(|e| e.0 == j).map(|e| e.2));
        }
        let (i1, i2) = (full.iter().position(|&n| n == n1).unwrap(), full.iter().position(|&n| n == n2).unwrap());
        if i1 == i2 {
            return Err("The line goes in and out at the same point".into());
        }
        let inner: Vec<NodeIdx> = lnodes.iter().enumerate().filter(|(k, _)| (*k as f64) > c1.s + 1e-9 && (*k as f64) < c2.s - 1e-9).map(|(_, &n)| n).collect();
        let m = full.len();
        let arc = |from: usize, to: usize| -> Vec<NodeIdx> {
            let mut v = vec![full[from]];
            let mut k = from;
            while k != to {
                k = (k + 1) % m;
                v.push(full[k]);
            }
            v
        };
        let mut a = arc(i1, i2);
        a.extend(inner.iter().rev().copied());
        a.push(n1);
        let mut b = arc(i2, i1);
        b.extend(inner.iter().copied());
        b.push(n2);
        if a.len() < 4 || b.len() < 4 {
            return Err("The cut leaves a piece too small".into());
        }
        let mut closed = full.clone();
        closed.push(full[0]);
        let p = Prim::Way(w);
        if kind(ds, p) == Some(Kind::Building) {
            cmd.push(Edit::WayNodes { way: w, nodes: closed.clone() });
            let tags = tags_3d(ds, p);
            let tags = part_tags(ds, &tags);
            for piece in [&a, &b] {
                let nw = cmd.add_way(ds, piece.clone());
                cmd.push(Edit::Tags { prim: Prim::Way(nw), tags: tags.clone() });
            }
        } else {
            cmd.push(Edit::WayNodes { way: w, nodes: a.clone() });
            let keep: Vec<(mapache_core::Sym, mapache_core::Sym)> = ds.tags(p).iter().copied().filter(|(k, _)| !matches!(ds.str(*k), "name" | "ref" | "wikidata" | "wikipedia" | "website" | "description")).collect();
            let nw = cmd.add_way(ds, b.clone());
            cmd.push(Edit::Tags { prim: Prim::Way(nw), tags: mapache_core::Tags::from(keep.as_slice()) });
            for r in ds.relations_of(p).to_vec() {
                let mut members = ds.relation(r).members.clone();
                if let Some(i) = members.iter().position(|m| m.prim == p) {
                    let mm = Member { prim: Prim::Way(nw), role: members[i].role };
                    members.insert(i + 1, mm);
                    cmd.push(Edit::Members { rel: r, members });
                }
            }
        }
        let on_edges: Vec<(NodeIdx, NodeIdx, Vec<NodeIdx>)> = {
            let mut v: Vec<(NodeIdx, NodeIdx, Vec<NodeIdx>)> = Vec::new();
            for &(j, _, n) in &on_edge {
                let (s, e) = (unique[j], unique[(j + 1) % unique.len()]);
                match v.iter_mut().find(|x| x.0 == s && x.1 == e) {
                    Some(x) => x.2.push(n),
                    None => v.push((s, e, vec![n])),
                }
            }
            v
        };
        let cut = crate::draw::Cut { ring: closed, pieces: vec![a, b], on_edges };
        share_new_nodes(ds, &mut cmd, &[w, line], &cut);
        let lp = Prim::Way(line);
        if ds.tags(lp).is_empty() && ds.relations_of(lp).is_empty() {
            cmd.push(ds.delete_edit(lp));
            for &n in &lnodes {
                let used = inner.contains(&n) || n == n1 || n == n2 || !ds.node_free(n, |o| o == line);
                if !used {
                    cmd.push(ds.delete_edit(Prim::Node(n)));
                }
            }
        }
        Ok(Output { command: cmd, select: Some(vec![p]) })
    }
}
