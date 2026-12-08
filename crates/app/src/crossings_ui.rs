use eframe::egui::{self, Color32, Sense, Stroke, Vec2};
use mapache_core::Prim;
use mapache_editor::module::Crossings;
use mapache_editor::ActionCall;
use serde_json::json;

use crate::i18n::{tr, trf};
use crate::icons;
use crate::junction_ui::dir;

pub fn show(ui: &mut egui::Ui, c: &Crossings, out: &mut Vec<ActionCall>, hover: &mut Vec<Prim>) {
    if c.arms.is_empty() {
        return;
    }
    let key = egui::Id::unique(("crossings_pick", c.node.as_str(), c.pick.as_deref()));
    let first = c.pick.as_ref().and_then(|p| c.arms.iter().position(|a| &a.id == p)).unwrap_or(0);
    let mut pick: usize = ui.data(|d| d.get_temp(key)).filter(|&i: &usize| i < c.arms.len()).unwrap_or(first);
    ui.label(crate::theme::hint(tr("Click a road's crossing (or its +) to say what crosses it.")));
    let road_w = 22.0;
    let crate::junction_ui::Arms { p, c: center, r } = crate::junction_ui::arms(ui, 220.0, road_w, c.arms.iter().map(|a| (a.bearing, a.label.as_str())));
    let edge = ui.visuals().widgets.inactive.bg_stroke.color;
    for (i, a) in c.arms.iter().enumerate() {
        let d = dir(a.bearing);
        let n = Vec2::new(-d.y, d.x);
        let at = center + d * (r * 0.58);
        let band = egui::Rect::from_center_size(at, Vec2::splat(road_w + 10.0));
        let resp = ui.interact(band, ui.scope_id().with(("crossing", i)), Sense::click());
        let on = pick == i;
        if resp.hovered() {
            *hover = a.prims.clone();
        }
        let tip = if a.crossing.is_empty() { trf("{road}: no crossing · click to pick", &[("road", &a.label)]) } else { trf("{road}: {kind} crossing · click to pick", &[("road", &a.label), ("kind", &tr(&a.crossing.replace('_', " ")))]) };
        let resp = resp.on_hover_text(tip);
        if resp.clicked() {
            pick = i;
        }
        let white = crate::ui::diagram::marking_white();
        if a.crossing.is_empty() {
            p.circle(at, 8.0, ui.visuals().extreme_bg_color, Stroke::new(1.0, edge));
            p.text(at, egui::Align2::CENTER_CENTER, icons::icon("plus"), egui::FontId::proportional(12.0), ui.visuals().weak_text_color());
        } else {
            let half_across = road_w / 2.0;
            let depth = 4.0;
            use crate::map::CrossingPaint as Cp;
            let paint = if a.crossing == "unknown" { None } else { crate::map::crossing_paint(Some(a.crossing.as_str()), Some(a.markings.as_str()).filter(|m| !m.is_empty())) };
            let rail = |sgn: f32| [at - n * half_across + d * (depth * sgn), at + n * half_across + d * (depth * sgn)];
            let band = [at - n * half_across - d * depth, at + n * half_across - d * depth, at + n * half_across + d * depth, at - n * half_across + d * depth];
            let stripes = |inset: f32| {
                (-2..=2).map(move |k| {
                    let o = at + n * (k as f32 * half_across / 2.5);
                    [o - d * (depth - inset), o + d * (depth - inset)]
                })
            };
            match paint {
                None => {
                    for k in -2..=2 {
                        let o = at + n * (k as f32 * half_across / 2.5);
                        p.extend(egui::Shape::dashed_line(&[o - d * depth, o + d * depth], Stroke::new(1.2, white), 2.0, 2.0));
                    }
                }
                Some(Cp::Zebra) => stripes(0.0).for_each(|s| {
                    p.line_segment(s, Stroke::new(2.6, white));
                }),
                Some(Cp::Ladder) => {
                    for sgn in [-1.0, 1.0] {
                        p.line_segment(rail(sgn), Stroke::new(1.4, white));
                    }
                    stripes(1.6).for_each(|s| {
                        p.line_segment(s, Stroke::new(2.6, white));
                    });
                }
                Some(Cp::Lines) => {
                    for sgn in [-1.0, 1.0] {
                        p.line_segment(rail(sgn), Stroke::new(1.4, white));
                    }
                }
                Some(Cp::Dashes | Cp::Dots) => {
                    let (dash, gap) = if paint == Some(Cp::Dots) { (1.2, 2.0) } else { (3.0, 2.0) };
                    for sgn in [-1.0, 1.0] {
                        p.extend(egui::Shape::dashed_line(&rail(sgn), Stroke::new(1.4, white), dash, gap));
                    }
                }
                Some(Cp::Surface) => {
                    p.add(egui::Shape::convex_polygon(band.to_vec(), Color32::from_rgb(0xb8, 0x4a, 0x3a), Stroke::NONE));
                }
                Some(Cp::Other) => {
                    p.add(egui::Shape::convex_polygon(band.to_vec(), white.gamma_multiply(0.35), Stroke::NONE));
                }
            }
            if a.crossing == "unknown" {
                p.text(at + n * (half_across + 7.0), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(12.0), crate::theme::warning(ui));
            }
            if a.crossing == "traffic_signals" {
                let light = at + n * (half_across + 6.0);
                p.circle_filled(light, 4.0, crate::theme::error(ui));
                p.circle_filled(light + n * 7.0, 4.0, crate::theme::good(ui));
            }
        }
        if on || resp.hovered() {
            p.rect_stroke(band, 3.0, Stroke::new(if on { 2.0 } else { 1.0 }, crate::theme::emphasis(ui)), egui::StrokeKind::Middle);
        }
    }
    ui.data_mut(|d| d.insert_temp(key, pick));

    let a = &c.arms[pick];
    let call = |k: &str, v: Option<&str>| ActionCall::new(&c.action, json!({ "node": c.node, "arm": a.id, "key": k, "value": v }));
    ui.add_space(crate::theme::space::S);
    ui.label(crate::theme::strong(trf("Crossing over {road}", &[("road", &a.label)]), crate::theme::size::SECTION));
    // TRANSLATORS: crossing type "None" (no pedestrian crossing here).
    choices(ui, tr("Kind"), &[("", crate::i18n::trc("crossing", "None")), ("unmarked", tr("Unmarked")), ("marked", tr("Marked")), ("traffic_signals", tr("Traffic lights"))], a.crossing.as_str(), &mut |v| out.push(call("type", v)));
    if a.crossing.is_empty() {
        return;
    }
    choices(ui, tr("Markings"), &[("zebra", tr("Zebra")), ("lines", tr("Lines")), ("ladder", tr("Ladder")), ("yes", tr("Other kind")), ("no", tr("None")), ("", tr("Unknown"))], a.markings.as_str(), &mut |v| out.push(call("markings", v)));
    if !a.drawn {
        ui.label(crate::theme::hint(tr("Only a node on the road. Choosing a kind draws the crossing and its curbs.")));
        return;
    }
    choices(ui, tr("Curbs"), &[("lowered", tr("Lowered")), ("flush", tr("Flush")), ("raised", tr("Raised")), ("rolled", tr("Rolled")), ("no", tr("No curb")), ("", tr("Unknown"))], a.kerb.as_str(), &mut |v| out.push(call("kerb", v)));
    choices(ui, tr("Tactile paving"), &[("yes", tr("Yes")), ("no", tr("No")), ("", tr("Unknown"))], a.tactile.as_str(), &mut |v| out.push(call("tactile", v)));
}

fn choices(ui: &mut egui::Ui, title: &str, options: &[(&str, &str)], current: &str, pick: &mut dyn FnMut(Option<&str>)) {
    crate::ui::choice_group(ui, title, |ui| {
        if let Some(v) = crate::ui::segmented_pick(ui, current, options) {
            pick((!v.is_empty()).then_some(v));
        }
    });
}
