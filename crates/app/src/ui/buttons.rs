use eframe::egui::{self, RichText};

use super::tokens::{Status, color, size, space};

pub fn primary_button(ui: &mut egui::Ui, label: impl Into<String>) -> egui::Response {
    primary_button_if(ui, true, label)
}

pub fn primary_button_if(ui: &mut egui::Ui, on: bool, label: impl Into<String>) -> egui::Response {
    ui.add_enabled(on, egui::Button::new(RichText::new(label.into()).strong()))
}

#[allow(dead_code)]
pub fn destructive_button(ui: &mut egui::Ui, label: impl Into<String>) -> egui::Response {
    destructive_button_if(ui, true, label)
}

pub fn destructive_button_if(ui: &mut egui::Ui, on: bool, label: impl Into<String>) -> egui::Response {
    let ink = color::status_ink(ui, Status::Error);
    ui.add_enabled(on, egui::Button::new(RichText::new(label.into()).color(ink)))
}

pub fn destructive_small_button(ui: &mut egui::Ui, label: impl Into<String>) -> egui::Response {
    let ink = color::status_ink(ui, Status::Error);
    ui.small_button(RichText::new(label.into()).color(ink))
}

#[allow(dead_code)]
pub fn toolbar_button(ui: &mut egui::Ui, icon: &str, selected: bool, side: f32) -> egui::Response {
    let icon_size = if side >= super::tokens::control::BTN_TOOL { size::TOOL_ICON } else { size::ICON };
    let text = RichText::new(crate::icons::icon(icon)).size(icon_size);
    ui.add(egui::Button::new(text).selected(selected).min_size(egui::Vec2::splat(side)))
}

#[allow(dead_code)]
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, current: &mut T, options: &[(T, &str)]) -> bool {
    if let Some(next) = segmented_pick(ui, *current, options) {
        *current = next;
        true
    } else {
        false
    }
}

pub fn segmented_pick<T: PartialEq + Copy>(ui: &mut egui::Ui, current: T, options: &[(T, &str)]) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S;
        for &(val, label) in options {
            let on = current == val;
            if ui.add(egui::Button::selectable(on, label)).clicked() && !on {
                picked = Some(val);
            }
        }
    });
    picked
}

pub fn choice_group(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(space::S);
    ui.label(super::tokens::hint(label));
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(super::tokens::ROW_RADIUS)
        .inner_margin(space::XS)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

#[allow(dead_code)]
pub fn chip_button(ui: &mut egui::Ui, label: impl Into<String>) -> egui::Response {
    ui.small_button(label.into())
}

#[allow(dead_code)]
pub fn removable_chip(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.small_button(format!("{label}  {}", crate::icons::icon("x")))
}

pub fn icon_button(ui: &mut egui::Ui, icon: &str) -> egui::Response {
    icon_button_if(ui, true, icon)
}

pub fn icon_button_if(ui: &mut egui::Ui, on: bool, icon: &str) -> egui::Response {
    ui.add_enabled(on, egui::Button::new(crate::icons::icon(icon)).frame(false))
}

pub fn row_icon_button_if(ui: &mut egui::Ui, on: bool, icon: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(space::XS + 1.0, 1.0);
        ui.add_enabled(on, egui::Button::new(crate::icons::icon(icon)).frame(true).frame_when_inactive(false))
    })
    .inner
}

pub fn switch(ui: &mut egui::Ui, on: &mut bool, left: impl Into<String>, right: impl Into<String>) -> egui::Response {
    let h = size::BODY + 1.0;
    let track = egui::vec2(h * 1.75, h);
    let before = *on;
    let (strong, weak) = (ui.visuals().strong_text_color(), ui.visuals().weak_text_color());
    let name = |text: String, chosen: bool| egui::Label::new(egui::RichText::new(text).color(if chosen { strong } else { weak })).sense(egui::Sense::click()).selectable(false);
    let (left, right) = (left.into(), right.into());
    let info = format!("{left} / {right}");
    let inner = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S + space::XS;
        let a = ui.add(name(left, !*on));
        let (rect, t) = ui.allocate_exact_size(track, egui::Sense::click());
        let b = ui.add(name(right, *on));
        if a.clicked() {
            *on = false;
        }
        if b.clicked() {
            *on = true;
        }
        if t.clicked() {
            *on = !*on;
        }
        if ui.is_rect_visible(rect) {
            let x = egui::lerp((rect.left() + h / 2.0)..=(rect.right() - h / 2.0), ui.ctx().animate_bool_responsive(t.id, *on));
            let v = ui.style().interact(&t);
            let p = ui.painter();
            p.rect(rect, h / 2.0, ui.visuals().widgets.inactive.bg_fill, v.bg_stroke, egui::StrokeKind::Inside);
            p.circle_filled(egui::pos2(x, rect.center().y), h / 2.0 - 2.0, ui.visuals().selection.bg_fill);
        }
        a.union(t).union(b)
    });
    let mut resp = inner.inner;
    if *on != before {
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *on, &info));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segmented_keeps_current_when_unclicked() {
        let ctx = egui::Context::default();
        let mut pick = 1u8;
        let mut changed = true;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            changed = segmented(ui, &mut pick, &[(0, "First"), (1, "Second")]);
        });
        out.textures_delta.clear();
        assert!(!changed);
        assert_eq!(pick, 1);
    }
}
