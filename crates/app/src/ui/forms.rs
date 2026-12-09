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

pub fn percent_slider(ui: &mut egui::Ui, value: &mut u8, range: std::ops::RangeInclusive<u8>, text: impl Into<egui::WidgetText>) -> egui::Response {
    let font = ui.style().drag_value_text_style.resolve(ui.style());
    let digits = range.end().to_string().len();
    let widest = (0..=9)
        .map(|d| {
            let shown = format!("{} %", d.to_string().repeat(digits));
            ui.painter().layout_no_wrap(shown, font.clone(), egui::Color32::WHITE).size().x
        })
        .fold(0.0, f32::max);
    ui.scope(|ui| {
        let w = widest + 2.0 * ui.spacing().button_padding.x + 1.0;
        ui.spacing_mut().interact_size.x = ui.spacing().interact_size.x.max(w);
        ui.add(egui::Slider::new(value, range).suffix(" %").text(text))
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percent_slider_keeps_its_width_at_every_value() {
        let ctx = egui::Context::default();
        super::super::style::apply(&ctx);
        for (lo, hi) in [(10u8, 90u8), (20, 100)] {
            let mut widths = Vec::new();
            for v in lo..=hi {
                let mut value = v;
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    widths.push(percent_slider(ui, &mut value, lo..=hi, "Strength").rect.width());
                });
                out.textures_delta.clear();
            }
            let (min, max) = widths.iter().fold((f32::MAX, 0.0f32), |(a, b), &w| (a.min(w), b.max(w)));
            assert!(max - min < 0.01, "{lo}..={hi}: from {min} to {max}");
        }
    }
}
