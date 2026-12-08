use mapache_editor::config::Settings;
use mapache_editor::module::Module;
use mapache_editor::Editor;

pub fn all() -> Vec<Box<dyn Module>> {
    vec![
        Box::new(mapache_mod_view3d::View3d),
        Box::new(mapache_mod_brands::Brands),
        Box::new(mapache_mod_buildings::Buildings),
        Box::new(mapache_mod_lanes::Lanes),
        Box::new(mapache_mod_hours::Hours),
        Box::new(mapache_mod_phone::Phone),
        Box::new(mapache_mod_shapes::Shapes),
        Box::new(mapache_mod_sidewalks::Sidewalks),
        Box::new(mapache_mod_turns::Turns),
        Box::new(mapache_mod_analysis::Analysis),
        Box::new(mapache_mod_ontology::Ontology),
        Box::new(mapache_mod_geofiction::Geofiction),
        Box::new(mapache_mod_transit::PublicTransport),
    ]
}

pub fn register(editor: &mut Editor, settings: &Settings, on: impl Fn(&mapache_editor::module::ModuleInfo) -> bool) {
    for m in all() {
        let enabled = on(&m.info());
        editor.add_module(m, enabled);
    }
    editor.apply_settings(settings);
    editor.use_server(settings);
}

pub fn chosen(settings: &Settings) -> impl Fn(&mapache_editor::module::ModuleInfo) -> bool + '_ {
    |i| if i.opt_in { settings.enabled_modules.iter().any(|d| d == i.id) } else { !settings.disabled_modules.iter().any(|d| d == i.id) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_name_early_ones_last() {
        let keys: Vec<(bool, String)> = all().iter().map(|m| (m.info().early, m.info().name.to_lowercase())).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
    }

    #[test]
    fn every_module_once_and_off_until_chosen() {
        let ids: Vec<&str> = all().iter().map(|m| m.info().id).collect();
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "{ids:?}");
        let mut e = Editor::new();
        let s = Settings { enabled_modules: vec!["lanes".into()], ..Default::default() };
        register(&mut e, &s, chosen(&s));
        let on: Vec<&str> = e.modules().filter(|(_, on)| *on).map(|(m, _)| m.id).collect();
        assert_eq!(on, ["lanes"], "every module is opt-in; only the chosen one is on");
    }
}
