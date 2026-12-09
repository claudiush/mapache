use serde_json::Value;

use crate::{ActionCall, Editor};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grants {
    pub files: bool,
    pub network: bool,
}

impl Grants {
    pub const NONE: Grants = Grants { files: false, network: false };

    pub fn parse(list: &str) -> Result<Grants, String> {
        let mut g = Grants::NONE;
        for part in list.split(',').map(str::trim).filter(|s| !s.is_empty() && *s != "none") {
            match part {
                "files" => g.files = true,
                "network" => g.network = true,
                "upload" => return Err("upload can't be granted. Only the user uploads, from the app or `mapache-cli do osm.upload`".into()),
                other => return Err(format!("unknown access \"{other}\" (files, network)")),
            }
        }
        Ok(g)
    }

    pub fn with(mut self, access: &str) -> Grants {
        match access {
            "files" => self.files = true,
            "network" => self.network = true,
            _ => {}
        }
        self
    }

    pub fn allows(&self, access: &str) -> bool {
        match access {
            "files" => self.files,
            "network" => self.network,
            _ => false,
        }
    }
}

fn calls_within(action: &str, params: &Value) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut stack = vec![(action.to_string(), params.clone())];
    while let Some((id, p)) = stack.pop() {
        if id == "edit.batch" {
            for c in p.get("calls").and_then(Value::as_array).into_iter().flatten() {
                if let Some(a) = c.get("action").and_then(Value::as_str) {
                    stack.push((a.to_string(), c.get("params").cloned().unwrap_or(Value::Null)));
                }
            }
        }
        out.push((id, p));
    }
    out
}

impl Editor {
    pub fn access_of(&self, action: &str, params: &Value) -> Vec<String> {
        let specs = self.actions();
        let mut out: Vec<String> = Vec::new();
        for (id, p) in calls_within(action, params) {
            if let Some(s) = specs.iter().find(|s| s.id == id) {
                let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null() && *v != Value::Bool(false));
                let extra = s.access_if.iter().filter(|(k, _)| given(k)).map(|(_, a)| a);
                for a in s.access.iter().chain(extra) {
                    if !out.contains(a) {
                        out.push(a.clone());
                    }
                }
            }
        }
        out
    }

    pub fn run_with(&mut self, call: &ActionCall, grants: &Grants) -> Result<Value, String> {
        if let Some(why) = self.refusal(call, grants) {
            return Err(why);
        }
        self.run(call)
    }

    pub fn missing_access(&self, call: &ActionCall, grants: &Grants) -> Vec<String> {
        self.access_of(&call.action, &call.params).into_iter().filter(|a| a != "upload" && !grants.allows(a)).collect()
    }

    pub fn refusal(&self, call: &ActionCall, grants: &Grants) -> Option<String> {
        let access = self.access_of(&call.action, &call.params);
        if access.iter().any(|a| a == "upload") {
            return Some(format!("{} uploads to OSM: only the user uploads (review the changes and upload in the app)", call.action));
        }
        let missing: Vec<&str> = access.iter().map(String::as_str).filter(|a| !grants.allows(a)).collect();
        (!missing.is_empty()).then(|| format!("{} needs {}: not granted to this session", call.action, missing.join(" and ")))
    }

    pub fn run_as(&mut self, call: &ActionCall, grants: &Grants, agent: &str) -> Result<Value, String> {
        for (id, _) in calls_within(&call.action, &call.params) {
            match id.as_str() {
                "edit.history_go" => return Err("edit.history_go moves the user's history. An agent takes back its own steps with edit.undo".into()),
                "session.reset" | "layer.merge" => return Err(format!("{id} is the user's: it can lose work that can't be undone")),
                _ => {}
            }
        }
        if matches!(call.action.as_str(), "edit.undo" | "edit.redo") {
            let undo = call.action == "edit.undo";
            let (u, r) = self.layer().map(|l| l.history.last_by()).unwrap_or((None, None));
            if (if undo { u } else { r }) != Some(agent) {
                return Err(format!("the {0} step isn't yours, and an agent only undoes and redoes its own", if undo { "last" } else { "next" }));
            }
        }
        self.acting = Some(agent.to_string());
        let r = self.run_with(call, grants);
        self.acting = None;
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ed() -> Editor {
        let mut e = Editor::new();
        e.run_id("file.new", json!({})).unwrap();
        e
    }

    fn call(id: &str, params: Value) -> ActionCall {
        ActionCall::new(id, params)
    }

    #[test]
    fn grants_are_read_from_a_list() {
        assert_eq!(Grants::parse("").unwrap(), Grants::NONE);
        assert_eq!(Grants::parse("none").unwrap(), Grants::NONE);
        assert_eq!(Grants::parse("files, network").unwrap(), Grants { files: true, network: true });
        assert!(Grants::parse("upload").unwrap_err().contains("Only the user"));
        assert!(Grants::parse("disk").is_err());
    }

    #[test]
    fn what_isnt_granted_is_refused_before_it_runs() {
        let mut e = ed();
        let dir = std::env::temp_dir().join(format!("mapache-grants-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.osm");
        let save = call("file.save", json!({ "path": path }));
        let err = e.run_with(&save, &Grants::NONE).unwrap_err();
        assert!(err.contains("needs files"), "{err}");
        assert!(!path.exists(), "not written");
        assert!(e.run_with(&call("osm.download", json!({ "bbox": [0.0, 0.0, 0.001, 0.001] })), &Grants { files: true, network: false }).unwrap_err().contains("needs network"));
        e.run_with(&save, &Grants { files: true, network: false }).unwrap();
        assert!(path.exists());
        e.run_with(&call("draw.node", json!({ "lat": 0.0, "lon": 0.0, "tags": { "amenity": "bench" } })), &Grants::NONE).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uploading_is_never_granted() {
        let mut e = ed();
        let all = Grants { files: true, network: true };
        for id in ["osm.upload", "changeset.close", "changeset.comment"] {
            assert!(e.run_with(&call(id, json!({ "comment": "x" })), &all).unwrap_err().contains("only the user uploads"), "{id}");
        }
    }

    #[test]
    fn a_batch_needs_what_its_calls_need() {
        let mut e = ed();
        let batch = call("edit.batch", json!({ "calls": [
            { "action": "draw.node", "params": { "lat": 0.0, "lon": 0.0 } },
            { "action": "edit.batch", "params": { "calls": [{ "action": "file.save", "params": { "path": "/nonexistent/x.osm" } }] } },
        ] }));
        assert_eq!(e.access_of(&batch.action, &batch.params), ["files"]);
        assert!(e.run_with(&batch, &Grants::NONE).unwrap_err().contains("needs files"));
        assert!(e.layer().unwrap().ds.changes().is_empty(), "nothing of it ran");
    }

    #[test]
    fn an_agent_s_steps_are_its_own() {
        let mut e = ed();
        let g = Grants::NONE;
        e.run_id("draw.node", json!({ "lat": 0.0, "lon": 0.0 })).unwrap();
        assert!(e.run_as(&call("edit.undo", json!({})), &g, "bot").unwrap_err().contains("isn't yours"));
        e.run_as(&call("draw.node", json!({ "lat": 0.0, "lon": 0.001, "tags": { "amenity": "bench" } })), &g, "bot").unwrap();
        let by: Vec<_> = e.layer().unwrap().history.done_steps().map(|s| s.by.map(str::to_string)).collect();
        assert_eq!(by, [None, Some("bot".to_string())]);
        assert!(e.run_as(&call("edit.undo", json!({})), &g, "other").is_err(), "another agent's");
        e.run_as(&call("edit.undo", json!({})), &g, "bot").unwrap();
        e.run_as(&call("edit.redo", json!({})), &g, "bot").unwrap();
        assert!(e.run_as(&call("edit.history_go", json!({ "done": 0 })), &g, "bot").is_err());
        let nested = call("edit.batch", json!({ "calls": [{ "action": "edit.history_go", "params": { "done": 0 } }] }));
        assert!(e.run_as(&nested, &g, "bot").unwrap_err().contains("history"));
        assert_eq!(e.layer().unwrap().history.len_done(), 2, "the user's steps stand");
        assert!(e.run_as(&call("session.reset", json!({ "force": true })), &g, "bot").is_err());
        assert!(e.run_as(&call("layer.close", json!({})), &g, "bot").unwrap_err().contains("unsaved"));
        assert!(e.layer().is_some());
        e.run_id("file.new", json!({})).unwrap();
        assert_eq!(e.layers().len(), 2);
        let switch = call("edit.batch", json!({ "calls": [{ "action": "layer.activate", "params": { "index": 0 } }, { "action": "layer.close", "params": {} }] }));
        assert!(e.run_as(&switch, &g, "bot").unwrap_err().contains("unsaved"));
        assert_eq!(e.layers().len(), 2, "the dirty layer stays");
        let edit_close = call("edit.batch", json!({ "calls": [{ "action": "draw.node", "params": { "lat": 1.0, "lon": 1.0 } }, { "action": "layer.close", "params": {} }] }));
        assert!(e.run_as(&edit_close, &g, "bot").is_err());
        assert_eq!(e.layers().len(), 2);
        e.run_id("draw.node", json!({ "lat": 0.0, "lon": 0.002 })).unwrap();
        assert_eq!(e.layer().unwrap().history.last_by().0, None);
    }

    #[test]
    fn every_access_is_one_grants_know() {
        let mut e = Editor::new();
        for m in e.modules().map(|(m, _)| m.id).collect::<Vec<_>>() {
            e.run_id("module.set", json!({ "id": m, "enabled": true })).unwrap();
        }
        for a in e.actions() {
            for x in a.access.iter().chain(a.access_if.iter().map(|(_, x)| x)) {
                assert!(matches!(x.as_str(), "files" | "network" | "upload"), "{}: {x}", a.id);
            }
        }
    }
}
