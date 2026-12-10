use mapache_core::{DataSet, NodeIdx, Prim};
use crate::{set_tags_fix, Fix, Severity};
use serde_json::{json, Map, Value};

use crate::compile::{CRuleKind, Classes, Compiled, Prop};
use crate::pack::{Element, Need};
use crate::value::Problem;

pub const CATALOG: &[(&str, &str)] = &[
    ("onto_required", "Ontology: required key missing"),
    ("onto_expected", "Ontology: expected key missing"),
    ("onto_value", "Ontology: value that doesn't fit"),
    ("onto_forbidden", "Ontology: key that doesn't belong"),
    ("onto_suspicious", "Ontology: key to check"),
    ("onto_replace", "Ontology: value to replace"),
    ("onto_graph", "Ontology: not connected as its class should be"),
    ("onto_spatial", "Ontology: not where its class should be"),
    ("onto_geometry", "Ontology: class on another geometry"),
    ("onto_disjoint", "Ontology: classes that exclude each other"),
    ("onto_age", "Ontology: not edited for years"),
    ("onto_implied", "Ontology: tag already implied"),
    ("onto_unknown_key", "Ontology: key its class doesn't list"),
    ("pack_rule", "Pack: a rule's message"),
];

pub const ON_REQUEST: &[&str] = &["onto_age", "onto_implied", "onto_unknown_key"];

#[derive(Clone, Debug)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub element: Element,
    pub class: Option<usize>,
    pub key: Option<String>,
    pub message: String,
    pub detail: String,
    pub fix: Option<Fix>,
    pub rule: String,
}

fn severity(s: Option<crate::pack::Severity>, default: Severity) -> Severity {
    match s {
        Some(crate::pack::Severity::Error) => Severity::Error,
        Some(crate::pack::Severity::Warning) => Severity::Warning,
        Some(crate::pack::Severity::Info) => Severity::Info,
        None => default,
    }
}

static STANDS_IN: std::sync::RwLock<Option<StandsIn>> = std::sync::RwLock::new(None);

pub type StandsIn = fn(&str) -> bool;

pub fn set_stands_in(f: StandsIn) {
    if let Ok(mut s) = STANDS_IN.write() {
        *s = Some(f);
    }
}

fn duplicated(same_as: Option<&str>) -> bool {
    let Some(code) = same_as else { return false };
    STANDS_IN.read().ok().and_then(|s| *s).is_some_and(|f| f(code))
}

fn pieces<const N: usize>(parts: [Option<String>; N]) -> String {
    parts.into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn list(values: &[String]) -> String {
    let mut s = values.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
    if values.len() > 8 {
        s.push_str(", …");
    }
    s
}

pub type MapcssRunner = fn(&Compiled, &DataSet, Prim, &str) -> Vec<Finding>;

static MAPCSS: std::sync::OnceLock<MapcssRunner> = std::sync::OnceLock::new();

pub fn set_mapcss_runner(f: MapcssRunner) {
    let _ = MAPCSS.set(f);
}

pub fn evaluate(c: &Compiled, ds: &DataSet, p: Prim, lang: &str) -> (Classes, Vec<Finding>) {
    let classes = c.classify(ds, p);
    let mut out = Vec::new();
    let pack = c.name(lang);
    for &i in &classes.best {
        let class = &c.classes[i];
        let name = c.chain(i, lang);
        for (key, prop) in &class.props {
            if duplicated(prop.same_as.as_deref()) {
                continue;
            }
            key_findings(&pack, &name, i, &class.id, key, prop, crate::compile::key_value(ds, p, key), lang, &mut out);
        }
        if class.closed {
            let known = |k: &str| class.props.keys().any(|pk| crate::compile::key_names(pk, k)) || class.conditions.iter().any(|x| x.key() == Some(k));
            for (k, _) in ds.tags(p) {
                let k = ds.str(*k);
                if !known(k) {
                    out.push(Finding {
                        code: "onto_unknown_key",
                        severity: Severity::Info,
                        element: Element::Commission,
                        class: Some(i),
                        key: Some(k.to_string()),
                        message: format!("{pack}: {k} isn't in its class"),
                        detail: name.clone(),
                        fix: None,
                        rule: format!("{}/closed", class.id),
                    });
                }
            }
        }
    }
    for &i in &classes.wrong_geometry {
        let class = &c.classes[i];
        if duplicated(class.same_as.as_deref()) {
            continue;
        }
        let geometry = crate::compile::geometry_of(ds, p);
        let goes_on = class.geometries().iter().map(|g| g.label()).collect::<Vec<_>>().join(", ");
        let (name, here) = (class.name(lang), geometry.label());
        out.push(Finding {
            code: "onto_geometry",
            severity: Severity::Info,
            element: Element::ConceptualConsistency,
            class: Some(i),
            key: None,
            message: format!("{pack}: {name} as a {here}"),
            detail: pieces([Some(c.chain(i, lang)), Some(format!("goes on: {goes_on}"))]),
            fix: None,
            rule: format!("{}/geometry", class.id),
        });
    }
    for r in &c.rules {
        if duplicated(r.same_as.as_deref()) {
            continue;
        }
        let reason = r.reason.as_ref().and_then(|t| t.get(lang)).map(str::to_string);
        match &r.kind {
            CRuleKind::Disjoint(a, b) if classes.all.contains(a) && classes.all.contains(b) => {
                let (na, nb) = (c.classes[*a].name(lang), c.classes[*b].name(lang));
                out.push(Finding {
                    code: "onto_disjoint",
                    severity: severity(r.severity, Severity::Warning),
                    element: r.element.unwrap_or(Element::ConceptualConsistency),
                    class: Some(*a),
                    key: None,
                    message: format!("{pack}: both {na} and {nb}"),
                    detail: pieces([Some("one excludes the other".to_string()), reason]),
                    fix: None,
                    rule: r.id.clone(),
                });
            }
            CRuleKind::Implies(a, tags) if classes.all.contains(a) => {
                for (k, v) in tags {
                    if ds.tag(p, k) == Some(v.as_str()) {
                        out.push(Finding {
                            code: "onto_implied",
                            severity: severity(r.severity, Severity::Info),
                            element: r.element.unwrap_or(Element::Commission),
                            class: Some(*a),
                            key: Some(k.clone()),
                            message: format!("{pack}: {k}={v} already implied"),
                            detail: pieces([Some(c.chain(*a, lang)), reason.clone()]),
                            fix: None,
                            rule: r.id.clone(),
                        });
                    }
                }
            }
            CRuleKind::OlderThan(a, years) if classes.all.contains(a) => {
                let m = ds.meta(p);
                let now = mapache_core::timestamp::now();
                let age = (now - m.timestamp) as f64 / (365.25 * 86400.0);
                if m.timestamp > 0 && !m.is_new() && !m.is_modified() && age > *years {
                    let years = format!("{years}");
                    out.push(Finding {
                        code: "onto_age",
                        severity: severity(r.severity, Severity::Info),
                        element: r.element.unwrap_or(Element::TemporalValidity),
                        class: Some(*a),
                        key: None,
                        message: format!("{pack}: not edited in {years} years"),
                        detail: pieces([Some(c.chain(*a, lang)), reason]),
                        fix: None,
                        rule: r.id.clone(),
                    });
                }
            }
            CRuleKind::NodesOf { class, node_class, min, ends } if classes.all.contains(class) => {
                let Prim::Way(w) = p else { continue };
                let nodes = &ds.way(w).nodes;
                let mut at: Vec<NodeIdx> = if *ends { nodes.first().into_iter().chain(nodes.last()).copied().collect() } else { nodes.clone() };
                at.sort_unstable();
                at.dedup();
                let k = at.iter().filter(|&&n| c.classify(ds, Prim::Node(n)).all.contains(node_class)).count() as u32;
                if k < *min {
                    let (name, node) = (c.classes[*class].name(lang), c.classes[*node_class].name(lang));
                    let count = if *ends { format!("{k} of {min} at its ends") } else { format!("{k} of {min} on it") };
                    out.push(graph(r, *class, format!("{pack}: {name} lacks {node}"), pieces([Some(c.chain(*class, lang)), Some(count), reason])));
                }
            }
            CRuleKind::On { class, way_class } if classes.all.contains(class) => {
                let Prim::Node(n) = p else { continue };
                if !ds.parent_ways(n).into_iter().any(|w| c.classify(ds, Prim::Way(w)).all.contains(way_class)) {
                    let (name, way) = (c.classes[*class].name(lang), c.classes[*way_class].name(lang));
                    out.push(graph(r, *class, format!("{pack}: {name} not on a {way}"), pieces([Some(c.chain(*class, lang)), reason])));
                }
            }
            CRuleKind::Connected { class, to } if classes.all.contains(class) => {
                let Prim::Way(w) = p else { continue };
                let joined = ds.way(w).nodes.iter().flat_map(|&n| ds.parent_ways(n)).filter(|&o| o != w).any(|o| {
                    let all = c.classify(ds, Prim::Way(o)).all;
                    to.iter().any(|t| all.contains(t))
                });
                if !joined {
                    let name = c.classes[*class].name(lang);
                    let others = to.iter().map(|&t| c.classes[t].name(lang)).collect::<Vec<_>>().join(" / ");
                    out.push(graph(r, *class, format!("{pack}: {name} not joined to {others}"), pieces([Some(c.chain(*class, lang)), reason])));
                }
            }
            CRuleKind::Inside { class, area_class } if classes.all.contains(class) => {
                let Some(q) = ds.point_of(p) else { continue };
                let bb = mapache_core::BBox::from_degrees(q.lat(), q.lon(), q.lat(), q.lon());
                let inside = crate::spatial::around(ds, &bb).into_iter().filter(|&a| a != p).any(|a| c.classify(ds, a).all.contains(area_class) && crate::spatial::contains(ds, a, q));
                if !inside {
                    let (name, area) = (c.classes[*class].name(lang), c.classes[*area_class].name(lang));
                    out.push(spatial(r, *class, format!("{pack}: {name} outside any {area}"), pieces([Some(c.chain(*class, lang)), reason])));
                }
            }
            CRuleKind::Near { class, of, within } if classes.all.contains(class) => {
                let Some(bb) = crate::spatial::grown(ds, p, *within) else { continue };
                let near = crate::spatial::around(ds, &bb).into_iter().filter(|&o| o != p).any(|o| c.classify(ds, o).all.contains(of) && crate::spatial::distance(ds, p, o) <= *within);
                if !near {
                    let (name, other) = (c.classes[*class].name(lang), c.classes[*of].name(lang));
                    let m = format!("{within}");
                    out.push(spatial(r, *class, format!("{pack}: {name} not within {m} m of a {other}"), pieces([Some(c.chain(*class, lang)), reason])));
                }
            }
            _ => {}
        }
    }
    if !c.pack.mapcss.is_empty()
        && let Some(run) = MAPCSS.get()
    {
        let mut found = run(c, ds, p, &pack);
        for f in &mut found {
            if let Some(s) = c.pack.mapcss.iter().find_map(|m| m.severity.get(&f.rule)) {
                f.severity = severity(Some(*s), f.severity);
            }
        }
        out.extend(found);
    }
    for i in c.plain_rules(ds, p) {
        let r = &c.rules[i];
        let CRuleKind::When { query, say, fix } = &r.kind else { continue };
        if duplicated(r.same_as.as_deref()) {
            continue;
        }
        let Some(group) = query.groups().iter().find(|g| g.iter().all(|t| t.holds(ds, p))) else { continue };
        let said = say.get(lang).map(|t| t.fill(group, ds, p)).unwrap_or_default();
        let fix = fix.as_ref().map(|f| rule_fix(f, group, ds, p, lang));
        out.push(Finding {
            code: "pack_rule",
            severity: severity(r.severity, Severity::Warning),
            element: r.element.unwrap_or(Element::NonQuantitativeAttribute),
            class: None,
            key: rule_key(fix.as_ref(), group, ds, p),
            message: format!("{pack}: {said}"),
            detail: r.reason.as_ref().and_then(|t| t.get(lang)).unwrap_or_default().to_string(),
            fix,
            rule: r.id.clone(),
        });
    }
    (classes, out)
}

fn rule_key(fix: Option<&Fix>, group: &[mapache_core::query::Term], ds: &DataSet, p: Prim) -> Option<String> {
    if let Some(k) = fix.and_then(|f| f.tags_key(|k| ds.tag(p, k))) {
        return Some(k.to_string());
    }
    let missing = group.iter().find_map(|t| match t {
        mapache_core::query::Term::Lacks(_) => t.key(),
        _ => None,
    });
    missing.or_else(|| group.iter().find_map(|t| t.key())).map(str::to_string)
}

fn rule_fix(f: &crate::compile::CFix, group: &[mapache_core::query::Term], ds: &DataSet, p: Prim, lang: &str) -> Fix {
    let params = f.params.fill(group, ds, p);
    let label = match f.label.get(lang) {
        Some(t) => t.fill(group, ds, p),
        None => params["tags"].as_object().map_or_else(String::new, |m| m.iter().map(|(k, v)| v.as_str().map_or_else(|| format!("-{k}"), |v| format!("{k}={v}"))).collect::<Vec<_>>().join(", ")),
    };
    Fix::new(label, &f.action, params)
}

fn spatial(r: &crate::compile::CRule, class: usize, message: String, detail: String) -> Finding {
    Finding { code: "onto_spatial", severity: severity(r.severity, Severity::Warning), element: r.element.unwrap_or(Element::TopologicalConsistency), class: Some(class), key: None, message, detail, fix: None, rule: r.id.clone() }
}

fn graph(r: &crate::compile::CRule, class: usize, message: String, detail: String) -> Finding {
    Finding { code: "onto_graph", severity: severity(r.severity, Severity::Warning), element: r.element.unwrap_or(Element::TopologicalConsistency), class: Some(class), key: None, message, detail, fix: None, rule: r.id.clone() }
}

#[allow(clippy::too_many_arguments)]
fn key_findings(pack: &str, class_name: &str, class: usize, class_id: &str, key: &str, prop: &Prop, value: Option<&str>, lang: &str, out: &mut Vec<Finding>) {
    let reason = prop.reason.as_ref().and_then(|t| t.get(lang)).map(str::to_string);
    let name = Some(class_name.to_string());
    let mut push = |code: &'static str, sev: Severity, element: Element, message: String, detail: String, fix: Option<Fix>| {
        out.push(Finding { code, severity: severity(prop.severity, sev), element: prop.element.unwrap_or(element), class: Some(class), key: Some(key.to_string()), message, detail, fix, rule: format!("{class_id}/{key}") });
    };
    let Some(value) = value else {
        match prop.need {
            Need::Required => push("onto_required", Severity::Warning, Element::Omission, format!("{pack}: {key} missing"), pieces([name, Some(format!("needs {key}")), reason]), None),
            Need::Expected => push("onto_expected", Severity::Info, Element::Omission, format!("{pack}: {key} missing"), pieces([name, Some(format!("usually has {key}")), reason]), None),
            _ => {}
        }
        return;
    };
    match prop.need {
        Need::Forbidden => {
            let fix = prop.replaced_by.as_ref().and_then(|to| {
                let mut m = Map::new();
                m.insert(key.to_string(), Value::Null);
                m.insert(to.clone(), json!(value));
                set_tags_fix(m, format!("Move it to {to}"))
            });
            push("onto_forbidden", Severity::Warning, Element::Commission, format!("{pack}: {key} doesn't belong"), pieces([name, Some(format!("{key}={value}")), reason]), fix);
            return;
        }
        Need::Suspicious => push("onto_suspicious", Severity::Info, Element::NonQuantitativeAttribute, format!("{pack}: {key} to check"), pieces([name.clone(), Some(format!("{key}={value}")), reason.clone()]), None),
        _ => {}
    }
    if let Some(r) = prop.replace.get(value) {
        if duplicated(r.same_as.as_deref()) {
            return;
        }
        let mut m = Map::new();
        if !r.tags.iter().any(|t| t.split_once('=').is_some_and(|(k, _)| k.trim() == key)) {
            m.insert(key.to_string(), Value::Null);
        }
        for t in &r.tags {
            if let Some((k, v)) = t.split_once('=') {
                m.insert(k.trim().to_string(), json!(v.trim()));
            }
        }
        let why = r.reason.get(lang).map(str::to_string);
        let to = r.tags.join(" + ");
        push("onto_replace", Severity::Info, Element::NonQuantitativeAttribute, format!("{pack}: {key}={value} to replace"), pieces([name, Some(format!("instead: {to}")), why]), set_tags_fix(m, format!("Use {to}")));
        return;
    }
    for (item, problem) in prop.rule.check(value) {
        let (sev, element, what, fix) = match problem {
            Problem::NotListed { close: Some(v), .. } => {
                let mut m = Map::new();
                m.insert(key.to_string(), json!(if item == value { v.clone() } else { value.replace(&item, &v) }));
                (Severity::Warning, Element::NonQuantitativeAttribute, format!("{item} is written {v}"), set_tags_fix(m, format!("Write {v}")))
            }
            Problem::NotListed { open: true, .. } => {
                let usual = list(&prop.values);
                (Severity::Info, Element::NonQuantitativeAttribute, format!("{item} isn't one of the usual ({usual})"), None)
            }
            Problem::NotListed { .. } => {
                let values = list(&prop.values);
                (Severity::Warning, Element::NonQuantitativeAttribute, format!("{item} isn't one of {values}"), None)
            }
            Problem::Type => {
                let kind = type_name(prop);
                (Severity::Warning, Element::DomainConsistency, format!("{item} isn't a {kind}"), None)
            }
            Problem::Range(n) => {
                let unit = prop.rule.unit.map(|_| prop_unit(prop)).unwrap_or_default();
                let range = match (prop.rule.min, prop.rule.max) {
                    (Some(a), Some(b)) => format!("{}–{}{}", a, b, unit),
                    (Some(a), None) => format!("≥{}{}", a, unit),
                    (None, Some(b)) => format!("≤{}{}", b, unit),
                    (None, None) => String::new(),
                };
                let what = if [format!("{n}"), format!("{n}{unit}")].iter().any(|x| x == item.trim()) {
                    format!("{item} is outside {range}")
                } else {
                    format!("{item} ({n}{unit}) is outside {range}")
                };
                (Severity::Warning, Element::DomainConsistency, what, None)
            }
            Problem::Pattern => (Severity::Warning, Element::DomainConsistency, format!("{item} isn't written as expected"), None),
        };
        push("onto_value", sev, element, format!("{pack}: {key} doesn't fit"), pieces([name.clone(), Some(format!("{key}: {what}")), reason.clone()]), fix);
    }
}

fn prop_unit(prop: &Prop) -> String {
    use crate::value::Unit;
    match prop.rule.unit {
        Some(Unit::Metre) => format!(" {}", "m"),
        Some(Unit::Kmh) => format!(" {}", "km/h"),
        Some(Unit::Tonne) => format!(" {}", "t"),
        Some(Unit::Degree) => "°".into(),
        Some(Unit::Ratio) | None => String::new(),
    }
}

fn type_name(prop: &Prop) -> &'static str {
    use crate::pack::ValueType as T;
    match prop.rule.kind {
        Some(T::Number) if prop.rule.unit.is_some() => "number in its unit",
        Some(T::Number) => "number",
        Some(T::Integer) => "whole number",
        Some(T::Boolean) => "yes or no",
        Some(T::Date) => "date (2024-05-17)",
        Some(T::Url) => "web address",
        Some(T::Wikidata) => "Wikidata id (Q…)",
        Some(T::Text | T::List) | None => "value of its kind",
    }
}

pub fn spatial_around(c: &Compiled, ds: &DataSet, p: Prim, lang: &str) -> Vec<(Prim, Finding)> {
    let mut out = Vec::new();
    let mut reach: Vec<(usize, f64)> = Vec::new();
    for r in &c.rules {
        match r.kind {
            CRuleKind::Near { of, within, .. } => reach.push((of, within)),
            CRuleKind::Inside { area_class, .. } => reach.push((area_class, 0.0)),
            _ => {}
        }
    }
    if reach.is_empty() {
        return out;
    }
    let mut moved = vec![p];
    if let Prim::Node(n) = p {
        moved.extend(ds.parent_ways(n).into_iter().map(Prim::Way));
    }
    for q in moved {
        let all = c.classify(ds, q).all;
        let Some(m) = reach.iter().filter(|(class, _)| all.contains(class)).map(|(_, d)| *d).reduce(f64::max) else { continue };
        let Some(bb) = crate::spatial::grown(ds, q, m) else { continue };
        for o in crate::spatial::around(ds, &bb) {
            if o == p || o == q {
                continue;
            }
            let (_, found) = evaluate(c, ds, o, lang);
            out.extend(found.into_iter().filter(|f| f.code == "onto_spatial").map(|f| (o, f)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::tests::{example, B};

    fn codes(found: &[Finding]) -> Vec<&'static str> {
        let mut v: Vec<_> = found.iter().map(|f| f.code).collect();
        v.sort();
        v
    }

    #[test]
    fn keys_values_and_fixes() {
        let c = example();
        let mut b = B::new();
        let w = b.way(&[("highway", "footway"), ("footway", "sidewalk"), ("kerb", "lowered"), ("name", "Calle Mayor")]);
        let (_, found) = evaluate(&c, &b.0.ds, w, "es");
        assert_eq!(codes(&found), ["onto_forbidden", "onto_required", "onto_suspicious"]);
        let req = found.iter().find(|f| f.code == "onto_required").unwrap();
        assert_eq!(req.severity, Severity::Warning);
        assert_eq!(req.element, Element::Omission);
        assert!(req.message.contains("Ejemplo peatonal") && req.detail.starts_with("Acera ⊂ edge"), "{req:?}");
        let forb = found.iter().find(|f| f.code == "onto_forbidden").unwrap();
        assert!(forb.detail.contains("kerbs are points"), "the pack's reason");

        let w = b.way(&[("highway", "footway"), ("footway", "sidewalk"), ("surface", "Concrete"), ("width", "200 cm")]);
        let (_, found) = evaluate(&c, &b.0.ds, w, "en");
        assert_eq!(codes(&found), ["onto_value"]);
        assert_eq!(found[0].fix.as_ref().unwrap().params, json!({ "tags": { "surface": "concrete" } }));
        let w = b.way(&[("highway", "footway"), ("footway", "sidewalk"), ("surface", "sett"), ("width", "60")]);
        let (_, found) = evaluate(&c, &b.0.ds, w, "en");
        let sev: Vec<_> = found.iter().map(|f| (f.key.clone().unwrap(), f.severity)).collect();
        assert!(sev.contains(&("surface".into(), Severity::Info)) && sev.contains(&("width".into(), Severity::Warning)), "{sev:?}");
        let mut range = |width: &str| {
            let w = b.way(&[("highway", "footway"), ("footway", "sidewalk"), ("surface", "asphalt"), ("width", width)]);
            evaluate(&c, &b.0.ds, w, "en").1.into_iter().find(|f| f.key.as_deref() == Some("width")).unwrap().detail
        };
        for (width, says) in [("60", "width: 60 is outside 0–50 m"), ("60 m", "width: 60 m is outside 0–50 m"), ("6000 cm", "width: 6000 cm (60 m) is outside 0–50 m")] {
            let got = range(width);
            assert!(got.contains(says), "{got}");
        }

        let w = b.way(&[("highway", "footway"), ("footway", "crossing"), ("crossing", "zebra")]);
        let (_, found) = evaluate(&c, &b.0.ds, w, "en");
        let r = found.iter().find(|f| f.code == "onto_replace").unwrap();
        assert_eq!(r.fix.as_ref().unwrap().params, json!({ "tags": { "crossing": "uncontrolled", "crossing:markings": "zebra" } }));
    }

    static MODULE_CHECKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn zebra_runs(code: &str) -> bool {
        code == "sw_test_zebra"
    }

    fn kerbs_run(code: &str) -> bool {
        code == "sw_test_kerbs"
    }

    fn nothing_runs(_: &str) -> bool {
        false
    }

    #[test]
    fn a_replacement_a_module_check_covers_is_skipped() {
        let pack = r#"{"format":"mapache-ontology/1","id":"z","name":"Z","classes":[{"id":"crossing","match":["highway=footway","footway=crossing"],"properties":{"crossing":{"replace":{
          "zebra":{"tags":["crossing=uncontrolled"],"same_as":"sw_test_zebra"},
          "island":{"tags":["crossing:island=yes"]}}}}}]}"#;
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let zebra = b.way(&[("highway", "footway"), ("footway", "crossing"), ("crossing", "zebra")]);
        let island = b.way(&[("highway", "footway"), ("footway", "crossing"), ("crossing", "island")]);
        let replaced = |b: &B, q| evaluate(&c, &b.0.ds, q, "en").1.iter().filter(|f| f.code == "onto_replace").count();
        assert_eq!((replaced(&b, zebra), replaced(&b, island)), (1, 1), "no such check: the pack's");
        let _turn = MODULE_CHECKS.lock().unwrap_or_else(|e| e.into_inner());
        set_stands_in(zebra_runs);
        assert_eq!((replaced(&b, zebra), replaced(&b, island)), (0, 1), "the module's check says it; the other value is still the pack's");
        set_stands_in(nothing_runs);
    }

    #[test]
    fn spatial_rules() {
        let pack = r#"{"format":"mapache-ontology/1","id":"s","name":"S","classes":[
          {"id":"bench","geometry":["point"],"match":["amenity=bench"]},
          {"id":"park","geometry":["area"],"match":["leisure=park"]},
          {"id":"bin","geometry":["point"],"match":["amenity=waste_basket"]}],
          "rules":[{"inside":{"class":"bench","area_class":"park"}},{"near":{"class":"bin","of":"bench","within":15}}]}"#;
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let at = |b: &mut B, lat: f64, lon: f64, tags: &[(&str, &str)]| b.node_at(lat, lon, tags);
        let ring: Vec<_> = [(40.0, -3.0), (40.0, -2.999), (40.001, -2.999), (40.001, -3.0)].iter().map(|&(la, lo)| at(&mut b, la, lo, &[])).collect();
        let mut nodes = ring.clone();
        nodes.push(ring[0]);
        b.way_of(&nodes, &[("leisure", "park")]);
        let in_park = at(&mut b, 40.0005, -2.9995, &[("amenity", "bench")]);
        let outside = at(&mut b, 40.01, -2.9995, &[("amenity", "bench")]);
        let near = at(&mut b, 40.0005 + 0.0001, -2.9995, &[("amenity", "waste_basket")]);
        let far = at(&mut b, 40.0005 + 0.001, -2.9995, &[("amenity", "waste_basket")]);
        b.0.ds.finish_load();
        let codes = |q| evaluate(&c, &b.0.ds, Prim::Node(q), "en").1.into_iter().filter(|f| f.code == "onto_spatial").map(|f| f.message).collect::<Vec<_>>();
        assert!(codes(in_park).is_empty());
        assert_eq!(codes(outside), ["S: bench outside any park"]);
        assert!(codes(near).is_empty(), "11 m from a bench");
        assert_eq!(codes(far), ["S: bin not within 15 m of a bench"]);
    }

    #[test]
    fn spatial_rules_around_an_edit() {
        let pack = r#"{"format":"mapache-ontology/1","id":"s","name":"S","classes":[
          {"id":"bench","geometry":["point"],"match":["amenity=bench"]},
          {"id":"park","geometry":["area"],"match":["leisure=park"]}],
          "rules":[{"inside":{"class":"bench","area_class":"park"}}]}"#;
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let ring: Vec<_> = [(40.0, -3.0), (40.0, -2.999), (40.001, -2.999)].iter().map(|&(la, lo)| b.node_at(la, lo, &[])).collect();
        let mut nodes = ring.clone();
        nodes.push(ring[0]);
        let park = b.way_of(&nodes, &[("leisure", "park")]);
        let inside = b.node_at(40.0002, -2.9992, &[("amenity", "bench")]);
        let outside = b.node_at(40.0008, -2.9998, &[("amenity", "bench")]);
        b.0.ds.finish_load();
        let out = spatial_around(&c, &b.0.ds, park, "en");
        let ids: Vec<_> = out.iter().map(|(q, _)| *q).collect();
        assert_eq!(ids, [Prim::Node(outside)], "{out:?}");
        assert!(!ids.contains(&Prim::Node(inside)));
        assert_eq!(spatial_around(&c, &b.0.ds, Prim::Node(ring[1]), "en").len(), 1);
    }

    #[test]
    fn graph_rules() {
        let pack = r#"{"format":"mapache-ontology/1","id":"g","name":"G","classes":[
          {"id":"path","abstract":true,"geometry":["line"]},
          {"id":"sidewalk","parent":"path","match":["highway=footway","footway=sidewalk"]},
          {"id":"crossing","parent":"path","match":["highway=footway","footway=crossing"]},
          {"id":"kerb","geometry":["vertex","point"],"match":["barrier=kerb"]}],
          "rules":[
            {"nodes_of":{"class":"crossing","node_class":"kerb","min":2,"at":"ends"},"same_as":"sw_test_kerbs","reason":"each end has its kerb"},
            {"on":{"class":"kerb","way_class":"crossing"}},
            {"connected":{"class":"sidewalk","to":["path"]}}]}"#;
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let k1 = b.node(&[("barrier", "kerb")]);
        let mid = b.node(&[]);
        let end = b.node(&[]);
        let crossing = b.way_of(&[k1, mid, end], &[("highway", "footway"), ("footway", "crossing")]);
        let sidewalk = b.way_of(&[end, b.0.ds.node_indices().last().unwrap()], &[("highway", "footway"), ("footway", "sidewalk")]);
        let loose = b.way(&[("highway", "footway"), ("footway", "sidewalk")]);
        let stray = b.node(&[("barrier", "kerb")]);
        b.0.ds.finish_load();
        let graph = |q: Prim| -> Vec<String> { evaluate(&c, &b.0.ds, q, "en").1.into_iter().filter(|f| f.code == "onto_graph").map(|f| format!("{} | {}", f.message, f.detail)).collect() };
        assert_eq!(graph(crossing), ["G: crossing lacks kerb | crossing ⊂ path · 1 of 2 at its ends · each end has its kerb"]);
        assert!(graph(Prim::Node(k1)).is_empty(), "on the crossing");
        assert_eq!(graph(Prim::Node(stray)), ["G: kerb not on a crossing | kerb"]);
        assert!(graph(sidewalk).is_empty(), "joined to the crossing (a path)");
        assert_eq!(graph(loose), ["G: sidewalk not joined to path | sidewalk ⊂ path"]);
        let _turn = MODULE_CHECKS.lock().unwrap_or_else(|e| e.into_inner());
        set_stands_in(kerbs_run);
        assert!(graph(crossing).is_empty());
        set_stands_in(nothing_runs);
    }

    #[test]
    fn alternatives_and_prefixes() {
        let pack = r#"{"format":"mapache-ontology/1","id":"k","name":"K","classes":[
          {"id":"house","match":["addr:housenumber"],"closed":true,"properties":{
            "addr:street|addr:place":{"need":"required"},
            "sidewalk:*":{"need":"expected","values":["yes","no","separate"]}}}]}"#;
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let codes = |b: &B, q| { let mut v: Vec<_> = evaluate(&c, &b.0.ds, Prim::Node(q), "en").1.into_iter().map(|f| format!("{}:{}", f.code, f.key.unwrap_or_default())).collect(); v.sort(); v };
        let bare = b.node(&[("addr:housenumber", "3")]);
        assert_eq!(codes(&b, bare), ["onto_expected:sidewalk:*", "onto_required:addr:street|addr:place"]);
        let placed = b.node(&[("addr:housenumber", "3"), ("addr:place", "La Granja"), ("sidewalk:left", "no")]);
        assert!(codes(&b, placed).is_empty(), "an alternative and a key under the prefix count; the closed class knows them");
        let odd = b.node(&[("addr:housenumber", "3"), ("addr:street", "Mayor"), ("sidewalk:right", "maybe")]);
        assert_eq!(codes(&b, odd), ["onto_value:sidewalk:*"]);
        let mut ds = DataSet::new();
        let t = ds.make_tags([("sidewalk", "both")]);
        let n = Prim::Node(ds.load_node(mapache_core::Meta { id: 1, ..Default::default() }, t, mapache_core::LatLon::from_degrees(0.0, 0.0)));
        assert_eq!(crate::compile::key_value(&ds, n, "sidewalk|sidewalk:*"), Some("both"));
        assert!(crate::compile::key_names("sidewalk|sidewalk:*", "sidewalk:left") && !crate::compile::key_names("sidewalk|sidewalk:*", "sidewalks"));
    }

    #[test]
    fn rules() {
        let pack = r#"{"format":"mapache-ontology/1","id":"r","name":"R","classes":[
          {"id":"bench","match":["amenity=bench"],"properties":{"seats":{"type":"integer"},"material":{"need":"forbidden","replaced_by":"bench:material"}}},
          {"id":"seat","match":["leisure=picnic_table"]}],
          "rules":[{"disjoint":["bench","seat"],"reason":"one or the other"},{"id":"no-leisure","implies":{"class":"bench","tags":["leisure=no"]}}]}"#;
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let n = b.node(&[("amenity", "bench"), ("leisure", "picnic_table"), ("seats", "3.5"), ("material", "wood")]);
        let (_, found) = evaluate(&c, &b.0.ds, Prim::Node(n), "en");
        assert_eq!(codes(&found), ["onto_disjoint", "onto_forbidden", "onto_value"]);
        assert!(found.iter().any(|f| f.code == "onto_disjoint" && f.detail.contains("one or the other")));
        let mut said: Vec<_> = found.iter().map(|f| f.rule.as_str()).collect();
        said.sort();
        assert_eq!(said, ["bench/material", "bench/seats", "rule-1"]);
        let moved = found.iter().find(|f| f.code == "onto_forbidden").unwrap().fix.clone().unwrap();
        assert_eq!(moved.params, json!({ "tags": { "material": null, "bench:material": "wood" } }));
        let n = b.node(&[("amenity", "bench"), ("leisure", "no")]);
        let found = evaluate(&c, &b.0.ds, Prim::Node(n), "en").1;
        assert_eq!(codes(&found), ["onto_implied"]);
        assert_eq!(found[0].rule, "no-leisure");
    }

    #[test]
    fn color_values() {
        let pack = crate::catalog::bundled_file("mapache/pack.json").unwrap();
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let mut said = |tags: &[(&str, &str)]| {
            let n = b.node(tags);
            evaluate(&c, &b.0.ds, Prim::Node(n), "en").1.into_iter().map(|f| (f.rule, f.fix.map(|f| f.params))).collect::<Vec<_>>()
        };
        for fine in ["#005EBF", "#fff", "white", "dark green", "light_blue", "#ff0000;white", "red; #00F"] {
            assert!(said(&[("colour", fine)]).is_empty(), "{fine}");
        }
        for wrong in ["#005EBX", "#12345", "rgb(0,0,0)", "#ff0000;#zz", "12"] {
            assert_eq!(said(&[("colour", wrong)]), [("colour-value".to_string(), None)], "{wrong}");
        }
        assert_eq!(said(&[("roof:colour", " 005EBF ")]), [("roof-colour-without-hash".to_string(), Some(json!({ "tags": { "roof:colour": "#005EBF" } })))]);
        let mut both = said(&[("building:colour", "#005EBX"), ("roof:colour", "#12")]);
        both.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(both, [("building-colour-value".to_string(), None), ("roof-colour-value".to_string(), None)]);
    }

    #[test]
    fn phone_values() {
        let pack = crate::catalog::bundled_file("mapache/pack.json").unwrap();
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let mut said = |k: &str, v: &str| {
            let n = b.node(&[("shop", "bakery"), (k, v)]);
            evaluate(&c, &b.0.ds, Prim::Node(n), "en").1.into_iter().map(|f| (f.rule, f.key, f.fix.map(|f| f.params["tags"][k].clone()))).collect::<Vec<_>>()
        };
        let separated = |k: &str, to: &str| vec![("phone-separator".to_string(), Some(k.to_string()), Some(json!(to)))];
        assert_eq!(said("phone", "+34 912 34 56 78, +34 600 00 00 00"), separated("phone", "+34 912 34 56 78;+34 600 00 00 00"));
        assert_eq!(said("contact:mobile", "600 000 000 o 611 111 111 or (55) 1234 5678"), separated("contact:mobile", "600 000 000;611 111 111;(55) 1234 5678"));
        assert_eq!(said("phone", "600 000 000 OR 611 111 111 Oder 622 222 222 y 633 333 333"), separated("phone", "600 000 000;611 111 111;622 222 222;633 333 333"));
        assert_eq!(said("phone", "+1 555 123 4567, +1 555 987 6543, 12"), separated("phone", "+1 555 123 4567;+1 555 987 6543, 12"));
        for fine in ["+34 912 34 56 78;+34 600 00 00 00", "+1 555 123 4567, ext 12", "+1 555 123 4567, 12", "+49 30 1234567-89"] {
            assert!(said("phone", fine).is_empty(), "{fine}");
        }
        for not_a_number in ["info@example.com", "https://wa.me/34600000000", "www.example.com", "HTTPS://EXAMPLE.COM", "WWW.EXAMPLE.COM"] {
            assert_eq!(said("fax", not_a_number), [("phone-not-a-number".to_string(), Some("fax".to_string()), None)], "{not_a_number}");
        }
    }

    #[test]
    fn lane_values() {
        let pack = crate::catalog::bundled_file("mapache/pack.json").unwrap();
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let mut said = |tags: &[(&str, &str)]| {
            let w = b.way(tags);
            let mut found = evaluate(&c, &b.0.ds, w, "en").1.into_iter().map(|f| (f.rule, f.fix.map(|f| f.params))).collect::<Vec<_>>();
            found.sort_by(|a, b| a.0.cmp(&b.0));
            found
        };
        let road = |more: &[(&'static str, &'static str)]| [&[("highway", "residential")][..], more].concat();
        for fine in [
            &[("lanes", "2"), ("divider", "dashed_line")][..],
            &[("lane_markings", "no"), ("lanes", "2")],
            &[("lane_markings", "no"), ("divider", "no")],
            &[("oneway", "yes"), ("lanes", "3")],
            &[("oneway", "no"), ("junction", "roundabout"), ("divider", "solid_line")],
            &[("lanes:forward", "2"), ("lanes:backward", "1"), ("lanes:both_ways", "1")],
        ] {
            assert!(said(&road(fine)).is_empty(), "{fine:?}");
        }
        assert_eq!(said(&road(&[("lanes", "0")])), [("lanes-zero".to_string(), Some(json!({ "tags": { "lanes": null, "lane_markings": "no" } })))]);
        for wrong in ["1.5", "none", "2;3", "-1"] {
            assert_eq!(said(&road(&[("lanes", wrong)])), [("lanes-not-a-count".to_string(), None)], "{wrong}");
        }
        assert_eq!(said(&road(&[("lanes:backward", "one")])), [("lanes-not-a-count".to_string(), None)]);
        assert_eq!(said(&road(&[("lane_markings", "no"), ("divider", "double_solid_line")])), [("lane-markings-painted-line".to_string(), None)]);
        let no_divider = || vec![("divider-one-way".to_string(), Some(json!({ "tags": { "divider": null } })))];
        assert_eq!(said(&road(&[("oneway", "yes"), ("divider", "solid_line")])), no_divider());
        assert_eq!(said(&road(&[("junction", "roundabout"), ("divider", "no")])), no_divider());
        assert_eq!(said(&[("highway", "motorway"), ("divider", "dashed_line")]), no_divider());
        assert_eq!(said(&road(&[("lanes", "1"), ("divider", "dashed_line")])), vec![("divider-one-lane".to_string(), Some(json!({ "tags": { "divider": null } })))]);
        assert!(said(&road(&[("lanes", "1"), ("oneway", "yes")])).is_empty());
        assert_eq!(said(&road(&[("oneway", "-1")])), [("oneway-reverse".to_string(), Some(json!({})))]);
        let w = b.way(&road(&[("lanes:backward", "one"), ("oneway", "yes"), ("divider", "no")]));
        let mut messages: Vec<_> = evaluate(&c, &b.0.ds, w, "en").1.into_iter().map(|f| f.message).collect();
        messages.sort();
        assert_eq!(messages, ["Mapache: divider=no on a one-way road", "Mapache: lanes:backward=one isn't a number of lanes"]);
    }

    #[test]
    fn plain_rules() {
        let pack = r#"{"format":"mapache-ontology/1","id":"p","name":"P","rules":[
          {"id":"mph","when":"highway maxspeed~/mph$/","say":{"en":"{1.tag} in miles","es":"{1.tag} en millas"},"severity":"info","reason":"km/h here"},
          {"id":"unnamed","when":"highway=residential|tertiary -name | place -name","say":"{0.key} {0.value} without a name"},
          {"id":"bare","when":"untagged type:node","say":"a node with no tags {braces} stay"}]}"#;
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let w = b.way(&[("highway", "residential"), ("maxspeed", "30 mph")]);
        let found = |b: &B, q, lang| evaluate(&c, &b.0.ds, q, lang).1;
        let mut said: Vec<_> = found(&b, w, "es").into_iter().map(|f| (f.rule, f.message, f.severity, f.key)).collect();
        said.sort();
        assert_eq!(said, [
            ("mph".into(), "P: maxspeed=30 mph en millas".into(), Severity::Info, Some("highway".into())),
            ("unnamed".into(), "P: highway residential without a name".into(), Severity::Warning, Some("name".into())),
        ]);
        let mph = found(&b, w, "en").into_iter().find(|f| f.rule == "mph").unwrap();
        assert_eq!((mph.code, mph.message.as_str(), mph.detail.as_str(), mph.class), ("pack_rule", "P: maxspeed=30 mph in miles", "km/h here", None));
        let n = b.node(&[("place", "village")]);
        assert_eq!(found(&b, Prim::Node(n), "en").iter().map(|f| f.message.as_str()).collect::<Vec<_>>(), ["P: place village without a name"]);
        let bare = b.node(&[]);
        assert_eq!(found(&b, Prim::Node(bare), "en").iter().map(|f| f.message.as_str()).collect::<Vec<_>>(), ["P: a node with no tags {braces} stay"]);
        let fine = b.way(&[("highway", "residential"), ("name", "Mayor"), ("maxspeed", "30")]);
        assert!(found(&b, fine, "en").is_empty());
        assert_eq!(c.plain_rules(&b.0.ds, fine), [0, 1, 2]);
        assert_eq!(c.plain_rules(&b.0.ds, Prim::Node(n)), [1, 2]);
    }

    #[test]
    fn plain_rules_that_cant_be_used() {
        let errors = |rules: &str| crate::Pack::parse(&format!(r#"{{"format":"mapache-ontology/1","id":"p","name":"P","rules":[{rules}]}}"#)).err().unwrap_or_default();
        assert!(errors(r#"{"when":"highway"}"#).contains("when needs say"));
        assert!(errors(r#"{"say":"x"}"#).contains("say and fix go with when"));
        assert!(errors(r#"{"id":"r","when":"k~/unclosed","say":"x"}"#).contains("rule r: "));
        assert!(errors(r#"{"id":"r","when":"a b | c","say":"{1.key}"}"#).contains("{1.…} names no term"));
        assert!(errors(r#"{"id":"r","when":"a","say":"{0.vaule}"}"#).contains("say: {0.vaule}"));
        assert_eq!(errors(r#"{"id":"r","when":"a b | c d","say":"{1.key} {x} {"}"#), "");
        let fix = |f: &str| errors(&format!(r#"{{"id":"r","when":"a","say":"x","fix":{f}}}"#));
        assert_eq!(fix(r#"{"tags":{"{0.key}":"{0.value|trim}","b":null}}"#), "");
        assert_eq!(fix(r#"{"label":"Split","action":"tool.split_way","params":{}}"#), "");
        assert!(fix(r#"{"label":"Up","action":"osm.upload"}"#).contains("can't run osm.upload"));
        assert!(fix(r#"{"label":"All","action":"edit.batch","params":{"calls":[]}}"#).contains("can't run edit.batch"));
        assert!(fix(r#"{"action":"tool.split_way"}"#).contains("needs a label"));
        assert!(fix(r#"{"tags":{"a":"b"},"action":"tool.split_way","label":"x"}"#).contains("one of them"));
        assert!(fix(r#"{}"#).contains("one of them"));
        assert!(fix(r#"{"tags":{"a":"{1.value}"}}"#).contains("{1.…} names no term"));
        assert!(fix(r#"{"tags":{"a":"{0.value|nope}"}}"#).contains("no filter"));
    }

    #[test]
    fn plain_rules_offer_fixes() {
        let pack = r#"{"format":"mapache-ontology/1","id":"p","name":"P","rules":[
          {"id":"comma","when":"height~/,/","say":"decimal comma","fix":{"tags":{"{0.key}":"{0.value|replace(',', '.')}"}}},
          {"id":"mph","when":"maxspeed~/^\\d+ ?MPH$/i","say":"spelled","fix":{"label":{"en":"Write {0.value|regex('(?i)^(\\d+) ?mph$', '$1 mph')}","es":"Escribir {0.value|regex('(?i)^(\\d+) ?mph$', '$1 mph')}"},"tags":{"maxspeed":"{0.value|regex('(?i)^(\\d+) ?mph$', '$1 mph')}","source:maxspeed":null}}},
          {"id":"long","when":"highway name~/ /","say":"split it?","fix":{"label":"Split","action":"tool.split_way","params":{"at":["{0.key}"],"n":2}}},
          {"id":"paved","when":"highway=residential -surface:note surface=paved","say":"which?","fix":{"tags":{"surface":"asphalt"}}}]}"#;
        let c = crate::Compiled::new(crate::Pack::parse(pack).unwrap());
        let mut b = B::new();
        let fix_of = |b: &B, q, rule: &str, lang| evaluate(&c, &b.0.ds, q, lang).1.into_iter().find(|f| f.rule == rule).and_then(|f| f.fix).unwrap();
        let w = b.way(&[("building", "yes"), ("height", "7,5")]);
        let f = fix_of(&b, w, "comma", "en");
        assert_eq!((f.label.as_str(), f.action.as_str(), f.params.clone()), ("height=7.5", "edit.set_tags", json!({ "tags": { "height": "7.5" } })));
        let w = b.way(&[("highway", "primary"), ("maxspeed", "30MPH"), ("source:maxspeed", "sign"), ("name", "Old Road")]);
        let f = fix_of(&b, w, "mph", "es");
        assert_eq!((f.label.as_str(), f.params.clone()), ("Escribir 30 mph", json!({ "tags": { "maxspeed": "30 mph", "source:maxspeed": null } })));
        let f = fix_of(&b, w, "long", "en");
        assert_eq!((f.label.as_str(), f.action.as_str(), f.params.clone()), ("Split", "tool.split_way", json!({ "at": ["highway"], "n": 2 })));
        let w2 = b.way(&[("highway", "residential"), ("surface", "paved"), ("name", "A B")]);
        let keys = |q| evaluate(&c, &b.0.ds, q, "en").1.into_iter().map(|f| (f.rule, f.key.unwrap_or_default())).collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(keys(w)["mph"], "maxspeed");
        assert_eq!(keys(w)["long"], "highway");
        assert_eq!(keys(w2)["paved"], "surface");
    }
}
