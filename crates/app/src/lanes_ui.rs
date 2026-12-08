use eframe::egui::{self, Color32, Pos2, RichText, Sense, Shape, Stroke, Vec2};
use mapache_editor::module::{ConnectivityPanel, LanesPanel, PanelLane};
use mapache_editor::ActionCall;
use serde_json::json;

use crate::i18n::{tr, trc, trf};
use crate::icons;

const TURNS: &[(&str, &str, &str)] = &[
    ("reverse", "undo-2", "U-turn"),
    ("sharp_left", "move-down-left", "Sharp left"),
    ("left", "corner-up-left", "Left"),
    ("slight_left", "arrow-up-left", "Slight left"),
    ("through", "arrow-up", "Through"),
    ("slight_right", "arrow-up-right", "Slight right"),
    ("right", "corner-up-right", "Right"),
    ("sharp_right", "move-down-right", "Sharp right"),
    ("merge_to_left", "move-up-left", "Merge left"),
    ("merge_to_right", "move-up-right", "Merge right"),
    ("slide_left", "corner-left-up", "Shift left"),
    ("slide_right", "corner-right-up", "Shift right"),
];

const TURN_GRID: [[Option<&str>; 3]; 5] = [
    [Some("left"), Some("through"), Some("right")],
    [Some("sharp_left"), Some("reverse"), Some("sharp_right")],
    [Some("slight_left"), None, Some("slight_right")],
    [Some("merge_to_left"), None, Some("merge_to_right")],
    [Some("slide_left"), None, Some("slide_right")],
];

const PARKING: &[(&str, &str)] = &[("no", "None"), ("lane", "Lane"), ("street_side", "Bay"), ("half_on_kerb", "Half on curb"), ("on_kerb", "On curb")];

const RESTRICTION: &[(&str, &str)] = &[("no_parking", "No parking"), ("no_stopping", "No stopping"), ("no_standing", "No standing"), ("loading_only", "Loading only"), ("charging_only", "Charging only")];

const PARK_ACCESS: &[(&str, &str)] = &[("yes", "Anyone"), ("private", "Private"), ("no", "No one")];

const STANDING: &[(&str, &str)] = &[("parallel", "Parallel"), ("diagonal", "Diagonal"), ("perpendicular", "Perpendicular")];

const CYCLE: &[(&str, &str)] = &[("no", "None"), ("lane", "Lane"), ("track", "Track")];

pub fn turn_icon(t: &str) -> &'static str {
    TURNS.iter().find(|x| x.0 == t).map_or("circle-help", |x| x.1)
}

pub const ASPHALT: Color32 = Color32::from_rgb(51, 53, 57);
pub const BUS_RED: Color32 = Color32::from_rgb(0xa8, 0x32, 0x2c);
pub const BIKE_GREEN: Color32 = Color32::from_rgb(0x2f, 0x8a, 0x4a);

static COLOURS: std::sync::RwLock<(Color32, Color32)> = std::sync::RwLock::new((BUS_RED, BIKE_GREEN));

pub fn set_colours(bus: Color32, bike: Color32) {
    *COLOURS.write().unwrap_or_else(|e| e.into_inner()) = (bus, bike);
}

fn colours() -> (Color32, Color32) {
    *COLOURS.read().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Strip {
    Lane(&'static str, usize),
    Bike(usize, bool),
    Park(usize, u8, u8),
}

pub(crate) fn park_code(kind: Option<&str>, orientation: Option<&str>) -> Option<(u8, u8)> {
    let place = match kind? {
        "lane" | "shoulder" | "yes" => 0,
        "half_on_kerb" => 1,
        "street_side" => 2,
        "on_kerb" => 3,
        _ => return None,
    };
    let how = match orientation {
        Some("diagonal") => 1,
        Some("perpendicular") => 2,
        _ => 0,
    };
    Some((place, how))
}

pub(crate) fn parks_of(l: &mapache_mod_lanes::tags::Lanes) -> [Option<(u8, u8)>; 2] {
    [0, 1].map(|i| park_code(l.parking[i].kind.as_deref(), l.parking[i].orientation.as_deref()))
}

pub(crate) fn park_depth(how: u8) -> f32 {
    mapache_mod_lanes::tags::parking_depth([None, Some("diagonal"), Some("perpendicular")][how.min(2) as usize])
}

pub(crate) const BIKE_M: f32 = 1.5;

impl Strip {
    pub(crate) fn width(self, metres_of: &dyn Fn(&str, usize) -> Option<f32>, default_m: f32) -> f32 {
        match self {
            Strip::Lane(d, i) => metres_of(d, i).map_or(1.0, |m| m / default_m),
            Strip::Bike(..) => BIKE_M / default_m,
            Strip::Park(_, _, how) => park_depth(how) / default_m,
        }
    }
    fn dir(self) -> &'static str {
        match self {
            Strip::Lane(d, _) => d,
            Strip::Bike(..) => "bike",
            Strip::Park(..) => "park",
        }
    }
}

pub(crate) fn strips(oneway: i8, forward: usize, backward: usize, both_ways: u32, cycle: &[Option<String>; 2], park: [Option<(u8, u8)>; 2], left_hand: bool) -> Vec<Strip> {
    let bike = |s: usize| match cycle[s].as_deref() {
        Some("lane") => Some(Strip::Bike(s, false)),
        Some("track") => Some(Strip::Bike(s, true)),
        _ => None,
    };
    let against: Vec<Strip> = if oneway <= 0 { (0..backward).rev().map(|i| Strip::Lane("backward", i)).collect() } else { vec![] };
    let along: Vec<Strip> = if oneway >= 0 { (0..forward).map(|i| Strip::Lane("forward", i)).collect() } else { vec![] };
    let centre = (0..both_ways).map(|_| Strip::Lane("both_ways", 0));
    let mut v: Vec<Strip> = Vec::new();
    v.extend(park[0].map(|(p, h)| Strip::Park(0, p, h)));
    v.extend(bike(0));
    if left_hand {
        v.extend(along);
        v.extend(centre);
        v.extend(against);
    } else {
        v.extend(against);
        v.extend(centre);
        v.extend(along);
    }
    v.extend(bike(1));
    v.extend(park[1].map(|(p, h)| Strip::Park(1, p, h)));
    v
}

pub(crate) enum Mark {
    None,
    Dashed,
    White,
    Yellow,
}

pub(crate) fn mark(a: Option<Strip>, b: Option<Strip>) -> Mark {
    match (a, b) {
        (None, Some(Strip::Park(_, p, _))) | (Some(Strip::Park(_, p, _)), None) if p >= 2 => Mark::None,
        (Some(Strip::Park(..)), _) | (_, Some(Strip::Park(..))) => Mark::White,
        (Some(Strip::Bike(_, true)), Some(_)) | (Some(_), Some(Strip::Bike(_, true))) => Mark::None,
        (None, _) | (_, None) | (Some(Strip::Bike(..)), _) | (_, Some(Strip::Bike(..))) => Mark::White,
        (Some(x), Some(y)) if x.dir() == y.dir() && x.dir() != "both_ways" => Mark::Dashed,
        _ => Mark::Yellow,
    }
}

pub(crate) fn divider_lines(divider: Option<&str>, centre_lane: bool) -> Vec<(f32, bool)> {
    match divider.filter(|_| !centre_lane) {
        Some("no") => vec![],
        Some("dashed_line") => vec![(0.0, true)],
        Some("double_solid_line") => vec![(-1.1, false), (1.1, false)],
        _ => vec![(0.0, false)],
    }
}

fn may_change<'a>(from: Option<Strip>, to: Option<Strip>, change: impl Fn(&str, usize) -> Option<&'a str>) -> bool {
    match (from, to) {
        (Some(Strip::Lane(d, i)), Some(Strip::Lane(_, j))) => {
            let c = change(d, i).unwrap_or("");
            !(c == "no" || (i < j && c == "not_right") || (i > j && c == "not_left"))
        }
        _ => true,
    }
}

pub(crate) fn change_lines<'a>(a: Option<Strip>, b: Option<Strip>, change: impl Fn(&str, usize) -> Option<&'a str> + Copy) -> Vec<(f32, bool)> {
    match (may_change(a, b, change), may_change(b, a, change)) {
        (true, true) => vec![(0.0, true)],
        (false, false) => vec![(0.0, false)],
        (ab, ba) => vec![(-1.1, ab), (1.1, ba)],
    }
}

fn pick_key(way: &str) -> egui::Id {
    egui::Id::unique(("lanes_pick", way))
}

pub fn picked(ctx: &egui::Context, way: &str) -> Option<(String, usize)> {
    ctx.data(|d| d.get_temp(pick_key(way))).flatten()
}

pub fn set_picked(ctx: &egui::Context, way: &str, lane: Option<(String, usize)>) {
    ctx.data_mut(|d| d.insert_temp(pick_key(way), lane));
}

pub(crate) fn metres_in(l: &mapache_mod_lanes::tags::Lanes) -> impl Fn(&str, usize) -> Option<f32> + '_ {
    move |d, i| if d == "both_ways" { None } else { l.dir(d).get(i).and_then(|x| x.metres()) }
}

pub fn centre_shift(l: &mapache_mod_lanes::tags::Lanes, default_m: f32) -> f32 {
    let Some(pl) = l.placement else { return 0.0 };
    let (strips, edges) = laid(l, default_m);
    for (i, s) in strips.iter().enumerate() {
        let (x, w) = (edges[i], edges[i + 1] - edges[i]);
        if *s == Strip::Lane(pl.dir, pl.lane) {
            let (left, right) = if pl.dir == "backward" { (x + w, x) } else { (x, x + w) };
            let on = match pl.at {
                -1 => left,
                0 => x + w / 2.0,
                _ => right,
            };
            return -on;
        }
    }
    0.0
}

pub(crate) fn laid(l: &mapache_mod_lanes::tags::Lanes, default_m: f32) -> (Vec<Strip>, Vec<f32>) {
    let strips = strips(l.oneway, l.forward.len(), l.backward.len(), l.both_ways, &l.cycle, parks_of(l), l.left_hand);
    let m = metres_in(l);
    let widths: Vec<f32> = strips.iter().map(|s| s.width(&m, default_m) * default_m).collect();
    let mut edges = vec![-widths.iter().sum::<f32>() / 2.0];
    for w in &widths {
        edges.push(edges.last().unwrap() + w);
    }
    (strips, edges)
}

fn divider_at(strips: &[Strip], edges: &[f32]) -> Option<f32> {
    let span = |dir: &str| {
        strips.iter().enumerate().filter(|(_, s)| matches!(s, Strip::Lane(d, _) if *d == dir)).fold(None, |acc: Option<(f32, f32)>, (i, _)| {
            Some(acc.map_or((edges[i], edges[i + 1]), |(a, b)| (a.min(edges[i]), b.max(edges[i + 1]))))
        })
    };
    let (f, b) = (span("forward")?, span("backward")?);
    Some(if b.1 <= f.0 + 1e-3 { (b.1 + f.0) / 2.0 } else { (f.1 + b.0) / 2.0 })
}

fn centre_line(l: &mapache_mod_lanes::tags::Lanes, default_m: f32) -> Option<f32> {
    let (s, e) = laid(l, default_m);
    Some(divider_at(&s, &e)? + centre_shift(l, default_m))
}

fn placement_for(l: &mapache_mod_lanes::tags::Lanes, default_m: f32, target: f32) -> Option<(&'static str, usize, i8)> {
    let (strips, edges) = laid(l, default_m);
    let div = divider_at(&strips, &edges)?;
    for (k, s) in strips.iter().enumerate() {
        let Strip::Lane(dir, lane) = *s else { continue };
        if dir == "both_ways" {
            continue;
        }
        let (x, w) = (edges[k], edges[k + 1] - edges[k]);
        let (left, right) = if dir == "backward" { (x + w, x) } else { (x, x + w) };
        for (at, on) in [(-1i8, left), (0, x + w / 2.0), (1, right)] {
            if (div - on - target).abs() < 0.05 {
                return Some((dir, lane, at));
            }
        }
    }
    None
}

fn straight_centre(ds: &mapache_core::DataSet, way: &str) -> Option<(&'static str, usize, i8)> {
    use mapache_core::Prim;
    let w = ds.find_way(way.trim_start_matches('w').parse().ok()?)?;
    let mine = mapache_mod_lanes::tags::read(ds, w);
    let my_m = mapache_mod_lanes::lane_width(ds, w, mine.total());
    let now = centre_line(&mine, my_m)?;
    let nodes = &ds.way(w).nodes;
    for (end, first) in [(nodes[0], true), (*nodes.last()?, false)] {
        let others: Vec<_> = ds.ways_of(end).filter(|&o| o != w && ds.is_live(Prim::Way(o)) && mapache_mod_lanes::is_road(ds, o)).collect();
        let [o] = others[..] else { continue };
        let theirs = mapache_mod_lanes::tags::read(ds, o);
        if !theirs.tagged {
            continue;
        }
        let Some(c) = centre_line(&theirs, mapache_mod_lanes::lane_width(ds, o, theirs.total())) else { continue };
        let on = &ds.way(o).nodes;
        let same = if first { on.last() == Some(&end) } else { on.first() == Some(&end) };
        let target = if same { c } else { -c };
        if (now - target).abs() < 0.05 {
            continue;
        }
        if let Some(p) = placement_for(&mine, my_m, target) {
            return Some(p);
        }
    }
    None
}

pub(crate) const ZEBRA_M: f32 = 3.0;

pub const ZEBRA_NEAR_M: f32 = 25.0;

pub(crate) fn usual_cycle_dir(oneway: i8, left_hand: bool, side: usize) -> i8 {
    match oneway {
        0 => {
            let along_on_right = !left_hand;
            if (side == 1) == along_on_right { 1 } else { -1 }
        }
        o => o,
    }
}

const MODE_NAMES: [&str; 5] = ["Everyone", "Motor vehicles", "Lorries", "Taxis", "Bicycles"];

fn lane_of<'a>(p: &'a LanesPanel, dir: &str, i: usize) -> Option<&'a PanelLane> {
    match dir {
        "backward" => p.backward.get(i),
        "forward" => p.forward.get(i),
        _ => None,
    }
}

pub fn show(ui: &mut egui::Ui, p: &LanesPanel, ds: &mapache_core::DataSet, out: &mut Vec<ActionCall>) {
    let key = pick_key(&p.way);
    let mut pick: Option<(String, usize)> = ui.data(|d| d.get_temp(key)).flatten();
    let call = |dir: &str, k: &str, lane: Option<usize>, v: Option<String>| ActionCall::new(&p.action, json!({ "way": p.way, "direction": dir, "key": k, "lane": lane, "value": v }));

    let (nf, nb, nc) = if p.tagged { (p.forward.len(), p.backward.len(), p.both_ways) } else { (0, 0, 0) };
    let park = [0, 1].map(|i| park_code(p.parking[i].kind.as_deref(), p.parking[i].orientation.as_deref()));
    let strips = strips(p.oneway, nf, nb, nc, &p.cycle, park, p.left_hand);
    if p.tagged && nf + nb + nc as usize == 0 {
        ui.label(crate::theme::hint(tr("No lanes marked (lanes=0).")));
    } else if p.tagged {
        ui.label(crate::theme::hint(tr("Click a lane to give it its arrows.")));
    } else {
        ui.label(crate::theme::hint(tr("Not mapped yet: set how many lanes it has below.")));
    }
    if p.left_hand {
        ui.label(crate::theme::hint(tr("Traffic drives on the left here.")));
    }
    let w = ui.available_width();
    let h = 96.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, crate::ui::diagram::asphalt(ui));
    let metres_of = |d: &str, i: usize| lane_of(p, d, i).and_then(|l| l.width);
    let unit = rect.width() / strips.iter().map(|s| s.width(&metres_of, p.lane_width)).sum::<f32>().max(1.0);
    let white = crate::ui::diagram::marking_white();
    let yellow = crate::ui::diagram::marking_yellow();
    let mut x = rect.left();
    for (k, strip) in strips.iter().enumerate() {
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(unit * strip.width(&metres_of, p.lane_width), h));
        x = r.right();
        let line = [egui::pos2(r.left(), r.top() + 4.0), egui::pos2(r.left(), r.bottom() - 4.0)];
        match mark(k.checked_sub(1).map(|j| strips[j]), Some(*strip)) {
            _ if k == 0 => {}
            Mark::Dashed => {
                for (dx, dashed) in change_lines(k.checked_sub(1).map(|j| strips[j]), Some(*strip), |d, i| lane_of(p, d, i).map(|l| l.change.as_str())) {
                    let line = line.map(|q| q + Vec2::new(dx * 2.0, 0.0));
                    if dashed {
                        painter.extend(Shape::dashed_line(&line, Stroke::new(1.5, white), 8.0, 6.0));
                    } else {
                        painter.line_segment(line, Stroke::new(1.5, white));
                    }
                }
            }
            Mark::White => {
                painter.line_segment(line, Stroke::new(1.5, white));
            }
            Mark::Yellow => {
                for (dx, dashed) in divider_lines(p.divider.as_deref(), p.both_ways > 0) {
                    let line = line.map(|q| q + Vec2::new(dx * 2.0, 0.0));
                    if dashed {
                        painter.extend(Shape::dashed_line(&line, Stroke::new(2.0, yellow), 8.0, 6.0));
                    } else {
                        painter.line_segment(line, Stroke::new(2.0, yellow));
                    }
                }
            }
            Mark::None => {}
        }
        if let Strip::Park(side, place, how) = *strip {
            painter.rect_filled(r, 0.0, if place == 3 { Color32::from_gray(88) } else { Color32::from_gray(70) });
            let n = (h / 12.0) as i32;
            for i in 1..n {
                let y = r.top() + h * i as f32 / n as f32;
                let slant = if how == 1 { r.width() * 0.5 } else { 0.0 };
                painter.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y - slant)], Stroke::new(1.0, Color32::from_white_alpha(120)));
            }
            painter.text(r.center(), egui::Align2::CENTER_CENTER, "P", egui::FontId::proportional((r.width() * 0.6).clamp(9.0, 16.0)), white);
            let tip = if side == 0 { tr("Parking on the left") } else { tr("Parking on the right") };
            ui.interact(r, ui.scope_id().with(("park", k)), Sense::hover()).on_hover_text(tip);
            continue;
        }
        let Strip::Lane(dir, index) = *strip else {
            let Strip::Bike(side, track) = *strip else { unreachable!() };
            let g = if track { r.shrink2(Vec2::new(3.0, 0.0)) } else { r };
            painter.rect_filled(g, 2.0, colours().1.gamma_multiply(0.75));
            let font = egui::FontId::proportional((r.width() * 0.7).min(18.0));
            painter.text(r.center(), egui::Align2::CENTER_CENTER, icons::icon("bike"), font, white);
            let tip = match (side, track) {
                (0, false) => tr("Bike lane on the left"),
                (0, true) => tr("Bike track on the left"),
                (_, false) => tr("Bike lane on the right"),
                (_, true) => tr("Bike track on the right"),
            };
            ui.interact(r, ui.scope_id().with(("bike", k)), Sense::hover()).on_hover_text(tip);
            continue;
        };
        let lane = lane_of(p, dir, index);
        if lane.is_some_and(|l| l.bus) {
            painter.rect_filled(r.shrink2(Vec2::new(1.0, 0.0)), 0.0, colours().0.gamma_multiply(0.8));
            painter.text(egui::pos2(r.center().x, r.top() + 10.0), egui::Align2::CENTER_CENTER, "BUS", egui::FontId::proportional(10.0), white);
        }
        let resp = ui.interact(r, ui.scope_id().with(("lane", k)), Sense::click());
        let picked = pick.as_ref().is_some_and(|(d, i)| d == dir && *i == index);
        if picked {
            painter.rect_stroke(r.shrink(2.0), 3.0, Stroke::new(2.0, crate::ui::diagram::selection_on_dark()), egui::StrokeKind::Inside);
        } else if resp.hovered() {
            painter.rect_filled(r.shrink(2.0), 3.0, Color32::from_white_alpha(14));
        }
        let down = dir == "backward";
        let mut names: Vec<&str> = if dir == "both_ways" { vec!["arrow-up-down"] } else { lane.map(|l| l.turns.iter().map(|t| turn_icon(t)).collect()).unwrap_or_default() };
        if down {
            names.reverse();
        }
        let size = if names.len() > 2 { 15.0 } else { 20.0 };
        let font = egui::FontId::proportional(size);
        let total = names.len() as f32 * size;
        for (j, name) in names.iter().enumerate() {
            let g = painter.layout_no_wrap(icons::icon(name), font.clone(), white);
            let c = egui::pos2(r.center().x - total / 2.0 + size * (j as f32 + 0.5), r.center().y);
            if down {
                painter.add(crate::theme::turned(g, c, std::f32::consts::PI, white));
            } else {
                painter.galley(c - g.size() / 2.0, g, white);
            }
        }
        if names.is_empty() {
            painter.circle_filled(r.center(), 2.0, Color32::from_white_alpha(90));
        }
        if lane.is_some_and(|l| l.access.iter().any(|v| !v.is_empty())) {
            painter.text(egui::pos2(r.center().x, r.bottom() - 10.0), egui::Align2::CENTER_CENTER, icons::icon("shield-alert"), egui::FontId::proportional(12.0), white);
        }
        let tip = match dir {
            "both_ways" => tr("Center lane, both ways").to_string(),
            "backward" => trf("Lane {n} against the way", &[("n", &(index + 1))]),
            _ => trf("Lane {n} along the way", &[("n", &(index + 1))]),
        };
        if resp.on_hover_text(tip).clicked() && dir != "both_ways" {
            pick = if picked { None } else { Some((dir.to_string(), index)) };
        }
    }

    let unset = !p.tagged;
    let stepper = |ui: &mut egui::Ui, label: &str, dir: &str, n: usize, out: &mut Vec<ActionCall>| {
        ui.label(label);
        let id = egui::Id::unique(("lanes_count", p.way.as_str(), dir));
        let mut v: i64 = ui.data(|d| d.get_temp(id)).unwrap_or(n as i64);
        let not_set = tr("not set");
        let r = ui.add(crate::theme::Number::new(&mut v).range(0..=mapache_mod_lanes::tools::MAX as i64).speed(0.05).formatter(move |x, _| if unset && x == 0.0 { not_set.to_string() } else { format!("{}", x as i64) }));
        if r.dragged() {
            ui.data_mut(|d| d.insert_temp(id, v));
        } else {
            ui.data_mut(|d| d.remove::<i64>(id));
            if (r.changed() || r.drag_stopped()) && v != n as i64 {
                out.push(call(dir, "count", None, Some(v.to_string())));
            }
        }
        ui.end_row();
    };
    let bike = |ui: &mut egui::Ui, label: &str, side: usize, out: &mut Vec<ActionCall>| {
        ui.label(label);
        let now = p.cycle[side].as_deref();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = crate::theme::space::XS;
            for (v, name) in CYCLE {
                let on = now == Some(*v);
                if ui.add(egui::Button::selectable(on, tr(name))).clicked() {
                    let value = (!on).then(|| v.to_string());
                    let side = if side == 0 { "left" } else { "right" };
                    out.push(ActionCall::new(&p.action, json!({ "way": p.way, "key": "cycle", "side": side, "value": value })));
                }
            }
            if let Some(other) = now.filter(|v| !CYCLE.iter().any(|c| c.0 == *v)) {
                ui.label(RichText::new(other).monospace());
            }
        });
        ui.end_row();
        if matches!(now, Some("lane" | "track")) {
            let usual = usual_cycle_dir(p.oneway, p.left_hand, side);
            let shown = match p.cycle_oneway[side] {
                None => 1,
                Some(0) => 0,
                Some(v) if v == usual => 1,
                Some(_) => -1,
            };
            ui.label("");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = crate::theme::space::XS;
                for (v, name, value) in [(1, "With traffic", None), (-1, "Against traffic", Some(-usual)), (0, "Both ways", Some(0))] {
                    if ui.add(egui::Button::selectable(shown == v, tr(name))).clicked() && shown != v {
                        let side = if side == 0 { "left" } else { "right" };
                        out.push(ActionCall::new(&p.action, json!({ "way": p.way, "key": "cycle_oneway", "side": side, "value": value.map(|x: i8| x.to_string()) })));
                    }
                }
            });
            ui.end_row();
        }
    };
    let lane_picked = p.tagged && pick.as_ref().is_some_and(|(d, i)| lane_of(p, d, *i).is_some());
    if !lane_picked {
        ui.add_space(crate::theme::space::S);
        egui::Grid::new(("lanes_counts", p.way.as_str())).num_columns(2).show(ui, |ui| {
            match p.oneway {
                1 => stepper(ui, tr("Lanes"), "forward", nf, out),
                -1 => stepper(ui, tr("Lanes"), "backward", nb, out),
                _ => {
                    stepper(ui, tr("Along the way"), "forward", nf, out);
                    stepper(ui, tr("Against the way"), "backward", nb, out);
                }
            }
            bike(ui, tr("Bike lane, left"), 0, out);
            bike(ui, tr("Bike lane, right"), 1, out);
            for (side, label) in [(0, tr("Parking, left")), (1, tr("Parking, right"))] {
                let (kind, how) = (p.parking[side].kind.as_deref(), p.parking[side].orientation.as_deref());
                let name = if side == 0 { "left" } else { "right" };
                let set = |key: &str, value: Option<&str>| ActionCall::new(&p.action, json!({ "way": p.way, "key": key, "side": name, "value": value }));
                ui.label(label);
                let shown = match kind {
                    None => "—".to_string(),
                    Some(k) => PARKING.iter().find(|c| c.0 == k).map_or(k.to_string(), |c| tr(c.1).to_string()),
                };
                let mut pick = kind.map(str::to_string);
                egui::ComboBox::from_id_salt(("lanes_parking", side)).selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, None, "—");
                    for (v, n) in PARKING {
                        ui.selectable_value(&mut pick, Some(v.to_string()), tr(n));
                    }
                });
                if pick.as_deref() != kind {
                    out.push(set("parking", pick.as_deref()));
                }
                ui.end_row();
                if park_code(kind, how).is_some() {
                    ui.label("");
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = crate::theme::space::XS;
                        for (v, n) in STANDING {
                            let on = how.unwrap_or("parallel") == *v;
                            if ui.add(egui::Button::selectable(on, tr(n))).clicked() && !on {
                                out.push(set("parking_orientation", Some(v)));
                            }
                        }
                    });
                    ui.end_row();
                }
                if kind.is_some() {
                    let pk = &p.parking[side];
                    let combo = |ui: &mut egui::Ui, id: &str, now: Option<&str>, options: &[(&str, &str)]| -> Option<Option<String>> {
                        let shown = match now {
                            None => "—".to_string(),
                            Some(v) => options.iter().find(|c| c.0 == v).map_or(v.to_string(), |c| tr(c.1).to_string()),
                        };
                        let mut pick = now.map(str::to_string);
                        egui::ComboBox::from_id_salt((id, side)).selected_text(shown).show_ui(ui, |ui| {
                            ui.selectable_value(&mut pick, None, "—");
                            for (v, n) in options {
                                ui.selectable_value(&mut pick, Some(v.to_string()), tr(n));
                            }
                        });
                        (pick.as_deref() != now).then_some(pick)
                    };
                    ui.label(crate::theme::hint(tr("Restriction")));
                    if let Some(v) = combo(ui, "lanes_park_restriction", pk.restriction.as_deref(), RESTRICTION) {
                        out.push(set("parking_restriction", v.as_deref()));
                    }
                    ui.end_row();
                    if park_code(kind, how).is_some() {
                        ui.label(crate::theme::hint(tr("Fee")));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = crate::theme::space::XS;
                            for (v, n) in [("no", "Free"), ("yes", "Paid")] {
                                let on = pk.fee.as_deref() == Some(v);
                                if ui.add(egui::Button::selectable(on, tr(n))).clicked() {
                                    out.push(set("parking_fee", (!on).then_some(v)));
                                }
                            }
                        });
                        ui.end_row();
                        ui.label(crate::theme::hint(tr("Max stay")));
                        let key = egui::Id::unique(("lanes_maxstay", p.way.as_str(), side));
                        let now = pk.maxstay.clone().unwrap_or_default();
                        let width = crate::theme::ROW * 6.0;
                        if let Some(v) = crate::theme::commit_field(ui, key, &now, |ui, buf| ui.add(egui::TextEdit::singleline(buf).hint_text(tr("e.g. 2 hours")).desired_width(width))) {
                            out.push(set("parking_maxstay", (!v.is_empty()).then_some(v.as_str())));
                        }
                        ui.end_row();
                        ui.label(crate::theme::hint(tr("Who")));
                        if let Some(v) = combo(ui, "lanes_park_access", pk.access.as_deref(), PARK_ACCESS) {
                            out.push(set("parking_access", v.as_deref()));
                        }
                        ui.end_row();
                    }
                }
            }
        });
        if p.oneway == 0 && p.tagged {
            let mut centre = p.both_ways > 0;
            if ui.checkbox(&mut centre, tr("Center turn lane")).changed() {
                out.push(call("both_ways", "count", None, Some(if centre { "1" } else { "0" }.into())));
            }
            if !centre {
                ui.horizontal(|ui| {
                    ui.label(tr("Center line")).on_hover_text("divider");
                    let names = [("no", trc("centre line", "None")), ("dashed_line", trc("centre line", "Dashed")), ("solid_line", trc("centre line", "Solid")), ("double_solid_line", trc("centre line", "Double solid"))];
                    let now = p.divider.as_deref();
                    let shown = now.map_or("—".to_string(), |v| names.iter().find(|n| n.0 == v).map_or(v.to_string(), |n| n.1.to_string()));
                    let mut pick = now.map(str::to_string);
                    egui::ComboBox::from_id_salt(("lanes_divider", p.way.as_str())).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut pick, None, "—");
                        for (v, n) in &names {
                            ui.selectable_value(&mut pick, Some(v.to_string()), *n);
                        }
                    });
                    if pick.as_deref() != now {
                        out.push(call("forward", "divider", None, pick));
                    }
                });
            }
        }
        if p.tagged {
            let ats = [(-1i8, "left_of", trc("placement", "Left edge")), (0, "middle_of", trc("placement", "Middle")), (1, "right_of", trc("placement", "Right edge"))];
            let lane_name = |dir: &str, i: usize| if dir == "backward" { trf("Lane {n} against the way", &[("n", &(i + 1))]) } else { trf("Lane {n} along the way", &[("n", &(i + 1))]) };
            let now = p.placement.as_ref().map(|(d, i, at)| (d.clone(), *i, *at));
            let name = |x: &Option<(String, usize, i8)>| match x {
                None => tr("Middle of the road").to_string(),
                Some((d, i, at)) => format!("{} · {}", ats.iter().find(|a| a.0 == *at).map_or("", |a| a.2), lane_name(d, *i)),
            };
            ui.horizontal(|ui| {
                ui.label(tr("The way runs along")).on_hover_text("placement");
                let mut pick = now.clone();
                egui::ComboBox::from_id_salt(("lanes_placement", p.way.as_str())).selected_text(name(&now)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, None, name(&None));
                    let dirs: &[&str] = match p.oneway {
                        0 => &["forward", "backward"],
                        1 => &["forward"],
                        _ => &["backward"],
                    };
                    for &d in dirs {
                        for i in 0..if d == "backward" { p.backward.len() } else { p.forward.len() } {
                            for at in [-1i8, 0, 1] {
                                let v = Some((d.to_string(), i, at));
                                let label = name(&v);
                                ui.selectable_value(&mut pick, v, label);
                            }
                        }
                    }
                });
                if pick != now {
                    let value = pick.as_ref().map(|(_, _, at)| ats.iter().find(|a| a.0 == *at).map_or("middle_of", |a| a.1).to_string());
                    let (d, i) = pick.as_ref().map_or(("forward".to_string(), None), |(d, i, _)| (d.clone(), Some(*i)));
                    out.push(call(&d, "placement", i, value));
                }
            });
            if let Some((d, i, at)) = straight_centre(ds, &p.way) {
                let value = ats.iter().find(|a| a.0 == at).map_or("middle_of", |a| a.1).to_string();
                let tip = trf("Sets where its way runs ({place}) so its center line meets the next road's", &[("place", &name(&Some((d.to_string(), i, at))))]);
                if ui.button(icons::with("align-center-vertical", tr("Keep the center line straight"))).on_hover_text(tip).clicked() {
                    out.push(call(d, "placement", Some(i), Some(value)));
                }
            }
        }
    }

    let lane = pick.as_ref().filter(|_| p.tagged).and_then(|(d, i)| lane_of(p, d, *i).map(|l| (d.clone(), *i, l)));
    match lane {
        Some((dir, i, lane)) => {
            ui.add_space(crate::theme::space::S);
            let mut back = false;
            crate::theme::block_frame(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if ui.button(icons::with("arrow-left", tr("Whole road"))).on_hover_text(tr("Back to what belongs to the whole road")).clicked() {
                    back = true;
                }
                let which = if dir == "backward" { trf("Lane {n} against the way (from the left as driven)", &[("n", &(i + 1))]) } else { trf("Lane {n} along the way (from the left as driven)", &[("n", &(i + 1))]) };
                ui.label(RichText::new(which).strong());
                let mut bus = lane.bus;
                if ui.checkbox(&mut bus, tr("Bus lane")).changed() {
                    out.push(call(&dir, "bus", Some(i), Some(if bus { "yes" } else { "no" }.into())));
                }
                ui.horizontal(|ui| {
                    ui.label(tr("Width"));
                    let now = lane.width.unwrap_or(p.lane_width);
                    let step = |m: f32| Some(format!("{}", ((m * 4.0).round() / 4.0).clamp(1.0, 8.0)));
                    if ui.add_enabled(now > 1.0, egui::Button::new(icons::icon("minus"))).clicked() {
                        out.push(call(&dir, "width", Some(i), step(now - 0.25)));
                    }
                    let text = trf("{m} m", &[("m", &format!("{:.2}", now))]);
                    ui.label(if lane.width.is_some() { RichText::new(text).strong() } else { RichText::new(text).weak() });
                    if ui.add_enabled(now < 8.0, egui::Button::new(icons::icon("plus"))).clicked() {
                        out.push(call(&dir, "width", Some(i), step(now + 0.25)));
                    }
                    if lane.width.is_some() && crate::theme::icon_button(ui, "x").on_hover_text(tr("Width not said")).clicked() {
                        out.push(call(&dir, "width", Some(i), None));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Change lanes"));
                    let (mut left, mut right) = (!matches!(lane.change.as_str(), "no" | "not_left"), !matches!(lane.change.as_str(), "no" | "not_right"));
                    let before = (left, right);
                    ui.checkbox(&mut left, trc("lane change", "To the left"));
                    ui.checkbox(&mut right, trc("lane change", "To the right"));
                    if (left, right) != before {
                        let v = match (left, right) {
                            (true, true) => "yes",
                            (false, false) => "no",
                            (true, false) => "not_right",
                            (false, true) => "not_left",
                        };
                        out.push(call(&dir, "change", Some(i), Some(v.into())));
                    }
                });
                let turns = &lane.turns;
                egui::Grid::new(("lane_turns", p.way.as_str(), dir.as_str(), i)).num_columns(3).spacing([crate::theme::space::S, crate::theme::space::XS]).show(ui, |ui| {
                    for row in TURN_GRID {
                        for cell in row {
                            let Some((t, icon, name)) = cell.and_then(|v| TURNS.iter().find(|x| x.0 == v)) else {
                                ui.label("");
                                continue;
                            };
                            let on = turns.iter().any(|x| x == t);
                            if ui.add(egui::Button::selectable(on, icons::with(icon, tr(name)))).clicked() {
                                let mut next: Vec<String> = turns.iter().filter(|x| x != t).cloned().collect();
                                if !on {
                                    next.push(t.to_string());
                                }
                                out.push(call(&dir, "turns", Some(i), (!next.is_empty()).then(|| next.join(";"))));
                            }
                        }
                        ui.end_row();
                    }
                });
                if ui.add_enabled(!turns.is_empty(), egui::Button::new(icons::with("x", tr("No arrows")))).clicked() {
                    out.push(call(&dir, "turns", Some(i), None));
                }
                let said = lane.access.iter().filter(|v| !v.is_empty()).count();
                if crate::theme::collapsible_with(ui, "lanes.access", tr("Who can use it"), (said > 0).then_some(said), said > 0, |_| {}) {
                    egui::Grid::new(("lanes_access", p.way.as_str(), dir.as_str(), i)).num_columns(2).show(ui, |ui| {
                        for (m, mode) in mapache_mod_lanes::tags::MODES.iter().enumerate() {
                            ui.label(tr(MODE_NAMES[m])).on_hover_text(format!("{mode}:lanes"));
                            let now = lane.access.get(m).map(String::as_str).unwrap_or("");
                            let mut pick = now.to_string();
                            egui::ComboBox::from_id_salt(("lane_access", m)).selected_text(if now.is_empty() { "—".to_string() } else { now.to_string() }).show_ui(ui, |ui| {
                                ui.selectable_value(&mut pick, String::new(), "—");
                                for v in mapache_mod_lanes::tags::ACCESS_VALUES {
                                    ui.selectable_value(&mut pick, v.to_string(), *v);
                                }
                            });
                            if pick != now {
                                out.push(ActionCall::new(&p.action, json!({ "way": p.way, "direction": dir, "key": "access", "mode": mode, "lane": i, "value": (!pick.is_empty()).then_some(pick) })));
                            }
                            ui.end_row();
                        }
                    });
                }
            });
            if back {
                pick = None;
            }
        }
        None => pick = None,
    }
    ui.data_mut(|d| d.insert_temp(key, pick));
}

pub(crate) fn turned(painter: &egui::Painter, text: String, c: Pos2, travel: Vec2, size: f32, color: Color32) -> Shape {
    crate::theme::turned(painter.layout_no_wrap(text, egui::FontId::proportional(size), color), c, travel.x.atan2(-travel.y), color)
}

pub fn show_connectivity(ui: &mut egui::Ui, c: &ConnectivityPanel, out: &mut Vec<ActionCall>) {
    use mapache_mod_lanes::connectivity::{format, parse, LaneId, Links};
    if c.through > 0 {
        ui.label(crate::theme::hint(tr("A road goes through the junction. Split it here to connect its lanes.")));
        if ui.button(icons::with("scissors", tr("Split the roads here"))).clicked() {
            out.push(ActionCall::new("tool.lanes_split_junction", json!({ "node": c.node })));
        }
    }
    let ins: Vec<usize> = (0..c.arms.len()).filter(|&i| c.arms[i].lanes_in > 0).collect();
    if ins.is_empty() {
        ui.label(crate::theme::hint(tr("No lanes come into this junction.")));
        return;
    }
    let key = egui::Id::unique(("lanes_conn_from", c.node.as_str()));
    let lane_key = egui::Id::unique(("lanes_conn_lane", c.node.as_str()));
    let mut from: usize = ui.data(|d| d.get_temp(key)).filter(|i| ins.contains(i)).unwrap_or(ins[0]);
    let mut lane: Option<LaneId> = ui.data(|d| d.get_temp(lane_key)).flatten();
    ui.label(crate::theme::hint(tr("Click the road you come in on, one of its lanes, then the lanes it goes on to.")));

    let w = ui.available_width();
    let h = w.min(300.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let p = ui.painter_at(rect);
    let mid = rect.center();
    let big = c.arms.iter().map(|a| a.width).fold(1.0, f32::max);
    let r_out = (h.min(w) / 2.0 - 20.0).max(60.0);
    let lw = (r_out / (big + 4.0)).clamp(9.0, 16.0);
    let r_in = (c.arms.iter().map(|a| a.width * lw / 2.0).fold(0.0, f32::max) + 6.0).min(r_out * 0.6);
    let road = crate::ui::diagram::asphalt(ui);
    let white = crate::ui::diagram::marking_white();
    let yellow = crate::ui::diagram::marking_yellow();
    let blue = Color32::from_rgb(0x4a, 0x90, 0xd9);
    let geo = |a: &mapache_editor::module::ConnArm| {
        let d = Vec2::new(a.dir[0], -a.dir[1]).normalized();
        (d, Vec2::new(-d.y, d.x))
    };
    let mouth = |a: &mapache_editor::module::ConnArm, x: f32| {
        let (d, r) = geo(a);
        mid + d * (r_in + lw * 0.7) + r * x * lw
    };
    p.circle_filled(mid, r_in, road);
    for a in &c.arms {
        let (d, r) = geo(a);
        let half = a.width * lw / 2.0;
        p.add(Shape::convex_polygon(vec![mid + r * half, mid + d * r_out + r * half, mid + d * r_out - r * half, mid - r * half], road, Stroke::NONE));
        let mut lanes: Vec<(f32, bool)> = a.x_in.iter().map(|&x| (x, true)).chain(a.x_out.iter().map(|&x| (x, false))).collect();
        lanes.sort_by(|x, y| x.0.total_cmp(&y.0));
        let line = |x: f32| [mid + d * (r_in + 2.0) + r * x * lw, mid + d * r_out + r * x * lw];
        for e in [-a.width / 2.0, a.width / 2.0] {
            p.line_segment(line(e), Stroke::new(1.0, white));
        }
        for pair in lanes.windows(2) {
            let x = (pair[0].0 + pair[1].0) / 2.0;
            if pair[0].1 == pair[1].1 && (pair[1].0 - pair[0].0 - 1.0).abs() < 0.01 {
                p.extend(Shape::dashed_line(&line(x), Stroke::new(1.0, white), 5.0, 4.0));
            } else {
                p.line_segment(line(x), Stroke::new(1.5, yellow));
            }
        }
        for (i, &x) in a.x_in.iter().enumerate() {
            let names: Vec<&str> = a.turns_in.get(i).map(|t| t.iter().map(|t| turn_icon(t)).collect()).unwrap_or_default();
            let at = mid + d * (r_in + lw * 2.4) + r * x * lw;
            let size = (lw * 0.9 / names.len().max(1) as f32).max(7.0);
            for (j, name) in names.iter().enumerate() {
                let across = (j as f32 + 0.5 - names.len() as f32 / 2.0) * size;
                p.add(turned(&p, icons::icon(name), at - r * across, -d, size, white.gamma_multiply(0.85)));
            }
        }
        let name = crate::theme::ellipsize(&a.label, 22);
        let galley = p.layout_no_wrap(name, egui::FontId::proportional(crate::theme::size::SMALL), ui.visuals().text_color());
        let at = mid + d * (r_out + 6.0);
        let size = galley.size();
        let min = (at - size / 2.0 + d * size.length() * 0.3).clamp(rect.min, rect.max - size);
        p.rect_filled(egui::Rect::from_min_size(min, size).expand(2.0), 3.0, ui.visuals().extreme_bg_color.gamma_multiply(0.85));
        p.galley(min, galley, ui.visuals().text_color());
    }
    let a = &c.arms[from];
    let value_to = |b: &mapache_editor::module::ConnArm| c.links.iter().find(|(f, t, _)| *f == a.way && *t == b.way).map(|x| x.2.clone());
    let x_of = |arm: &mapache_editor::module::ConnArm, id: LaneId, incoming: bool| match id {
        LaneId::Bw => arm.x_bw,
        LaneId::N(k) => if incoming { arm.x_in.get(k as usize - 1).copied() } else { arm.x_out.get(k as usize - 1).copied() },
    };
    let (da, _) = geo(a);
    for b in c.arms.iter().filter(|b| b.way != a.way) {
        let (db, _) = geo(b);
        let links: Links = value_to(b).and_then(|v| parse(&v).ok()).unwrap_or_default();
        for (f, tos) in &links {
            let Some(xf) = x_of(a, *f, true) else { continue };
            for (t, optional) in tos {
                let Some(xt) = x_of(b, *t, false) else { continue };
                let (s, e) = (mouth(a, xf), mouth(b, xt));
                let k = s.distance(e) * 0.45;
                let curve = egui::epaint::CubicBezierShape::from_points_stroke([s, s - da * k, e - db * k, e], false, Color32::TRANSPARENT, Stroke::NONE);
                let pts: Vec<Pos2> = (0..=20).map(|i| curve.sample(i as f32 / 20.0)).collect();
                let on = lane.is_none() || lane == Some(*f);
                let stroke = Stroke::new(if on { 2.5 } else { 1.5 }, blue.gamma_multiply(if on { 1.0 } else { 0.35 }));
                if *optional {
                    p.extend(Shape::dashed_line(&pts, stroke, 5.0, 4.0));
                } else {
                    p.line(pts, stroke);
                }
            }
        }
    }
    let mut spots: Vec<(Pos2, usize, LaneId, bool)> = Vec::new();
    for (i, b) in c.arms.iter().enumerate() {
        let incoming = i == from;
        let ids: Vec<(LaneId, f32)> = if incoming {
            b.x_in.iter().enumerate().map(|(k, &x)| (LaneId::N(k as u32 + 1), x)).chain(b.x_bw.map(|x| (LaneId::Bw, x))).collect()
        } else {
            b.x_out.iter().enumerate().map(|(k, &x)| (LaneId::N(k as u32 + 1), x)).chain(b.x_bw.map(|x| (LaneId::Bw, x))).collect()
        };
        for (id, x) in ids {
            spots.push((mouth(b, x), i, id, incoming));
        }
    }
    let rad = (lw * 0.45).max(6.0);
    let hover = resp.hover_pos();
    let mut order: Vec<&(Pos2, usize, LaneId, bool)> = spots.iter().collect();
    order.sort_by_key(|s| s.3 && lane == Some(s.2));
    for &&(at, i, id, incoming) in &order {
        let picked = incoming && lane == Some(id);
        let linked = !incoming && lane.is_some_and(|f| value_to(&c.arms[i]).and_then(|v| parse(&v).ok()).is_some_and(|l| l.iter().any(|(x, tos)| *x == f && tos.iter().any(|(t, _)| *t == id))));
        let hovered = hover.is_some_and(|h| h.distance(at) <= rad + 2.0);
        let text = match id {
            LaneId::Bw => "↕".to_string(),
            LaneId::N(k) => k.to_string(),
        };
        let r = if picked { rad * 1.2 } else { rad };
        let (fill, ink) = if picked {
            (Color32::from_rgb(0xff, 0xd0, 0x40), Color32::BLACK)
        } else if incoming {
            (white, Color32::BLACK)
        } else if linked {
            (blue, Color32::WHITE)
        } else {
            (Color32::from_gray(40), white)
        };
        if picked {
            p.circle_filled(at, r + 3.0, Color32::from_gray(30));
            p.circle_stroke(at, r + 3.0, Stroke::new(2.0, Color32::from_rgb(0xff, 0xd0, 0x40)));
        }
        p.circle_filled(at, r, fill);
        let ring = if picked || !incoming {
            white
        } else if hovered {
            crate::ui::diagram::focus_on_dark()
        } else {
            Color32::from_gray(30)
        };
        p.circle_stroke(at, r, Stroke::new(if hovered { 2.0 } else { 1.0 }, ring));
        let font = egui::FontId::new((r * 1.35).min(if picked { 17.0 } else { 13.0 }), egui::FontFamily::Proportional);
        p.text(at, egui::Align2::CENTER_CENTER, text, font, ink);
    }
    if let Some(at) = resp.clicked().then(|| resp.interact_pointer_pos()).flatten() {
        match spots.iter().find(|s| s.0.distance(at) <= rad + 3.0) {
            Some(&(_, _, id, true)) => lane = if lane == Some(id) { None } else { Some(id) },
            Some(&(_, i, id, false)) => {
                if let Some(f) = lane {
                    let b = &c.arms[i];
                    let links: Links = value_to(b).and_then(|v| parse(&v).ok()).unwrap_or_default();
                    let now = links.iter().find(|(x, _)| *x == f).and_then(|(_, tos)| tos.iter().find(|(y, _)| *y == id)).map(|(_, o)| *o);
                    let mut next = links.clone();
                    let entry = match next.iter().position(|(x, _)| *x == f) {
                        Some(k) => k,
                        None => {
                            next.push((f, Vec::new()));
                            next.len() - 1
                        }
                    };
                    next[entry].1.retain(|(y, _)| *y != id);
                    match now {
                        None => next[entry].1.push((id, false)),
                        Some(false) => next[entry].1.push((id, true)),
                        Some(true) => {}
                    }
                    let v = format(&next);
                    out.push(ActionCall::new(&c.action, json!({ "node": c.node, "from": a.way, "to": b.way, "value": (!v.is_empty()).then_some(v) })));
                }
            }
            None if at.distance(mid) > r_in => {
                let v = at - mid;
                if let Some(i) = ins.iter().copied().max_by(|&x, &y| geo(&c.arms[x]).0.dot(v).total_cmp(&geo(&c.arms[y]).0.dot(v)))
                    && i != from
                {
                    from = i;
                    lane = None;
                }
            }
            None => {}
        }
    }
    if !ins.contains(&from) {
        from = ins[0];
    }
    ui.data_mut(|d| {
        d.insert_temp(key, from);
        d.insert_temp(lane_key, lane);
    });

    let a = &c.arms[from];
    ui.label(RichText::new(trf("Coming in on {road}", &[("road", &a.label)])).strong());
    match lane {
        Some(LaneId::N(k)) => ui.label(trf("Lane {n} picked. Click the lanes it goes on to.", &[("n", &k)])),
        Some(LaneId::Bw) => ui.label(tr("The center lane is picked. Click the lanes it goes on to.")),
        None => ui.label(crate::theme::hint(tr("Click one of its lanes to connect it."))),
    };
    let mut any = false;
    for b in c.arms.iter().filter(|b| b.way != a.way) {
        let Some(v) = value_to(b) else { continue };
        any = true;
        ui.horizontal(|ui| {
            ui.label(trf("To {road}", &[("road", &b.label)]));
            ui.label(RichText::new(v).monospace().weak());
            if crate::theme::icon_button(ui, "x").on_hover_text(tr("As usual (no relation)")).clicked() {
                out.push(ActionCall::new(&c.action, json!({ "node": c.node, "from": a.way, "to": b.way, "value": null })));
            }
        });
    }
    if !any {
        ui.label(crate::theme::hint(tr("Its lanes connect as usual.")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_turn_has_its_button() {
        assert_eq!(TURNS.iter().map(|t| t.0).collect::<Vec<_>>(), mapache_mod_lanes::tags::TURNS);
        let grid: Vec<&str> = TURN_GRID.iter().flatten().flatten().copied().collect();
        assert!(TURNS.iter().all(|t| grid.contains(&t.0)));
    }

    #[test]
    fn the_centre_line_kept_straight_into_the_next_road() {
        use mapache_core::{DataSet, LatLon, Meta};
        let mut ds = DataSet::new();
        let node = |ds: &mut DataSet, id: i64, lon: f64| ds.load_node(Meta { id, version: 1, ..Default::default() }, Default::default(), LatLon::from_degrees(0.0, lon));
        let (a, b, c) = (node(&mut ds, 1, 0.0), node(&mut ds, 2, 0.001), node(&mut ds, 3, 0.002));
        let t = ds.make_tags([("highway", "primary"), ("lanes", "3"), ("lanes:forward", "2"), ("lanes:backward", "1")]);
        ds.load_way(Meta { id: 100, version: 1, ..Default::default() }, t, vec![a, b]);
        let t = ds.make_tags([("highway", "primary"), ("lanes", "4"), ("lanes:forward", "3"), ("lanes:backward", "1")]);
        ds.load_way(Meta { id: 101, version: 1, ..Default::default() }, t, vec![b, c]);
        ds.finish_load();
        assert_eq!(straight_centre(&ds, "w101"), Some(("forward", 0, 0)));
        assert_eq!(straight_centre(&ds, "w100"), Some(("forward", 0, 1)));
        let mut ds2 = DataSet::new();
        let (a, b, c) = (node(&mut ds2, 1, 0.0), node(&mut ds2, 2, 0.001), node(&mut ds2, 3, 0.002));
        let t = ds2.make_tags([("highway", "primary"), ("lanes", "2")]);
        ds2.load_way(Meta { id: 100, version: 1, ..Default::default() }, t.clone(), vec![a, b]);
        ds2.load_way(Meta { id: 101, version: 1, ..Default::default() }, t, vec![b, c]);
        ds2.finish_load();
        assert_eq!(straight_centre(&ds2, "w101"), None);
    }

    #[test]
    fn bike_lanes_ridden_as_traffic() {
        assert_eq!((usual_cycle_dir(0, false, 0), usual_cycle_dir(0, false, 1)), (-1, 1));
        assert_eq!((usual_cycle_dir(0, true, 0), usual_cycle_dir(0, true, 1)), (1, -1));
        assert_eq!((usual_cycle_dir(-1, false, 0), usual_cycle_dir(-1, false, 1)), (-1, -1));
    }
}
