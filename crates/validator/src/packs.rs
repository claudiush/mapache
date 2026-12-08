use mapache_core::{DataSet, Prim};
use mapache_packs::checks::{evaluate, spatial_around, Finding, ON_REQUEST};
use mapache_packs::compile::{CRuleKind, Compiled};

use crate::{is_enabled, issue, Issue};

pub fn check(ds: &DataSet, p: Prim, out: &mut Vec<Issue>) {
    if !ds.meta(p).is_edited() {
        return;
    }
    let packs = mapache_packs::manage::enabled();
    if packs.is_empty() {
        return;
    }
    let lang = mapache_packs::manage::language();
    for c in packs.iter() {
        let (_, found) = evaluate(c, ds, p, &lang);
        out.extend(found.into_iter().filter(|f| !ON_REQUEST.contains(&f.code) || is_enabled(f.code)).map(|f| to_issue(c, f, p)));
        if let Prim::Node(n) = p
            && c.rules.iter().any(|r| matches!(r.kind, CRuleKind::NodesOf { .. } | CRuleKind::Connected { .. }))
        {
            for w in ds.parent_ways(n) {
                let (_, found) = evaluate(c, ds, Prim::Way(w), &lang);
                out.extend(found.into_iter().filter(|f| f.code == "onto_graph").map(|f| to_issue(c, f, Prim::Way(w))));
            }
        }
        out.extend(spatial_around(c, ds, p, &lang).into_iter().map(|(q, f)| to_issue(c, f, q)));
    }
}

pub fn register() {
    mapache_packs::checks::set_mapcss_runner(mapcss_findings);
    mapache_packs::manage::set_mapcss_importer(Some(crate::mapcss_pack::import));
}

pub fn mapcss_messages(c: &Compiled) -> rustc_hash::FxHashMap<String, String> {
    let mut out = rustc_hash::FxHashMap::default();
    if let Some(sets) = sets_of(c) {
        for (set, _) in sets {
            out.extend(set.rules().into_iter().map(|r| (r.id, r.message)));
        }
    }
    out
}

type MapcssSets = Vec<(crate::mapcss::RuleSet, rustc_hash::FxHashSet<String>)>;

fn sets_of(c: &Compiled) -> Option<&MapcssSets> {
    let sets = c.mapcss.get_or_init(|| {
        let sets: MapcssSets = c
            .pack
            .mapcss
            .iter()
            .map(|m| {
                let name = m.file.trim_start_matches("mapcss/").trim_end_matches(".mapcss");
                (crate::mapcss::RuleSet::parse(name, &m.text), m.rules.iter().cloned().collect())
            })
            .collect();
        Box::new(sets)
    });
    sets.downcast_ref::<MapcssSets>()
}

fn mapcss_findings(c: &Compiled, ds: &DataSet, p: Prim, pack: &str) -> Vec<Finding> {
    let Some(sets) = sets_of(c) else { return Vec::new() };
    let mut out = Vec::new();
    for (set, on) in sets {
        for h in set.check_some(ds, p, &|id| on.contains(id)) {
            let (detail, fix) = h.detail_and_fix();
            out.push(Finding {
                code: "pack_rule",
                severity: h.severity,
                element: mapache_packs::pack::Element::NonQuantitativeAttribute,
                class: None,
                key: h.key.clone(),
                message: format!("{pack}: {}", h.message),
                detail,
                fix,
                rule: h.rule,
            });
        }
    }
    out
}

pub fn to_issue(c: &Compiled, f: Finding, p: Prim) -> Issue {
    let key = f.key;
    let mut i = issue(f.severity, f.code, &f.message, f.detail, vec![p], f.fix).from_rule(&c.pack.id, &f.rule);
    i.key = key;
    i
}

pub fn issues_of(ds: &DataSet, objects: &[Prim], packs: &[std::sync::Arc<Compiled>]) -> Vec<Issue> {
    use rayon::prelude::*;
    let lang = mapache_packs::manage::language();
    objects.par_iter().flat_map_iter(|&p| findings_of(ds, p, packs, &lang).into_iter().map(move |(i, f)| to_issue(&packs[i], f, p))).collect()
}

pub fn findings_of(ds: &DataSet, p: Prim, packs: &[std::sync::Arc<Compiled>], lang: &str) -> Vec<(usize, Finding)> {
    packs
        .iter()
        .enumerate()
        .flat_map(|(i, c)| evaluate(c, ds, p, lang).1.into_iter().map(move |f| (i, f)))
        .filter(|(_, f)| !ON_REQUEST.contains(&f.code) || is_enabled(f.code))
        .collect()
}
