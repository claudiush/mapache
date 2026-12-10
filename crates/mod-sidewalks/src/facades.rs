use mapache_core::geodesy::Plane;
use mapache_core::{Command, DataSet, EastNorth, Edit, LatLon, NodeIdx, Prim, WayIdx};
use mapache_tools::{param_f64, Category, Output, ParamKind, ParamSpec, Tool, ToolInfo};
use rustc_hash::FxHashSet;
use serde_json::Value;

use crate::shift::{is_sidewalk, street_beside};

pub const REACH: f64 = 25.0;
pub const MIN_LENGTH: f64 = 2.0;
const STEP: f64 = 0.5;
const SAME_NODE: f64 = 1.0;
const SNAP: f64 = 3.0;

#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub along: f64,
    pub at: LatLon,
    pub node: Option<NodeIdx>,
    pub seg: usize,
    pub facade: Option<LatLon>,
}

use crate::shift::sub;

fn buildings_near(ds: &DataSet, w: WayIdx, plane: &Plane, reach: f64) -> Vec<Vec<EastNorth>> {
    let Some(b) = ds.way_bbox(w) else { return Vec::new() };
    ds.ways_in(&mapache_core::geodesy::grown(&b, reach + 1.0))
        .into_iter()
        .filter(|&o| o != w && mapache_core::building::is_outline(ds, o))
        .map(|o| ds.way(o).nodes.iter().map(|&n| plane.en(ds.coord(n))).collect())
        .collect()
}

fn first_hit(rings: &[Vec<EastNorth>], p: EastNorth, dir: [f64; 2], max: f64) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for (i, ring) in rings.iter().enumerate() {
        for s in ring.windows(2) {
            let Some((u, v)) = mapache_core::plane::line_crossing(p.xy(), mapache_core::plane::add(p.xy(), dir), s[0].xy(), s[1].xy()) else { continue };
            if u > 0.0 && u <= max && (0.0..=1.0).contains(&v) && best.is_none_or(|b| u < b.1) {
                best = Some((i, u));
            }
        }
    }
    best
}

fn foot(ps: &[EastNorth], p: EastNorth) -> (f64, f64) {
    let line: Vec<[f64; 2]> = ps.iter().map(|q| [q.x, q.y]).collect();
    mapache_core::plane::nearest_on_line(&line, [p.x, p.y]).map_or((0.0, f64::MAX), |n| (n.along, n.dist))
}

pub fn cuts(ds: &DataSet, w: WayIdx, reach: f64, min_length: f64) -> Vec<Cut> {
    if !is_sidewalk(ds, w) || ds.way(w).is_closed() {
        return Vec::new();
    }
    let nodes = &ds.way(w).nodes;
    let Some(bb) = ds.way_bbox(w) else { return Vec::new() };
    let plane = Plane::new(bb.center());
    let ps: Vec<EastNorth> = nodes.iter().map(|&n| plane.en(ds.coord(n))).collect();
    let acc = mapache_core::plane::cumulative(&ps.iter().map(|q| q.xy()).collect::<Vec<_>>());
    let total = *acc.last().unwrap();
    if total < 2.0 * min_length {
        return Vec::new();
    }
    let rings = buildings_near(ds, w, &plane, reach);
    if rings.is_empty() {
        return Vec::new();
    }
    let sides: &[f64] = match street_beside(ds, w) {
        Some((.., away)) if away > 0.0 => &[1.0],
        Some(_) => &[-1.0],
        None => &[1.0, -1.0],
    };
    let point = |s: f64| -> (usize, EastNorth) {
        let k = acc.windows(2).position(|a| s <= a[1]).unwrap_or(ps.len() - 2);
        let t = if acc[k + 1] > acc[k] { (s - acc[k]) / (acc[k + 1] - acc[k]) } else { 0.0 };
        let (a, b) = (ps[k], ps[k + 1]);
        (k, EastNorth::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t))
    };
    let n = (total / STEP).ceil().max(1.0) as usize;
    let cell = total / n as f64;
    let mut runs: Vec<(Option<usize>, f64, f64)> = Vec::new();
    for i in 0..n {
        let (k, p) = point((i as f64 + 0.5) * cell);
        let d = sub(ps[k + 1], ps[k]);
        let t = mapache_core::plane::unit(d).unwrap_or_default();
        let hit = sides.iter().filter_map(|&sg| first_hit(&rings, p, mapache_core::plane::mul(mapache_core::plane::left_of(t), sg), reach)).min_by(|a, b| a.1.total_cmp(&b.1)).map(|h| h.0);
        match runs.last_mut() {
            Some(r) if r.0 == hit => r.2 = (i + 1) as f64 * cell,
            _ => runs.push((hit, i as f64 * cell, (i + 1) as f64 * cell)),
        }
    }
    while runs.len() > 1 {
        let Some(i) = (0..runs.len()).filter(|&i| runs[i].2 - runs[i].1 < min_length).min_by(|&a, &b| (runs[a].2 - runs[a].1).total_cmp(&(runs[b].2 - runs[b].1))) else { break };
        let (prev, next) = (i.checked_sub(1), (i + 1 < runs.len()).then_some(i + 1));
        match (prev, next) {
            (Some(p), Some(q)) if runs[p].0 == runs[q].0 => {
                runs[p].2 = runs[q].2;
                runs.drain(i..=q);
            }
            (Some(p), Some(q)) if runs[p].2 - runs[p].1 < runs[q].2 - runs[q].1 => {
                runs[q].1 = runs[i].1;
                runs.remove(i);
            }
            (Some(p), _) => {
                runs[p].2 = runs[i].2;
                runs.remove(i);
            }
            (None, Some(q)) => {
                runs[q].1 = runs[i].1;
                runs.remove(i);
            }
            (None, None) => break,
        }
    }
    let mut out: Vec<Cut> = Vec::new();
    for r in runs.windows(2) {
        let raw = r[0].2;
        let corner = [r[0].0, r[1].0]
            .into_iter()
            .flatten()
            .flat_map(|b| rings[b].iter())
            .map(|&c| (c, foot(&ps, c)))
            .filter(|&(_, (s, d))| d <= reach && (s - raw).abs() <= SNAP)
            .min_by(|a, b| (a.1 .0 - raw).abs().total_cmp(&(b.1 .0 - raw).abs()));
        let along = corner.map_or(raw, |c| c.1 .0);
        let last = out.last().map_or(0.0, |c| c.along);
        if along - last < SAME_NODE || total - along < SAME_NODE {
            continue;
        }
        let node = (1..nodes.len() - 1).filter(|&k| (acc[k] - along).abs() <= SAME_NODE).min_by(|&a, &b| (acc[a] - along).abs().total_cmp(&(acc[b] - along).abs()));
        let mut cut = match node {
            Some(k) => Cut { along: acc[k], at: ds.coord(nodes[k]), node: Some(nodes[k]), seg: k.min(ps.len() - 2), facade: None },
            None => {
                let (seg, p) = point(along);
                Cut { along, at: plane.to_map([p.x, p.y]), node: None, seg, facade: None }
            }
        };
        cut.facade = match corner {
            Some((c, _)) => Some(plane.to_map([c.x, c.y])),
            None => {
                let p = plane.en(cut.at);
                let d = sub(ps[cut.seg + 1], ps[cut.seg]);
                let t = mapache_core::plane::unit(d).unwrap_or_default();
                sides
                    .iter()
                    .filter_map(|&sg| {
                        let dir = mapache_core::plane::mul(mapache_core::plane::left_of(t), sg);
                        first_hit(&rings, p, dir, reach).map(|h| (h.1, EastNorth::new(p.x + dir[0] * h.1, p.y + dir[1] * h.1)))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|h| plane.to_map([h.1.x, h.1.y]))
            }
        };
        if out.last().is_none_or(|c| c.along < cut.along) {
            out.push(cut);
        }
    }
    out
}

pub struct SplitFacades;

impl Tool for SplitFacades {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "sidewalk_split_facades",
            icon: "panel-left-right-dashed",
            name: "Split a sidewalk by facades",
            description: "Split a sidewalk drawn as its own way where the building it faces changes, one piece per facade and one per stretch with no building in front (params: way, else the selected sidewalk)",
            category: Category::Geometry,
            shortcut: None,
            params: vec![
                ParamSpec { name: "reach", label: "Facades up to", kind: ParamKind::Number { default: REACH, min: 2.0, max: 100.0, unit: "m" } },
                ParamSpec { name: "min_length", label: "Shortest piece", kind: ParamKind::Number { default: MIN_LENGTH, min: 0.5, max: 50.0, unit: "m" } },
            ],
        }
    }

    fn check(&self, ds: &DataSet, sel: &[Prim]) -> Result<(), String> {
        match sel {
            [Prim::Way(w)] if is_sidewalk(ds, *w) => Ok(()),
            _ => Err("Select a sidewalk drawn as its own way".into()),
        }
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        let w = mapache_tools::way_param(ds, sel, params, "way", "Select a sidewalk")?;
        if !is_sidewalk(ds, w) {
            return Err("Not a sidewalk drawn as its own way".into());
        }
        if ds.way(w).is_closed() {
            return Err("A closed sidewalk can't be split by facades".into());
        }
        let info = self.info();
        let cuts = cuts(ds, w, param_f64(&info, params, "reach"), param_f64(&info, params, "min_length"));
        if cuts.is_empty() {
            return Err("This sidewalk faces one facade all along, so there is nothing to split".into());
        }
        let mut put: Vec<Edit> = Vec::new();
        let mut list = ds.way(w).nodes.clone();
        let mut at: FxHashSet<NodeIdx> = FxHashSet::default();
        for c in cuts.iter().rev() {
            let n = match c.node {
                Some(n) => n,
                None => {
                    let n = ds.alloc_node(c.at);
                    put.push(ds.create_edit(Prim::Node(n)));
                    list.insert(c.seg + 1, n);
                    n
                }
            };
            at.insert(n);
        }
        if list != ds.way(w).nodes {
            put.push(Edit::WayNodes { way: w, nodes: list });
        }
        let undo = ds.apply_all(put.clone());
        let mut split = Command::new("");
        let mut sp = mapache_tools::topology::split::Splitter::new();
        let pieces = sp.split(ds, &mut split, w, &at);
        sp.finish(ds, &mut split);
        ds.apply_all(undo);
        let mut cmd = Command::new("Split a sidewalk by facades");
        cmd.edits.extend(put);
        cmd.edits.extend(split.edits);
        Ok(Output { command: cmd, select: Some(pieces.iter().map(|p| Prim::Way(p.0)).collect()) })
    }
}
