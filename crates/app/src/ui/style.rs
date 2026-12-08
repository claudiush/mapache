use std::sync::Arc;

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, TextStyle};

use super::tokens::{ACCENT, MARGIN, ROW, SEMIBOLD, default_link, ink_on, radius, size, space};

const DARK_WINDOW: u8 = 48;

pub(crate) fn window_fill(v: &egui::Visuals) -> Color32 {
    if v.dark_mode { Color32::from_gray(DARK_WINDOW) } else { v.window_fill }
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    };
    add("inter", include_bytes!("../../assets/fonts/Inter-Regular.ttf"));
    add("inter-semibold", include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"));
    add("jetbrains-mono", include_bytes!("../../assets/fonts/JetBrainsMonoNL-Regular.ttf"));
    fonts.font_data.insert(
        "lucide".to_string(),
        Arc::new(FontData::from_static(include_bytes!("../../assets/fonts/lucide.ttf")).tweak(egui::FontTweak {
            scale: 1.1,
            y_offset_factor: 0.08,
            ..Default::default()
        })),
    );

    let fallbacks_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let fallbacks_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let with = |first: &str, rest: &[String]| -> Vec<String> {
        std::iter::once(first.to_string()).chain(rest.iter().cloned()).collect()
    };
    fonts.families.insert(FontFamily::Proportional, with("inter", &fallbacks_prop));
    fonts.families.insert(FontFamily::Monospace, with("jetbrains-mono", &fallbacks_mono));
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), with("inter-semibold", &fallbacks_prop));
    for fam in fonts.families.values_mut() {
        fam.insert(0, "lucide".to_string());
    }
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(size::TITLE, FontFamily::Name(SEMIBOLD.into()))),
            (TextStyle::Body, FontId::new(size::BODY, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(size::BODY, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(size::SMALL, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(size::MONO, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(space::M, space::S);
        style.spacing.button_padding = egui::vec2(space::M, space::S);
        style.spacing.interact_size.y = ROW;
        style.spacing.window_margin = egui::Margin::same(MARGIN as i8);
        style.spacing.menu_margin = egui::Margin::same(space::M as i8);
        style.spacing.indent = space::L + space::XS;
        style.spacing.scroll.floating_allocated_width = style.spacing.scroll.bar_width + space::S;
    });
    set_colors(ctx, None, None);
}

pub fn set_colors(ctx: &egui::Context, accent: Option<Color32>, link: Option<Color32>) {
    let accent = accent.unwrap_or(ACCENT);
    ctx.style_mut_of(egui::Theme::Dark, |s| palette(&mut s.visuals, false, accent, link));
    ctx.style_mut_of(egui::Theme::Light, |s| palette(&mut s.visuals, true, accent, link));
}

pub fn theme_preference(setting: &str) -> egui::ThemePreference {
    match setting {
        "light" => egui::ThemePreference::Light,
        "system" => egui::ThemePreference::System,
        _ => egui::ThemePreference::Dark,
    }
}

pub fn set_theme(ctx: &egui::Context, setting: &str) {
    ctx.set_theme(theme_preference(setting));
}

fn palette(v: &mut egui::Visuals, light: bool, accent: Color32, link: Option<Color32>) {
    let grey = |g: u8| Color32::from_gray(if light { 255 - g / 2 - g / 4 + 8 } else { g });
    let (panel, window, faint, sunken) = if light { (grey(43), grey(36), grey(51), Color32::from_gray(252)) } else { (grey(43), grey(58), grey(51), grey(29)) };
    v.panel_fill = panel;
    v.window_fill = window;
    v.faint_bg_color = faint;
    v.extreme_bg_color = sunken;
    v.code_bg_color = sunken;
    v.window_stroke = egui::Stroke::new(1.0, if light { Color32::from_gray(190) } else { grey(75) });
    let shade = |a: u8| Color32::from_black_alpha(if light { a / 2 } else { a });
    v.window_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 12, spread: 0, color: shade(90) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 2], blur: 6, spread: 0, color: shade(80) };
    v.window_corner_radius = radius::L.into();
    v.menu_corner_radius = 5.0.into();
    v.selection.bg_fill = accent;
    v.selection.stroke = egui::Stroke::new(1.0, ink_on(accent));
    v.hyperlink_color = link.unwrap_or_else(|| default_link(light));
    let (inactive, hovered, open) = if light {
        (Color32::from_gray(214), Color32::from_gray(200), Color32::from_gray(214))
    } else {
        (grey(61), grey(74), grey(61))
    };
    for (w, fill) in [
        (&mut v.widgets.noninteractive, panel),
        (&mut v.widgets.inactive, inactive),
        (&mut v.widgets.hovered, hovered),
        (&mut v.widgets.active, if light { Color32::from_gray(186) } else { grey(92) }),
        (&mut v.widgets.open, open),
    ] {
        w.corner_radius = radius::M.into();
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
    }
    let text = if light { Color32::from_gray(28) } else { Color32::from_gray(230) };
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, if light { Color32::from_gray(205) } else { grey(36) });
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, text);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, text);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, text);
    v.widgets.open.fg_stroke = egui::Stroke::new(1.0, text);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0, if light { Color32::BLACK } else { Color32::WHITE });
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, if light { Color32::from_gray(150) } else { grey(110) });
    v.text_edit_bg_color = Some(if light { Color32::WHITE } else { grey(32) });
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, if light { Color32::from_gray(185) } else { grey(58) });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::RawInput;

    #[test]
    fn system_theme_follows_the_computer() {
        let ctx = egui::Context::default();
        let theme_when = |ctx: &egui::Context, system: egui::Theme| {
            ctx.run_ui(RawInput { system_theme: Some(system), ..Default::default() }, |_| {}).textures_delta.clear();
            ctx.theme()
        };
        set_theme(&ctx, "system");
        assert_eq!(theme_when(&ctx, egui::Theme::Light), egui::Theme::Light);
        assert_eq!(theme_when(&ctx, egui::Theme::Dark), egui::Theme::Dark, "changes when the computer does");
        set_theme(&ctx, "dark");
        assert_eq!(theme_when(&ctx, egui::Theme::Light), egui::Theme::Dark, "a theme chosen stays");
        set_theme(&ctx, "");
        assert_eq!(theme_when(&ctx, egui::Theme::Light), egui::Theme::Dark, "dark by default");
    }
}
