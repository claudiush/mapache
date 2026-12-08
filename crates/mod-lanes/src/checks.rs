use mapache_core::{DataSet, Prim};
use mapache_validator::{Fix, Issue, Severity};
use serde_json::json;

use crate::tags;

pub const CATALOG: &[(&str, &str)] = &[
    ("ln_turn_count", "Turn arrows for another number of lanes"),
    ("ln_bus_count", "Bus lanes said for another number of lanes"),
    ("ln_access_count", "Access said for another number of lanes"),
    ("ln_sum", "Lanes each way don't add up to lanes"),
    ("ln_turn_value", "Unknown turn arrow"),
    ("ln_oneway_directional", "Lanes said by direction on a one-way road"),
    ("ln_twoway_turns", "turn:lanes on a two-way road"),
    ("ln_kerbs_line", "Curbs of a crossing not in line with it"),
    ("ln_parking_old", "Parking tagged the old way (parking:lane)"),
    ("ln_parking_orientation", "Parking orientation without parking"),
];

fn issue(severity: Severity, code: &'static str, message: &str, detail: String, p: Prim, fix: Option<Fix>) -> Issue {
    mapache_validator::issue(severity, code, message, detail, vec![p], fix)
}

use crate::tags::count;

pub fn check(ds: &DataSet, p: Prim, out: &mut Vec<Issue>) {
    let Prim::Way(w) = p else { return };
    if !ds.is_live(p) || !crate::is_road(ds, w) {
        return;
    }
    let id = ds.osm_id(p).to_string();
    let old = tags::old_parking_keys(ds, p);
    if !old.is_empty() {
        let fix = Fix::new("Tag it as parking:*", "tool.lanes_set", json!({ "way": id, "key": "parking_tidy" }));
        out.push(issue(Severity::Warning, "ln_parking_old", "Parking tagged the old way (parking:lane)", old.join(", "), p, Some(fix)).on_key(&old[0]));
    }
    let park = tags::read_parking(ds, p);
    for (i, s) in ["left", "right"].iter().enumerate() {
        if park[i].orientation.is_some() && !park[i].parks() && old.is_empty() {
            out.push(issue(Severity::Warning, "ln_parking_orientation", "Parking orientation without parking", format!("parking:{s}"), p, None).on_key(&format!("parking:{s}:orientation")));
            break;
        }
    }
    if !ds.tag_pairs(p).any(|(k, _)| k.contains("lanes")) {
        return;
    }
    let off = crate::tools::kerbs_out_of_line(ds, w);
    if !off.is_empty() {
        let fix = Fix::new("Snap curbs to the road's edges", "tool.lanes_snap_kerbs", json!({ "way": id }));
        let detail = off.iter().map(|&n| ds.osm_id(Prim::Node(n)).to_string()).collect::<Vec<_>>().join(", ");
        out.push(mapache_validator::issue(Severity::Warning, "ln_kerbs_line", "Curbs of a crossing not in line with it", detail, vec![p], Some(fix)));
    }
    let tidy = |label: &str| Some(Fix::new(label, "tool.lanes_set", json!({ "way": id, "key": "tidy" })));
    let oneway = if tags::contraflow(ds, w) { 0 } else { tags::oneway(ds, w) };

    let pairs: &[(&str, &str)] = if oneway != 0 { &[("lanes", "lanes")] } else { &[("lanes:forward", "lanes:forward"), ("lanes:backward", "lanes:backward")] };
    for (suffix, count_key) in pairs {
        let Some(n) = count(ds, p, count_key) else { continue };
        for prefix in ["turn", "bus", "psv", "width"].into_iter().chain(tags::MODES) {
            let key = format!("{prefix}:{suffix}");
            let Some(v) = ds.tag(p, &key) else { continue };
            let k = v.split('|').count();
            if k != n {
                let (code, message) = match prefix {
                    "turn" => ("ln_turn_count", "Turn arrows for another number of lanes"),
                    "bus" | "psv" => ("ln_bus_count", "Bus lanes said for another number of lanes"),
                    _ => ("ln_access_count", "Access said for another number of lanes"),
                };
                out.push(issue(Severity::Warning, code, message, format!("{key} has {k}, {count_key}={n}"), p, None).on_key(&key));
            }
        }
    }
    for (k, v) in ds.tag_pairs(p).filter(|(k, _)| k.starts_with("turn:lanes")) {
        if let Some(bad) = v.split(['|', ';']).map(str::trim).find(|t| !tags::known_turn(t)) {
            out.push(issue(Severity::Warning, "ln_turn_value", "Unknown turn arrow", format!("{k}: {bad}"), p, None).on_key(k));
        }
    }
    if oneway != 0 {
        let directional = ["lanes:forward", "lanes:backward", "turn:lanes:forward", "turn:lanes:backward"].into_iter().filter(|k| ds.tag(p, k).is_some()).collect::<Vec<_>>();
        if !directional.is_empty() {
            out.push(issue(Severity::Warning, "ln_oneway_directional", "Lanes said by direction on a one-way road", directional.join(", "), p, tidy("Use lanes and turn:lanes")).on_key(directional[0]));
        }
        return;
    }
    if let (Some(total), Some(f), Some(b)) = (count(ds, p, "lanes"), count(ds, p, "lanes:forward"), count(ds, p, "lanes:backward")) {
        let both = count(ds, p, "lanes:both_ways").unwrap_or(0);
        if f + b + both != total {
            out.push(issue(Severity::Warning, "ln_sum", "Lanes each way don't add up to lanes", format!("{f} + {b} + {both} ≠ {total}"), p, None).on_key("lanes"));
        }
    }
    if ds.tag(p, "turn:lanes").is_some() {
        out.push(issue(Severity::Warning, "ln_twoway_turns", "turn:lanes on a two-way road", "say which way: turn:lanes:forward, turn:lanes:backward".into(), p, None).on_key("turn:lanes"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(tags: &[(&str, &str)]) -> Vec<&'static str> {
        let (ds, w) = crate::test_road(tags);
        let mut out = Vec::new();
        check(&ds, Prim::Way(w), &mut out);
        out.iter().map(|i| i.code).collect()
    }

    #[test]
    fn lane_tags_checked() {
        assert!(codes(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "2"), ("turn:lanes", "left|through")]).is_empty());
        assert_eq!(codes(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "3"), ("turn:lanes", "left|through")]), ["ln_turn_count"]);
        assert_eq!(codes(&[("highway", "primary"), ("lanes", "4"), ("lanes:forward", "2"), ("lanes:backward", "1")]), ["ln_sum"]);
        assert_eq!(codes(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "3"), ("bus:lanes", "yes|designated")]), ["ln_bus_count"]);
        assert_eq!(codes(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "3"), ("hgv:lanes", "|no")]), ["ln_access_count"]);
        assert_eq!(codes(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "2"), ("turn:lanes", "left|up")]), ["ln_turn_value"]);
        assert!(codes(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "4"), ("turn:lanes", "reverse;left|slide_left|slide_right;through|merge_to_left;none")]).is_empty());
        assert_eq!(codes(&[("highway", "primary"), ("oneway", "yes"), ("lanes:forward", "2")]), ["ln_oneway_directional"]);
        assert_eq!(codes(&[("highway", "primary"), ("lanes", "2"), ("turn:lanes", "left|right")]), ["ln_twoway_turns"]);
        assert_eq!(codes(&[("highway", "residential"), ("parking:lane:both", "parallel")]), ["ln_parking_old"]);
        assert_eq!(codes(&[("highway", "residential"), ("parking:both", "no"), ("parking:both:orientation", "parallel")]), ["ln_parking_orientation"]);
        assert!(codes(&[("highway", "footway"), ("lanes", "2"), ("turn:lanes", "x")]).is_empty());
    }
}
