use eframe::egui;

use crate::i18n::tr;

const PREF: &str = "props.sections";

fn arrange(shown: &[String], saved: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in saved {
        if !out.contains(s) {
            out.push(s.clone());
        }
    }
    for (i, s) in shown.iter().enumerate() {
        if out.contains(s) {
            continue;
        }
        let at = shown[..i].iter().rev().find_map(|p| out.iter().position(|o| o == p)).map_or(0, |p| p + 1);
        out.insert(at, s.clone());
    }
    out
}

fn moved(full: &[String], shown: &[String], id: &str, to: usize) -> Vec<String> {
    let mut seen: Vec<String> = full.iter().filter(|f| shown.contains(f)).cloned().collect();
    let Some(from) = seen.iter().position(|s| s == id) else { return full.to_vec() };
    let s = seen.remove(from);
    seen.insert(to.min(seen.len()), s);
    let mut next = seen.into_iter();
    full.iter().map(|f| if shown.contains(f) { next.next().unwrap_or_else(|| f.clone()) } else { f.clone() }).collect()
}

pub fn order(shown: &[String]) -> Vec<usize> {
    let saved: Vec<String> = crate::theme::pref(PREF).unwrap_or_default();
    arrange(shown, &saved).iter().filter_map(|f| shown.iter().position(|s| s == f)).collect()
}

fn grip_id(section: &str) -> egui::Id {
    egui::Id::unique(("section-grip", section))
}

pub fn grip(ui: &mut egui::Ui, section: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, crate::theme::ROW), egui::Sense::hover());
    let r = ui.interact(rect, grip_id(section), egui::Sense::drag());
    let color = if r.hovered() || r.dragged() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, crate::icons::icon("grip-vertical"), egui::FontId::proportional(crate::theme::size::ROW_ICON), color);
    r.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text(tr("Drag to move this panel"));
}

pub fn drop(ui: &egui::Ui, shown: &[String], spans: &[(String, egui::Rangef)]) {
    let ctx = ui.ctx();
    let stopped = ctx.drag_stopped_id();
    let Some((dragged, span)) = spans.iter().find(|(id, _)| ctx.is_being_dragged(grip_id(id)) || stopped == Some(grip_id(id))) else { return };
    let Some(y) = ctx.pointer_latest_pos().map(|p| p.y) else { return };
    let others: Vec<&egui::Rangef> = spans.iter().filter(|(id, _)| id != dragged).map(|(_, r)| r).collect();
    let to = others.iter().filter(|r| r.center() < y).count();
    if stopped.is_some() {
        let saved: Vec<String> = crate::theme::pref(PREF).unwrap_or_default();
        crate::theme::set_pref(PREF, &moved(&arrange(shown, &saved), shown, dragged, to));
        return;
    }
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    let x = ui.max_rect().x_range();
    let p = ui.painter();
    p.rect_filled(egui::Rect::from_x_y_ranges(x, *span), crate::theme::ROW_RADIUS, ui.visuals().panel_fill.gamma_multiply(0.6));
    let at = match to {
        0 => others.first().map_or(span.min, |r| r.min),
        _ => others[to - 1].max,
    };
    crate::ui::drop_line(ui, x, at);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn saved_order_first_new_sections_after_their_neighbour() {
        let shown = ids(&["module:Ontologies", "module:Brand", "fields", "tags", "members"]);
        assert_eq!(arrange(&shown, &[]), shown);
        let saved = ids(&["tags", "module:Lanes", "module:Ontologies", "fields", "members"]);
        assert_eq!(arrange(&shown, &saved), ids(&["tags", "module:Lanes", "module:Ontologies", "module:Brand", "fields", "members"]));
    }

    #[test]
    fn a_move_keeps_the_hidden_ones_in_place() {
        let shown = ids(&["a", "b", "c"]);
        let full = ids(&["a", "x", "b", "c"]);
        assert_eq!(moved(&full, &shown, "c", 0), ids(&["c", "x", "a", "b"]));
        assert_eq!(moved(&full, &shown, "a", 2), ids(&["b", "x", "c", "a"]));
        assert_eq!(moved(&full, &shown, "b", 1), full, "to where it is: no change");
    }
}
