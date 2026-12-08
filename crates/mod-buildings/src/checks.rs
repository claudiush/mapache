use mapache_core::{plane, DataSet, Prim};
use mapache_validator::{Fix, Issue, Severity};
use serde_json::json;

use crate::{building_of, height_of, kind, meters, parts_of, whole, Kind, HEIGHT_KEYS, KEY_MISTAKES, LEVEL_HEIGHT, LEVEL_KEYS, ROOF_MATERIALS, WALL_MATERIALS};

pub const CATALOG: &[(&str, &str)] = &[
    ("bld_levels", "Levels aren't a whole number"),
    ("bld_height", "Height isn't in meters"),
    ("bld_starts_above", "Starts above its top"),
    ("bld_roof_shape", "Roof size without a roof shape"),
    ("bld_height_levels", "Height doesn't fit its levels"),
    ("bld_part_outside", "Building part outside any building"),
    ("bld_lower_than_parts", "Building lower than its parts"),
    ("bld_roof_start", "Roof alone without where it starts"),
    ("bld_roof_value", "Roof shape not known"),
    ("bld_key", "3D tag under the wrong key"),
    ("bld_levels_zero", "No levels above ground"),
    ("bld_roof_taller", "Roof taller than the building"),
    ("bld_roof_both", "Both roof height and roof angle"),
    ("bld_value", "3D tag with a value it doesn't take"),
    ("bld_colour", "Color the 3D view doesn't take"),
    ("bld_material", "Material not known"),
    ("bld_wall", "A wall tagged as a building"),
    ("bld_parts_cover", "Parts don't cover the whole building"),
    ("bld_parts_overlap", "Building parts overlap in 3D"),
    ("bld_relation", "Building relation without an outline or parts"),
    ("bld_roof_footprint", "Roof shape that doesn't suit the outline"),
];

use mapache_validator::{issue, set_tags_fix as set_tags};

pub fn check(ds: &DataSet, p: Prim, out: &mut Vec<Issue>) {
    if !ds.is_live(p) {
        return;
    }
    if let Prim::Relation(r) = p
        && ds.tag(p, "type") == Some("building")
    {
        relation(ds, r, out);
    }
    for key in ["building:colour", "roof:colour"] {
        if let Some(v) = ds.tag(p, key)
            && crate::model::colour(v).is_none()
        {
            let bare = v.trim();
            let fix = (bare.len() == 6 && bare.chars().all(|c| c.is_ascii_hexdigit())).then(|| set_tags(json!({ key: format!("#{bare}") }), "Add the # of a hexadecimal color")).flatten();
            out.push(issue(Severity::Warning, "bld_colour", "Color the 3D view doesn't take", format!("{key} takes a color as #rrggbb or a name (white, red, lightgrey…), not {v}"), vec![p], fix));
        }
    }
    let Some(k) = kind(ds, p) else { return };
    for &key in LEVEL_KEYS {
        if let Some(v) = ds.tag(p, key)
            && whole(v).is_none()
        {
            let t = v.trim();
            let t = ["levels", "level", "floors", "floor"].iter().find_map(|w| t.strip_suffix(w)).map(str::trim).unwrap_or(t);
            let fix = t.parse::<f64>().ok().filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n <= 300.0).and_then(|n| set_tags(json!({ key: format!("{}", n as u32) }), "Use the whole number"));
            out.push(issue(Severity::Warning, "bld_levels", "Levels aren't a whole number", format!("{key}={v}"), vec![p], fix));
        }
    }
    for &key in HEIGHT_KEYS {
        if let Some(v) = ds.tag(p, key) {
            let glued = v.trim().strip_suffix('m').is_some_and(|n| !n.ends_with(' '));
            if meters(v).is_none() || glued {
                let n = meters(&v.replace(',', "."));
                let fix = n.and_then(|n| set_tags(json!({ key: format!("{n}") }), "Use the number alone"));
                out.push(issue(Severity::Warning, "bld_height", "Height isn't in meters", format!("{key}={v}; height is a number of meters, without units"), vec![p], fix));
            }
        }
    }
    let num = |key: &str| ds.tag(p, key).and_then(meters);
    if let (Some(min), Some(h)) = (num("min_height"), num("height"))
        && min >= h
    {
        out.push(issue(Severity::Error, "bld_starts_above", "Starts above its top", format!("min_height {min} m, height {h} m"), vec![p], None).on_key("min_height"));
    }
    let lvl = |key: &str| ds.tag(p, key).and_then(whole);
    if let (Some(min), Some(l)) = (lvl("building:min_level"), lvl("building:levels"))
        && min >= l && l > 0
    {
        out.push(issue(Severity::Error, "bld_starts_above", "Starts above its top", format!("building:min_level {min}, building:levels {l}"), vec![p], None).on_key("building:min_level"));
    }
    if ds.tag(p, "building:part") == Some("roof") && ds.tag(p, "height").is_some() && ds.tag(p, "min_height").is_none() && ds.tag(p, "building:min_level").is_none() {
        out.push(issue(Severity::Info, "bld_roof_start", "Roof alone without where it starts", "height counts from the ground, and min_height says where the roof starts (the top of what it sits on)".into(), vec![p], None).on_key("min_height"));
    }
    let roof_size = lvl("roof:levels").is_some_and(|r| r > 0) || num("roof:height").is_some_and(|h| h > 0.0);
    match ds.tag(p, "roof:shape") {
        None if roof_size => out.push(issue(Severity::Warning, "bld_roof_shape", "Roof size without a roof shape", "roof:levels or roof:height, but no roof:shape".into(), vec![p], None).on_key("roof:shape")),
        Some("flat") if roof_size => out.push(issue(Severity::Warning, "bld_roof_shape", "Roof size without a roof shape", "a flat roof has no height of its own".into(), vec![p], None).on_key("roof:shape")),
        _ => {}
    }
    values(ds, p, out);
    footprint(ds, p, out);
    if let (Some(h), Some(l)) = (num("height"), lvl("building:levels")) {
        let start_m = num("min_height");
        let start_l = lvl("building:min_level").or_else(|| start_m.map(|m| (m / LEVEL_HEIGHT).round() as u32));
        let start = start_m.or_else(|| start_l.map(|x| x as f64 * LEVEL_HEIGHT)).unwrap_or(0.0);
        let roof_h = num("roof:height");
        let count = l.saturating_sub(start_l.unwrap_or(0)) + if roof_h.is_some() { 0 } else { lvl("roof:levels").unwrap_or(0) };
        let walls = h - start - roof_h.unwrap_or(0.0);
        if count >= 2 && walls > 0.0 {
            let per = walls / count as f64;
            if !(2.0..=8.0).contains(&per) {
                out.push(issue(Severity::Warning, "bld_height_levels", "Height doesn't fit its levels", format!("{walls} m for {count} levels is {per:.1} m each (usually about {LEVEL_HEIGHT:.0} m)"), vec![p], None).on_key("height"));
            }
        }
    }
    match k {
        Kind::Part => {
            let Prim::Way(w) = p else { return };
            match building_of(ds, w) {
                None => out.push(issue(Severity::Warning, "bld_part_outside", "Building part outside any building", "a building:part goes inside the building=* outline it is part of, or with it in a type=building relation (for overhangs)".into(), vec![p], None)),
                Some(b) => whole_building(ds, b, out),
            }
        }
        Kind::Building => whole_building(ds, p, out),
    }
}

fn whole_building(ds: &DataSet, b: Prim, out: &mut Vec<Issue>) {
    let parts = parts_of(ds, b);
    if parts.is_empty() {
        return;
    }
    coverage(ds, b, &parts, out);
    let Some(h) = ds.tag(b, "height").and_then(meters) else { return };
    let tallest = parts.iter().filter_map(|&pw| height_of(ds, Prim::Way(pw)).map(|ph| (pw, ph))).max_by(|a, c| a.1.total_cmp(&c.1));
    if let Some((pw, ph)) = tallest
        && ph > h + 0.5
    {
        let fix = mapache_validator::set_tags_fix_on(&[ds.osm_id(b).to_string()], json!({ "height": format!("{}", (ph * 100.0).round() / 100.0) }), "Use the tallest part's height");
        out.push(issue(Severity::Info, "bld_lower_than_parts", "Building lower than its parts", format!("{h} m, its tallest part {ph:.1} m; the outline's height is the whole building's"), vec![b, Prim::Way(pw)], fix));
    }
}

fn values(ds: &DataSet, p: Prim, out: &mut Vec<Issue>) {
    let num = |key: &str| ds.tag(p, key).and_then(meters);
    if let Some(v) = ds.tag(p, "roof:shape") {
        match (crate::roof_alias(v), crate::roof_shape(v)) {
            (Some("many"), _) | (None, Some("many")) => out.push(issue(Severity::Info, "bld_roof_value", "Several roof shapes in one", format!("roof:shape={v} is drawn flat; building parts, each with its own roof:shape, show them"), vec![p], None).on_key("roof:shape")),
            (Some(meant), _) => out.push(issue(Severity::Warning, "bld_roof_value", "Roof shape not known", format!("roof:shape={v} means {meant}"), vec![p], set_tags(json!({ "roof:shape": meant }), "Use the documented value"))),
            (None, None) => out.push(issue(Severity::Info, "bld_roof_value", "Roof shape not known", format!("roof:shape={v} is drawn flat"), vec![p], None).on_key("roof:shape")),
            (None, Some(meant)) if meant != v => out.push(issue(Severity::Warning, "bld_roof_value", "Roof shape not known", format!("roof:shape={v} means {meant}"), vec![p], set_tags(json!({ "roof:shape": meant }), "Use the documented value"))),
            _ => {}
        }
    }
    for &(wrong, right) in KEY_MISTAKES {
        let Some(v) = ds.tag(p, wrong) else { continue };
        let fix = match ds.tag(p, right) {
            None => set_tags(json!({ wrong: null, right: v }), "Move to the right key"),
            Some(r) if r == v => set_tags(json!({ wrong: null }), "Remove the repeated tag"),
            Some(_) => None,
        };
        out.push(issue(Severity::Warning, "bld_key", "3D tag under the wrong key", format!("{wrong}={v} should use the key {right}"), vec![p], fix));
    }
    let lvl = |key: &str| ds.tag(p, key).and_then(whole);
    if lvl("building:levels") == Some(0) && lvl("building:levels:underground").unwrap_or(0) == 0 && ds.tag(p, "building:part") != Some("roof") {
        out.push(issue(Severity::Info, "bld_levels_zero", "No levels above ground", "building:levels=0 is only right for something all underground (say how many with building:levels:underground)".into(), vec![p], None).on_key("building:levels"));
    }
    if let (Some(r), Some(h)) = (num("roof:height"), num("height")) {
        let walls = h - num("min_height").unwrap_or(0.0);
        if r > walls + 0.01 && ds.tag(p, "building:part") != Some("roof") {
            out.push(issue(Severity::Warning, "bld_roof_taller", "Roof taller than the building", format!("roof:height {r} m, but the building is {walls} m tall (height counts the roof)"), vec![p], None).on_key("roof:height"));
        }
    }
    if ds.tag(p, "roof:height").is_some() && ds.tag(p, "roof:angle").is_some() {
        out.push(issue(Severity::Info, "bld_roof_both", "Both roof height and roof angle", "one of them says it: roof:height is used".into(), vec![p], None).on_key("roof:angle"));
    }
    if let Some(v) = ds.tag(p, "roof:direction")
        && crate::direction(v).is_none()
    {
        out.push(issue(Severity::Warning, "bld_value", "3D tag with a value it doesn't take", format!("roof:direction={v} should be degrees from north (90 is east) or N, NE, E…"), vec![p], None).on_key("roof:direction"));
    }
    if let Some(v) = ds.tag(p, "roof:angle")
        && crate::angle(v).is_none()
    {
        out.push(issue(Severity::Warning, "bld_value", "3D tag with a value it doesn't take", format!("roof:angle takes degrees between 0 and 90, not {v}"), vec![p], None).on_key("roof:angle"));
    }
    if let Some(v) = ds.tag(p, "roof:orientation")
        && !matches!(v, "along" | "across")
    {
        out.push(issue(Severity::Warning, "bld_value", "3D tag with a value it doesn't take", format!("roof:orientation is along or across, not {v}"), vec![p], None).on_key("roof:orientation"));
    }
    for (key, known) in [("building:material", WALL_MATERIALS), ("roof:material", ROOF_MATERIALS)] {
        let Some(v) = ds.tag(p, key) else { continue };
        if v == "masonry" {
            out.push(issue(Severity::Info, "bld_material", "Material not known", format!("brick or cement_block say more than {key}=masonry"), vec![p], None).on_key(key));
        } else if !known.contains(&v) {
            out.push(issue(Severity::Info, "bld_material", "Material not known", format!("{key}={v}"), vec![p], None).on_key(key));
        }
    }
    if ds.tag(p, "barrier") == Some("wall") || ds.tag(p, "man_made") == Some("wall") {
        out.push(issue(Severity::Warning, "bld_wall", "A wall tagged as a building", "a wall isn't a building, so its parts would float in 3D".into(), vec![p], None));
    }
}

fn relation(ds: &DataSet, r: mapache_core::RelIdx, out: &mut Vec<Issue>) {
    let p = Prim::Relation(r);
    let members = &ds.relation(r).members;
    let outlines: Vec<Prim> = members.iter().filter(|m| ds.str(m.role) == "outline").map(|m| m.prim).collect();
    if outlines.is_empty() {
        out.push(issue(Severity::Warning, "bld_relation", "Building relation without an outline", "type=building takes the building=* outline with role outline".into(), vec![p], None));
    }
    for &o in &outlines {
        if ds.is_live(o) && kind(ds, o) != Some(Kind::Building) {
            out.push(issue(Severity::Warning, "bld_relation", "Building relation's outline isn't a building", "the member with role outline needs building=*".into(), vec![p, o], None));
        }
    }
    if !members.iter().any(|m| ds.str(m.role) == "part") {
        out.push(issue(Severity::Info, "bld_relation", "Building relation without parts", "its building:part=* areas go in it with role part".into(), vec![p], None));
    }
}

fn samples(ring: &[mapache_core::LatLon], n: usize) -> Vec<mapache_core::LatLon> {
    let lat = ring.iter().map(|q| q.lat());
    let lon = ring.iter().map(|q| q.lon());
    let (s, nn) = (lat.clone().fold(f64::MAX, f64::min), lat.fold(f64::MIN, f64::max));
    let (w, e) = (lon.clone().fold(f64::MAX, f64::min), lon.fold(f64::MIN, f64::max));
    let mut out = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let q = mapache_core::LatLon::from_degrees(s + (nn - s) * (i as f64 + 0.5) / n as f64, w + (e - w) * (j as f64 + 0.5) / n as f64);
            if crate::inside(ring, q) {
                out.push(q);
            }
        }
    }
    out
}

fn coverage(ds: &DataSet, b: Prim, parts: &[mapache_core::WayIdx], out: &mut Vec<Issue>) {
    let body: Vec<mapache_core::WayIdx> = parts.iter().copied().filter(|&pw| ds.tag(Prim::Way(pw), "building:part") != Some("roof") && !crate::underground(ds, Prim::Way(pw))).collect();
    if body.is_empty() || body.len() > 200 {
        return;
    }
    let ring_of = |x: mapache_core::WayIdx| ds.placed(&ds.way(x).nodes);
    let rings: Vec<Vec<mapache_core::LatLon>> = body.iter().map(|&pw| ring_of(pw)).collect();
    let boxes: Vec<mapache_core::BBox> = rings.iter().map(|r| mapache_core::BBox::around(r.iter().copied())).collect();
    let (outer, _) = crate::rings_of(ds, b);
    let pts: Vec<mapache_core::LatLon> = outer.iter().flat_map(|o| samples(o, 24)).filter(|&q| crate::inside_building(ds, b, q)).collect();
    if !pts.is_empty() {
        let bare = pts.iter().filter(|&&q| !rings.iter().any(|r| crate::inside(r, q))).count();
        let pct = 100.0 * bare as f64 / pts.len() as f64;
        if pct >= 5.0 {
            use mapache_tools::Tool;
            let fix = crate::parts::FillParts.check(ds, &[b]).ok().map(|_| Fix::new("Make parts of what is left", "tool.building_fill_parts", json!({})));
            out.push(issue(Severity::Warning, "bld_parts_cover", "Parts don't cover the whole building", format!("about {pct:.0}% of it has no part. With parts the outline isn't drawn in 3D, so that piece is missing"), vec![b], fix));
        }
    }
    let shapes: Vec<crate::model::Shape> = body.iter().map(|&pw| crate::model::placed(ds, Prim::Way(pw))).collect();
    let areas: Vec<f64> = rings.iter().map(|r| plane::signed_area(&r.iter().map(|q| [q.lon(), q.lat()]).collect::<Vec<_>>()).abs()).collect();
    for i in 0..body.len() {
        let mut inner: Option<Vec<mapache_core::LatLon>> = None;
        for j in 0..body.len() {
            let smaller = areas[i] < areas[j] || (areas[i] == areas[j] && i < j);
            if i == j || !smaller || !boxes[i].intersects(&boxes[j]) {
                continue;
            }
            let (a, c) = (&shapes[i], &shapes[j]);
            if a.top.min(c.top) - a.base.max(c.base) <= 0.5 {
                continue;
            }
            let inner = inner.get_or_insert_with(|| samples(&rings[i], 10));
            if inner.is_empty() {
                break;
            }
            let both = inner.iter().filter(|&&q| crate::inside(&rings[j], q)).count();
            if both as f64 / inner.len() as f64 > 0.1 {
                out.push(issue(Severity::Info, "bld_parts_overlap", "Building parts overlap in 3D", "two parts take the same space at the same heights. Where one stands on another, min_height says where it starts".into(), vec![Prim::Way(body[i]), Prim::Way(body[j])], None));
            }
        }
    }
}

fn footprint(ds: &DataSet, p: Prim, out: &mut Vec<Issue>) {
    let Some(shape) = ds.tag(p, "roof:shape").and_then(crate::roof_shape) else { return };
    let Prim::Way(w) = p else { return };
    let r = crate::draw::ring_en(ds, w);
    if r.len() < 3 {
        return;
    }
    let area = plane::signed_area(&r).abs();
    let (_, _, a, b) = crate::model::frame(&r);
    if area <= 0.0 || b <= 0.0 {
        return;
    }
    let (n, mid) = (r.len(), plane::centroid(&r));
    let reach = r.iter().map(|q| (q[0] - mid[0]).hypot(q[1] - mid[1])).fold(0.0, f64::max);
    let round = n >= 10 && area / (std::f64::consts::PI * reach * reach) > 0.85;
    let ridged = matches!(shape, "gabled" | "half-hipped" | "side_hipped" | "side_half-hipped" | "hipped-and-gabled" | "saltbox" | "gabled_height_moved" | "gambrel" | "bellcast_gable" | "crosspitched" | "sawtooth" | "butterfly" | "skillion" | "round");
    if round && ridged {
        out.push(issue(Severity::Info, "bld_roof_footprint", "Roof shape that doesn't suit the outline", format!("roof:shape={shape} on a round building, rather than dome, cone, onion or pyramidal?"), vec![p], None).on_key("roof:shape"));
    }
    if matches!(shape, "dome" | "onion") && a / b > 2.0 {
        out.push(issue(Severity::Info, "bld_roof_footprint", "Roof shape that doesn't suit the outline", format!("roof:shape={shape} on a building {0:.1} times as long as wide. Maybe round (a barrel roof), or the dome as a part of its own?", a / b), vec![p], None).on_key("roof:shape"));
    }
}
