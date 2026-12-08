use eframe::egui;

use super::headers::info;
use super::tokens::space;

#[allow(dead_code)]
pub fn form_grid<R>(ui: &mut egui::Ui, id: impl egui::AsIdSalt, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Grid::new(id).num_columns(2).spacing([space::M, space::S]).show(ui, add).inner
}

pub fn option_row(ui: &mut egui::Ui, on: &mut bool, label: impl Into<egui::WidgetText>, about: &str) -> bool {
    ui.horizontal(|ui| {
        let changed = ui.checkbox(on, label).changed();
        info(ui, about);
        changed
    })
    .inner
}

#[allow(dead_code)]
pub fn optional_combo<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: impl egui::AsIdSalt,
    current: Option<T>,
    none_label: &str,
    options: &[T],
    fmt: impl Fn(T) -> String,
) -> Option<Option<T>> {
    let shown = current.map(&fmt).unwrap_or_else(|| none_label.to_string());
    let mut picked = None;
    egui::ComboBox::from_id_salt(id).selected_text(shown).show_ui(ui, |ui| {
        if ui.selectable_label(current.is_none(), none_label).clicked() && current.is_some() {
            picked = Some(None);
        }
        for &opt in options {
            let on = current == Some(opt);
            if ui.selectable_label(on, fmt(opt)).clicked() && !on {
                picked = Some(Some(opt));
            }
        }
    });
    picked
}

#[allow(dead_code)]
pub fn opacity_slider(ui: &mut egui::Ui, opacity: &mut f32, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(
        egui::Slider::new(opacity, 0.1..=1.0)
            .text(text)
            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
    )
}
