use mapache_core::edit::Edit;
use mapache_core::geo::LatLon;
use mapache_core::testkit::Builder;
use mapache_core::{DataSet, Prim};
use mapache_validator::{validate, Scope};
use std::time::Instant;

struct Seq(u64);

impl Seq {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn city(blocks: usize) -> DataSet {
    let mut b = Builder::new();
    let mut r = Seq(0x9e37_79b9_7f4a_7c15);
    let presets = mapache_presets::PresetIndex::new(mapache_packs::manage::bundled_presets("en"));
    let points: Vec<Vec<(String, String)>> = presets
        .packs()
        .flat_map(|(p, _)| p.presets.iter())
        .filter(|p| p.geometry.contains(&mapache_presets::Geometry::Point) && !p.tags.is_empty())
        .map(|p| p.tags.iter().map(|(k, v)| (k.clone(), if v == "*" { "yes".to_string() } else { v.clone() })).collect())
        .collect();
    let step = 0.001;
    let (lat0, lon0) = (40.0, -3.0);
    let kinds = ["residential", "residential", "residential", "tertiary", "secondary", "service", "footway", "residental"];
    let corner: Vec<Vec<_>> = (0..=blocks).map(|i| (0..=blocks).map(|j| b.point(lat0 + i as f64 * step, lon0 + j as f64 * step)).collect()).collect();
    for (i, row) in corner.iter().enumerate() {
        let row = row.clone();
        let col: Vec<_> = corner.iter().map(|r| r[i]).collect();
        for (n, line) in [row, col].into_iter().enumerate() {
            let kind = kinds[r.below(kinds.len())];
            let name = format!("Street {i}-{n}");
            let speed = ["30", "50", "50 mph", "fast"][r.below(4)];
            b.way(&line, &[("highway", kind), ("name", &name), ("maxspeed", speed)]);
        }
    }
    for i in 0..blocks {
        for j in 0..blocks {
            let (la, lo) = (lat0 + i as f64 * step, lon0 + j as f64 * step);
            for k in 0..4 {
                let (a, o) = (la + 0.0002 + (k / 2) as f64 * 0.0003, lo + 0.0002 + (k % 2) as f64 * 0.0003);
                let ring = [b.point(a, o), b.point(a, o + 0.0002), b.point(a + 0.0002, o + 0.0002), b.point(a + 0.0002, o)];
                let height = if r.below(20) == 0 { "7,5" } else { "9" };
                let number = (k + 1).to_string();
                b.way(&[ring[0], ring[1], ring[2], ring[3], ring[0]], &[("building", "yes"), ("height", height), ("addr:housenumber", &number), ("addr:street", "Street")]);
            }
            for k in 0..3 {
                let mut tags = points[r.below(points.len())].clone();
                match r.below(30) {
                    0 => tags.push(("fixme".into(), "check".into())),
                    1 => tags.push(("panoramax".into(), "not-an-id".into())),
                    2 => tags.clear(),
                    _ => {}
                }
                let t: Vec<(&str, &str)> = tags.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                b.node(la + 0.0001 + k as f64 * 0.0002, lo + 0.0008, &t);
            }
        }
    }
    b.done()
}

fn edit(ds: &mut DataSet, n: usize) {
    let nodes: Vec<_> = ds.node_indices().step_by(37).take(n).collect();
    let ways: Vec<_> = ds.way_indices().step_by(11).take(n).collect();
    let mut edits = Vec::new();
    for node in nodes {
        let c = ds.node(node).coord;
        edits.push(Edit::Coord { node, coord: LatLon::from_degrees(c.lat() + 0.00001, c.lon()) });
    }
    for w in ways {
        let pairs: Vec<(String, String)> = ds.tag_pairs(Prim::Way(w)).chain([("surface", "asphalt")]).map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let tags = ds.make_tags(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        edits.push(Edit::Tags { prim: Prim::Way(w), tags });
    }
    ds.apply_all(edits);
}

fn time(ds: &DataSet, scope: Scope) -> (f64, usize) {
    let mut best = f64::MAX;
    let mut found = 0;
    for _ in 0..3 {
        let t = Instant::now();
        found = validate(ds, scope).len();
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    (best, found)
}

fn report(what: &str, ds: &DataSet) {
    let objects = ds.node_indices().count() + ds.way_indices().count() + ds.relation_indices().count();
    let (all, n_all) = time(ds, Scope::All);
    let (changes, n_changes) = time(ds, Scope::Changes);
    eprintln!("{what}: {objects} objects; everything {all:.0} ms ({n_all} issues); the changes {changes:.1} ms ({n_changes} issues)");
}

fn josm_rules() -> Option<Vec<(String, String)>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let dir = std::env::var("MAPACHE_JOSM_DIR")
        .map(std::path::PathBuf::from)
        .ok()
        .into_iter()
        .chain([root.join("josm"), root.join("_Sandbox/josm")])
        .flat_map(|d| [d.join("resources/data/validator"), d])
        .find(|d| d.is_dir() && std::fs::read_dir(d).is_ok_and(|mut e| e.any(|f| f.is_ok_and(|f| f.path().extension().is_some_and(|x| x == "mapcss")))))?;
    let mut files = Vec::new();
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "mapcss") {
            files.push((p.file_stem()?.to_string_lossy().into_owned(), std::fs::read_to_string(&p).ok()?));
        }
    }
    files.sort();
    Some(files)
}

#[test]
#[ignore]
fn validation_speed() {
    let t = Instant::now();
    let mut ds = city(70);
    edit(&mut ds, 1000);
    eprintln!("made the city in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    let real = std::env::var("MAPACHE_BENCH_OSM").ok().map(|p| {
        let mut ds = mapache_io::read_file(std::path::Path::new(&p)).expect("MAPACHE_BENCH_OSM").0;
        edit(&mut ds, 1000);
        (p, ds)
    });
    report("city, built-in checks", &ds);
    if let Some((p, ds)) = &real {
        report(&format!("{p}, built-in checks"), ds);
    }
    match josm_rules() {
        Some(files) => {
            let dir = std::env::temp_dir().join(format!("mapache-bench-packs-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            mapache_packs::manage::set_root(Some(dir.clone()));
            mapache_validator::packs::register();
            let (pack, _) = mapache_validator::mapcss_pack::josm_pack(&files, "bench");
            mapache_packs::manage::keep_made(&pack, "generated:josm", Vec::new(), true, true).expect("the pack installs");
            report(&format!("city, with JOSM's rules as a pack ({} plain, {} as MapCSS)", pack.rules.len(), pack.mapcss.iter().map(|m| m.rules.len()).sum::<usize>()), &ds);
            if let Some((p, ds)) = &real {
                report(&format!("{p}, with JOSM's rules as a pack"), ds);
            }
            mapache_packs::manage::set_root(None);
            let _ = std::fs::remove_dir_all(&dir);
        }
        None => eprintln!("(no JOSM checkout: MAPACHE_JOSM_DIR to measure with its rules)"),
    }
}
