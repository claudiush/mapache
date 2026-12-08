use std::sync::Arc;

use mapache_core::{BBox, DataSet, LatLon, Prim};
use mapache_mod_ontology::Compiled;
use mapache_validator::{Issue, Severity};
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Clone, Debug, PartialEq)]
pub enum Measure {
    Objects,
    Problems,
    Incomplete { pack: Option<String>, class: Option<String> },
    Unfit { pack: Option<String>, class: Option<String> },
    Untagged,
    Age,
    Editors,
    Rating { pack: String, profile: String },
}

pub const HARD: u8 = 2;

impl Measure {
    pub fn parse(s: &str, pack: Option<&str>, class: Option<&str>, profile: Option<&str>) -> Option<Measure> {
        Some(match s {
            "objects" => Measure::Objects,
            "problems" => Measure::Problems,
            "incomplete" => Measure::Incomplete { pack: pack.map(str::to_string), class: class.map(str::to_string) },
            "unfit" => Measure::Unfit { pack: pack.map(str::to_string), class: class.map(str::to_string) },
            "untagged" => Measure::Untagged,
            "age" => Measure::Age,
            "editors" => Measure::Editors,
            "rating" => Measure::Rating { pack: pack?.to_string(), profile: profile?.to_string() },
            _ => return None,
        })
    }

    pub fn is_share(&self) -> bool {
        matches!(self, Measure::Problems | Measure::Incomplete { .. } | Measure::Unfit { .. } | Measure::Rating { .. })
    }
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
    pub bbox: BBox,
    pub objects: usize,
    pub value: f64,
    pub step: u8,
    pub behind: Vec<Prim>,
}

#[derive(Clone, Debug)]
pub struct Grid {
    pub zoom: u8,
    pub measure: Measure,
    pub cells: Vec<Cell>,
    pub breaks: [f64; 4],
}

impl Grid {
    pub fn at(&self, p: LatLon) -> Option<&Cell> {
        let (x, y) = tile(p, self.zoom);
        self.cells.iter().find(|c| c.x == x && c.y == y)
    }
}

pub use mapache_core::geo::{tile_bbox, tile_of as tile};

fn breaks(measure: &Measure, values: &mut [f64]) -> [f64; 4] {
    if measure.is_share() {
        return [0.2, 0.4, 0.6, 0.8];
    }
    values.sort_by(f64::total_cmp);
    if values.is_empty() {
        return [1.0; 4];
    }
    let q = |f: f64| values[((values.len() as f64 * f) as usize).min(values.len() - 1)];
    [q(0.2), q(0.4), q(0.6), q(0.8)]
}

fn step(b: &[f64; 4], v: f64) -> u8 {
    b.iter().filter(|&&x| v >= x).count() as u8
}

type Profiles<'a> = Vec<(&'a Arc<Compiled>, usize, Vec<String>)>;

fn profiles<'a>(measure: &Measure, packs: &'a [Arc<Compiled>]) -> Result<Profiles<'a>, String> {
    if let Measure::Rating { pack, profile } = measure {
        return match rated_by(packs, pack, profile) {
            Some(_) => Ok(Vec::new()),
            None => Err(format!("no enabled ontology pack {pack} rating for a profile {profile}")),
        };
    }
    if let Measure::Unfit { pack, class } = measure {
        let found = packs.iter().filter(|c| pack.as_deref().is_none_or(|p| c.id() == p)).any(|c| class.as_deref().is_none_or(|k| c.classes.iter().any(|x| x.id == k)));
        return if found { Ok(Vec::new()) } else { Err("no enabled ontology pack with that class (turn one on)".into()) };
    }
    let Measure::Incomplete { pack, class } = measure else { return Ok(Vec::new()) };
    let mut v = Vec::new();
    for c in packs.iter().filter(|c| pack.as_deref().is_none_or(|p| c.id() == p)) {
        for (i, cl) in c.classes.iter().enumerate() {
            let keys: Vec<String> = cl.props.iter().filter(|(_, x)| matches!(x.need, mapache_mod_ontology::pack::Need::Required | mapache_mod_ontology::pack::Need::Expected)).map(|(k, _)| k.clone()).collect();
            if !cl.is_abstract && !keys.is_empty() && class.as_deref().is_none_or(|k| cl.id == k) {
                v.push((c, i, keys));
            }
        }
    }
    if v.is_empty() {
        return Err("no ontology class with keys to carry for that (turn on a pack such as Mapping basics)".into());
    }
    Ok(v)
}

use mapache_core::timestamp::now;

fn unfit(ds: &DataSet, p: Prim, c: &Compiled, class: Option<&str>, lang: &str) -> Option<bool> {
    let (classes, found) = mapache_mod_ontology::checks::evaluate(c, ds, p, lang);
    let best: Vec<usize> = classes.best.into_iter().filter(|&i| class.is_none_or(|k| c.classes[i].id == k)).collect();
    if best.is_empty() {
        return None;
    }
    Some(found.iter().any(|f| f.severity != Severity::Info && f.class.is_some_and(|i| best.contains(&i))))
}

fn rated_by<'a>(packs: &'a [Arc<Compiled>], pack: &str, profile: &str) -> Option<(&'a Arc<Compiled>, usize)> {
    let c = packs.iter().find(|c| c.id() == pack)?;
    let i = c.assessment.as_ref()?.profiles.iter().position(|x| x.id == profile)?;
    Some((c, i))
}

#[allow(clippy::too_many_arguments)]
fn measure_cell(ds: &DataSet, objs: &[Prim], measure: &Measure, profiles: &Profiles, packs: &[Arc<Compiled>], problems: &FxHashSet<Prim>, now: i64) -> Option<(f64, Vec<Prim>)> {
    if objs.is_empty() {
        return None;
    }
    Some(match measure {
        Measure::Objects => (objs.len() as f64, objs.to_vec()),
        Measure::Problems => {
            let bad: Vec<Prim> = objs.iter().copied().filter(|p| problems.contains(p)).collect();
            (bad.len() as f64 / objs.len() as f64, bad)
        }
        Measure::Untagged => {
            let u: Vec<Prim> = objs.iter().copied().filter(|&p| !matches!(p, Prim::Node(_)) && ds.tags(p).is_empty()).collect();
            (u.len() as f64, u)
        }
        Measure::Age => {
            let mut days: Vec<i64> = objs.iter().map(|&p| ds.meta(p).timestamp).filter(|&t| t > 0).map(|t| (now - t).max(0) / 86_400).collect();
            if days.is_empty() {
                return None;
            }
            days.sort_unstable();
            (days[days.len() / 2] as f64, objs.to_vec())
        }
        Measure::Editors => {
            let users: FxHashSet<u32> = objs.iter().map(|&p| ds.meta(p)).filter(|m| m.timestamp > 0).map(|m| m.user.0).collect();
            if users.is_empty() {
                return None;
            }
            (users.len() as f64, objs.to_vec())
        }
        Measure::Unfit { pack, class } => {
            let lang = mapache_mod_ontology::language();
            let (mut classified, mut bad) = (0usize, Vec::new());
            for &p in objs {
                let said: Vec<bool> = packs.iter().filter(|c| pack.as_deref().is_none_or(|k| c.id() == k)).filter_map(|c| unfit(ds, p, c, class.as_deref(), &lang)).collect();
                if !said.is_empty() {
                    classified += 1;
                    if said.contains(&true) {
                        bad.push(p);
                    }
                }
            }
            if classified == 0 {
                return None;
            }
            (bad.len() as f64 / classified as f64, bad)
        }
        Measure::Rating { pack, profile } => {
            let (c, i) = rated_by(packs, pack, profile)?;
            let (mut rated, mut hard) = (0usize, Vec::new());
            for &p in objs {
                if let Some((level, impassable)) = mapache_mod_ontology::assess::level(c, ds, p, i) {
                    rated += 1;
                    if level >= HARD || impassable {
                        hard.push(p);
                    }
                }
            }
            if rated == 0 {
                return None;
            }
            (hard.len() as f64 / rated as f64, hard)
        }
        Measure::Incomplete { .. } => {
            let (mut lacking, mut counted) = (0usize, 0usize);
            let mut incomplete = Vec::new();
            for &p in objs {
                for (c, i, keys) in profiles {
                    if !c.classify(ds, p).best.contains(i) {
                        continue;
                    }
                    let miss = keys.iter().filter(|k| mapache_mod_ontology::compile::key_value(ds, p, k).is_none()).count();
                    lacking += miss;
                    counted += keys.len();
                    if miss > 0 && incomplete.last() != Some(&p) {
                        incomplete.push(p);
                    }
                }
            }
            if counted == 0 {
                return None;
            }
            (lacking as f64 / counted as f64, incomplete)
        }
    })
}

fn problem_set(issues: &[Issue], ignored: &impl Fn(&Issue) -> bool) -> FxHashSet<Prim> {
    issues.iter().filter(|i| i.severity != Severity::Info && !ignored(i)).flat_map(|i| i.prims.iter().copied()).collect()
}

fn assemble(zoom: u8, measure: Measure, members: &FxHashMap<(u32, u32), Vec<Prim>>, values: &FxHashMap<(u32, u32), (f64, Vec<Prim>)>) -> Grid {
    let mut cells: Vec<Cell> = values
        .iter()
        .map(|(&(x, y), (value, behind))| Cell { zoom, x, y, bbox: tile_bbox(zoom, x, y), objects: members.get(&(x, y)).map_or(0, Vec::len), value: *value, step: 0, behind: behind.clone() })
        .collect();
    let mut vs: Vec<f64> = cells.iter().map(|c| c.value).collect();
    let b = breaks(&measure, &mut vs);
    for c in &mut cells {
        c.step = step(&b, c.value);
    }
    cells.sort_by_key(|c| (c.y, c.x));
    Grid { zoom, measure, cells, breaks: b }
}

pub fn grid(ds: &DataSet, objects: &[Prim], zoom: u8, measure: Measure, packs: &[Arc<Compiled>], issues: &[Issue], ignored: impl Fn(&Issue) -> bool) -> Result<Grid, String> {
    if !(15..=17).contains(&zoom) {
        return Err("zoom is 15, 16 or 17".into());
    }
    let profiles = profiles(&measure, packs)?;
    let mut members: FxHashMap<(u32, u32), Vec<Prim>> = FxHashMap::default();
    for &p in objects {
        if let Some(a) = ds.first_point(p) {
            members.entry(tile(a, zoom)).or_default().push(p);
        }
    }
    let problems = if measure == Measure::Problems { problem_set(issues, &ignored) } else { FxHashSet::default() };
    let t = now();
    let values: FxHashMap<(u32, u32), (f64, Vec<Prim>)> = members.iter().filter_map(|(k, objs)| measure_cell(ds, objs, &measure, &profiles, packs, &problems, t).map(|v| (*k, v))).collect();
    Ok(assemble(zoom, measure, &members, &values))
}

#[derive(Clone, Debug)]
pub enum Area {
    All,
    Box(BBox),
    These(Vec<Prim>),
    Inside(Prim),
}

impl Area {
    pub fn objects(&self, ds: &DataSet) -> Vec<Prim> {
        match self {
            Area::All => crate::measure::all(ds),
            Area::Box(b) => crate::in_bbox(ds, b),
            Area::These(v) => crate::measure::objects(ds, v.iter().copied()),
            Area::Inside(a) if ds.is_live(*a) => crate::inside(ds, *a),
            Area::Inside(_) => Vec::new(),
        }
    }
}

fn fingerprint(ds: &DataSet, p: Prim) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    for (k, v) in ds.tags(p) {
        (k.0, v.0).hash(&mut h);
    }
    ds.meta(p).version.hash(&mut h);
    match p {
        Prim::Node(n) => (ds.coord(n).lat, ds.coord(n).lon).hash(&mut h),
        Prim::Way(w) => {
            for &n in &ds.way(w).nodes {
                (n.0, ds.coord(n).lat, ds.coord(n).lon).hash(&mut h);
            }
        }
        Prim::Relation(r) => {
            for m in &ds.relation(r).members {
                (m.prim, m.role.0).hash(&mut h);
            }
        }
    }
    h.finish()
}

pub struct LiveGrid {
    pub zoom: u8,
    pub measure: Measure,
    area: Area,
    prints: FxHashMap<Prim, (u64, (u32, u32))>,
    members: FxHashMap<(u32, u32), Vec<Prim>>,
    values: FxHashMap<(u32, u32), (f64, Vec<Prim>)>,
    issues: Vec<Issue>,
    generation: u64,
    snapshot: Arc<Grid>,
    pub last_dirty: usize,
}

impl LiveGrid {
    pub fn new(ds: &DataSet, area: Area, zoom: u8, measure: Measure, packs: &[Arc<Compiled>], issues: Vec<Issue>, ignored: impl Fn(&Issue) -> bool) -> Result<LiveGrid, String> {
        if !(15..=17).contains(&zoom) {
            return Err("zoom is 15, 16 or 17".into());
        }
        let profiles = profiles(&measure, packs)?;
        let mut prints = FxHashMap::default();
        let mut members: FxHashMap<(u32, u32), Vec<Prim>> = FxHashMap::default();
        for p in area.objects(ds) {
            if let Some(a) = ds.first_point(p) {
                let cell = tile(a, zoom);
                prints.insert(p, (fingerprint(ds, p), cell));
                members.entry(cell).or_default().push(p);
            }
        }
        let problems = if measure == Measure::Problems { problem_set(&issues, &ignored) } else { FxHashSet::default() };
        let t = now();
        let values = members.iter().filter_map(|(k, objs)| measure_cell(ds, objs, &measure, &profiles, packs, &problems, t).map(|v| (*k, v))).collect();
        let snapshot = Arc::new(assemble(zoom, measure.clone(), &members, &values));
        Ok(LiveGrid { zoom, measure, area, prints, members, values, issues, generation: ds.generation(), snapshot, last_dirty: 0 })
    }

    pub fn grid(&self) -> Arc<Grid> {
        self.snapshot.clone()
    }

    pub fn update(&mut self, ds: &DataSet, packs: &[Arc<Compiled>], ignored: impl Fn(&Issue) -> bool) -> Result<bool, String> {
        if ds.generation() == self.generation {
            return Ok(false);
        }
        self.generation = ds.generation();
        let profiles = profiles(&self.measure, packs)?;
        let mut dirty_cells: FxHashSet<(u32, u32)> = FxHashSet::default();
        let mut changed: Vec<Prim> = Vec::new();
        let mut seen: FxHashSet<Prim> = FxHashSet::default();
        for p in self.area.objects(ds) {
            seen.insert(p);
            let Some(a) = ds.first_point(p) else { continue };
            let (fp, cell) = (fingerprint(ds, p), tile(a, self.zoom));
            match self.prints.get(&p) {
                Some(&(old, old_cell)) if old == fp && old_cell == cell => {}
                old => {
                    if let Some(&(_, old_cell)) = old {
                        dirty_cells.insert(old_cell);
                        if let Some(m) = self.members.get_mut(&old_cell) {
                            m.retain(|&q| q != p);
                        }
                    }
                    dirty_cells.insert(cell);
                    self.members.entry(cell).or_default().push(p);
                    self.prints.insert(p, (fp, cell));
                    changed.push(p);
                }
            }
        }
        let gone: Vec<Prim> = self.prints.keys().copied().filter(|p| !seen.contains(p)).collect();
        for p in &gone {
            if let Some((_, cell)) = self.prints.remove(p) {
                dirty_cells.insert(cell);
                if let Some(m) = self.members.get_mut(&cell) {
                    m.retain(|q| q != p);
                }
            }
        }
        if dirty_cells.is_empty() {
            self.last_dirty = 0;
            return Ok(false);
        }
        if self.measure == Measure::Problems {
            let touched: FxHashSet<Prim> = changed.iter().chain(&gone).copied().collect();
            let mut out = Vec::new();
            for i in std::mem::take(&mut self.issues) {
                if i.prims.iter().any(|p| touched.contains(p)) {
                    out.push(i);
                } else {
                    self.issues.push(i);
                }
            }
            let fresh = mapache_validator::validate_objects(ds, &changed);
            for i in out.iter().chain(&fresh) {
                for p in &i.prims {
                    if let Some(&(_, cell)) = self.prints.get(p) {
                        dirty_cells.insert(cell);
                    }
                }
            }
            self.issues.extend(fresh);
        }
        let problems = if self.measure == Measure::Problems { problem_set(&self.issues, &ignored) } else { FxHashSet::default() };
        let t = now();
        for cell in &dirty_cells {
            let objs = self.members.get(cell).map(Vec::as_slice).unwrap_or(&[]);
            match measure_cell(ds, objs, &self.measure, &profiles, packs, &problems, t) {
                Some(v) => {
                    self.values.insert(*cell, v);
                }
                None => {
                    self.values.remove(cell);
                }
            }
        }
        self.members.retain(|_, m| !m.is_empty());
        self.last_dirty = dirty_cells.len();
        self.snapshot = Arc::new(assemble(self.zoom, self.measure.clone(), &self.members, &self.values));
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapache_core::Meta;

    #[test]
    fn tiles() {
        let (x, y) = tile(LatLon::from_degrees(40.4168, -3.7038), 16);
        assert_eq!((x, y), (32093, 24711), "as the standard formula gives");
        let b = tile_bbox(16, x, y);
        assert!(b.contains(LatLon::from_degrees(40.4168, -3.7038)));
        assert!((b.max.lon() - b.min.lon() - 360.0 / 65536.0).abs() < 1e-6);
    }

    #[test]
    fn a_profile_s_hard_going() {
        let pack = mapache_mod_ontology::Pack::parse(r#"{"format":"mapache-ontology/1","id":"a","name":"A","classes":[],
          "assessments":{"profiles":[{"id":"wheelchair","label":"Wheelchair"}],"rules":[
            {"id":"steps","when":["highway=steps"],"effects":{"wheelchair":{"level":4,"impassable":true}}},
            {"id":"rough","when":["smoothness=bad"],"effects":{"wheelchair":{"level":2}}},
            {"id":"fine","when":["smoothness=good"],"effects":{"wheelchair":{"level":0}}}]}}"#).unwrap();
        let packs = [Arc::new(Compiled::new(pack))];
        let mut ds = DataSet::new();
        let mut id = 0;
        let mut node = |ds: &mut DataSet, tags: &[(&str, &str)]| {
            id += 1;
            let t = ds.make_tags(tags.iter().copied());
            Prim::Node(ds.load_node(Meta { id, ..Default::default() }, t, LatLon::from_degrees(40.4168, -3.7038)))
        };
        let steps = node(&mut ds, &[("highway", "steps")]);
        let rough = node(&mut ds, &[("highway", "footway"), ("smoothness", "bad")]);
        node(&mut ds, &[("highway", "footway"), ("smoothness", "good")]);
        node(&mut ds, &[("highway", "footway")]);
        let objs = crate::measure::all(&ds);
        let m = Measure::parse("rating", Some("a"), None, Some("wheelchair")).unwrap();
        assert!(m.is_share());
        let g = grid(&ds, &objs, 16, m, &packs, &[], |_| false).unwrap();
        let c = &g.cells[0];
        assert_eq!((c.value, c.behind.clone()), (2.0 / 3.0, vec![steps, rough]), "of the three rated; the bare footway says nothing");
        assert!(Measure::parse("rating", Some("a"), None, None).is_none(), "needs its profile");
        assert!(grid(&ds, &objs, 16, Measure::Rating { pack: "a".into(), profile: "blind".into() }, &packs, &[], |_| false).is_err());
    }

    #[test]
    fn cells_and_steps() {
        let mut ds = DataSet::new();
        let mut id = 0;
        let mut node = |ds: &mut DataSet, lat: f64, lon: f64, tags: &[(&str, &str)]| {
            id += 1;
            let t = ds.make_tags(tags.iter().copied());
            Prim::Node(ds.load_node(Meta { id, timestamp: 1_600_000_000, ..Default::default() }, t, LatLon::from_degrees(lat, lon)))
        };
        let a = node(&mut ds, 40.4168, -3.7038, &[("shop", "bakery"), ("name", "A")]);
        let b = node(&mut ds, 40.4169, -3.7037, &[("shop", "bakery")]);
        let _c = node(&mut ds, 40.4167, -3.7039, &[("shop", "bakery"), ("name", "C")]);
        let d = node(&mut ds, 40.4300, -3.6900, &[("shop", "bakery")]);
        let objs = crate::measure::all(&ds);
        let g = grid(&ds, &objs, 16, Measure::Objects, &[], &[], |_| false).unwrap();
        assert_eq!(g.cells.len(), 2);
        assert_eq!(g.at(LatLon::from_degrees(40.4168, -3.7038)).unwrap().objects, 3);
        let pack = mapache_mod_ontology::Pack::parse(r#"{"format":"mapache-ontology/1","id":"p","name":"P","classes":[{"id":"shop","match":["shop"],"properties":{"name":{"need":"expected"}}}]}"#).unwrap();
        let packs = [Arc::new(Compiled::new(pack))];
        let g = grid(&ds, &objs, 16, Measure::Incomplete { pack: None, class: None }, &packs, &[], |_| false).unwrap();
        let here = g.at(LatLon::from_degrees(40.4168, -3.7038)).unwrap();
        assert!((here.value - 1.0 / 3.0).abs() < 1e-9);
        assert_eq!((here.behind.clone(), here.step), (vec![b], 1));
        let there = g.at(LatLon::from_degrees(40.43, -3.69)).unwrap();
        assert_eq!((there.value, there.step, there.behind.clone()), (1.0, 4, vec![d]));
        let issue = mapache_validator::issue(Severity::Warning, "x", "", String::new(), vec![a], None);
        let g = grid(&ds, &objs, 16, Measure::Problems, &[], &[issue], |_| false).unwrap();
        assert_eq!(g.at(LatLon::from_degrees(40.4168, -3.7038)).unwrap().behind, vec![a]);
        let strict = mapache_mod_ontology::Pack::parse(r#"{"format":"mapache-ontology/1","id":"s","name":"S","classes":[{"id":"shop","match":["shop"],"properties":{"name":{"need":"required"}}}]}"#).unwrap();
        let strict = [Arc::new(Compiled::new(strict))];
        let g = grid(&ds, &objs, 16, Measure::Unfit { pack: None, class: None }, &strict, &[], |_| false).unwrap();
        let here = g.at(LatLon::from_degrees(40.4168, -3.7038)).unwrap();
        assert_eq!((here.behind.clone(), here.step), (vec![b], 1), "1 of 3");
        let g = grid(&ds, &objs, 16, Measure::Unfit { pack: None, class: None }, &packs, &[], |_| false).unwrap();
        assert!(g.cells.iter().all(|c| c.value == 0.0), "expected keys are information: everything fits");
        assert!(grid(&ds, &objs, 16, Measure::Unfit { pack: Some("s".into()), class: Some("bench".into()) }, &strict, &[], |_| false).is_err(), "no such class");
        assert!(grid(&ds, &objs, 16, Measure::Unfit { pack: None, class: None }, &[], &[], |_| false).is_err(), "no pack");
        assert!(grid(&ds, &objs, 14, Measure::Objects, &[], &[], |_| false).is_err());
        assert!(grid(&ds, &objs, 16, Measure::Incomplete { pack: None, class: None }, &[], &[], |_| false).is_err(), "no profiles");
    }

    #[test]
    fn follows_edits() {
        use mapache_core::{Command, Edit};
        let mut ds = DataSet::new();
        let node = |ds: &mut DataSet, id: i64, lat: f64, lon: f64, tags: &[(&str, &str)]| {
            let t = ds.make_tags(tags.iter().copied());
            Prim::Node(ds.load_node(Meta { id, timestamp: 1_600_000_000, ..Default::default() }, t, LatLon::from_degrees(lat, lon)))
        };
        let a = node(&mut ds, 1, 40.4168, -3.7038, &[("shop", "bakery")]);
        let _b = node(&mut ds, 2, 40.4300, -3.6900, &[("shop", "bakery")]);
        let pack = mapache_mod_ontology::Pack::parse(r#"{"format":"mapache-ontology/1","id":"p","name":"P","classes":[{"id":"shop","match":["shop"],"properties":{"name":{"need":"expected"}}}]}"#).unwrap();
        let packs = [Arc::new(Compiled::new(pack))];
        let mut g = LiveGrid::new(&ds, Area::All, 16, Measure::Incomplete { pack: None, class: None }, &packs, Vec::new(), |_| false).unwrap();
        assert!(g.grid().cells.iter().all(|c| c.value == 1.0));
        assert!(!g.update(&ds, &packs, |_| false).unwrap(), "nothing changed");
        let tags = ds.tags_with(a, [("name", Some("Pan"))]);
        let mut cmd = Command::new("name");
        cmd.push(Edit::Tags { prim: a, tags });
        ds.apply_all(cmd.edits);
        assert!(g.update(&ds, &packs, |_| false).unwrap());
        assert_eq!(g.last_dirty, 1);
        let here = g.grid().at(LatLon::from_degrees(40.4168, -3.7038)).unwrap().clone();
        assert_eq!((here.value, here.behind.len()), (0.0, 0));
        let n1 = node(&mut ds, 3, 40.42, -3.70, &[]);
        let n2 = node(&mut ds, 4, 40.4201, -3.70, &[]);
        let Prim::Node(i1) = n1 else { unreachable!() };
        let Prim::Node(i2) = n2 else { unreachable!() };
        let t = mapache_core::Tags::default();
        let w = Prim::Way(ds.load_way(Meta { id: 10, ..Default::default() }, t, vec![i1, i2]));
        ds.finish_load();
        let issues = mapache_validator::validate(&ds, mapache_validator::Scope::All);
        let mut g = LiveGrid::new(&ds, Area::All, 16, Measure::Problems, &packs, issues, |_| false).unwrap();
        let cell = |g: &LiveGrid| g.grid().at(LatLon::from_degrees(40.42, -3.70)).map(|c| c.behind.clone()).unwrap_or_default();
        assert_eq!(cell(&g), vec![w], "untagged");
        let tags = ds.tags_with(w, [("highway", Some("footway"))]);
        let mut cmd = Command::new("tag");
        cmd.push(Edit::Tags { prim: w, tags });
        ds.apply_all(cmd.edits);
        g.update(&ds, &packs, |_| false).unwrap();
        assert!(cell(&g).is_empty(), "tagged: no longer a problem");
    }
}
