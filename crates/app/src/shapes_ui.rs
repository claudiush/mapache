use std::collections::BTreeSet;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use mapache_core::LatLon;
use mapache_editor::ActionCall;
use mapache_mod_shapes::ops::{self, Axis};
use mapache_mod_shapes::{Design, Ring, Shape, Vertex};
use serde_json::json;

use crate::i18n::{tr, trf};
use crate::icons;
use crate::theme::{size, space};

struct Photo {
    name: String,
    texture: egui::TextureHandle,
    aspect: f64,
    center: [f64; 2],
    width: f64,
    turn: f64,
    opacity: f32,
}

impl Photo {
    fn calibrate(&mut self, a: [f64; 2], b: [f64; 2], metres: f64, level: bool) {
        let now = (b[0] - a[0]).hypot(b[1] - a[1]);
        if now < 1e-9 || !metres.is_finite() || metres <= 0.0 {
            return;
        }
        let k = metres / now;
        self.width *= k;
        self.center = [a[0] + (self.center[0] - a[0]) * k, a[1] + (self.center[1] - a[1]) * k];
        if level {
            let t = -(b[1] - a[1]).atan2(b[0] - a[0]);
            let (s, c) = t.sin_cos();
            let (x, y) = (self.center[0] - a[0], self.center[1] - a[1]);
            self.center = [a[0] + x * c - y * s, a[1] + x * s + y * c];
            self.turn += t.to_degrees();
        }
    }
}

#[derive(Clone)]
struct Snapshot {
    design: Design,
    frame: Option<(LatLon, f64)>,
    rotation: f64,
}

type Pairs = (Vec<(Vertex, Vertex)>, Axis, f64);

const GRIDS: [f64; 5] = [0.1, 0.25, 0.5, 1.0, 5.0];
const UNDO: usize = 200;
const NEAR_PT: f32 = 11.0;

pub struct ShapesWindow {
    pub open: bool,
    design: Design,
    sel: BTreeSet<Vertex>,
    drawing: Option<(usize, usize)>,
    active: usize,
    grid: f64,
    snap: bool,
    center: [f64; 2],
    zoom: f64,
    fit: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    drag: Option<(Vec<(Vertex, [f64; 2])>, Vertex, Option<Pairs>, bool)>,
    symmetry: Option<Axis>,
    dims: bool,
    tweaking: Option<egui::Id>,
    rect: [f64; 2],
    poly: (usize, f64),
    rotation: f64,
    anchor: (u8, u8),
    lock: bool,
    turned: f64,
    slant: f64,
    shown_for: Option<usize>,
    pivot: Option<[f64; 2]>,
    frame: Option<(LatLon, f64)>,
    pub want_click: bool,
    shown_at: Option<Rect>,
    maximized: bool,
    pub room: Rect,
    bg_imagery: bool,
    bg_opacity: f32,
    bg_frame: Option<(LatLon, f64)>,
    photo: Option<Photo>,
    photo_error: Option<String>,
    calib: Option<(Option<[f64; 2]>, Option<[f64; 2]>)>,
    calib_m: f64,
    calib_level: bool,
    scroll_top: bool,
}

impl Default for ShapesWindow {
    fn default() -> Self {
        ShapesWindow {
            open: false,
            design: Design::default(),
            sel: BTreeSet::new(),
            drawing: None,
            active: 0,
            grid: 1.0,
            snap: true,
            center: [0.0, 0.0],
            zoom: 20.0,
            fit: true,
            undo: Vec::new(),
            redo: Vec::new(),
            drag: None,
            symmetry: None,
            dims: true,
            tweaking: None,
            rect: [10.0, 6.0],
            poly: (6, 4.0),
            rotation: 0.0,
            anchor: (0, 2),
            lock: false,
            turned: 0.0,
            slant: 0.0,
            shown_for: None,
            pivot: None,
            frame: None,
            want_click: false,
            shown_at: None,
            maximized: false,
            room: Rect::NOTHING,
            bg_imagery: std::env::var_os("MAPACHE_SHAPES_IMAGERY").is_some(),
            bg_opacity: 0.8,
            bg_frame: None,
            photo: None,
            photo_error: None,
            calib: None,
            calib_m: 10.0,
            calib_level: false,
            scroll_top: false,
        }
    }
}

impl ShapesWindow {
    pub fn show_design(&mut self, design: Option<Design>, frame: Option<(LatLon, f64)>) {
        let same = |d: &Design| frame.is_some() && d.shapes.iter().map(|s| s.source.clone()).collect::<Option<Vec<_>>>().is_some_and(|s| s == self.sources());
        if !self.open || design.as_ref().is_some_and(|d| !same(d)) {
            self.start_fresh();
        }
        self.open = true;
        if design.is_some() || frame.is_some() {
            self.undo.clear();
            self.redo.clear();
            self.frame = frame;
        }
        if let Some(d) = design {
            self.design = d;
            self.sel.clear();
            self.drawing = None;
            self.active = 0;
            self.fit = true;
        }
    }

    fn start_fresh(&mut self) {
        let old = std::mem::take(self);
        *self = ShapesWindow {
            grid: old.grid,
            snap: old.snap,
            dims: old.dims,
            rect: old.rect,
            poly: old.poly,
            anchor: old.anchor,
            lock: old.lock,
            shown_at: old.shown_at,
            maximized: old.maximized,
            room: old.room,
            bg_imagery: old.bg_imagery,
            bg_opacity: old.bg_opacity,
            scroll_top: true,
            ..Default::default()
        };
    }

    pub fn place_call(&self, at: LatLon) -> ActionCall {
        let mut d = self.design.clone();
        if let Some(b) = ops::bounds(&d) {
            let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            for s in &mut d.shapes {
                for r in &mut s.rings {
                    r.pts.iter_mut().for_each(|p| *p = [p[0] - cx, p[1] - cy]);
                }
            }
        }
        ActionCall::new("tool.shape_place", json!({ "design": d, "at": [at.lat(), at.lon()], "rotation": self.rotation }))
    }

    fn change(&mut self, f: impl FnOnce(&mut Self)) {
        self.undo.push(self.snapshot());
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        f(self);
        self.active = self.active.min(self.design.shapes.len().saturating_sub(1));
    }

    fn snapped(&self, p: [f64; 2]) -> [f64; 2] {
        if self.snap { [ops::snap(p[0], self.grid), ops::snap(p[1], self.grid)] } else { p }
    }

    fn beside(&self) -> [f64; 2] {
        match ops::bounds(&self.design) {
            Some(b) => [ops::snap(b[2] + 2.0, self.grid.max(1.0)), ops::snap(b[1], self.grid.max(1.0))],
            None => [0.0, 0.0],
        }
    }

    fn add_shape(&mut self, ring: Ring) {
        let at = self.beside();
        let (mx, my) = ring.pts.iter().fold((f64::MAX, f64::MAX), |(x, y), p| (x.min(p[0]), y.min(p[1])));
        let ring = Ring::new(ring.pts.iter().map(|p| [p[0] - mx + at[0], p[1] - my + at[1]]).collect());
        self.change(|w| {
            w.design.shapes.push(Shape { rings: vec![ring], source: None });
            w.active = w.design.shapes.len() - 1;
            w.sel.clear();
            w.drawing = None;
        });
        self.fit = true;
    }

    fn finish(&mut self) {
        if let Some((s, r)) = self.drawing.take()
            && self.design.shapes.get(s).and_then(|sh| sh.rings.get(r)).is_some_and(|ring| ring.pts.len() < 3)
        {
            if r == 0 {
                self.design.shapes.remove(s);
            } else {
                self.design.shapes[s].rings.remove(r);
            }
            self.sel.clear();
            self.active = self.active.min(self.design.shapes.len().saturating_sub(1));
        }
    }

    fn delete_selected(&mut self) {
        let mut all = self.sel.clone();
        if let Some((pairs, ..)) = self.pairs(&self.sel.iter().copied().collect::<Vec<_>>()) {
            all.extend(pairs.into_iter().map(|p| p.1));
        }
        let sel: Vec<Vertex> = all.iter().rev().copied().collect();
        self.change(|w| {
            for v in sel {
                if let Some(ring) = w.design.shapes.get_mut(v.shape).and_then(|s| s.rings.get_mut(v.ring))
                    && ring.pts.len() > 3 && v.i < ring.pts.len()
                {
                    ring.remove(v.i);
                }
            }
            w.sel.clear();
        });
    }

    fn mirror(&mut self, axis: Axis) {
        let Some(b) = self.design.shapes.get(self.active).and_then(ops::shape_bounds) else { return };
        let at = if axis == Axis::Vertical { b[0] + (b[2] - b[0]) * self.anchor.0 as f64 / 2.0 } else { b[1] + (b[3] - b[1]) * (1.0 - self.anchor.1 as f64 / 2.0) };
        let s = self.active;
        self.change(|w| {
            ops::flip(&mut w.design.shapes[s], axis, at);
            w.sel.clear();
        });
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { design: self.design.clone(), frame: self.frame, rotation: self.rotation }
    }

    fn restore(&mut self, s: Snapshot) {
        self.design = s.design;
        self.frame = s.frame;
        self.rotation = s.rotation;
    }

    fn turn_plane(&mut self, degrees: f64) {
        if !degrees.is_finite() || degrees == 0.0 {
            return;
        }
        self.change(|w| {
            for s in &mut w.design.shapes {
                ops::rotate(s, [0.0, 0.0], degrees);
            }
            match &mut w.frame {
                Some((_, r)) => *r += degrees,
                None => w.rotation += degrees,
            }
            if let Some((_, r)) = &mut w.bg_frame {
                *r += degrees;
            }
        });
        self.fit = true;
    }

    fn axis(&self) -> Option<(Axis, f64)> {
        let a = self.symmetry?;
        let b = ops::bounds(&self.design)?;
        Some((a, if a == Axis::Vertical { (b[0] + b[2]) / 2.0 } else { (b[1] + b[3]) / 2.0 }))
    }

    fn pairs(&self, vs: &[Vertex]) -> Option<Pairs> {
        let (axis, at) = self.axis()?;
        Some((vs.iter().filter_map(|&v| ops::partner(&self.design, v, axis, at).map(|u| (v, u))).collect(), axis, at))
    }

    fn follow(&mut self, pairs: Option<Pairs>) {
        if let Some((pairs, axis, at)) = pairs {
            ops::follow(&mut self.design, &pairs, axis, at);
        }
    }

    fn step_back(&mut self) {
        if let Some(d) = self.undo.pop() {
            let now = self.snapshot();
            self.restore(d);
            self.redo.push(now);
            self.sel.clear();
            self.drawing = None;
            self.active = self.active.min(self.design.shapes.len().saturating_sub(1));
        }
    }

    fn step_forward(&mut self) {
        if let Some(d) = self.redo.pop() {
            let now = self.snapshot();
            self.restore(d);
            self.undo.push(now);
            self.sel.clear();
            self.drawing = None;
            self.active = self.active.min(self.design.shapes.len().saturating_sub(1));
        }
    }

    pub fn axes(&self) -> Option<(LatLon, f64)> {
        self.frame
    }

    pub fn sources(&self) -> Vec<String> {
        if self.frame.is_none() {
            return Vec::new();
        }
        self.design.shapes.iter().filter_map(|s| s.source.clone()).collect()
    }

    pub fn close(&mut self) {
        self.finish();
        self.open = false;
    }

    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.open && self.shown_at.zip(ctx.pointer_hover_pos()).is_some_and(|(r, p)| r.contains(p))
    }

    pub fn keys(&mut self, ctx: &egui::Context) -> bool {
        use egui::{Key, Modifiers};
        let (redo, undo, delete, enter, esc) = ctx.input_mut(|i| {
            let redo = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
            let undo = !redo && i.consume_key(Modifiers::COMMAND, Key::Z);
            let delete = i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace);
            (redo, undo, delete, i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Escape))
        });
        if redo {
            self.step_forward();
        }
        if undo {
            self.step_back();
        }
        if delete && !self.sel.is_empty() {
            self.delete_selected();
        }
        if enter || esc {
            if self.drawing.is_some() {
                self.finish();
            } else if esc {
                self.sel.clear();
            }
        }
        redo || undo || delete || enter || esc
    }

    pub fn ui(&mut self, ctx: &egui::Context, map_middle: LatLon, imagery: &mut crate::imagery::Imagery) -> Vec<ActionCall> {
        let mut out = Vec::new();
        if !self.open {
            return out;
        }
        let mut open = true;
        let id = egui::Id::unique("shapes_window");
        let was = self.maximized;
        let mut maximized = self.maximized;
        let top = std::mem::take(&mut self.scroll_top);
        let shown = crate::ui::maximizable_window(ctx, id, tr("Precision shapes"), &icons::with("drafting-compass", tr("Precision shapes")), self.room, [980.0, 640.0], &mut maximized, &mut open, |ui| {
            self.toolbar(ui);
            ui.separator();
            ui.horizontal_top(|ui| {
                let side_w = 330.0;
                let w = (ui.available_width() - side_w - space::M).max(240.0);
                let h = ui.available_height().max(320.0);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click_and_drag());
                self.canvas(ui, rect, &resp, imagery);
                ui.vertical(|ui| {
                    ui.set_width(side_w);
                    crate::ui::Scroll::vertical().id_salt("shapes_side").auto_shrink([false, false]).back_to_top(top).show(ui, |ui| self.side(ui, map_middle, &mut out));
                });
            });
        });
        self.maximized = maximized;
        self.shown_at = shown.map(|s| s.response.rect);
        if self.maximized != was {
            self.fit = true;
        }
        if !open {
            self.finish();
            self.open = false;
        }
        out
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Rectangle"));
            ui.add(crate::theme::Number::new(&mut self.rect[0]).step(0.1).range(0.1..=10_000.0).speed(0.1).suffix(" m"));
            ui.label("×");
            ui.add(crate::theme::Number::new(&mut self.rect[1]).step(0.1).range(0.1..=10_000.0).speed(0.1).suffix(" m"));
            if ui.button(icons::with("square", tr("Add"))).clicked() {
                self.add_shape(ops::rectangle(self.rect[0], self.rect[1]));
            }
            ui.separator();
            ui.label(tr("Polygon"));
            ui.add(crate::theme::Number::new(&mut self.poly.0).range(3..=64));
            ui.label(tr("sides of"));
            ui.add(crate::theme::Number::new(&mut self.poly.1).step(0.1).range(0.1..=10_000.0).speed(0.1).suffix(" m"));
            if ui.button(icons::with("hexagon", tr("Add"))).clicked() {
                self.add_shape(ops::regular(self.poly.0, self.poly.1));
            }
            ui.separator();
            if self.drawing.is_some() {
                if ui.button(icons::with("check", tr("Done drawing"))).clicked() {
                    self.finish();
                }
            } else {
                if ui.button(icons::with("pen-line", tr("Draw a shape"))).on_hover_text(tr("Click on the plane to add its corners, then Done drawing")).clicked() {
                    self.change(|w| {
                        w.design.shapes.push(Shape { rings: vec![Ring::default()], source: None });
                        w.active = w.design.shapes.len() - 1;
                        w.drawing = Some((w.active, 0));
                        w.sel.clear();
                    });
                }
                let can_hole = self.design.shapes.get(self.active).is_some_and(|s| s.rings.first().is_some_and(|r| r.pts.len() >= 3));
                if ui.add_enabled(can_hole, egui::Button::new(icons::with("square-dashed", tr("Draw a hole")))).on_hover_text(tr("For a hole in the shape picked, click its corners inside it, then Done drawing")).clicked() {
                    self.change(|w| {
                        let s = w.active;
                        w.design.shapes[s].rings.push(Ring::default());
                        w.drawing = Some((s, w.design.shapes[s].rings.len() - 1));
                        w.sel.clear();
                    });
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let sel: Vec<Vertex> = self.sel.iter().copied().collect();
            let many = sel.len() >= 2;
            if ui.add_enabled(many, egui::Button::new(icons::with("align-center-horizontal", tr("Level")))).on_hover_text(tr("Line the selected vertices up level (the same y)")).clicked() {
                self.change(|w| ops::align(&mut w.design, &sel, Axis::Horizontal, None));
            }
            if ui.add_enabled(many, egui::Button::new(icons::with("align-center-vertical", tr("Plumb")))).on_hover_text(tr("Line the selected vertices up plumb (the same x)")).clicked() {
                self.change(|w| ops::align(&mut w.design, &sel, Axis::Vertical, None));
            }
            let three = sel.len() >= 3;
            if ui.add_enabled(three, egui::Button::new(icons::with("move-horizontal", tr("Spread")))).on_hover_text(tr("Spread the selected vertices evenly left to right")).clicked() {
                self.change(|w| ops::distribute(&mut w.design, &sel, Axis::Horizontal));
            }
            if ui.add_enabled(three, egui::Button::new(icons::with("move-vertical", tr("Spread")))).on_hover_text(tr("Spread the selected vertices evenly bottom to top")).clicked() {
                self.change(|w| ops::distribute(&mut w.design, &sel, Axis::Vertical));
            }
            ui.separator();
            let any = !self.design.shapes.is_empty();
            let lr = tr("Flip the shape picked left–right, in place, over the plumb line through its anchor (the point picked beside X and Y)");
            let tb = tr("Flip the shape picked top–bottom, in place, over the level line through its anchor (the point picked beside X and Y)");
            if ui.add_enabled(any, egui::Button::new(icons::with("flip-vertical-2", tr("Mirror")))).on_hover_text(lr).clicked() {
                self.mirror(Axis::Vertical);
            }
            if ui.add_enabled(any, egui::Button::new(icons::with("flip-horizontal-2", tr("Mirror")))).on_hover_text(tb).clicked() {
                self.mirror(Axis::Horizontal);
            }
            if ui.add_enabled(!sel.is_empty(), egui::Button::new(icons::with("trash-2", tr("Delete vertices")))).on_hover_text(tr("A ring keeps three at least")).clicked() {
                self.delete_selected();
            }
            ui.separator();
            if ui.add_enabled(!self.undo.is_empty(), egui::Button::new(icons::icon("undo-2"))).on_hover_text(crate::i18n::trf("Undo in this window ({keys} with the pointer here)", &[("keys", &icons::shortcut("Cmd+Z"))])).clicked() {
                self.step_back();
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new(icons::icon("redo-2"))).on_hover_text(crate::i18n::trf("Redo in this window ({keys} with the pointer here)", &[("keys", &icons::shortcut("Cmd+Shift+Z"))])).clicked() {
                self.step_forward();
            }
            ui.separator();
            ui.label(tr("Grid"));
            egui::ComboBox::from_id_salt("shapes_grid").selected_text(format!("{} m", self.grid)).show_ui(ui, |ui| {
                for g in GRIDS {
                    ui.selectable_value(&mut self.grid, g, format!("{g} m"));
                }
            });
            ui.checkbox(&mut self.snap, tr("Snap"));
            ui.checkbox(&mut self.dims, tr("Dimensions")).on_hover_text(tr("Sides' lengths, angles and the shape's width and height"));
            ui.separator();
            ui.label(tr("Symmetry"));
            let name = |a: Option<Axis>| match a {
                None => tr("None").to_string(),
                Some(Axis::Vertical) => tr("Left–right").to_string(),
                Some(Axis::Horizontal) => tr("Top–bottom").to_string(),
            };
            egui::ComboBox::from_id_salt("shapes_symmetry").selected_text(name(self.symmetry)).show_ui(ui, |ui| {
                for a in [None, Some(Axis::Vertical), Some(Axis::Horizontal)] {
                    ui.selectable_value(&mut self.symmetry, a, name(a));
                }
            })
            .response
            .on_hover_text(tr("A vertex moved, its mirror across the design's middle follows; one on the axis stays on it"));
            if ui.button(icons::with("scan", tr("Fit"))).on_hover_text(tr("Show the whole design")).clicked() {
                self.fit = true;
            }
        });
    }

    fn canvas(&mut self, ui: &mut egui::Ui, rect: Rect, resp: &egui::Response, imagery: &mut crate::imagery::Imagery) {
        let painter = ui.painter_at(rect);
        if std::mem::take(&mut self.fit) {
            match ops::bounds(&self.design) {
                Some(b) => {
                    self.center = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
                    let (bw, bh) = ((b[2] - b[0]).max(1.0), (b[3] - b[1]).max(1.0));
                    self.zoom = (rect.width() as f64 / (bw * 1.4)).min(rect.height() as f64 / (bh * 1.4)).clamp(0.5, 400.0);
                }
                None => {
                    self.center = [0.0, 0.0];
                    self.zoom = 20.0;
                }
            }
        }
        let (c, z, mid) = (self.center, self.zoom, rect.center());
        let to_screen = move |p: [f64; 2]| Pos2::new(mid.x + ((p[0] - c[0]) * z) as f32, mid.y - ((p[1] - c[1]) * z) as f32);
        let to_plane = move |s: Pos2| [c[0] + (s.x - mid.x) as f64 / z, c[1] - (s.y - mid.y) as f64 / z];
        let pointer = resp.hover_pos().or(resp.interact_pointer_pos());

        if let Some(p) = resp.hover_pos() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let before = to_plane(p);
                self.zoom = (self.zoom * (scroll as f64 * 0.003).exp()).clamp(0.5, 400.0);
                let after = [self.center[0] + (p.x - mid.x) as f64 / self.zoom, self.center[1] - (p.y - mid.y) as f64 / self.zoom];
                self.center = [self.center[0] + before[0] - after[0], self.center[1] + before[1] - after[1]];
            }
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            let d = resp.drag_delta();
            self.center = [self.center[0] - d.x as f64 / self.zoom, self.center[1] + d.y as f64 / self.zoom];
        }

        let near_vertex = |p: Pos2, d: &Design| d.vertices().into_iter().map(|v| (v, to_screen(d.point(v).unwrap()).distance(p))).filter(|x| x.1 <= NEAR_PT).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
        let near_side = |p: Pos2, d: &Design| -> Option<(Vertex, [f64; 2])> {
            let mut best: Option<(f32, Vertex, [f64; 2])> = None;
            for v in d.vertices() {
                let ring = &d.shapes[v.shape].rings[v.ring].pts;
                let (a, b) = (ring[v.i], ring[(v.i + 1) % ring.len()]);
                let (sa, sb) = (to_screen(a), to_screen(b));
                let (dist, t) = crate::map::seg_dist(p, sa, sb);
                if dist <= NEAR_PT && best.as_ref().is_none_or(|x| dist < x.0) {
                    best = Some((dist, v, [a[0] + (b[0] - a[0]) * t as f64, a[1] + (b[1] - a[1]) * t as f64]));
                }
            }
            best.map(|x| (x.1, x.2))
        };
        let hover_v = pointer.and_then(|p| near_vertex(p, &self.design));
        if self.drawing.is_none() && (self.drag.as_ref().is_some_and(|d| d.3) || (hover_v.is_none() && resp.hovered() && pointer.is_some_and(|p| ops::shape_at(&self.design, to_plane(p)).is_some()))) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }
        let shift = ui.input(|i| i.modifiers.shift);

        if let Some((a, b)) = &mut self.calib {
            if resp.clicked() && let Some(p) = pointer {
                let q = to_plane(p);
                if a.is_none() || b.is_some() {
                    (*a, *b) = (Some(q), None);
                } else {
                    *b = Some(q);
                }
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) && self.drawing.is_none() && self.calib.is_none() {
            let pressed = ui.input(|i| i.pointer.press_origin()).or(pointer);
            if let Some(v) = pressed.and_then(|p| near_vertex(p, &self.design)) {
                if shift {
                    if !self.sel.remove(&v) {
                        self.sel.insert(v);
                    }
                } else if !self.sel.contains(&v) {
                    self.sel = [v].into();
                }
                if self.sel.contains(&v) {
                    let held: Vec<(Vertex, [f64; 2])> = self.sel.iter().filter_map(|&s| self.design.point(s).map(|p| (s, p))).collect();
                    let pairs = self.pairs(&held.iter().map(|h| h.0).collect::<Vec<_>>());
                    self.change(|_| {});
                    self.drag = Some((held, v, pairs, false));
                }
            } else if let Some(s) = pressed.and_then(|p| ops::shape_at(&self.design, to_plane(p))) {
                self.active = s;
                self.sel.clear();
                let held: Vec<(Vertex, [f64; 2])> = self.design.vertices().into_iter().filter(|v| v.shape == s).filter_map(|v| self.design.point(v).map(|p| (v, p))).collect();
                if let Some(&(first, _)) = held.first() {
                    self.change(|_| {});
                    self.drag = Some((held, first, None, true));
                }
            }
        }
        if let (Some((held, anchor, pairs, whole)), Some(p)) = (self.drag.clone(), pointer) {
            let anchor = &anchor;
            if resp.dragged_by(egui::PointerButton::Primary) {
                let start = held.iter().find(|(v, _)| v == anchor).map(|x| x.1).unwrap_or([0.0, 0.0]);
                let origin = ui.input(|i| i.pointer.press_origin()).map(to_plane).unwrap_or(start);
                let now = to_plane(p);
                let raw = [now[0] - origin[0], now[1] - origin[1]];
                let d = if whole {
                    if self.snap { [ops::snap(raw[0], self.grid), ops::snap(raw[1], self.grid)] } else { raw }
                } else {
                    let want = self.snapped([start[0] + raw[0], start[1] + raw[1]]);
                    [want[0] - start[0], want[1] - start[1]]
                };
                for (v, at) in held.clone() {
                    if let Some(q) = self.design.point_mut(v) {
                        *q = [at[0] + d[0], at[1] + d[1]];
                    }
                }
                self.follow(pairs);
            }
        }
        if resp.drag_stopped() {
            self.drag = None;
        }
        if resp.clicked() && self.calib.is_none() {
            if let (Some((s, r)), Some(p)) = (self.drawing, pointer) {
                let at = self.snapped(to_plane(p));
                if let Some(ring) = self.design.shapes.get_mut(s).and_then(|sh| sh.rings.get_mut(r)) {
                    ring.push(at);
                }
            } else {
                match hover_v {
                    Some(v) if shift => {
                        if !self.sel.remove(&v) {
                            self.sel.insert(v);
                        }
                    }
                    Some(v) => self.sel = [v].into(),
                    None if !shift => {
                        self.sel.clear();
                        if let Some(s) = pointer.and_then(|p| ops::shape_at(&self.design, to_plane(p))) {
                            self.active = s;
                        }
                    }
                    None => {}
                }
                if let Some(v) = hover_v {
                    self.active = v.shape;
                }
            }
        }
        if resp.double_clicked() && self.drawing.is_none() && hover_v.is_none()
            && let Some((v, at)) = pointer.and_then(|p| near_side(p, &self.design))
        {
            let at = self.snapped(at);
            let mirror = self.axis();
            self.change(|w| {
                let added = ops::insert_symmetric(&mut w.design, v, at, mirror);
                w.sel = added.into_iter().collect();
            });
        }

        painter.rect_filled(rect, 0.0, crate::ui::diagram::canvas_bg(ui));
        if self.bg_imagery {
            self.draw_imagery(&painter, rect, &to_plane, &to_screen, imagery);
        }
        if let Some(ph) = &self.photo {
            let (s, c) = ph.turn.to_radians().sin_cos();
            let (hw, hh) = (ph.width / 2.0, ph.width * ph.aspect / 2.0);
            let corner = |x: f64, y: f64| to_screen([ph.center[0] + x * c - y * s, ph.center[1] + x * s + y * c]);
            let mut m = egui::Mesh::with_texture(ph.texture.id());
            let tint = crate::theme::tint(ph.opacity);
            for (p, uv) in [(corner(-hw, hh), [0.0, 0.0]), (corner(hw, hh), [1.0, 0.0]), (corner(hw, -hh), [1.0, 1.0]), (corner(-hw, -hh), [0.0, 1.0])] {
                m.vertices.push(egui::epaint::Vertex { pos: p, uv: Pos2::new(uv[0], uv[1]), color: tint });
            }
            m.indices.extend([0, 1, 2, 0, 2, 3]);
            painter.add(egui::Shape::mesh(m));
        }
        let under = self.bg_imagery || self.photo.is_some();
        let (minor, major) = if under {
            crate::ui::diagram::grid_over_imagery(ui)
        } else {
            (crate::ui::diagram::grid_minor(ui), crate::ui::diagram::grid_major(ui))
        };
        let mut step = self.grid;
        while step * self.zoom < 6.0 {
            step *= 5.0;
        }
        let (lo, hi) = (to_plane(rect.left_bottom()), to_plane(rect.right_top()));
        let mut k = (lo[0] / step).floor() as i64;
        while (k as f64) * step <= hi[0] && k - ((lo[0] / step).floor() as i64) < 2000 {
            let x = k as f64 * step;
            let sx = to_screen([x, 0.0]).x;
            painter.line_segment([Pos2::new(sx, rect.top()), Pos2::new(sx, rect.bottom())], Stroke::new(1.0, if k % 5 == 0 { major } else { minor }));
            k += 1;
        }
        let mut k = (lo[1] / step).floor() as i64;
        while (k as f64) * step <= hi[1] && k - ((lo[1] / step).floor() as i64) < 2000 {
            let y = k as f64 * step;
            let sy = to_screen([0.0, y]).y;
            painter.line_segment([Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)], Stroke::new(1.0, if k % 5 == 0 { major } else { minor }));
            k += 1;
        }
        let o = to_screen([0.0, 0.0]);
        painter.line_segment([Pos2::new(rect.left(), o.y), Pos2::new(rect.right(), o.y)], Stroke::new(1.5, Color32::from_rgb(0xc8, 0x5a, 0x5a)));
        painter.line_segment([Pos2::new(o.x, rect.top()), Pos2::new(o.x, rect.bottom())], Stroke::new(1.5, Color32::from_rgb(0x5a, 0xa8, 0x6a)));

        let ink = ui.visuals().text_color();
        let accent = crate::ui::diagram::info_accent(ui);
        let small = egui::FontId::proportional(size::SMALL);
        for (s, shape) in self.design.shapes.iter().enumerate() {
            let on = s == self.active;
            for (r, ring) in shape.rings.iter().enumerate() {
                let pts: Vec<Pos2> = ring.pts.iter().map(|&p| to_screen(p)).collect();
                let open_ring = self.drawing == Some((s, r));
                let color = if on { accent } else { ink.gamma_multiply(0.7) };
                let stroke = Stroke::new(if on { 2.0 } else { 1.5 }, color);
                if pts.len() >= 2 {
                    let mut line = pts.clone();
                    if !open_ring {
                        line.push(pts[0]);
                    }
                    if r > 0 {
                        painter.extend(egui::Shape::dashed_line(&line, stroke, 6.0, 4.0));
                    } else {
                        painter.add(egui::Shape::line(line, stroke));
                    }
                }
                if !open_ring && self.dims {
                    for i in 0..ring.pts.len() {
                        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                        if a.distance(b) < 48.0 {
                            continue;
                        }
                        let m = a + (b - a) * 0.5;
                        let n = Vec2::new(-(b - a).y, (b - a).x).normalized();
                        let inward = if ops::signed_area(ring) >= 0.0 { -1.0 } else { 1.0 };
                        let at = m + n * (11.0 * inward * if r > 0 { -1.0 } else { 1.0 });
                        painter.text(at, egui::Align2::CENTER_CENTER, format!("{:.2}", ops::side(ring, i)), small.clone(), ink.gamma_multiply(0.85));
                    }
                }
                if open_ring && let (Some(last), Some(p)) = (ring.pts.last(), pointer) {
                    let to = to_screen(self.snapped(to_plane(p)));
                    painter.line_segment([to_screen(*last), to], Stroke::new(1.0, color.gamma_multiply(0.6)));
                    painter.circle_stroke(to, 4.0, Stroke::new(1.0, color));
                }
            }
        }
        if let Some((axis, at)) = self.drag.as_ref().and_then(|d| d.2.as_ref().map(|p| (p.1, p.2))).or(self.axis()) {
            let line = if axis == Axis::Vertical {
                let x = to_screen([at, 0.0]).x;
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())]
            } else {
                let y = to_screen([0.0, at]).y;
                [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)]
            };
            painter.extend(egui::Shape::dashed_line(&line, Stroke::new(1.2, accent.gamma_multiply(0.7)), 10.0, 6.0));
        }
        if self.dims {
            self.draw_dims(&painter, &to_screen, ink, accent);
        }
        if let Some((a, b)) = self.calib {
            let mark = crate::ui::diagram::highlight_amber(ui);
            let b = b.or_else(|| a.and(pointer.map(to_plane)));
            if let (Some(a), Some(b)) = (a, b) {
                let (sa, sb) = (to_screen(a), to_screen(b));
                painter.line_segment([sa, sb], Stroke::new(2.0, mark));
                painter.text(sa + (sb - sa) * 0.5 + Vec2::new(0.0, -12.0), egui::Align2::CENTER_BOTTOM, format!("{:.3} m", (b[0] - a[0]).hypot(b[1] - a[1])), egui::FontId::proportional(size::SMALL), mark);
            }
            for (p, name) in [(a, "A"), (self.calib.and_then(|c| c.1), "B")] {
                if let Some(p) = p {
                    let s = to_screen(p);
                    painter.circle_stroke(s, 6.0, Stroke::new(2.0, mark));
                    painter.text(s + Vec2::new(9.0, -9.0), egui::Align2::LEFT_BOTTOM, name, egui::FontId::proportional(size::SMALL), mark);
                }
            }
        }
        for v in self.design.vertices() {
            let p = to_screen(self.design.point(v).unwrap());
            let picked = self.sel.contains(&v);
            let r = Rect::from_center_size(p, Vec2::splat(if picked { 9.0 } else { 7.0 }));
            painter.rect_filled(r, 1.0, if picked { accent } else { ink });
            if hover_v == Some(v) {
                painter.rect_stroke(r.expand(3.0), 2.0, Stroke::new(1.5, accent), egui::StrokeKind::Outside);
            }
        }
        let at = pointer.map(|p| self.snapped(to_plane(p)));
        let mut note = trf("Grid {g} m", &[("g", &step)]);
        if let Some(a) = at {
            note = format!("x {:.2} m · y {:.2} m · {note}", a[0], a[1]);
        }
        painter.text(rect.left_bottom() + Vec2::new(8.0, -8.0), egui::Align2::LEFT_BOTTOM, note, small.clone(), ink.gamma_multiply(0.8));
        if self.design.shapes.is_empty() {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, tr("Add a rectangle or a polygon above, or draw a shape"), egui::FontId::proportional(size::BODY), ink.gamma_multiply(0.6));
        } else if self.drawing.is_some() {
            painter.text(rect.center_top() + Vec2::new(0.0, 10.0), egui::Align2::CENTER_TOP, tr("Click to add corners · Done drawing when finished"), small, ink.gamma_multiply(0.8));
        }
    }

    fn on_map(&self) -> Option<(LatLon, f64)> {
        self.frame.or(self.bg_frame)
    }

    fn draw_imagery(&self, painter: &egui::Painter, rect: Rect, to_plane: &impl Fn(Pos2) -> [f64; 2], to_screen: &impl Fn([f64; 2]) -> Pos2, imagery: &mut crate::imagery::Imagery) {
        use mapache_mod_shapes::place::{from_map, to_map};
        let Some((at, rotation)) = self.on_map() else { return };
        let corners: Vec<mapache_core::EastNorth> = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].iter().map(|&p| to_map(at, rotation, to_plane(p)).project()).collect();
        let (x0, x1) = corners.iter().fold((f64::MAX, f64::MIN), |(a, b), e| (a.min(e.x), b.max(e.x)));
        let (y0, y1) = corners.iter().fold((f64::MAX, f64::MIN), |(a, b), e| (a.min(e.y), b.max(e.y)));
        let (east, north) = mapache_core::geodesy::mercator_scales(at.lat());
        let mpp = (1.0 / self.zoom) / east.max(1e-6);
        let Some((tiles, off)) = imagery.ground(mapache_core::EastNorth::new(x0, y1), mapache_core::EastNorth::new(x1, y0), mpp) else { return };
        let tint = crate::theme::tint(self.bg_opacity);
        let off = [off[0] / east.max(1e-6), off[1] / north.max(1e-6)];
        let screen = |x: f64, y: f64| to_screen(from_map(at, rotation, LatLon::from_en(mapache_core::EastNorth::new(x + off[0], y + off[1]))));
        for t in tiles {
            let ([sw, ne], [u0, u1]) = (t.world, t.uv);
            let mut m = egui::Mesh::with_texture(t.texture);
            for (p, uv) in [(screen(sw.x, ne.y), [u0[0], u0[1]]), (screen(ne.x, ne.y), [u1[0], u0[1]]), (screen(ne.x, sw.y), [u1[0], u1[1]]), (screen(sw.x, sw.y), [u0[0], u1[1]])] {
                m.vertices.push(egui::epaint::Vertex { pos: p, uv: Pos2::new(uv[0], uv[1]), color: tint });
            }
            m.indices.extend([0, 1, 2, 0, 2, 3]);
            painter.add(egui::Shape::mesh(m));
        }
        let credits = imagery.credits();
        if !credits.is_empty() {
            let ink = crate::ui::diagram::overlay_pill_ink();
            let g = painter.layout_no_wrap(credits, egui::FontId::proportional(size::SMALL), ink);
            let pos = rect.right_bottom() - g.size() - Vec2::new(8.0, 8.0);
            let pill = Rect::from_min_size(pos, g.size()).expand2(Vec2::new(4.0, 2.0));
            painter.rect_filled(pill, crate::ui::radius::S, crate::ui::diagram::overlay_pill_bg());
            painter.galley(pos, g, ink);
        }
    }

    fn load_photo(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        match image::open(path) {
            Ok(img) => {
                let img = crate::pictures::fit(img, 4096);
                let (w, h) = (img.width() as usize, img.height() as usize);
                let texture = ctx.load_texture("shapes_photo", crate::pictures::color_image(&img.to_rgba8()), egui::TextureOptions::LINEAR);
                let b = ops::bounds(&self.design);
                self.photo = Some(Photo {
                    name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                    texture,
                    aspect: h as f64 / w.max(1) as f64,
                    center: b.map_or([0.0, 0.0], |b| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]),
                    width: b.map_or(20.0, |b| (b[2] - b[0]).max(5.0)),
                    turn: 0.0,
                    opacity: 0.6,
                });
                self.photo_error = None;
                self.fit = true;
            }
            Err(e) => self.photo_error = Some(e.to_string()),
        }
    }

    fn background(&mut self, ui: &mut egui::Ui, map_middle: LatLon) {
        crate::theme::section_title(ui, tr("Under it"), None, |_| {});
        let mut on = self.bg_imagery;
        if ui.checkbox(&mut on, tr("The map's imagery")).on_hover_text(tr("The imagery layer shown on the map, where the design lies (a new one goes in the middle of the map, as it is now)")).changed() {
            self.bg_imagery = on;
            if on && self.frame.is_none() && self.bg_frame.is_none() {
                let c = ops::bounds(&self.design).map_or([0.0, 0.0], |b| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
                let at = mapache_mod_shapes::place::to_map(map_middle, self.rotation, [-c[0], -c[1]]);
                self.bg_frame = Some((at, self.rotation));
            }
            if !on {
                self.bg_frame = None;
            }
        }
        if self.bg_imagery {
            ui.horizontal(|ui| {
                ui.label(tr("Opacity"));
                ui.add(egui::Slider::new(&mut self.bg_opacity, 0.1..=1.0).show_value(false));
            });
        }
        if let Some(path) = std::env::var_os("MAPACHE_SHAPES_PHOTO").filter(|_| self.photo.is_none() && self.photo_error.is_none()) {
            self.load_photo(ui.ctx(), std::path::Path::new(&path));
        }
        if ui.button(icons::with("image", tr("Photo…"))).on_hover_text(tr("A PNG or JPEG picture of yours under the design (a plan to trace)")).clicked()
            && let Some(path) = crate::file_dialog::FileDialog::new().add_filter(tr("Pictures"), &["png", "jpg", "jpeg"]).pick_file()
        {
            self.load_photo(ui.ctx(), &path);
        }
        if let Some(e) = &self.photo_error {
            ui.label(crate::theme::hint(e));
        }
        let mut remove = false;
        if let Some(ph) = &mut self.photo {
            ui.label(crate::theme::hint(&ph.name));
            egui::Grid::new("shapes_photo").num_columns(4).spacing([space::S, space::XS]).show(ui, |ui| {
                ui.label(tr("Wide"));
                ui.add(crate::theme::Number::new(&mut ph.width).step(0.1).range(0.1..=100_000.0).speed(0.05).fixed_decimals(2).suffix(" m"));
                ui.label("R:");
                ui.add(crate::theme::Number::new(&mut ph.turn).range(-360.0..=360.0).speed(0.2).fixed_decimals(1).suffix("°"));
                ui.end_row();
                ui.label("X:");
                ui.add(crate::theme::Number::new(&mut ph.center[0]).step(0.1).speed(0.05).fixed_decimals(2).suffix(" m"));
                ui.label("Y:");
                ui.add(crate::theme::Number::new(&mut ph.center[1]).step(0.1).speed(0.05).fixed_decimals(2).suffix(" m"));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.label(tr("Opacity"));
                ui.add(egui::Slider::new(&mut ph.opacity, 0.1..=1.0).show_value(false));
                if ui.small_button(icons::icon("x")).on_hover_text(tr("Remove photo")).clicked() {
                    remove = true;
                }
            });
            match self.calib {
                None => {
                    if ui.button(icons::with("ruler", tr("Calibrate"))).on_hover_text(tr("Click two points on the photo a known distance apart, then say that distance")).clicked() {
                        self.calib = Some((None, None));
                    }
                }
                Some((a, b)) => {
                    ui.label(crate::theme::hint(match (a, b) {
                        (None, _) => tr("Click the first point (A) on the photo"),
                        (Some(_), None) => tr("Click the second point (B)"),
                        _ => tr("How far apart are A and B really?"),
                    }));
                    let mut apply = false;
                    ui.horizontal(|ui| {
                        if let (Some(_), Some(_)) = (a, b) {
                            ui.add(crate::theme::Number::new(&mut self.calib_m).step(0.1).range(0.01..=100_000.0).speed(0.05).fixed_decimals(3).suffix(" m"));
                            apply = ui.button(tr("Apply")).clicked();
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            self.calib = None;
                        }
                    });
                    if let (Some(_), Some(_)) = (a, b) {
                        ui.checkbox(&mut self.calib_level, tr("A→B along x")).on_hover_text(tr("Also turn the photo about A so A→B runs along x (a plan scanned askew)"));
                    }
                    if let (true, Some(a), Some(b)) = (apply, a, b) {
                        ph.calibrate(a, b, self.calib_m, self.calib_level);
                        self.calib = None;
                    }
                }
            }
        }
        if remove {
            self.photo = None;
            self.calib = None;
        }
        ui.add_space(space::M);
    }

    fn draw_dims(&self, painter: &egui::Painter, to_screen: &impl Fn([f64; 2]) -> Pos2, ink: Color32, accent: Color32) {
        let small = egui::FontId::proportional(size::SMALL);
        let soft = ink.gamma_multiply(0.75);
        let Some(shape) = self.design.shapes.get(self.active) else { return };
        if self.drawing.is_none() {
            for ring in &shape.rings {
                let n = ring.pts.len();
                if n < 3 {
                    continue;
                }
                for i in 0..n {
                    let (p, c, q) = (to_screen(ring.pts[(i + n - 1) % n]), to_screen(ring.pts[i]), to_screen(ring.pts[(i + 1) % n]));
                    if c.distance(p) < 36.0 || c.distance(q) < 36.0 {
                        continue;
                    }
                    let (a, b) = ((p - c).normalized(), (q - c).normalized());
                    let ang = ops::angle(ring, i);
                    let mut mid = (a + b).normalized();
                    if mid.length() < 0.5 {
                        mid = Vec2::new(-a.y, a.x);
                    }
                    let inward = if ang > 180.0 { -mid } else { mid };
                    if (ang - 90.0).abs() < 0.05 {
                        let s = 9.0;
                        let corner = [c + a * s, c + a * s + b * s, c + b * s];
                        painter.add(egui::Shape::line(corner.to_vec(), Stroke::new(1.0, soft)));
                    } else {
                        painter.text(c + inward * 22.0, egui::Align2::CENTER_CENTER, format!("{ang:.1}°"), small.clone(), soft);
                    }
                }
            }
        }
        if let Some(b) = ops::shape_bounds(shape) {
            let (lo, hi) = (to_screen([b[0], b[1]]), to_screen([b[2], b[3]]));
            let stroke = Stroke::new(1.0, soft);
            let tick = |at: Pos2, along: Vec2| {
                let t = Vec2::new(along.y, -along.x) * 4.0 + along * 4.0;
                painter.line_segment([at - t, at + t], stroke);
            };
            if hi.x - lo.x > 40.0 {
                let y = lo.y + 24.0;
                painter.line_segment([Pos2::new(lo.x, lo.y + 4.0), Pos2::new(lo.x, y + 4.0)], stroke);
                painter.line_segment([Pos2::new(hi.x, lo.y + 4.0), Pos2::new(hi.x, y + 4.0)], stroke);
                painter.line_segment([Pos2::new(lo.x, y), Pos2::new(hi.x, y)], stroke);
                tick(Pos2::new(lo.x, y), Vec2::X);
                tick(Pos2::new(hi.x, y), Vec2::X);
                painter.text(Pos2::new((lo.x + hi.x) / 2.0, y + 2.0), egui::Align2::CENTER_TOP, format!("{:.2} m", b[2] - b[0]), small.clone(), ink);
            }
            if lo.y - hi.y > 40.0 {
                let x = lo.x - 24.0;
                painter.line_segment([Pos2::new(lo.x - 4.0, lo.y), Pos2::new(x - 4.0, lo.y)], stroke);
                painter.line_segment([Pos2::new(lo.x - 4.0, hi.y), Pos2::new(x - 4.0, hi.y)], stroke);
                painter.line_segment([Pos2::new(x, lo.y), Pos2::new(x, hi.y)], stroke);
                tick(Pos2::new(x, lo.y), Vec2::Y);
                tick(Pos2::new(x, hi.y), Vec2::Y);
                let g = painter.layout_no_wrap(format!("{:.2} m", b[3] - b[1]), small.clone(), ink);
                let at = Pos2::new(x - 4.0, (lo.y + hi.y) / 2.0);
                painter.add(crate::theme::turned(g.clone(), at - Vec2::new(g.size().y / 2.0, 0.0), -std::f32::consts::FRAC_PI_2, ink));
            }
        }
        if self.sel.len() == 2 {
            let mut it = self.sel.iter().filter_map(|&v| self.design.point(v));
            if let (Some(a), Some(b)) = (it.next(), it.next()) {
                let (sa, sb) = (to_screen(a), to_screen(b));
                painter.extend(egui::Shape::dashed_line(&[sa, sb], Stroke::new(1.2, accent), 5.0, 4.0));
                let n = Vec2::new(-(sb - sa).y, (sb - sa).x).normalized();
                painter.text(sa + (sb - sa) * 0.5 + n * 12.0, egui::Align2::CENTER_CENTER, format!("{:.3} m", (b[0] - a[0]).hypot(b[1] - a[1])), small, accent);
            }
        }
    }

    fn side(&mut self, ui: &mut egui::Ui, map_middle: LatLon, out: &mut Vec<ActionCall>) {
        if self.sel.len() == 1 {
            let v = *self.sel.iter().next().unwrap();
            if let Some(p) = self.design.point(v) {
                crate::theme::section_title(ui, tr("Vertex"), None, |_| {});
                let mut q = p;
                let mut changed = false;
                egui::Grid::new("shapes_vertex").num_columns(2).show(ui, |ui| {
                    for (k, name) in [(0, "x"), (1, "y")] {
                        ui.label(name);
                        let r = ui.add(crate::theme::Number::new(&mut q[k]).step(0.1).speed(0.05).fixed_decimals(3).suffix(" m"));
                        changed |= self.tweak(&r);
                    }
                    ui.end_row();
                });
                if changed {
                    let pairs = self.pairs(&[v]);
                    if let Some(at) = self.design.point_mut(v) {
                        *at = q;
                    }
                    self.follow(pairs);
                }
                let ring = self.design.shapes[v.shape].rings[v.ring].clone();
                let mut len = ops::side(&ring, v.i);
                let mut ang = ops::angle(&ring, v.i);
                egui::Grid::new("shapes_side_angle").num_columns(2).show(ui, |ui| {
                    ui.label(tr("Side to the next")).on_hover_text(tr("Its end moves along it"));
                    let r = ui.add(crate::theme::Number::new(&mut len).step(0.1).range(0.01..=100_000.0).speed(0.05).fixed_decimals(3).suffix(" m"));
                    if self.tweak(&r) {
                        let next = Vertex { i: (v.i + 1) % ring.pts.len(), ..v };
                        let pairs = self.pairs(&[next]);
                        ops::set_side(&mut self.design.shapes[v.shape].rings[v.ring], v.i, len);
                        self.follow(pairs);
                    }
                    ui.end_row();
                    ui.label(tr("Angle inside")).on_hover_text(tr("The side to the next turns about this vertex"));
                    let r = ui.add(crate::theme::Number::new(&mut ang).range(1.0..=359.0).speed(0.5).fixed_decimals(2).suffix("°"));
                    if self.tweak(&r) {
                        let next = Vertex { i: (v.i + 1) % ring.pts.len(), ..v };
                        let pairs = self.pairs(&[next]);
                        ops::set_angle(&mut self.design.shapes[v.shape].rings[v.ring], v.i, ang);
                        self.follow(pairs);
                    }
                    ui.end_row();
                });
            }
            ui.add_space(space::M);
        } else if self.sel.len() == 2 {
            let mut it = self.sel.iter().filter_map(|&v| self.design.point(v));
            if let (Some(a), Some(b)) = (it.next(), it.next()) {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                crate::theme::section_title(ui, tr("Between the two"), None, |_| {});
                ui.label(trf("{d} m apart · Δx {x} m · Δy {y} m", &[("d", &format!("{:.3}", dx.hypot(dy))), ("x", &format!("{:.3}", dx.abs())), ("y", &format!("{:.3}", dy.abs()))]));
                ui.label(crate::theme::hint(tr("Level, Plumb or Spread them above")));
            }
            ui.add_space(space::M);
        } else if self.sel.len() > 1 {
            ui.label(crate::theme::hint(crate::i18n::trn("{n} vertex selected. Level, Plumb or Spread it above", "{n} vertices selected. Level, Plumb or Spread them above", self.sel.len())));
            ui.add_space(space::M);
        } else {
            ui.label(crate::theme::hint(crate::i18n::trf("Click a vertex to set it by numbers; {shift} adds to the selection; double-click a side for a new vertex; right drag moves the plane", &[("shift", &icons::shortcut("Shift"))])));
            ui.add_space(space::M);
        }

        self.transform(ui);
        self.plane_turn(ui);
        self.background(ui, map_middle);
        crate::theme::section_title(ui, tr("Shapes"), None, |_| {});
        let mut remove = None;
        for (s, shape) in self.design.shapes.iter().enumerate() {
            ui.horizontal(|ui| {
                let holes = shape.rings.len().saturating_sub(1);
                let mut text = trf("Shape {n}: {a} m²", &[("n", &(s + 1)), ("a", &format!("{:.2}", ops::area(shape)))]);
                if holes > 0 {
                    text = format!("{text} · {}", crate::i18n::trn("{n} hole", "{n} holes", holes));
                }
                let points: usize = shape.rings.iter().map(|r| r.pts.len()).sum();
                text = format!("{text} · {}", crate::i18n::trn("{n} point", "{n} points", points));
                if ui.selectable_label(s == self.active, text).on_hover_text(trf("Perimeter {p} m", &[("p", &format!("{:.2}", ops::perimeter(shape)))])).clicked() {
                    self.active = s;
                }
                if ui.small_button(icons::icon("x")).on_hover_text(tr("Remove this shape")).clicked() {
                    remove = Some(s);
                }
            });
        }
        if let Some(s) = remove {
            self.change(|w| {
                w.design.shapes.remove(s);
                w.sel.clear();
                w.drawing = None;
            });
        }
        if self.design.shapes.is_empty() {
            ui.label(crate::theme::hint(tr("None yet")));
        }

        ui.add_space(space::L);
        let problem = if self.drawing.is_some() { Some(tr("Finish drawing first").to_string()) } else { self.design.problem().map(|p| crate::i18n::tr_msg(&p)) };
        if let Some((at, rotation)) = self.frame {
            let from: Vec<&str> = self.design.shapes.iter().filter_map(|s| s.source.as_deref()).collect();
            crate::theme::section_title(ui, tr("On the map"), None, |_| {});
            ui.label(crate::theme::hint(trf("Opened from {ids}; shapes added here go on the map as new", &[("ids", &from.join(", "))])));
            let r = ui.add_enabled(problem.is_none(), egui::Button::new(icons::with("check", tr("Put back on the map"))));
            if let Some(p) = &problem {
                ui.label(crate::theme::hint(p));
            }
            if r.on_hover_text(crate::i18n::trf("One step on the map, undone with {undo} there. It moves, adds or takes out nodes and keeps tags", &[("undo", &crate::keymap::shown("edit.undo", "Cmd+Z"))])).clicked() {
                out.push(ActionCall::new("tool.shape_apply", json!({ "design": self.design, "at": [at.lat(), at.lon()], "rotation": rotation })));
            }
            if ui.button(icons::with("file-plus", tr("Make it a new design"))).on_hover_text(tr("Forget where it came from (placing it makes new areas)")).clicked() {
                self.frame = None;
                for s in &mut self.design.shapes {
                    s.source = None;
                    for r in &mut s.rings {
                        r.ids.clear();
                        r.way = None;
                    }
                }
            }
            return;
        }
        crate::theme::section_title(ui, tr("Place on the map"), None, |_| {});
        ui.horizontal(|ui| {
            ui.label(tr("Turned"));
            ui.add(crate::theme::Number::new(&mut self.rotation).range(-360.0..=360.0).speed(0.5).fixed_decimals(1).suffix("°")).on_hover_text(tr("Degrees clockwise"));
        });
        let ok = problem.is_none();
        if let (Some((at, rotation)), true) = (self.bg_frame, self.bg_imagery)
            && ui.add_enabled(ok, egui::Button::new(icons::with("layers", tr("Place over the imagery")))).on_hover_text(tr("Where it lies on the imagery under it here")).clicked()
        {
            out.push(ActionCall::new("tool.shape_place", json!({ "design": self.design, "at": [at.lat(), at.lon()], "rotation": rotation })));
        }
        let r = ui.add_enabled(ok, egui::Button::new(icons::with("mouse-pointer-click", tr("Place with a click on the map"))));
        if r.on_hover_text(tr("Its middle goes where you click (Esc gives up). Without tags, choose its type after")).clicked() {
            self.want_click = true;
        }
        let r = ui.add_enabled(ok, egui::Button::new(icons::with("map-pin", tr("Place in the middle of the map"))));
        if let Some(p) = &problem {
            ui.label(crate::theme::hint(p));
        }
        if r.on_hover_text(tr("Placed untagged, so choose its type after. Move or turn it there with the usual tools")).clicked() {
            out.push(self.place_call(map_middle));
        }
    }

    fn transform(&mut self, ui: &mut egui::Ui) {
        let Some(b) = self.design.shapes.get(self.active).and_then(ops::shape_bounds) else { return };
        if self.shown_for != Some(self.active) {
            (self.turned, self.slant, self.shown_for) = (0.0, 0.0, Some(self.active));
        }
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let (fx, fy) = (self.anchor.0 as f64 / 2.0, 1.0 - self.anchor.1 as f64 / 2.0);
        let at = [b[0] + w * fx, b[1] + h * fy];
        crate::theme::section_title(ui, trf("Shape {n}", &[("n", &(self.active + 1))]), None, |_| {});
        ui.horizontal_top(|ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
            let p = ui.painter_at(r);
            let inner = r.shrink(10.0);
            let dark = ui.visuals().dark_mode;
            p.rect_filled(inner, 1.0, if dark { Color32::from_gray(92) } else { Color32::from_gray(196) });
            let spot = |c: u8, row: u8| Pos2::new(inner.left() + inner.width() * c as f32 / 2.0, inner.top() + inner.height() * row as f32 / 2.0);
            for c in 0..3u8 {
                for row in 0..3u8 {
                    let on = (c, row) == self.anchor;
                    let s = if on { 11.0 } else { 6.0 };
                    let fill = if on { if dark { Color32::WHITE } else { Color32::BLACK } } else if dark { Color32::from_gray(160) } else { Color32::from_gray(120) };
                    p.rect_filled(Rect::from_center_size(spot(c, row), Vec2::splat(s)), 1.0, fill);
                }
            }
            if let Some(q) = resp.on_hover_text(tr("Where X and Y are measured from, and what turning, slanting and resizing keep in place")).interact_pointer_pos().filter(|_| ui.input(|i| i.pointer.primary_clicked())) {
                let pick = |v: f32, lo: f32, len: f32| (((v - lo) / len * 2.0).round().clamp(0.0, 2.0)) as u8;
                self.anchor = (pick(q.x, inner.left(), inner.width()), pick(q.y, inner.top(), inner.height()));
            }
            let si = self.active;
            egui::Grid::new("shapes_transform").num_columns(5).spacing([space::S, space::XS]).show(ui, |ui| {
                let mut x = at[0];
                ui.label("X:");
                let r = ui.add(crate::theme::Number::new(&mut x).step(0.1).speed(0.05).fixed_decimals(2).suffix(" m"));
                if self.tweak(&r) {
                    ops::translate(&mut self.design.shapes[si], [x - at[0], 0.0]);
                }
                let mut nw = w;
                ui.label("W:");
                let r = ui.add(crate::theme::Number::new(&mut nw).step(0.1).range(0.01..=100_000.0).speed(0.05).fixed_decimals(2).suffix(" m"));
                if self.tweak(&r) && w > 1e-9 {
                    let k = nw / w;
                    ops::scale(&mut self.design.shapes[si], at, k, if self.lock { k } else { 1.0 });
                }
                let lock = if self.lock { "link" } else { "unlink" };
                if ui.add(egui::Button::new(icons::icon(lock)).frame(false)).on_hover_text(if self.lock { tr("Width and height kept in proportion") } else { tr("Width and height apart") }).clicked() {
                    self.lock = !self.lock;
                }
                ui.end_row();
                let mut y = at[1];
                ui.label("Y:");
                let r = ui.add(crate::theme::Number::new(&mut y).step(0.1).speed(0.05).fixed_decimals(2).suffix(" m"));
                if self.tweak(&r) {
                    ops::translate(&mut self.design.shapes[si], [0.0, y - at[1]]);
                }
                let mut nh = h;
                ui.label("H:");
                let r = ui.add(crate::theme::Number::new(&mut nh).step(0.1).range(0.01..=100_000.0).speed(0.05).fixed_decimals(2).suffix(" m"));
                if self.tweak(&r) && h > 1e-9 {
                    let k = nh / h;
                    ops::scale(&mut self.design.shapes[si], at, if self.lock { k } else { 1.0 }, k);
                }
                ui.end_row();
                let mut turn = self.turned;
                ui.label("R:").on_hover_text(tr("Turn, degrees counter-clockwise"));
                let r = ui.add(crate::theme::Number::new(&mut turn).range(-360.0..=360.0).speed(0.5).fixed_decimals(1).suffix("°"));
                if self.tweak(&r) {
                    let about = *self.pivot.get_or_insert(at);
                    ops::rotate(&mut self.design.shapes[si], about, turn - self.turned);
                    self.turned = turn;
                }
                let mut slant = self.slant;
                ui.label("S:").on_hover_text(tr("Slant sideways, degrees"));
                let r = ui.add(crate::theme::Number::new(&mut slant).range(-80.0..=80.0).speed(0.5).fixed_decimals(1).suffix("°"));
                if self.tweak(&r) {
                    let about = *self.pivot.get_or_insert(at);
                    ops::shear(&mut self.design.shapes[si], about, self.slant, slant);
                    self.slant = slant;
                }
                ui.end_row();
            });
        });
        ui.add_space(space::M);
    }

    fn plane_turn(&mut self, ui: &mut egui::Ui) {
        if self.design.shapes.is_empty() {
            return;
        }
        crate::theme::section_title(ui, tr("Axes"), None, |ui| {
            crate::theme::info(ui, tr("Turn the axes the shapes are measured in. Here they turn with them, while on the map they stay where they are"));
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(icons::icon("rotate-ccw")).on_hover_text(tr("The axes a quarter turn to the right (the shapes turn left here)")).clicked() {
                self.turn_plane(90.0);
            }
            if ui.button(icons::icon("rotate-cw")).on_hover_text(tr("The axes a quarter turn to the left (the shapes turn right here)")).clicked() {
                self.turn_plane(-90.0);
            }
            let id = egui::Id::unique("shapes_turn_by");
            let mut by: f64 = ui.data(|d| d.get_temp(id)).unwrap_or(15.0);
            ui.add(crate::theme::Number::new(&mut by).range(-180.0..=180.0).speed(0.5).fixed_decimals(1).suffix("°"));
            ui.data_mut(|d| d.insert_temp(id, by));
            if ui.button(tr("Turn")).on_hover_text(tr("Turn the axes so many degrees (the shapes turn as many counter-clockwise here)")).clicked() {
                self.turn_plane(by);
            }
            let level = (self.sel.len() == 1).then(|| *self.sel.iter().next().unwrap()).and_then(|v| {
                let ring = &self.design.shapes.get(v.shape)?.rings.get(v.ring)?.pts;
                let (a, b) = (ring[v.i], ring[(v.i + 1) % ring.len()]);
                Some(-(b[1] - a[1]).atan2(b[0] - a[0]).to_degrees())
            });
            if ui.add_enabled(level.is_some(), egui::Button::new(icons::with("move-horizontal", tr("Side along x")))).on_hover_text(tr("Turn the axes so x runs along the side after the selected vertex")).clicked()
                && let Some(d) = level
            {
                self.turn_plane(d);
            }
        });
        ui.add_space(space::M);
    }

    fn tweak(&mut self, r: &egui::Response) -> bool {
        if r.changed() {
            if self.tweaking != Some(r.id) {
                self.change(|_| {});
                self.tweaking = Some(r.id);
            }
            return true;
        }
        if self.tweaking == Some(r.id) && !r.dragged() && !r.has_focus() && !r.is_pointer_button_down_on() {
            self.tweaking = None;
            self.pivot = None;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, RawInput};

    fn press(key: Key, modifiers: Modifiers) -> RawInput {
        RawInput { events: vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }], ..Default::default() }
    }

    #[test]
    fn flipped_in_place_over_its_anchor() {
        let mut w = ShapesWindow::default();
        w.add_shape(Ring::new(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [2.0, 4.0]]));
        let b = ops::shape_bounds(&w.design.shapes[0]).unwrap();
        w.anchor = (1, 1);
        w.mirror(Axis::Vertical);
        assert_eq!(w.design.shapes.len(), 1, "no copy");
        assert_eq!(ops::shape_bounds(&w.design.shapes[0]), Some(b));
        assert!(w.design.shapes[0].rings[0].pts.contains(&[b[0] + 8.0, b[1] + 4.0]), "the slanted side on the other hand");
        w.anchor = (2, 1);
        w.mirror(Axis::Vertical);
        assert_eq!(ops::shape_bounds(&w.design.shapes[0]), Some([b[2], b[1], b[2] + 10.0, b[3]]));
    }

    #[test]
    fn opened_again_it_starts_afresh() {
        let at = Some((LatLon::from_degrees(40.0, -3.0), 0.0));
        let from_map = |id: &str| Design { shapes: vec![Shape { rings: vec![ops::rectangle(20.0, 10.0)], source: Some(id.into()) }] };
        let mut w = ShapesWindow::default();
        w.show_design(Some(from_map("w1")), at);
        w.grid = 0.5;
        w.symmetry = Some(Axis::Vertical);
        w.turned = 15.0;
        w.scroll_top = false;
        w.show_design(Some(from_map("w1")), at);
        assert_eq!((w.symmetry, w.turned, w.scroll_top), (Some(Axis::Vertical), 15.0, false));
        w.show_design(Some(from_map("w2")), at);
        assert_eq!((w.symmetry, w.turned, w.scroll_top, w.grid), (None, 0.0, true, 0.5));
        assert_eq!(w.sources(), ["w2"]);
        w.close();
        w.show_design(None, None);
        assert!(w.open && w.design.shapes.is_empty() && w.axes().is_none() && w.undo.is_empty());
        w.add_shape(ops::rectangle(1.0, 1.0));
        w.show_design(None, None);
        assert_eq!(w.design.shapes.len(), 1);
    }

    #[test]
    fn symmetric_points_come_and_go_in_pairs() {
        let mut w = ShapesWindow::default();
        w.add_shape(ops::rectangle(10.0, 4.0));
        w.symmetry = Some(Axis::Vertical);
        let (axis, at) = w.axis().unwrap();
        let v = Vertex { shape: 0, ring: 0, i: 1 };
        let x = w.design.point(v).unwrap()[0];
        let added = ops::insert_symmetric(&mut w.design, v, [x, 1.0], Some((axis, at)));
        assert_eq!(added.len(), 2);
        assert_eq!(w.design.shapes[0].rings[0].pts.len(), 6);
        w.sel = [added[0]].into();
        w.delete_selected();
        assert_eq!(w.design.shapes[0].rings[0].pts.len(), 4);
    }

    #[test]
    fn axes_turned_the_map_stays() {
        let mut w = ShapesWindow::default();
        w.add_shape(ops::rectangle(10.0, 4.0));
        let at = LatLon::from_degrees(19.4443, -99.1668);
        w.frame = Some((at, -30.0));
        let v = Vertex { shape: 0, ring: 0, i: 2 };
        let on_map = |w: &ShapesWindow| {
            let (at, r) = w.frame.unwrap();
            mapache_mod_shapes::place::to_map(at, r, w.design.point(v).unwrap())
        };
        let before = on_map(&w);
        let was = w.design.point(v);
        w.turn_plane(37.5);
        assert_ne!(w.design.point(v), was, "turned here");
        let after = on_map(&w);
        assert!((before.lat() - after.lat()).abs() < 2e-7 && (before.lon() - after.lon()).abs() < 2e-7, "{before:?} {after:?}");
        w.step_back();
        assert_eq!(w.frame.map(|f| f.1), Some(-30.0));
        assert_eq!(w.design.point(v), was);
    }

    #[test]
    fn a_photo_calibrated_by_two_points() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture("t", egui::ColorImage::filled([4, 2], Color32::WHITE), egui::TextureOptions::LINEAR);
        let mut ph = Photo { name: String::new(), texture, aspect: 0.5, center: [10.0, 5.0], width: 20.0, turn: 0.0, opacity: 1.0 };
        let (a, b) = ([2.0, 1.0], [6.0, 1.0]);
        ph.calibrate(a, b, 6.0, false);
        assert!((ph.width - 30.0).abs() < 1e-9);
        assert!((ph.center[0] - 14.0).abs() < 1e-9 && (ph.center[1] - 7.0).abs() < 1e-9, "{:?}", ph.center);
        let mut ph2 = Photo { name: String::new(), texture: ph.texture.clone(), aspect: 0.5, center: [3.0, 3.0], width: 10.0, turn: 0.0, opacity: 1.0 };
        ph2.calibrate([0.0, 0.0], [3.0, 3.0], 3.0 * 2f64.sqrt(), true);
        assert!((ph2.turn + 45.0).abs() < 1e-9, "{}", ph2.turn);
        assert!((ph2.center[0] - 18f64.sqrt()).abs() < 1e-9 && ph2.center[1].abs() < 1e-9, "{:?}", ph2.center);
    }

    #[test]
    fn its_keys_undo_redo_and_delete_here() {
        let ctx = egui::Context::default();
        let mut w = ShapesWindow::default();
        w.add_shape(ops::rectangle(10.0, 4.0));
        w.add_shape(ops::rectangle(2.0, 2.0));
        assert_eq!(w.design.shapes.len(), 2);
        let mut used = false;
        ctx.run_ui(press(Key::Z, Modifiers::COMMAND), |ui| used = w.keys(ui.ctx())).textures_delta.clear();
        assert!(used && w.design.shapes.len() == 1, "⌘Z undid the second shape");
        ctx.run_ui(press(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT), |ui| used = w.keys(ui.ctx())).textures_delta.clear();
        assert!(used && w.design.shapes.len() == 2, "⇧⌘Z redid it, not undid again");
        w.sel = [Vertex { shape: 0, ring: 0, i: 0 }].into();
        ctx.run_ui(press(Key::Delete, Modifiers::NONE), |ui| used = w.keys(ui.ctx())).textures_delta.clear();
        assert_eq!(w.design.shapes[0].rings[0].pts.len(), 3);
        ctx.run_ui(press(Key::A, Modifiers::NONE), |ui| used = w.keys(ui.ctx())).textures_delta.clear();
        assert!(!used);
    }
}
