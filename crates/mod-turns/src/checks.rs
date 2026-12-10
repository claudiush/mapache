use mapache_core::{DataSet, NodeIdx, Prim, RelIdx, WayIdx};
use mapache_tools::topology::split::is_restriction;
use mapache_validator::{Issue, Severity};

use crate::junction::{self, Rule};

const KNOWN: &[&str] = &[
    "no_left_turn", "no_right_turn", "no_straight_on", "no_u_turn", "no_entry", "no_exit", "only_left_turn", "only_right_turn", "only_straight_on", "only_u_turn",
];

pub fn check(ds: &DataSet, p: Prim, out: &mut Vec<Issue>) {
    if let Prim::Relation(r) = p
        && is_restriction(ds, r)
    {
        restriction_issues(ds, r, out);
    }
}

fn issue(severity: Severity, code: &'static str, message: &str, detail: String, prims: Vec<Prim>) -> Issue {
    mapache_validator::issue(severity, code, message, detail, prims, None)
}

fn ways(ds: &DataSet, r: RelIdx, role: &str) -> Vec<WayIdx> {
    ds.way_members(r, role)
}

pub fn restriction_issues(ds: &DataSet, r: RelIdx, out: &mut Vec<Issue>) {
    let rp = Prim::Relation(r);
    let rel = ds.relation(r);
    if !ds.missing_members(r).is_empty() {
        return;
    }
    let from = ways(ds, r, "from");
    let to = ways(ds, r, "to");
    let vias: Vec<Prim> = rel.members.iter().filter(|m| ds.str(m.role) == "via").map(|m| m.prim).collect();
    let mut missing = Vec::new();
    if from.is_empty() {
        missing.push("from");
    }
    if vias.is_empty() {
        missing.push("via");
    }
    if to.is_empty() {
        missing.push("to");
    }
    if !missing.is_empty() {
        out.push(issue(Severity::Error, "turn_broken", "Turn restriction is incomplete", format!("missing {}", missing.join(", ")), vec![rp]));
        return;
    }
    let value = ds.tag(rp, "restriction");
    let partial = ds.tag_pairs(rp).any(|(k, _)| k.starts_with("restriction:"));
    match value {
        Some(v) if !KNOWN.contains(&v) => out.push(issue(Severity::Warning, "turn_value", "Unknown kind of turn restriction", format!("restriction={v}"), vec![rp]).on_key("restriction")),
        None if !partial => out.push(issue(Severity::Warning, "turn_value", "Unknown kind of turn restriction", "no restriction tag".into(), vec![rp]).on_key("restriction")),
        _ => {}
    }
    let [Prim::Node(n)] = vias[..] else { return };
    let ends_at = |w: WayIdx| {
        let ns = &ds.way(w).nodes;
        ns.first() == Some(&n) || ns.last() == Some(&n)
    };
    for (role, list) in [("from", &from), ("to", &to)] {
        for &w in list.iter() {
            let ns = &ds.way(w).nodes;
            if !ns.contains(&n) {
                out.push(issue(Severity::Error, "turn_broken", "Turn restriction is broken", format!("its {role} road doesn't reach the junction"), vec![rp, Prim::Way(w)]));
            } else if !ends_at(w) && !ds.way(w).is_closed() {
                out.push(issue(Severity::Error, "turn_broken", "Turn restriction is broken", format!("its {role} road runs through the junction, so split it there"), vec![rp, Prim::Way(w), Prim::Node(n)]));
            }
        }
    }
    if from.len() > 1 && value.is_some_and(|v| v != "no_entry") || to.len() > 1 && value.is_some_and(|v| v != "no_exit") {
        out.push(issue(Severity::Warning, "turn_broken", "Turn restriction is broken", "more than one from or to road".into(), vec![rp]));
    }
    pointless_or_conflicting(ds, r, n, out);
}

fn pointless_or_conflicting(ds: &DataSet, r: RelIdx, n: NodeIdx, out: &mut Vec<Issue>) {
    let a = junction::analyze(ds, n);
    let Some(me) = a.restrictions.iter().find(|x| x.rel == r) else { return };
    if me.value.is_none() || me.detail.is_some() {
        return;
    }
    let rp = Prim::Relation(r);
    if me.rule == Rule::No {
        let possible = a.arms.iter().filter(|f| me.from.contains(&f.way) && f.enter).any(|_| a.arms.iter().any(|t| me.to.contains(&t.way) && t.exit));
        if !possible {
            out.push(issue(Severity::Warning, "turn_pointless", "Restriction on a turn one-way streets rule out", me.value.clone().unwrap_or_default(), vec![rp]));
        }
    }
    if me.rule == Rule::Only {
        let others: Vec<Prim> = a
            .restrictions
            .iter()
            .filter(|x| x.rel != r && x.value.is_some() && x.detail.is_none() && x.rule != Rule::Other && x.from.iter().any(|w| me.from.contains(w)))
            .map(|x| Prim::Relation(x.rel))
            .collect();
        if !others.is_empty() {
            let mut prims = vec![rp];
            prims.extend(others);
            out.push(issue(Severity::Warning, "turn_conflict", "Contradicting turn restrictions", "an only_* restriction with others from the same road".into(), prims));
        }
    }
}
