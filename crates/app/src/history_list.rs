use std::time::SystemTime;

use eframe::egui::{self, pos2, Color32, RichText, Sense, Stroke};
use mapache_core::history::{Step, Summary, TagChange};
use mapache_core::{BBox, Prim};
use mapache_editor::{ActionCall, Editor};
use serde_json::json;

use crate::i18n::{tr, trf, trn};
use crate::icons;
use crate::review::{CREATED, DELETED, MODIFIED};

#[derive(Default)]
pub struct Out {
    pub hover: Vec<Prim>,
    pub zoom_to: Option<BBox>,
}

pub fn ui(ui: &mut egui::Ui, editor: &Editor, calls: &mut Vec<ActionCall>) -> Out {
    let mut out = Out::default();
    let layer = editor.layer();
    crate::theme::panel_title(ui, tr("History"), |ui| {
        let (undo, redo) = layer.map_or((false, false), |l| (l.history.can_undo(), l.history.can_redo_on(&l.ds)));
        let b = |s: &str| egui::Button::new(icons::icon(s)).frame(false);
        if ui.add_enabled(redo, b("redo-2")).on_hover_text(tr("Redo")).clicked() {
            calls.push(ActionCall::new("edit.redo", json!({})));
        }
        if ui.add_enabled(undo, b("undo-2")).on_hover_text(tr("Undo")).clicked() {
            calls.push(ActionCall::new("edit.undo", json!({})));
        }
    });
    let Some(l) = layer else {
        ui.label(RichText::new(tr("No data layer")).weak());
        return out;
    };
    let h = &l.history;
    let done: Vec<Step> = h.done_steps().collect();
    let undone: Vec<Step> = h.undone_steps().collect();
    if done.is_empty() && undone.is_empty() {
        ui.label(crate::theme::hint(tr("No edits yet. Each one shows up here with what it did and when.")));
        return out;
    }
    let n_done = done.len();
    crate::ui::Scroll::vertical().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let rows = undone
            .iter()
            .enumerate()
            .rev()
            .map(|(j, s)| (Some(s), n_done + j + 1, Place::Undone))
            .chain(done.iter().enumerate().rev().map(|(i, s)| (Some(s), i + 1, if i + 1 == n_done { Place::Current } else { Place::Done })))
            .chain(std::iter::once((None, 0, if n_done == 0 { Place::Current } else { Place::Done })));
        let total = done.len() + undone.len() + 1;
        for (k, (step, target, place)) in rows.enumerate() {
            let r = row(ui, target, step, place, k == 0, k + 1 == total);
            if r.hovered()
                && let Some(s) = step
            {
                out.hover = s.summary.touched.iter().copied().filter(|&p| l.ds.is_live(p)).collect();
            }
            if r.double_clicked() {
                if let Some(s) = step {
                    let touched: Vec<Prim> = s.summary.touched.iter().copied().filter(|p| !matches!(p, Prim::Relation(_))).collect();
                    let b = l.ds.bbox_of(&touched);
                    if !b.is_empty() {
                        out.zoom_to = Some(b);
                    }
                }
            } else if r.clicked() && place != Place::Current {
                calls.push(ActionCall::new("edit.history_go", json!({ "done": target })));
            }
        }
    });
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Undone,
    Current,
    Done,
}

fn row(ui: &mut egui::Ui, key: usize, step: Option<&Step>, place: Place, first: bool, last: bool) -> egui::Response {
    let gutter = 22.0;
    let weak = place == Place::Undone;
    let accent = ui.visuals().selection.bg_fill;
    let bg = ui.painter().add(egui::Shape::Noop);
    let r = egui::Frame::new().inner_margin(egui::Margin { left: gutter as i8, right: 4, top: 5, bottom: 5 }).corner_radius(crate::theme::ROW_RADIUS).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let dim = |c: Color32| if weak { c.gamma_multiply(0.5) } else { c };
        let text_color = dim(ui.visuals().text_color());
        let Some(step) = step else {
            ui.label(RichText::new(icons::with("folder-open", tr("As opened"))).color(text_color));
            ui.label(crate::theme::hint(tr("Before any edit")));
            return;
        };
        let s = step.summary;
        let (icon, color) = look(s);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = crate::theme::space::S;
            let icon_color = color.map(|c| crate::review::ink(ui, c)).unwrap_or(text_color);
            ui.label(RichText::new(icons::icon(icon)).color(dim(icon_color)));
            let name = crate::i18n::tr_msg(step.name);
            let title = RichText::new(&name).color(text_color);
            let title = if place == Place::Current { title.strong() } else { title };
            ui.add(egui::Label::new(title).truncate()).on_hover_text(&name);
        });
        let what = what_it_did(s);
        let mut line = if what.is_empty() { ago(step.at) } else { format!("{} · {what}", ago(step.at)) };
        if let Some(by) = step.by {
            line = format!("{} · {line}", icons::with("bot", &trf("by {agent}", &[("agent", &by)])));
        }
        ui.label(RichText::new(line).color(dim(ui.visuals().weak_text_color())).size(crate::theme::size::SMALL));
        if s.retagged + s.created <= 3 {
            for t in s.tags.iter().take(3) {
                ui.label(tag_line(ui, t, weak).size(crate::theme::size::SMALL));
            }
        }
    });
    let rect = r.response.rect;
    let resp = ui.interact(rect, egui::Id::unique(("history_row", key)), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.set(bg, egui::Shape::rect_filled(rect, crate::theme::ROW_RADIUS, ui.visuals().widgets.hovered.weak_bg_fill));
    }
    let x = rect.left() + gutter / 2.0;
    let dot_y = rect.top() + 5.0 + crate::theme::size::BODY * 0.7;
    let ink = ui.visuals().weak_text_color();
    let line = |from: f32, to: f32, undone: bool| {
        let s = if undone { Stroke::new(1.5, ink.gamma_multiply(0.4)) } else { Stroke::new(1.5, ink) };
        p.line_segment([pos2(x, from), pos2(x, to)], s);
    };
    if !first {
        line(rect.top(), dot_y, weak);
    }
    if !last {
        line(dot_y, rect.bottom(), place == Place::Undone);
    }
    match place {
        Place::Current => {
            p.circle_filled(pos2(x, dot_y), 6.0, accent);
            p.circle_stroke(pos2(x, dot_y), 6.0, Stroke::new(1.5, ui.visuals().strong_text_color()));
        }
        Place::Done => {
            p.circle_filled(pos2(x, dot_y), 3.5, ui.visuals().text_color());
        }
        Place::Undone => {
            p.circle_filled(pos2(x, dot_y), 3.5, ui.visuals().panel_fill);
            p.circle_stroke(pos2(x, dot_y), 3.5, Stroke::new(1.5, ink.gamma_multiply(0.6)));
        }
    }
    let tip = match place {
        Place::Current => tr("Where the data is now · double-click to frame it"),
        Place::Done => tr("Click: go back to here · double-click: frame it"),
        Place::Undone => tr("Undone · click to redo up to here · double-click to frame it"),
    };
    resp.on_hover_text(tip)
}

fn look(s: &Summary) -> (&'static str, Option<Color32>) {
    let other = s.moved + s.retagged + s.reshaped + s.members;
    if s.deleted > 0 && s.created == 0 {
        ("trash-2", Some(DELETED))
    } else if s.created > 0 && s.deleted == 0 {
        ("plus", Some(CREATED))
    } else if s.created > 0 {
        ("git-merge", Some(MODIFIED))
    } else if other == s.retagged {
        ("tag", None)
    } else if other == s.moved {
        ("move", None)
    } else if other == s.members {
        ("network", None)
    } else if other == s.reshaped + s.moved {
        ("spline", None)
    } else {
        ("pencil", None)
    }
}

fn what_it_did(s: &Summary) -> String {
    let mut parts = Vec::new();
    if s.created > 0 {
        parts.push(trn("{n} object added", "{n} objects added", s.created));
    }
    if s.deleted > 0 {
        parts.push(trn("{n} object deleted", "{n} objects deleted", s.deleted));
    }
    if s.moved > 0 {
        parts.push(trn("{n} point moved", "{n} points moved", s.moved));
    }
    if s.reshaped > 0 {
        parts.push(trn("{n} way reshaped", "{n} ways reshaped", s.reshaped));
    }
    if s.retagged > 0 {
        parts.push(trn("tags of {n} object", "tags of {n} objects", s.retagged));
    }
    if s.members > 0 {
        parts.push(trn("members of {n} relation", "members of {n} relations", s.members));
    }
    parts.join(" · ")
}

fn tag_line(ui: &egui::Ui, t: &TagChange, weak: bool) -> RichText {
    let short = |v: &str| crate::theme::ellipsize(v, 28);
    let (text, color) = match (&t.old, &t.new) {
        (None, Some(n)) => (format!("+ {}={}", t.key, short(n)), CREATED),
        (Some(o), None) => (format!("− {}={}", t.key, short(o)), DELETED),
        (Some(o), Some(n)) => (format!("{}: {} → {}", t.key, short(o), short(n)), MODIFIED),
        (None, None) => (t.key.clone(), MODIFIED),
    };
    let color = crate::review::ink(ui, color);
    RichText::new(text).monospace().color(if weak { color.gamma_multiply(0.5) } else { color })
}

pub(crate) fn ago(at: SystemTime) -> String {
    crate::autosave::ago(at.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}
