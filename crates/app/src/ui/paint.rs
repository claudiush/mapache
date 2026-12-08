use std::sync::Arc;

use eframe::egui::{self, Color32};

pub fn turned_origin(centre: egui::Pos2, size: egui::Vec2, angle: f32) -> egui::Pos2 {
    centre - egui::emath::Rot2::from_angle(angle) * (size / 2.0)
}

pub fn turned(g: Arc<egui::Galley>, centre: egui::Pos2, angle: f32, color: Color32) -> egui::Shape {
    egui::Shape::Text(egui::epaint::TextShape::new(turned_origin(centre, g.size(), angle), g, color).with_angle(angle))
}
