use eframe::egui::{self, RichText};
use mapache_editor::module::{BrandChoice, BrandForm};
use mapache_editor::ActionCall;
use serde_json::json;

use crate::i18n::{tr, trf, trn};
use crate::icons;
use crate::theme::{self, space};

const SHOWN: usize = 30;

fn kind(k: &str) -> &'static str {
    match k {
        "operator" => tr("operator"),
        "network" => tr("network"),
        "flag" => tr("flag"),
        _ => tr("brand"),
    }
}

fn wikidata_link(ui: &mut egui::Ui, c: &BrandChoice) {
    if let Some(q) = &c.wikidata {
        ui.hyperlink_to(RichText::new(format!("{q} ↗")).size(theme::size::SMALL), format!("https://www.wikidata.org/wiki/{q}"));
    }
}

pub fn show(ui: &mut egui::Ui, f: &BrandForm, out: &mut Vec<ActionCall>, scope: egui::Id) {
    if !f.status.is_empty() {
        ui.label(theme::hint(crate::i18n::tr_msg(&f.status)));
        return;
    }
    let set = |id: &str| ActionCall::new(&f.action, json!({ "id": id }));
    if let Some(m) = &f.matched {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S;
            ui.label(RichText::new(icons::with("badge-check", &m.name)).strong());
            ui.label(theme::hint(kind(&m.kind)));
            wikidata_link(ui, m);
        });
        if f.changes.is_empty() {
            ui.label(theme::hint(tr("Its tags are complete")));
        } else {
            ui.label(theme::hint(tr("Its tags would be:")));
            for c in &f.changes {
                let text = match &c.from {
                    None => format!("+ {}={}", c.key, c.to),
                    Some(from) => format!("~ {}={} → {}", c.key, from, c.to),
                };
                ui.add(egui::Label::new(RichText::new(text).monospace().size(theme::size::SMALL)).wrap());
            }
            if ui.button(icons::with("check", tr("Apply these tags"))).clicked() {
                out.push(set(&m.id));
            }
        }
        ui.add_space(space::M);
    }
    if f.options.is_empty() {
        return;
    }
    let id = scope.with("brand_search");
    let mut q: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let title = if f.matched.is_some() { tr("Or another") } else { tr("Pick a brand") };
    theme::section_title(ui, title, Some(f.options.len()), |_| {});
    ui.add(egui::TextEdit::singleline(&mut q).hint_text(tr("Search by name")).desired_width(f32::INFINITY));
    ui.data_mut(|d| d.insert_temp(id, q.clone()));
    let needle = crate::i18n::Search::new(&q);
    let found: Vec<&BrandChoice> = f.options.iter().filter(|o| needle.finds(&o.name)).collect();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::XS;
        for o in found.iter().take(SHOWN) {
            ui.horizontal(|ui| {
                let label = format!("{}  ·  {}", o.name, kind(&o.kind));
                if ui.add(egui::Button::new(label).frame(false)).on_hover_text(tr("Set its tags on this place")).clicked() {
                    out.push(set(&o.id));
                }
                wikidata_link(ui, o);
            });
        }
    });
    if found.len() > SHOWN {
        ui.label(theme::hint(trf("{n} more (type to narrow them down)", &[("n", &(found.len() - SHOWN))])));
    } else if found.is_empty() {
        ui.label(theme::hint(tr("None by that name here")));
    } else if needle.is_empty() {
        ui.label(theme::hint(trn("{n} for this kind of place here", "{n} for this kind of place here", f.options.len())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_is_the_selections() {
        let option = BrandChoice { id: "x".into(), name: "Oxxo".into(), kind: "brand".into(), wikidata: None };
        let f = BrandForm { status: String::new(), matched: None, changes: Vec::new(), options: vec![option], action: "tool.brand_set".into() };
        let (one, other) = (egui::Id::unique(("selection", 1)), egui::Id::unique(("selection", 2)));
        let ctx = egui::Context::default();
        ctx.data_mut(|d| d.insert_temp(one.with("brand_search"), "Ox".to_string()));
        for scope in [one, other] {
            ctx.run_ui(Default::default(), |ui| show(ui, &f, &mut Vec::new(), scope)).textures_delta.clear();
        }
        let typed = |scope: egui::Id| ctx.data(|d| d.get_temp::<String>(scope.with("brand_search")));
        assert_eq!(typed(one).as_deref(), Some("Ox"));
        assert_eq!(typed(other).as_deref(), Some(""));
    }
}
