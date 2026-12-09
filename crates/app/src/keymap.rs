use std::collections::{BTreeMap, HashMap};
use std::sync::RwLock;

use eframe::egui::{Key, KeyboardShortcut, Modifiers};
use mapache_editor::Editor;

use crate::palette::APP_COMMANDS;

#[derive(Clone, Debug)]
pub struct Binding {
    pub id: String,
    pub name: String,
    pub category: String,
    pub icon: String,
    pub default: Option<String>,
}

const ALIASES: &[(&str, &str)] = &[("Backspace", "tool.delete"), ("Equals", "view.zoom_in")];

const MENU_ACCELERATORS: &[(&str, &str)] = &[("view.zoom_data", "Cmd+0"), ("view.zoom_selection", "Cmd+E"), ("app.download_area", "Cmd+Shift+D")];

const MENU_COMMANDS: &[(&str, &str, &str, &str, Option<&str>)] = &[
    ("ui.palette", "Command palette", "View", "command", Some("Cmd+K")),
    ("ui.find", "Find with a tag query (the command palette, ? typed)", "Edit", "search", Some("Cmd+F")),
    ("app.review", "Review & upload changes", "File", "cloud-upload", Some("Cmd+Shift+U")),
    ("app.review_selection", "Upload selection", "File", "cloud-upload", None),
    ("app.changesets", "Your changesets", "File", "git-commit-horizontal", None),
    ("app.open_session", "Open session", "File", "folder-open", None),
    ("app.save_session", "Save session", "File", "archive", None),
    ("app.export_changes", "Export changes (.osc)", "File", "file-down", None),
    ("app.settings", "Settings", "App", "settings", Some("Cmd+,")),
    ("layer.close", "Close layer", "Layers", "x", Some("Cmd+W")),
];

const JOSM: &[(&str, Option<&str>)] = &[
    ("tool.create_multipolygon", Some("Cmd+B")),
    ("ui.toggle_left", None),
    ("tool.mirror", Some("Shift+M")),
    ("tool.duplicate", Some("Cmd+D")),
    ("tool.distribute", Some("Shift+B")),
    ("tool.create_circle", Some("Shift+O")),
    ("tool.parallel", Some("Shift+P")),
    ("tool.join_areas", Some("Shift+J")),
    ("tool.join_crossings", Some("Shift+I")),
    ("tool.extrude", Some("X")),
    ("tool.extend_way", None),
    ("tool.purge", Some("Cmd+Shift+P")),
    ("view.zoom_data", Some("1")),
    ("view.zoom_selection", Some("3")),
    ("app.download_area", Some("Cmd+Shift+Down")),
    ("app.review", Some("Cmd+Shift+Up")),
    ("app.review_selection", Some("Cmd+Alt+Shift+U")),
    ("osm.update_areas", Some("Cmd+U")),
    ("osm.update", Some("Cmd+Alt+U")),
    ("osm.download_referrers", Some("Cmd+Alt+D")),
    ("edit.redo", Some("Cmd+Y")),
    ("ui.toggle_wireframe", Some("Cmd+W")),
    ("layer.close", Some("Cmd+F4")),
    ("view.go_to", Some("Cmd+J")),
    ("data.validate", Some("Shift+V")),
    ("app.changesets", Some("Cmd+Alt+C")),
    ("app.download_object", Some("Cmd+Shift+O")),
    ("app.open_reference", None),
    ("app.cycle_imagery", Some("Backtick")),
];

pub fn parse(s: &str) -> Option<KeyboardShortcut> {
    let mut mods = Modifiers::NONE;
    let mut key = None;
    for part in s.split('+') {
        match part {
            "Cmd" | "Ctrl" => mods |= Modifiers::COMMAND,
            "Shift" => mods |= Modifiers::SHIFT,
            "Alt" => mods |= Modifiers::ALT,
            k => key = Key::from_name(k),
        }
    }
    key.map(|k| KeyboardShortcut::new(mods, k))
}

pub fn format(mods: Modifiers, key: Key) -> String {
    let mut s = String::new();
    if mods.command || mods.mac_cmd || mods.ctrl {
        s.push_str("Cmd+");
    }
    if mods.alt {
        s.push_str("Alt+");
    }
    if mods.shift {
        s.push_str("Shift+");
    }
    s.push_str(key.name());
    s
}

pub struct Keymap {
    pub bindings: Vec<Binding>,
    overrides: BTreeMap<String, String>,
}

static CURRENT: RwLock<Option<HashMap<String, String>>> = RwLock::new(None);

pub fn shown(id: &str, fallback: &str) -> String {
    crate::icons::shortcut(&display(id).unwrap_or_else(|| fallback.to_string()))
}

pub fn with_key(name: &str, id: &str) -> String {
    match display(id) {
        Some(k) => format!("{name}  {}", crate::icons::shortcut(&k)),
        None => name.to_string(),
    }
}

pub fn display(id: &str) -> Option<String> {
    CURRENT.read().ok()?.as_ref()?.get(id).cloned()
}

impl Keymap {
    pub fn new(editor: &Editor, overrides: BTreeMap<String, String>, preset: &str) -> Self {
        let mut bindings: Vec<Binding> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut add = |b: Binding| {
            if seen.insert(b.id.clone()) {
                bindings.push(b);
            }
        };
        for c in APP_COMMANDS {
            let category = if c.id.starts_with("view.") || c.id.starts_with("ui.") {
                "View"
            } else if matches!(c.id, "app.copy" | "app.paste" | "app.paste_in_place" | "app.copy_tags" | "app.paste_tags" | "app.replace_tags") {
                "Edit"
            } else {
                "File"
            };
            add(Binding { id: c.id.into(), name: c.name.into(), category: category.into(), icon: c.icon.into(), default: c.shortcut.map(Into::into) });
        }
        for (id, name, category, icon, default) in MENU_COMMANDS {
            add(Binding { id: (*id).into(), name: (*name).into(), category: (*category).into(), icon: (*icon).into(), default: default.map(Into::into) });
        }
        for a in editor.actions() {
            if a.params.iter().any(|p| p.required) || a.scripts_only || matches!(a.id.as_str(), "file.open" | "file.save" | "layer.close") {
                continue;
            }
            add(Binding { id: a.id.clone(), name: a.name.clone(), category: a.category.clone(), icon: a.icon.clone().unwrap_or_default(), default: a.shortcut.clone() });
        }
        if preset == "josm" {
            for (id, key) in JOSM {
                if let Some(b) = bindings.iter_mut().find(|b| b.id == *id) {
                    b.default = key.map(Into::into);
                }
            }
        }
        let k = Keymap { bindings, overrides };
        k.publish();
        k
    }

    fn publish(&self) {
        let map: HashMap<String, String> = self.bindings.iter().filter_map(|b| Some((b.id.clone(), self.get(&b.id)?))).collect();
        if let Ok(mut c) = CURRENT.write() {
            *c = Some(map);
        }
    }

    pub fn overrides(&self) -> &BTreeMap<String, String> {
        &self.overrides
    }

    fn default_of(&self, id: &str) -> Option<String> {
        self.bindings.iter().find(|b| b.id == id).and_then(|b| b.default.clone())
    }

    pub fn get(&self, id: &str) -> Option<String> {
        match self.overrides.get(id) {
            Some(s) if s.is_empty() => None,
            Some(s) => Some(s.clone()),
            None => self.default_of(id),
        }
    }

    pub fn is_default(&self, id: &str) -> bool {
        !self.overrides.contains_key(id)
    }

    pub fn owner(&self, shortcut: &str, except: &str) -> Option<&Binding> {
        let k = parse(shortcut)?;
        self.bindings.iter().find(|b| b.id != except && self.get(&b.id).and_then(|s| parse(&s)) == Some(k))
    }

    pub fn set(&mut self, id: &str, shortcut: Option<String>) -> Option<String> {
        let mut taken = None;
        if let Some(s) = &shortcut
            && let Some(other) = self.owner(s, id).map(|b| (b.id.clone(), b.name.clone()))
        {
            self.overrides.insert(other.0, String::new());
            taken = Some(other.1);
        }
        let value = shortcut.unwrap_or_default();
        if Some(&value) == self.default_of(id).as_ref() || (value.is_empty() && self.default_of(id).is_none()) {
            self.overrides.remove(id);
        } else {
            self.overrides.insert(id.into(), value);
        }
        self.publish();
        taken
    }

    pub fn reset(&mut self, id: &str) {
        self.overrides.remove(id);
        self.publish();
    }

    pub fn reset_all(&mut self) {
        self.overrides.clear();
        self.publish();
    }

    pub fn menu_accelerator(&self, id: &str) -> Option<String> {
        match self.get(id) {
            Some(s) if s.contains("Cmd") => Some(s),
            Some(_) if self.is_default(id) => MENU_ACCELERATORS.iter().find(|(i, _)| *i == id).map(|(_, s)| s.to_string()),
            Some(_) => None,
            None => None,
        }
    }

    pub fn key_bindings(&self, menu_ids: &[String]) -> Vec<(KeyboardShortcut, String)> {
        let mut out: Vec<(KeyboardShortcut, String)> = Vec::new();
        for b in &self.bindings {
            let Some(k) = self.get(&b.id).and_then(|s| parse(&s)) else { continue };
            if cfg!(target_os = "macos") && k.modifiers.command && menu_ids.contains(&b.id) {
                continue;
            }
            out.push((k, b.id.clone()));
        }
        if !cfg!(target_os = "macos") {
            for (id, s) in MENU_ACCELERATORS {
                if self.is_default(id)
                    && let Some(k) = parse(s)
                {
                    out.push((k, id.to_string()));
                }
            }
        }
        for (s, id) in ALIASES {
            if self.is_default(id)
                && let Some(k) = parse(s)
            {
                out.push((k, id.to_string()));
            }
        }
        out.sort_by_key(|(k, _)| std::cmp::Reverse(k.modifiers.shift as u8 + k.modifiers.command as u8 + k.modifiers.alt as u8));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keys_with_equals_too() {
        let ed = Editor::new();
        let mut k = Keymap::new(&ed, BTreeMap::new(), "mapache");
        assert_eq!((k.get("view.zoom_in").as_deref(), k.get("view.zoom_out").as_deref()), (Some("Plus"), Some("Minus")));
        let on = |k: &Keymap, key: Key| k.key_bindings(&[]).into_iter().any(|(s, id)| s.logical_key == key && id == "view.zoom_in");
        assert!(on(&k, Key::Plus) && on(&k, Key::Equals));
        k.set("view.zoom_in", Some("I".into()));
        assert!(!on(&k, Key::Equals));
    }

    #[test]
    fn overrides_conflicts_and_reset() {
        let ed = Editor::new();
        let mut k = Keymap::new(&ed, BTreeMap::new(), "mapache");
        assert_eq!(k.get("view.zoom_selection").as_deref(), Some("F"));
        assert_eq!(k.get("tool.orthogonalize").as_deref(), Some("Q"));
        let taken = k.set("view.zoom_selection", Some("Q".into()));
        assert!(taken.is_some());
        assert_eq!(k.get("tool.orthogonalize"), None);
        assert_eq!(display("view.zoom_selection").as_deref(), Some("Q"));
        k.set("view.zoom_selection", Some("F".into()));
        assert!(k.is_default("view.zoom_selection"));
        k.reset_all();
        assert_eq!(k.get("tool.orthogonalize").as_deref(), Some("Q"));
        assert_eq!(k.menu_accelerator("view.zoom_selection").as_deref(), Some("Cmd+E"));
        assert_eq!(format(Modifiers::COMMAND | Modifiers::SHIFT, Key::K), "Cmd+Shift+K");
        assert_eq!(parse("Cmd+,").map(|s| s.logical_key), Some(Key::Comma));
    }

    const PRESETS: &[&str] = &["mapache", "josm"];

    fn all(preset: &str) -> Keymap {
        let mut ed = Editor::new();
        for m in mapache_modules::all() {
            ed.add_module(m, true);
        }
        Keymap::new(&ed, BTreeMap::new(), preset)
    }

    #[test]
    fn the_josm_preset() {
        let k = all("josm");
        for (id, _) in JOSM {
            assert!(k.bindings.iter().any(|b| b.id == *id), "{id} isn't a command");
        }
        assert_eq!(k.get("tool.create_multipolygon").as_deref(), Some("Cmd+B"));
        assert_eq!(k.get("view.zoom_selection").as_deref(), Some("3"));
        assert_eq!(k.get("tool.split_way").as_deref(), Some("P"), "alike in both");
        assert_eq!(k.get("ui.toggle_left"), None, "Cmd+B is JOSM's multipolygon");
        for (id, key) in JOSM.iter().filter_map(|(i, k)| Some((i, (*k)?))) {
            assert_eq!(parse(key).map(|s| format(s.modifiers, s.logical_key)).as_deref(), Some(key), "{id}: written as format writes it");
        }
        for preset in PRESETS {
            let k = all(preset);
            let mut seen: HashMap<KeyboardShortcut, &str> = HashMap::new();
            for b in &k.bindings {
                if let Some(s) = k.get(&b.id).and_then(|s| parse(&s)) {
                    assert!(seen.insert(s, &b.id).is_none(), "{preset}: {} and {} share a key", b.id, seen[&s]);
                }
            }
        }
        assert_eq!(all("mapache").get("tool.create_multipolygon").as_deref(), Some("Shift+M"));
    }
}
