//! Cores, tipografia e molduras no estilo escuro do NitroSense.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke, TextStyle,
};

/// Vermelho da marca, usado na seleção e nos alertas.
pub const ACCENT: Color32 = Color32::from_rgb(232, 50, 60);
/// Cores fixas de cada FAN nos gráficos e no editor.
pub const CPU_COLOR: Color32 = Color32::from_rgb(56, 189, 248);
pub const GPU_COLOR: Color32 = Color32::from_rgb(192, 132, 252);
/// Escala de temperatura dos medidores.
pub const COOL: Color32 = Color32::from_rgb(74, 222, 128);
pub const WARM: Color32 = Color32::from_rgb(245, 165, 36);
pub const HOT: Color32 = Color32::from_rgb(239, 68, 68);

pub const BG: Color32 = Color32::from_rgb(13, 14, 17);
pub const CARD: Color32 = Color32::from_rgb(22, 24, 28);
pub const CARD_STROKE: Color32 = Color32::from_rgb(38, 41, 47);
pub const TRACK: Color32 = Color32::from_rgb(36, 39, 45);
pub const TEXT: Color32 = Color32::from_rgb(232, 234, 238);
pub const WEAK: Color32 = Color32::from_rgb(140, 146, 156);

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        use FontFamily::Proportional;
        style.text_styles = [
            (TextStyle::Small, FontId::new(11.5, Proportional)),
            (TextStyle::Body, FontId::new(14.0, Proportional)),
            (TextStyle::Button, FontId::new(14.0, Proportional)),
            (TextStyle::Heading, FontId::new(20.0, Proportional)),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.slider_width = 260.0;
        style.spacing.interact_size.y = 26.0;

        let visuals = &mut style.visuals;
        visuals.panel_fill = BG;
        visuals.window_fill = CARD;
        visuals.extreme_bg_color = Color32::from_rgb(16, 17, 20);
        visuals.faint_bg_color = CARD;
        visuals.override_text_color = Some(TEXT);
        visuals.weak_text_color = Some(WEAK);
        visuals.selection.bg_fill = ACCENT;
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.slider_trailing_fill = true;
        let radius = CornerRadius::same(6);
        for (state, fill) in [
            (&mut visuals.widgets.inactive, Color32::from_rgb(34, 37, 43)),
            (&mut visuals.widgets.hovered, Color32::from_rgb(46, 50, 58)),
            (&mut visuals.widgets.active, Color32::from_rgb(56, 60, 70)),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.corner_radius = radius;
        }
        visuals.widgets.noninteractive.corner_radius = radius;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, CARD_STROKE);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(70, 75, 85));
    });
}

/// Moldura dos blocos da janela.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_STROKE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

/// Título de um bloco, em maiúsculas pequenas como no NitroSense.
pub fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(12.0)
            .strong()
            .color(WEAK)
            .extra_letter_spacing(1.2),
    );
}

/// Faixa colorida de aviso, com título e detalhe.
pub fn banner(ui: &mut egui::Ui, color: Color32, title: &str, detail: &str) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.7)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(title).strong().color(color));
                ui.label(detail);
            });
        });
}
