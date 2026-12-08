use eframe::egui::{self, RichText, Stroke};

use super::tokens::{MARGIN, ROW, Status, color, hint, radius, size, stroke, strong};

fn status_icon(status: Status) -> &'static str {
    match status {
        Status::Info => "info",
        Status::Good => "circle-check",
        Status::Warning => "triangle-alert",
        Status::Error => "circle-x",
    }
}

#[allow(dead_code)]
pub fn notice(ui: &mut egui::Ui, status: Status, msg: &str) -> egui::Response {
    notice_raw(ui, status, &crate::i18n::tr_msg(msg))
}

pub fn notice_raw(ui: &mut egui::Ui, status: Status, text: &str) -> egui::Response {
    let ink = color::status_ink(ui, status);
    let label = crate::icons::with(status_icon(status), text);
    ui.add(egui::Label::new(RichText::new(label).color(ink)).wrap())
}

pub fn notice_with(ui: &mut egui::Ui, status: Status, text: &str, actions: impl FnOnce(&mut egui::Ui)) {
    let ink = color::status_ink(ui, status);
    let label = crate::icons::with(status_icon(status), text);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(label).color(ink));
        actions(ui);
    });
}

pub fn alert_card<R>(ui: &mut egui::Ui, status: Status, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ink = color::status_ink(ui, status);
    let fill = color::status_fill(ui, status);
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(stroke::HAIRLINE, ink))
        .corner_radius(radius::L)
        .inner_margin(MARGIN)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn loading_row(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(hint(text));
    });
}

pub fn empty_state(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.add(egui::Label::new(hint(text)).wrap())
}

pub fn sign_in_prompt(ui: &mut egui::Ui, reason: impl Into<String>, button_label: &str) -> bool {
    empty_state(ui, reason);
    ui.button(crate::icons::with("log-in", button_label)).clicked()
}

#[allow(dead_code)]
pub trait ResponseExt {
    fn with_tip(self, title: impl Into<String>, description: impl Into<String>) -> Self;
    fn with_disabled_tip(self, reason: impl Into<String>) -> Self;
}

impl ResponseExt for egui::Response {
    fn with_tip(self, title: impl Into<String>, description: impl Into<String>) -> Self {
        let title = title.into();
        let description = description.into();
        self.on_hover_ui(move |ui| {
            ui.set_max_width(ROW * 14.0);
            ui.label(strong(&title, size::BODY));
            if !description.is_empty() {
                ui.label(hint(&description));
            }
        })
    }

    fn with_disabled_tip(self, reason: impl Into<String>) -> Self {
        self.on_disabled_hover_text(reason.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_widgets_render_without_panicking() {
        let ctx = egui::Context::default();
        let mut clicked = false;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            notice_raw(ui, Status::Warning, "Check this");
            notice_with(ui, Status::Error, "Failed", |ui| {
                let _ = ui.small_button("Retry");
            });
            alert_card(ui, Status::Warning, |ui| {
                loading_row(ui, "Loading");
                empty_state(ui, "Nothing yet");
                clicked = sign_in_prompt(ui, "Sign in first", "Sign in");
            });
        });
        out.textures_delta.clear();
        assert!(!clicked);
    }
}
