use eframe::egui;
use mapache_core::{DataSet, Prim};
use mapache_editor::ActionCall;
use serde_json::json;

use crate::i18n::tr;
use crate::icons;

pub fn show(resp: &egui::Response, ds: &DataSet, web: &str, p: Prim) -> Option<ActionCall> {
    let mut call = None;
    resp.context_menu(|ui| {
        let id = ds.osm_id(p);
        let on_server = id.id > 0;
        let b = ui.add_enabled(on_server, egui::Button::new(icons::with("external-link", tr("Open on OpenStreetMap")))).on_disabled_hover_text(tr("Not uploaded yet: it isn't on OpenStreetMap"));
        if b.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(mapache_io::url::object_page(web, id)));
            ui.close();
        }
        if ui.add_enabled(ds.is_live(p), egui::Button::new(icons::with("download", tr("Export as GeoJSON…")))).clicked() {
            ui.close();
            if let Some(path) = crate::file_dialog::FileDialog::new().add_filter("GeoJSON", &["geojson"]).set_file_name(format!("{id}.geojson")).save_file() {
                call = Some(ActionCall::new("data.export_geojson", json!({ "path": path.to_string_lossy(), "ids": [id.to_string()] })));
            }
        }
    });
    call
}
