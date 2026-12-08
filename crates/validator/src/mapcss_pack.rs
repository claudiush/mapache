use std::collections::BTreeMap;

use rustc_hash::FxHashMap;

use mapache_core::query::{Key, Op, Pattern, Query, Term};
use mapache_core::dataset::OsmType;
use mapache_mapcss::eval::Expr;
use mapache_mapcss::{Cond, Kind, Link, NumOp, Selector};
use mapache_packs::pack::{MapcssFile, Pack, Rule, RuleFix, Severity, Text};

use crate::mapcss::{FixOp, RuleSet};

#[derive(Debug, Default)]
pub struct Converted {
    pub rules: Vec<Rule>,
    pub left_out: Vec<(String, String)>,
}

type Classes = FxHashMap<String, Result<Vec<Vec<Term>>, String>>;

const MOST_GROUPS: usize = 64;

impl RuleSet {
    pub fn to_plain_rules(&self) -> Converted {
        let mut out = Converted::default();
        let mut classes = Classes::default();
        let ids = stable_ids(self);
        for r in self.rules_inner() {
            let groups = groups_of_rule(r, &classes);
            for c in &r.sets {
                let entry = classes.entry(c.clone()).or_insert_with(|| Ok(Vec::new()));
                match (&groups, entry) {
                    (Ok((g, _)), Ok(have)) => have.extend(g.iter().cloned()),
                    (Err(e), entry) if e.starts_with("a class") => *entry = Err(e.clone()),
                    (Err(e), entry) => *entry = Err(format!("a class set by a rule that reads {e}")),
                    _ => {}
                }
            }
            if r.throws {
                match groups.and_then(|g| plain_rule(r, g)) {
                    Ok(rule) => out.rules.push(Rule { id: ids.get(&r.id).cloned(), ..rule }),
                    Err(why) => out.left_out.push((r.id.clone(), why)),
                }
            }
        }
        out
    }
}

fn stable_ids(set: &RuleSet) -> FxHashMap<String, String> {
    let throws: Vec<&crate::mapcss::Rule> = set.rules_inner().iter().filter(|r| r.throws).collect();
    let said = |r: &crate::mapcss::Rule| {
        let args: Vec<String> = r.message.1.iter().map(|a| if let Expr::Str(s) = a { s.clone() } else { format!("{a:?}") }).collect();
        format!("{}\u{1}{}", r.message.0, args.join("\u{1}"))
    };
    let mut seen: FxHashMap<String, usize> = FxHashMap::default();
    for r in &throws {
        *seen.entry(said(r)).or_default() += 1;
    }
    let mut out = FxHashMap::default();
    let mut taken = rustc_hash::FxHashSet::default();
    for r in throws {
        let m = said(r);
        let text = if seen[&m] > 1 { format!("{m}\u{1}{}", r.selector_text) } else { m };
        let mut id = format!("{}-{:08x}", set.name, crate::mapcss::fnv(&text) & 0xffff_ffff);
        let mut n = 2;
        while !taken.insert(id.clone()) {
            id = format!("{}-{:08x}-{n}", set.name, crate::mapcss::fnv(&text) & 0xffff_ffff);
            n += 1;
        }
        out.insert(r.id.clone(), id);
    }
    out
}

pub fn pack_of(id: &str, name: Text, files: &[(String, String)], version: &str) -> (Pack, Vec<String>) {
    let mut rules = Vec::new();
    let mut mapcss = Vec::new();
    let mut report = Vec::new();
    for (file, text) in files {
        let set = RuleSet::parse(file, text);
        let c = set.to_plain_rules();
        let mut why: BTreeMap<String, usize> = BTreeMap::new();
        for (_, w) in &c.left_out {
            *why.entry(w.clone()).or_default() += 1;
        }
        if !why.is_empty() {
            let list: Vec<String> = why.iter().map(|(w, n)| format!("{n} {w}")).collect();
            report.push(format!("{file}: {} of {} rules run as MapCSS ({})", c.left_out.len(), c.left_out.len() + c.rules.len(), list.join("; ")));
        }
        if set.skipped > 0 {
            report.push(format!("{file}: {} rules Mapache's MapCSS reader doesn't understand don't run", set.skipped));
        }
        rules.extend(c.rules);
        if !c.left_out.is_empty() {
            mapcss.push(MapcssFile { file: format!("mapcss/{file}.mapcss"), rules: c.left_out.into_iter().map(|(id, _)| id).collect(), text: text.clone(), ..Default::default() });
        }
    }
    let pack = Pack { format: mapache_packs::pack::FORMAT.to_string(), id: id.to_string(), name, version: version.to_string(), rules, mapcss, ..Default::default() };
    (pack, report)
}

fn text(en: &str, es: &str) -> Text {
    Text(BTreeMap::from([("en".to_string(), en.to_string()), ("es".to_string(), es.to_string())]))
}

pub fn josm_pack(files: &[(String, String)], version: &str) -> (Pack, Vec<String>) {
    let (mut pack, report) = pack_of("josm", text("JOSM's rules", "Reglas de JOSM"), files, version);
    pack.description = text("The tag checks of JOSM's validator, made into a pack on this computer from JOSM's rule files", "Las comprobaciones de etiquetas del validador de JOSM, convertidas en pack en este equipo a partir de sus archivos de reglas");
    pack.licence = "GPL-2.0-or-later".to_string();
    pack.attribution = "JOSM contributors".to_string();
    pack.homepage = "https://josm.openstreetmap.de/wiki/Help/Validator/MapCSSTagChecker".to_string();
    (pack, report)
}

pub fn import(text: &str, at: &str, _format: Option<&str>, id: &str, _mapping: Option<&str>) -> Result<mapache_packs::manage::Converted, String> {
    let set = RuleSet::parse(id, text);
    if set.is_empty() {
        return Err(format!("{at}: no rules Mapache's MapCSS reader understands ({} it doesn't)", set.skipped));
    }
    let stem = at.rsplit(['/', '\\']).next().unwrap_or(at).trim_end_matches(".mapcss").trim_end_matches(".validator");
    let name = Text(BTreeMap::from([("en".to_string(), stem.to_string())]));
    let (mut pack, report) = pack_of(id, name, &[(id.to_string(), text.to_string())], "1");
    pack.source = at.to_string();
    Ok((pack, report, "mapcss"))
}

pub fn my_mapcss(text: &str) -> Option<MapcssFile> {
    if text.trim().is_empty() {
        return None;
    }
    let set = RuleSet::parse("mine", text);
    Some(MapcssFile { file: "mapcss/mine.mapcss".to_string(), rules: set.rules().into_iter().map(|r| r.id).collect(), text: text.to_string(), ..Default::default() })
}

fn groups_of_rule(r: &crate::mapcss::Rule, classes: &Classes) -> Result<(Vec<Vec<Term>>, Vec<usize>), String> {
    let mut groups = Vec::new();
    let mut places: Vec<Vec<usize>> = Vec::new();
    for sel in &r.selectors {
        let (g, at) = groups_of(sel, classes)?;
        places.push(at);
        groups.extend(g);
    }
    if groups.len() > MOST_GROUPS {
        return Err("too many alternatives".into());
    }
    let named = named_conditions(r);
    let first = places.first().cloned().unwrap_or_default();
    if places.iter().any(|p| named.iter().any(|&i| p.get(i) != first.get(i) || p.get(i).is_none())) {
        return Err("names conditions at different places in its selectors".into());
    }
    Ok((groups, first))
}

fn named_conditions(r: &crate::mapcss::Rule) -> Vec<usize> {
    let mut texts: Vec<&str> = r.message.1.iter().filter_map(|a| if let Expr::Str(s) = a { Some(s.as_str()) } else { None }).collect();
    texts.push(&r.message.0);
    for f in &r.fixes {
        match f {
            FixOp::Add(t) | FixOp::Remove(t) => texts.push(t),
            FixOp::ChangeKey(a, b) => texts.extend([a.as_str(), b.as_str()]),
            FixOp::AddExpr(_) => {}
        }
    }
    let mut out: Vec<usize> = texts.iter().flat_map(|t| t.split('{').skip(1).filter_map(|x| x.split_once('.').and_then(|(n, _)| n.parse().ok()))).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn plain_rule(r: &crate::mapcss::Rule, (groups, places): (Vec<Vec<Term>>, Vec<usize>)) -> Result<Rule, String> {
    let when = groups.iter().map(|g| g.iter().map(Term::to_string).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" | ");
    let back = Query::parse(&when).map_err(|_| "a query that doesn't read")?;
    if back.groups() != groups.as_slice() {
        return Err("a query that doesn't read back the same".into());
    }
    let (fmt, args) = &r.message;
    let mut say = fmt.clone();
    for (i, a) in args.iter().enumerate() {
        let Expr::Str(s) = a else { return Err("message worked out from the tags".into()) };
        say = say.replace(&format!("{{{i}}}"), s);
    }
    let say = renumbered(&say, &places)?;
    let severity = match r.severity {
        crate::Severity::Error => Severity::Error,
        crate::Severity::Warning => Severity::Warning,
        crate::Severity::Info => Severity::Info,
    };
    let fix = fix_of(r, &groups, &places)?;
    let suggestion = r.suggestion.as_deref().filter(|s| !s.contains('{')).map(|s| format!("use {s}"));
    let reason = [r.group.clone(), suggestion].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let en = |t: String| Text(BTreeMap::from([("en".to_string(), t)]));
    Ok(Rule { id: Some(r.id.clone()), when: Some(when), say: Some(en(say)), reason: (!reason.is_empty()).then(|| en(reason)), severity: Some(severity), fix, ..Default::default() })
}

fn renumbered(t: &str, places: &[usize]) -> Result<String, String> {
    let mut out = t.to_string();
    for (i, &at) in places.iter().enumerate().filter(|(i, at)| i != *at) {
        out = out.replace(&format!("{{{i}."), &format!("{{\u{1}{at}."));
    }
    Ok(out.replace("{\u{1}", "{"))
}

fn groups_of(sel: &Selector, classes: &Classes) -> Result<(Vec<Vec<Term>>, Vec<usize>), String> {
    let mut terms = Vec::new();
    let mut places = Vec::new();
    let mut alts: Vec<Vec<Term>> = vec![vec![]];
    for c in &sel.conds {
        places.push(terms.len());
        match c {
            Cond::Class(name, negated) => {
                let set = match classes.get(name) {
                    Some(Ok(g)) => g.clone(),
                    Some(Err(e)) => return Err(e.clone()),
                    None => Vec::new(),
                };
                let set = if *negated { not(&set)? } else { set };
                alts = cross(&alts, &set)?;
            }
            c => terms.push(term_of(c)?),
        }
    }
    if let Some((link, other, on_link)) = &sel.link {
        terms.push(within(*link, other, on_link)?);
    }
    let kinds: Vec<Vec<Term>> = match sel.kind {
        Kind::Any => vec![vec![]],
        Kind::Node => vec![vec![Term::Type(OsmType::Node)]],
        Kind::Way => vec![vec![Term::Type(OsmType::Way)]],
        Kind::Relation => vec![vec![Term::Type(OsmType::Relation)]],
        Kind::Area => vec![vec![Term::Type(OsmType::Way), Term::Closed], vec![Term::Type(OsmType::Relation), Term::Eq("type".into(), vec!["multipolygon".into(), "boundary".into()])]],
    };
    let alts = cross(&alts, &kinds)?;
    Ok((alts.into_iter().map(|a| terms.iter().cloned().chain(a).collect()).collect(), places))
}

fn cross(a: &[Vec<Term>], b: &[Vec<Term>]) -> Result<Vec<Vec<Term>>, String> {
    if a.len() * b.len() > MOST_GROUPS {
        return Err("too many alternatives".into());
    }
    let mut out: Vec<Vec<Term>> = Vec::new();
    for x in a {
        for y in b {
            let mut g: Vec<Term> = Vec::new();
            for t in x.iter().chain(y) {
                if !g.contains(t) {
                    g.push(t.clone());
                }
            }
            if !contradicts(&g) && !out.contains(&g) {
                out.push(g);
            }
        }
    }
    Ok(out)
}

fn contradicts(g: &[Term]) -> bool {
    let types = g.iter().filter(|t| matches!(t, Term::Type(_))).count();
    types > 1 || g.iter().any(|t| matches!(t, Term::Has(k) if g.contains(&Term::Lacks(k.clone()))))
}

fn not(set: &[Vec<Term>]) -> Result<Vec<Vec<Term>>, String> {
    let mut out: Vec<Vec<Term>> = vec![vec![]];
    for g in set {
        let negs: Vec<Vec<Term>> = g.iter().map(negated).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect();
        out = cross(&out, &negs)?;
    }
    Ok(out)
}

fn negated(t: &Term) -> Result<Vec<Vec<Term>>, String> {
    let one = |t: Term| Ok(vec![vec![t]]);
    match t.clone() {
        Term::Has(k) => one(Term::Lacks(k)),
        Term::Lacks(k) => one(Term::Has(k)),
        Term::Eq(k, v) => one(Term::Ne(k, v)),
        Term::Ne(k, v) => one(Term::Eq(k, v)),
        Term::Regex(k, p) => one(Term::NotRegex(k, p)),
        Term::NotRegex(k, p) => one(Term::Regex(k, p)),
        Term::Type(ty) => Ok([OsmType::Node, OsmType::Way, OsmType::Relation].into_iter().filter(|o| *o != ty).map(|o| vec![Term::Type(o)]).collect()),
        Term::In { within, negated } => one(Term::In { within, negated: !negated }),
        _ => Err("a class that can't be negated".into()),
    }
}

fn within(link: Link, other: &Selector, on_link: &[Cond]) -> Result<Term, String> {
    use mapache_core::query::Within;
    if link != Link::Child || !on_link.is_empty() || other.link.is_some() {
        return Err("about another object".into());
    }
    let within = match (other.kind, other.conds.as_slice()) {
        (Kind::Way, []) => Within::Way,
        (Kind::Relation, []) => Within::Relation,
        (Kind::Relation, [c]) => Within::RelationWhere(Box::new(term_of(c)?)),
        _ => return Err("about another object".into()),
    };
    Ok(Term::In { within, negated: false })
}

fn pattern(re: &str) -> Result<Pattern, String> {
    Ok(Pattern { written: format!("/{re}/"), re: regex::Regex::new(re).map_err(|e| e.to_string())? })
}

fn term_of(c: &Cond) -> Result<Term, String> {
    let s = |x: &str| x.to_string();
    let key = |x: &str| Key::Exact(x.to_string());
    Ok(match c {
        Cond::Has(k) => Term::Has(key(k)),
        Cond::Lacks(k) => Term::Lacks(key(k)),
        Cond::Eq(k, v) => Term::Eq(key(k), vec![s(v)]),
        Cond::Ne(k, v) => Term::Ne(key(k), vec![s(v)]),
        Cond::Prefix(k, v) => Term::Regex(key(k), pattern(&format!("^{}", regex::escape(v)))?),
        Cond::Suffix(k, v) => Term::Regex(key(k), pattern(&format!("{}$", regex::escape(v)))?),
        Cond::Contains(k, v) => Term::Regex(key(k), pattern(&regex::escape(v))?),
        Cond::Regex(k, re, false) => Term::Regex(key(k), pattern(re.as_str())?),
        Cond::Regex(k, re, true) => Term::NotRegex(key(k), pattern(re.as_str())?),
        Cond::ListHas(k, v) => Term::Regex(key(k), pattern(&format!(r"(^|;)\s*{}\s*(;|$)", regex::escape(v)))?),
        Cond::Num(k, op, n) => Term::Compare {
            key: key(k),
            abs: false,
            op: match op {
                NumOp::Gt => Op::Gt,
                NumOp::Ge => Op::Ge,
                NumOp::Lt => Op::Lt,
                NumOp::Le => Op::Le,
            },
            value: *n,
            unit: None,
        },
        Cond::Truthy(k) => Term::Eq(key(k), vec![s("yes"), s("true"), s("1")]),
        Cond::Falsy(k) => Term::Eq(key(k), vec![s("no"), s("false"), s("0")]),
        Cond::Closed => Term::Closed,
        Cond::Untagged => Term::Untagged,
        Cond::New => Term::New,
        Cond::Modified => Term::Modified,
        Cond::Not(inner) => match term_of(inner)? {
            Term::Has(k) => Term::Lacks(k),
            Term::Lacks(k) => Term::Has(k),
            Term::Eq(k, v) => Term::Ne(k, v),
            Term::Ne(k, v) => Term::Eq(k, v),
            Term::Regex(k, p) => Term::NotRegex(k, p),
            Term::NotRegex(k, p) => Term::Regex(k, p),
            _ => return Err("a negated condition".into()),
        },
        Cond::EqTag(..) | Cond::NeTag(..) => return Err("two tags compared".into()),
        Cond::KeyRegex(..) | Cond::KeyValueRegex(..) => return Err("a key by regular expression".into()),
        Cond::Expr(_) => return Err("an expression".into()),
        Cond::Class(..) => return Err("a class".into()),
        Cond::Connection | Cond::Unconnected => return Err("how it connects to other ways".into()),
        Cond::RightHandTraffic(_) => return Err("the driving side".into()),
        Cond::Clockwise(_) => return Err("the way's direction".into()),
        Cond::Tagged => return Err("having tags".into()),
        Cond::Const(_) | Cond::Setting(..) => return Err("a pseudo-class the map doesn't track".into()),
    })
}

fn fix_of(r: &crate::mapcss::Rule, groups: &[Vec<Term>], places: &[usize]) -> Result<Option<RuleFix>, String> {
    if r.fixes.is_empty() {
        return Ok(None);
    }
    let mut tags: BTreeMap<String, Option<String>> = BTreeMap::new();
    let r#in = |t: &str| renumbered(t, places);
    for f in &r.fixes {
        match f {
            FixOp::Add(t) => {
                let (k, v) = t.split_once('=').ok_or("a fix without =")?;
                tags.insert(r#in(k.trim())?, Some(r#in(v.trim())?));
            }
            FixOp::Remove(k) => {
                tags.insert(r#in(k)?, None);
            }
            FixOp::ChangeKey(a, b) => {
                let a = r#in(a)?;
                let term = |g: &[Term]| if a.starts_with('{') { a.strip_prefix('{').and_then(|x| x.split_once('.')).and_then(|(n, _)| n.parse().ok()) } else { g.iter().position(|t| t.key() == Some(a.as_str())) };
                let at: Vec<Option<usize>> = groups.iter().map(|g| term(g)).collect();
                let Some(Some(i)) = at.first().copied().filter(|_| at.windows(2).all(|w| w[0] == w[1])) else { return Err("a key changed that no condition names".into()) };
                tags.insert(a.clone(), None);
                tags.insert(r#in(b)?, Some(format!("{{{i}.value}}")));
            }
            FixOp::AddExpr(_) => return Err("a fix worked out by an expression".into()),
        }
    }
    Ok(Some(RuleFix { tags: Some(tags), ..Default::default() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = r#"
*[playground=old_swing] { throwWarning: tr("{0} is outdated", "{0.tag}"); group: tr("outdated tags"); fixAdd: "playground=swing"; assertMatch: "node playground=old_swing"; }
way[highway][!name][noname!=yes] { throwOther: tr("{0} without {1}", "{0.key}", "{1.key}"); assertMatch: "way highway=residential"; assertNoMatch: "way highway=residential noname=yes"; }
*[shop=bakery], *[amenity=cafe] { set .food; }
*.food[!opening_hours] { throwWarning: tr("{0} without opening hours", "{1.key}"); }
*!.food[cuisine] { throwWarning: "cuisine on something not food"; }
*[hours] { throwWarning: "hours is opening_hours"; fixChangeKey: "hours => opening_hours"; }
*[lanes][count(split("|", tag("turn:lanes"))) != tag(lanes)] { throwWarning: "lanes and turn:lanes differ"; }
*[addr:street][addr:street=*name] { throwWarning: "the street of its own name"; }
"#;

    #[test]
    fn a_rule_file_as_a_pack_finds_the_same() {
        let (pack, report) = josm_pack(&[("t".to_string(), RULES.to_string())], "2026-12-06");
        assert_eq!(pack.rules.len(), 5, "{:#?}", pack.rules);
        assert_eq!(pack.mapcss[0].rules.len(), 2);
        assert!(report[0].starts_with("t: 2 of 7 rules run as MapCSS"), "{report:?}");
        let food = pack.rules.iter().find(|r| r.say.as_ref().unwrap().get("en").unwrap().contains("opening hours")).unwrap();
        assert_eq!(food.when.as_deref(), Some("-opening_hours shop=bakery | -opening_hours amenity=cafe"));
        assert_eq!(food.say.as_ref().unwrap().get("en"), Some("{0.key} without opening hours"));
        let hours = pack.rules.iter().find(|r| r.when.as_deref() == Some("hours")).unwrap();
        assert_eq!(serde_json::to_value(&hours.fix.as_ref().unwrap().tags).unwrap(), serde_json::json!({"hours": null, "opening_hours": "{0.value}"}));
        let not_food = pack.rules.iter().find(|r| r.say.as_ref().unwrap().get("en").unwrap().starts_with("cuisine")).unwrap();
        assert_eq!(not_food.when.as_deref(), Some("cuisine shop!=bakery amenity!=cafe"));
        let old = pack.rules.iter().find(|r| r.when.as_deref() == Some("playground=old_swing")).unwrap();
        assert_eq!(old.reason.as_ref().and_then(|t| t.get("en")), Some("outdated tags"));
        let (again, _) = josm_pack(&[("t".to_string(), RULES.replace("assertMatch: \"node playground=old_swing\"; ", ""))], "2026-12-07");
        assert_eq!(again.rules.iter().map(|r| &r.id).collect::<Vec<_>>(), pack.rules.iter().map(|r| &r.id).collect::<Vec<_>>());

        let dir = std::env::temp_dir().join(format!("mapache-josm-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        mapache_packs::folder::write(&dir, &pack).unwrap();
        let back = mapache_packs::folder::read(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back.mapcss, pack.mapcss);

        crate::packs::register();
        let c = mapache_packs::compile::Compiled::new(back);
        let rs = RuleSet::parse("t", RULES);
        for example in ["node playground=old_swing", "way highway=residential", "node shop=bakery", "node amenity=cafe cuisine=coffee", "node cuisine=pizza", "node hours=24/7", "way lanes=2 turn:lanes=left", "way addr:street=Main name=Main"] {
            let (ds, p) = crate::mapcss::example_object(example).unwrap();
            let mut want: Vec<String> = rs.check(&ds, p).into_iter().map(|h| format!("t: {}", h.message)).collect();
            let mut got: Vec<String> = mapache_packs::checks::evaluate(&c, &ds, p, "en").1.into_iter().map(|f| f.message).collect();
            want.sort();
            got.sort();
            assert_eq!(got, want.iter().map(|m| m.replacen("t: ", "JOSM's rules: ", 1)).collect::<Vec<_>>(), "{example}");
        }
    }

    #[test]
    #[ignore]
    fn josm_rules_as_a_pack() {
        let Ok(root) = std::env::var("MAPACHE_JOSM_DIR") else { return };
        let dir = std::path::Path::new(&root).join("resources/data/validator");
        let mut files: Vec<(String, String)> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "mapcss"))
            .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
            .collect();
        files.sort();
        let (pack, report) = josm_pack(&files, "test");
        for line in &report {
            println!("{line}");
        }
        let as_mapcss: usize = pack.mapcss.iter().map(|m| m.rules.len()).sum();
        println!("{} plain rules, {as_mapcss} run as MapCSS", pack.rules.len());
        crate::packs::register();
        let c = mapache_packs::compile::Compiled::new(pack.clone());
        assert_eq!(c.rules.len(), pack.rules.len(), "every plain rule compiles");
        let sets: Vec<RuleSet> = files.iter().map(|(n, t)| RuleSet::parse(n, t)).collect();
        let mut examples: Vec<&str> = sets.iter().flat_map(|s| s.rules_inner().iter().flat_map(|r| r.asserts.iter().map(|(_, e)| e.as_str()))).collect();
        examples.sort_unstable();
        examples.dedup();
        let empty_tag = regex::Regex::new(r"=( |$)").unwrap();
        let (mut same, mut differ) = (0, 0);
        for example in examples {
            let Some((ds, p)) = crate::mapcss::example_object(example) else { continue };
            let mut want: Vec<String> = sets.iter().flat_map(|s| s.check(&ds, p)).map(|h| format!("JOSM's rules: {}", empty_tag.replace_all(&h.message, "$1"))).collect();
            let mut got: Vec<String> = mapache_packs::checks::evaluate(&c, &ds, p, "en").1.into_iter().map(|f| empty_tag.replace_all(&f.message, "$1").into_owned()).collect();
            want.sort();
            got.sort();
            if got == want {
                same += 1;
            } else {
                differ += 1;
                if differ <= 20 {
                    println!("differs on {example}:\n  MapCSS {want:?}\n  pack   {got:?}");
                }
            }
        }
        println!("on JOSM's examples: {same} the same, {differ} not");
        assert_eq!(differ, 0);
    }
}
