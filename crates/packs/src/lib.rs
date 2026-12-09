pub mod catalog;
pub mod checks;
pub mod compile;
pub mod extend;
pub mod folder;
pub mod import_id;
pub mod import_josm;
pub mod import_tag2link;
pub mod manage;
pub mod pack;
pub mod presets;
pub mod spatial;
pub mod store;
pub mod template;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod value;

pub use compile::Compiled;
pub use pack::Pack;

use serde::Serialize;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Source {
    pub pack: String,
    pub rule: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Fix {
    pub label: String,
    pub action: String,
    pub params: Value,
}

impl Fix {
    pub fn new(label: impl Into<String>, action: &str, params: Value) -> Fix {
        Fix { label: label.into(), action: action.into(), params }
    }

    pub fn tags_key<'a>(&'a self, now: impl Fn(&str) -> Option<&'a str>) -> Option<&'a str> {
        let tags = Some(self).filter(|f| f.action == "edit.set_tags")?.params.get("tags")?.as_object()?;
        changed_key(tags.iter().map(|(k, v)| (k.as_str(), v.as_str())), now)
    }
}

pub fn changed_key<'a>(changes: impl Iterator<Item = (&'a str, Option<&'a str>)> + Clone, now: impl Fn(&str) -> Option<&'a str>) -> Option<&'a str> {
    let changed = changes.clone().find(|(k, want)| now(k).is_some_and(|v| *want != Some(v)));
    let added = || changes.clone().find(|(k, want)| now(k).is_none() && want.is_some());
    changed.or_else(added).or_else(|| changes.clone().next()).map(|(k, _)| k)
}

pub fn set_tags_fix(changes: impl Into<Value>, label: impl Into<String>) -> Option<Fix> {
    Some(Fix::new(label, "edit.set_tags", json!({ "tags": changes.into() })))
}

pub fn set_tags_fix_on(ids: &[String], changes: impl Into<Value>, label: impl Into<String>) -> Option<Fix> {
    Some(Fix::new(label, "edit.set_tags", json!({ "tags": changes.into(), "ids": ids })))
}
