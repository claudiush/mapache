use mapache_core::{Command, DataSet, Member, NodeIdx, Prim, RelIdx, WayIdx};
use mapache_editor::module::TurnState;
use mapache_tools::topology::split::Splitter;
use mapache_tools::{Category, Output, Tool, ToolInfo};
use rustc_hash::FxHashSet;
use serde_json::Value;

use crate::junction::{self, Analysis, Rule};

pub struct SetTurn;

fn arm_index(ds: &DataSet, a: &Analysis, id: &str) -> Result<usize, String> {
    a.arms.iter().position(|x| x.id(ds) == id).ok_or_else(|| format!("no road {id} at this junction"))
}

fn node_param(ds: &DataSet, sel: &[Prim], params: &Value) -> Result<NodeIdx, String> {
    mapache_tools::node_param(ds, sel, params, "node", "Select a junction node")
}

impl Tool for SetTurn {
    fn info(&self) -> ToolInfo {
        ToolInfo {
            id: "turn_set",
            icon: "corner-up-right",
            name: "Set a turn",
            description: "Allow a turn at a junction, forbid it or make it the only one (params: node, from and to as \"w12/n34\" — the road and its next node —, state: no, only or allowed)",
            category: Category::Panel,
            shortcut: None,
            params: vec![],
        }
    }

    fn check(&self, _: &DataSet, _: &[Prim]) -> Result<(), String> {
        Ok(())
    }

    fn run(&self, ds: &mut DataSet, sel: &[Prim], params: &Value) -> Result<Output, String> {
        let n = node_param(ds, sel, params)?;
        let a = junction::analyze(ds, n);
        let get = |k: &str| mapache_tools::str_param(params, k);
        let fi = arm_index(ds, &a, get("from")?)?;
        let ti = arm_index(ds, &a, get("to")?)?;
        let state = get("state")?;
        if !a.arms[fi].enter {
            return Err("No traffic comes in along that road (one-way)".into());
        }
        let turn = a.turns.iter().find(|t| t.from == fi && t.to == ti).ok_or("no such turn")?.clone();
        let mut cmd = Command::new("Set a turn");
        let mut sp = Splitter::new();
        let from_here: Vec<(RelIdx, Rule, Vec<WayIdx>)> = a
            .restrictions
            .iter()
            .filter(|x| x.from.contains(&a.arms[fi].way) && x.value.is_some() && x.detail.is_none() && x.rule != Rule::Other)
            .map(|x| (x.rel, x.rule, x.to.clone()))
            .collect();
        let to_way = a.arms[ti].way;
        let mut delete: Vec<RelIdx> = Vec::new();
        let mut add: Vec<(usize, bool)> = Vec::new();
        match state {
            "only" => {
                delete.extend(from_here.iter().map(|x| x.0));
                add.push((ti, false));
                cmd.name = "Make it the only turn".into();
            }
            "no" => {
                if turn.state == TurnState::NotOnly {
                    return Err("Already forbidden: another turn is the only one allowed".into());
                }
                delete.extend(from_here.iter().filter(|x| x.1 == Rule::Only && x.2.contains(&to_way)).map(|x| x.0));
                if turn.state != TurnState::No {
                    add.push((ti, true));
                }
                cmd.name = "Forbid a turn".into();
            }
            "allowed" => {
                delete.extend(from_here.iter().filter(|x| x.2.contains(&to_way)).map(|x| x.0));
                let others: Vec<&(RelIdx, Rule, Vec<WayIdx>)> = from_here.iter().filter(|x| x.1 == Rule::Only && !x.2.contains(&to_way)).collect();
                if !others.is_empty() {
                    delete.extend(others.iter().map(|x| x.0));
                    let kept: Vec<WayIdx> = others.iter().flat_map(|x| x.2.clone()).collect();
                    for t in a.turns.iter().filter(|t| t.from == fi && t.to != ti && a.arms[t.to].exit && !kept.contains(&a.arms[t.to].way)) {
                        let forbidden_already = from_here.iter().any(|x| x.1 == Rule::No && x.2.contains(&a.arms[t.to].way));
                        if !forbidden_already {
                            add.push((t.to, true));
                        }
                    }
                }
                cmd.name = "Allow a turn".into();
            }
            _ => return Err(format!("state must be no, only or allowed, not {state}")),
        }
        delete.sort_unstable();
        delete.dedup();
        if delete.is_empty() && add.is_empty() {
            return Ok(Output { command: cmd, select: None });
        }
        let at: FxHashSet<NodeIdx> = [n].into_iter().collect();
        let mut piece = |ds: &mut DataSet, cmd: &mut Command, arm: usize| -> WayIdx {
            let x = &a.arms[arm];
            let pieces = sp.split(ds, cmd, x.way, &at);
            pieces.iter().find(|p| p.1.windows(2).any(|s| (s[0] == n && s[1] == x.next) || (s[1] == n && s[0] == x.next))).map_or(x.way, |p| p.0)
        };
        let mut new_rels = Vec::new();
        for &(to, no) in &add {
            let from_w = piece(ds, &mut cmd, fi);
            let to_w = piece(ds, &mut cmd, to);
            let k = junction::kind(&a.arms, fi, to);
            new_rels.push((from_w, to_w, junction::value(no, k)));
        }
        sp.finish(ds, &mut cmd);
        for r in delete {
            cmd.push(ds.delete_edit(Prim::Relation(r)));
        }
        let (from_role, via_role, to_role) = (ds.intern("from"), ds.intern("via"), ds.intern("to"));
        for (from_w, to_w, v) in new_rels {
            let tags = ds.make_tags([("type", "restriction"), ("restriction", v.as_str())]);
            let members = vec![
                Member { prim: Prim::Way(from_w), role: from_role },
                Member { prim: Prim::Node(n), role: via_role },
                Member { prim: Prim::Way(to_w), role: to_role },
            ];
            cmd.add_relation_tagged(ds, tags, members);
        }
        Ok(Output { command: cmd, select: Some(vec![Prim::Node(n)]) })
    }
}
