//! Catppuccin Mocha — the app's one color source. Every color literal in
//! the app must trace to a token here.
//!
//! Shader channels are inline WGSL literals (wgsl can't see Rust consts);
//! their fractions (hex/255) and tokens:
//!   surface2 #585b70 → [0.345, 0.357, 0.439]  (fs_mesh base)
//!   surface1 #45475a → [0.271, 0.278, 0.353]  (fs_line)
//!   sapphire #74c7ec → [0.455, 0.780, 0.925]  (fs_sketch)
//!   peach    #fab387 → [0.980, 0.702, 0.529]  (fs_highlight)
//!   yellow   #f9e2af → [0.976, 0.886, 0.686]  (fs_hover)
//!   mauve    #cba6f7 → [0.796, 0.651, 0.969]  (fs_dimension)
//!   lavender #b4befe → [0.706, 0.745, 0.996]  (fs_dimension_highlight)
//!   surface0 #313244 → [0.192, 0.196, 0.267]  (fs_plane, α 0.5)
//!   overlay0 #6c7086 → [0.424, 0.439, 0.525]  (fs_plane_edge)

use eframe::egui;

pub const BASE: egui::Color32 = egui::Color32::from_rgb(0x1e, 0x1e, 0x2e);
pub const MANTLE: egui::Color32 = egui::Color32::from_rgb(0x18, 0x18, 0x25);
pub const CRUST: egui::Color32 = egui::Color32::from_rgb(0x11, 0x11, 0x1b);
pub const SURFACE0: egui::Color32 = egui::Color32::from_rgb(0x31, 0x32, 0x44);
pub const SURFACE1: egui::Color32 = egui::Color32::from_rgb(0x45, 0x47, 0x5a);
/// Shader-only tokens: referenced by inline WGSL literals (the fraction
/// table in this module's docs), not by Rust code.
#[allow(dead_code)]
pub const OVERLAY0: egui::Color32 = egui::Color32::from_rgb(0x6c, 0x70, 0x86);
pub const TEXT: egui::Color32 = egui::Color32::from_rgb(0xcd, 0xd6, 0xf4);
#[allow(dead_code)]
pub const SUBTEXT0: egui::Color32 = egui::Color32::from_rgb(0xa6, 0xad, 0xc8);
pub const BLUE: egui::Color32 = egui::Color32::from_rgb(0x89, 0xb4, 0xfa);
#[allow(dead_code)]
pub const LAVENDER: egui::Color32 = egui::Color32::from_rgb(0xb4, 0xbe, 0xfe);
#[allow(dead_code)]
pub const SAPPHIRE: egui::Color32 = egui::Color32::from_rgb(0x74, 0xc7, 0xec);
pub const GREEN: egui::Color32 = egui::Color32::from_rgb(0xa6, 0xe3, 0xa1);
pub const YELLOW: egui::Color32 = egui::Color32::from_rgb(0xf9, 0xe2, 0xaf);
#[allow(dead_code)]
pub const PEACH: egui::Color32 = egui::Color32::from_rgb(0xfa, 0xb3, 0x87);
pub const MAUVE: egui::Color32 = egui::Color32::from_rgb(0xcb, 0xa6, 0xf7);
pub const RED: egui::Color32 = egui::Color32::from_rgb(0xf3, 0x8b, 0xa8);

/// Status-line severity (moved here: a presentation concept). The hue
/// mapping — green/yellow/red — was the requester's decision; the shades
/// are Catppuccin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusSeverity {
    /// Neutral instruction (e.g. an armed tool's next step).
    #[default]
    Info,
    /// Something worked (solve OK, dimension added).
    Success,
    /// The action was refused or ineffective (blank name, same point twice).
    Warning,
    /// The edit broke the sketch (solver failure).
    Error,
}

pub fn severity_color(sev: StatusSeverity) -> egui::Color32 {
    match sev {
        StatusSeverity::Info => TEXT,
        StatusSeverity::Success => GREEN,
        StatusSeverity::Warning => YELLOW,
        StatusSeverity::Error => RED,
    }
}

/// Apply the Mocha chrome to egui once at startup, before the first frame.
/// Both themes get the same treatment: the app never switches to light.
pub fn apply_egui(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.panel_fill = MANTLE;
        v.window_fill = MANTLE;
        v.extreme_bg_color = CRUST;
        v.faint_bg_color = SURFACE0;
        v.override_text_color = Some(TEXT);
        v.widgets.noninteractive.bg_fill = SURFACE0;
        v.widgets.noninteractive.fg_stroke.color = SUBTEXT0;
        v.widgets.inactive.bg_fill = SURFACE0;
        v.widgets.inactive.fg_stroke.color = TEXT;
        v.widgets.hovered.bg_fill = SURFACE1;
        v.widgets.hovered.fg_stroke.color = TEXT;
        v.widgets.active.bg_fill = SURFACE1;
        v.widgets.active.fg_stroke.color = TEXT;
        v.selection.bg_fill = BLUE.gamma_multiply(0.5);
        v.selection.stroke.color = TEXT;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_colors_map_to_catppuccin_tokens() {
        assert_eq!(severity_color(StatusSeverity::Info), TEXT);
        assert_eq!(severity_color(StatusSeverity::Success), GREEN);
        assert_eq!(severity_color(StatusSeverity::Warning), YELLOW);
        assert_eq!(severity_color(StatusSeverity::Error), RED);
    }

    #[test]
    fn apply_egui_sets_panel_fill_to_mantle() {
        let ctx = egui::Context::default();
        apply_egui(&ctx);
        assert_eq!(ctx.style_of(egui::Theme::Dark).visuals.panel_fill, MANTLE);
        assert_eq!(ctx.style_of(egui::Theme::Light).visuals.panel_fill, MANTLE);
        // Weak/secondary text (egui's dim slot) must be the subtext token.
        assert_eq!(
            ctx.style_of(egui::Theme::Dark).visuals.widgets.noninteractive.fg_stroke.color,
            SUBTEXT0
        );
    }
}
