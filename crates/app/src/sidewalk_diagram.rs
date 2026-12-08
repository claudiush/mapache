use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};

pub struct Params {
    pub road: f32,
    pub beyond: f32,
    pub buildings: f32,
    pub corner: f32,
    pub setback: f32,
    pub crossings: bool,
    pub caption: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    None,
    Beyond,
    Buildings,
    Corner,
    Setback,
    Crossings,
}

pub fn show(ui: &mut egui::Ui, p: &Params, focus: Focus) {
    let hw = p.road / 2.0;
    let s = hw + p.beyond;
    let r = p.corner;
    let c = hw + p.setback.max(p.beyond + r);
    let far = hw + p.beyond.max(1.0) + 1.5;
    let reach = (c.max(s + r) + 9.0).max(s + p.buildings + 10.0);
    let w = ui.available_width();
    let h = (w * 0.72).min(250.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let span = far + reach;
    let k = (w / span).min(h / span);
    let origin = Pos2::new(rect.center().x - span * k / 2.0 + far * k, rect.center().y + span * k / 2.0 - far * k);
    let at = |x: f32, y: f32| Pos2::new(origin.x + x * k, origin.y - y * k);

    let v = ui.visuals();
    let ground = v.faint_bg_color;
    let asphalt = crate::ui::diagram::asphalt(ui);
    let kerb = crate::ui::diagram::curb(ui);
    let walk = crate::ui::diagram::sidewalk_path(ui);
    let on_asphalt_hot = crate::ui::diagram::focus_on_dark();
    let building = if v.dark_mode { Color32::from_rgb(0x5a, 0x50, 0x48) } else { Color32::from_rgb(0xc9, 0xb8, 0xa6) };
    let weak = v.weak_text_color();
    let hot = v.strong_text_color();
    let small = egui::FontId::proportional(crate::theme::size::SMALL);
    let color_of = |f: Focus| if focus == f { hot } else { weak };

    painter.rect_filled(rect, crate::theme::ROW_RADIUS, ground);
    let rk = r + p.beyond;
    painter.rect_filled(egui::Rect::from_two_pos(at(-far - 1.0, -hw), at(reach + 1.0, hw)), 0.0, asphalt);
    painter.rect_filled(egui::Rect::from_two_pos(at(-hw, -far - 1.0), at(hw, reach + 1.0)), 0.0, asphalt);
    let quadrants = [(1.0f32, 1.0f32), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
    for (sx, sy) in quadrants {
        painter.rect_filled(egui::Rect::from_two_pos(at(sx * hw, sy * hw), at(sx * (hw + rk), sy * (hw + rk))), 0.0, asphalt);
        painter.circle_filled(at(sx * (hw + rk), sy * (hw + rk)), rk * k, ground);
    }
    let corner_path = |off: f32, rad: f32| -> Vec<(f32, f32)> {
        let mut pts = vec![(reach + 1.0, off)];
        let cx = off + rad;
        let n = if rad > 0.0 { 16 } else { 0 };
        for i in 0..=n {
            let t = std::f32::consts::FRAC_PI_2 * i as f32 / n.max(1) as f32;
            pts.push((cx - rad * t.sin(), cx - rad * t.cos()));
        }
        pts.push((off, reach + 1.0));
        pts
    };
    for (sx, sy) in quadrants {
        let line: Vec<Pos2> = corner_path(hw, rk).into_iter().map(|(x, y)| at(sx * x, sy * y)).collect();
        painter.add(egui::Shape::line(line, Stroke::new(1.5, kerb)));
    }
    for pts in [[at(-far - 1.0, 0.0), at(reach + 1.0, 0.0)], [at(0.0, -far - 1.0), at(0.0, reach + 1.0)]] {
        painter.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.0, Color32::from_gray(if v.dark_mode { 110 } else { 170 })), 6.0, 5.0));
    }
    painter.text(at(reach - 0.5, -hw / 2.0), egui::Align2::RIGHT_CENTER, format!("{:.1} m", p.road), small.clone(), Color32::from_gray(235));

    let b0 = s + p.buildings;
    let b_rect = egui::Rect::from_two_pos(at(b0 + r * 0.3, b0 + r * 0.3), at(reach + 2.0, reach + 2.0));
    painter.rect_filled(b_rect, 0.0, building);

    if p.crossings {
        let stripe = if focus == Focus::Setback || focus == Focus::Crossings { on_asphalt_hot } else { crate::ui::diagram::marking_white() };
        for (along_x, sign) in [(false, 1.0f32), (false, -1.0), (true, 1.0), (true, -1.0)] {
            let pos = |a: f32, b: f32| if along_x { at(sign * b, a) } else { at(a, sign * b) };
            let mut x = -hw + 0.6;
            while x < hw - 0.3 {
                let (p1, p2) = (pos(x, c - 1.2), pos(x, c + 1.2));
                painter.line_segment([p1, p2], Stroke::new((0.5 * k).max(1.5), stripe.gamma_multiply(0.8)));
                x += 1.1;
            }
            let line = [pos(-s, c), pos(s, c)];
            painter.line_segment(line, Stroke::new(1.5, walk));
            for e in [-s, s] {
                painter.circle_filled(pos(e, c), 2.5, walk);
            }
            for kx in [-hw, hw] {
                painter.circle(pos(kx, c), 3.0, Color32::from_rgb(0xe8, 0x9a, 0x3c), Stroke::new(1.0, Color32::BLACK));
            }
            painter.circle(pos(0.0, c), 2.5, Color32::WHITE, Stroke::new(1.0, Color32::BLACK));
        }
    }

    for (sx, sy) in quadrants {
        let pts: Vec<Pos2> = corner_path(s, r).into_iter().map(|(x, y)| at(sx * x, sy * y)).collect();
        let st = if focus == Focus::Corner && (sx, sy) == (1.0, 1.0) { Stroke::new(3.0, hot) } else { Stroke::new(2.5, walk) };
        painter.add(egui::Shape::line(pts, st));
        let mut nodes = vec![(s + r, s), (s, s + r)];
        let chord = r * std::f32::consts::SQRT_2;
        if r > 0.0 && chord >= 3.0 {
            let inner = ((r * std::f32::consts::FRAC_PI_2 / 2.0) as usize).clamp(1, 3);
            for i in 1..=inner {
                let t = std::f32::consts::FRAC_PI_2 * i as f32 / (inner + 1) as f32;
                nodes.push((s + r - r * t.sin(), s + r - r * t.cos()));
            }
        }
        for (x, y) in nodes {
            painter.circle_filled(at(sx * x, sy * y), 2.5, walk);
        }
    }

    let dim = |a: Pos2, b: Pos2, label: String, f: Focus, side: egui::Align2| {
        let col = color_of(f);
        let width = if focus == f { 1.5 } else { 1.0 };
        painter.line_segment([a, b], Stroke::new(width, col));
        let d = (b - a).normalized();
        let n = Vec2::new(-d.y, d.x) * 3.5;
        for q in [a, b] {
            painter.line_segment([q - n, q + n], Stroke::new(width, col));
        }
        if label.is_empty() {
            return;
        }
        let mid = a + (b - a) / 2.0;
        let text_col = if focus == f { hot } else { v.text_color() };
        let g = painter.layout_no_wrap(label, small.clone(), text_col);
        let place = side.anchor_size(mid + Vec2::new(if side.x() == egui::Align::Min { 5.0 } else { -5.0 }, 0.0), g.size());
        painter.rect_filled(place.expand(1.5), 2.0, ground.gamma_multiply(0.85));
        painter.galley(place.min, g, text_col);
    };
    let x_dim = reach - 3.0;
    dim(at(x_dim, hw), at(x_dim, s), format!("{:.1} m", p.beyond), Focus::Beyond, egui::Align2::LEFT_CENTER);
    let x_b = x_dim - 2.5;
    dim(at(x_b, s), at(x_b, b0), format!("{:.1} m", p.buildings), Focus::Buildings, egui::Align2::RIGHT_CENTER);
    if p.crossings {
        let x_c = -hw - (p.beyond * 0.5).max(0.4);
        dim(at(x_c, hw), at(x_c, c), format!("{:.1} m", c - hw), Focus::Setback, egui::Align2::RIGHT_CENTER);
    }
    if r > 0.05 {
        let center = at(s + r, s + r);
        let t = std::f32::consts::FRAC_PI_4;
        let on_arc = at(s + r - r * t.sin(), s + r - r * t.cos());
        dim(center, on_arc, String::new(), Focus::Corner, egui::Align2::LEFT_CENTER);
    }
    let col = if focus == Focus::Corner { on_asphalt_hot } else { crate::ui::diagram::marking_white() };
    let label = if r > 0.05 { format!("r {r:.1} m") } else { "90°".to_string() };
    let t = std::f32::consts::FRAC_PI_4;
    let tip = at(s + r - r * t.sin(), s + r - r * t.cos()) + Vec2::new(-4.0, 4.0);
    let g = painter.layout_no_wrap(label, small.clone(), col);
    let place = egui::Align2::RIGHT_TOP.anchor_size(tip, g.size());
    painter.rect_filled(place.expand(1.5), 2.0, asphalt.gamma_multiply(0.9));
    painter.galley(place.min, g, col);
    ui.label(crate::theme::hint(&p.caption));
}
