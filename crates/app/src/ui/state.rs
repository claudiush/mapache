use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

#[derive(Default)]
struct Folds {
    open: BTreeMap<String, bool>,
    changed: bool,
}

fn folds() -> MutexGuard<'static, Folds> {
    static F: OnceLock<Mutex<Folds>> = OnceLock::new();
    F.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

pub fn load_folds(open: BTreeMap<String, bool>) {
    *folds() = Folds { open, changed: false };
}

pub fn take_folds() -> Option<BTreeMap<String, bool>> {
    let mut f = folds();
    std::mem::take(&mut f.changed).then(|| f.open.clone())
}

pub fn is_open(id: &str, default: bool) -> bool {
    folds().open.get(id).copied().unwrap_or(default)
}

pub fn set_open(id: &str, open: bool) {
    let mut f = folds();
    if f.open.get(id) != Some(&open) {
        f.open.insert(id.to_string(), open);
        f.changed = true;
    }
}

#[derive(Default)]
struct Prefs {
    values: BTreeMap<String, serde_json::Value>,
    changed: bool,
}

fn prefs() -> MutexGuard<'static, Prefs> {
    static P: OnceLock<Mutex<Prefs>> = OnceLock::new();
    P.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

pub fn load_prefs(values: BTreeMap<String, serde_json::Value>) {
    *prefs() = Prefs { values, changed: false };
}

pub fn take_prefs() -> Option<BTreeMap<String, serde_json::Value>> {
    let mut p = prefs();
    std::mem::take(&mut p.changed).then(|| p.values.clone())
}

pub fn pref<T: serde::de::DeserializeOwned>(id: &str) -> Option<T> {
    prefs().values.get(id).and_then(|v| serde_json::from_value(v.clone()).ok())
}

pub fn set_pref<T: serde::Serialize>(id: &str, value: &T) {
    let Ok(v) = serde_json::to_value(value) else { return };
    let mut p = prefs();
    if p.values.get(id) != Some(&v) {
        p.values.insert(id.to_string(), v);
        p.changed = true;
    }
}
