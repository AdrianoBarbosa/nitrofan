//! Cores, tipografia e molduras no estilo do NitroSense, em tema escuro e claro.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke, TextStyle, Theme,
};

/// Todas as cores pintadas à mão. Cada tema tem a sua.
pub struct Palette {
    /// Vermelho da marca, usado na seleção e nos alertas.
    pub accent: Color32,
    /// Cores fixas de cada FAN nos gráficos e no editor, na ordem `[CPU, GPU]`.
    pub fans: [Color32; 2],
    /// Escala de temperatura dos medidores.
    pub cool: Color32,
    pub warm: Color32,
    pub hot: Color32,
    pub bg: Color32,
    pub header: Color32,
    pub card: Color32,
    pub card_stroke: Color32,
    /// Trilho dos medidores e fundo dos controles desligados.
    pub track: Color32,
    /// Marcas a cada 10 °C em volta do medidor.
    pub tick: Color32,
    pub text: Color32,
    pub weak: Color32,
    /// Botões segmentados fora da seleção.
    pub segment: Color32,
    pub segment_hover: Color32,
    /// Interruptor desligado.
    pub toggle_off: Color32,
    /// Faixa abaixo da velocidade mínima no editor de curva.
    pub shade: Color32,
    /// Linha e ponto do "agora" no editor de curva.
    pub marker: Color32,
    pub now: Color32,
    /// Contorno da bolinha branca do medidor, para ela não sumir no fundo claro.
    pub knob_stroke: Color32,
    pub extreme_bg: Color32,
    pub widget: [Color32; 3],
    pub hover_stroke: Color32,
}

impl Palette {
    pub fn fan(&self, fan: usize) -> Color32 {
        self.fans[fan]
    }
}

pub const DARK: Palette = Palette {
    accent: Color32::from_rgb(232, 50, 60),
    fans: [
        Color32::from_rgb(56, 189, 248),
        Color32::from_rgb(192, 132, 252),
    ],
    cool: Color32::from_rgb(74, 222, 128),
    warm: Color32::from_rgb(245, 165, 36),
    hot: Color32::from_rgb(239, 68, 68),
    bg: Color32::from_rgb(13, 14, 17),
    header: Color32::from_rgb(18, 19, 23),
    card: Color32::from_rgb(22, 24, 28),
    card_stroke: Color32::from_rgb(38, 41, 47),
    track: Color32::from_rgb(36, 39, 45),
    tick: Color32::from_rgb(58, 62, 72),
    text: Color32::from_rgb(232, 234, 238),
    weak: Color32::from_rgb(140, 146, 156),
    segment: Color32::from_rgb(30, 33, 38),
    segment_hover: Color32::from_rgb(44, 48, 56),
    toggle_off: Color32::from_rgb(52, 56, 64),
    shade: Color32::from_rgba_premultiplied(6, 6, 6, 6),
    marker: Color32::from_rgba_premultiplied(120, 120, 120, 120),
    now: Color32::WHITE,
    knob_stroke: Color32::TRANSPARENT,
    extreme_bg: Color32::from_rgb(16, 17, 20),
    widget: [
        Color32::from_rgb(34, 37, 43),
        Color32::from_rgb(46, 50, 58),
        Color32::from_rgb(56, 60, 70),
    ],
    hover_stroke: Color32::from_rgb(70, 75, 85),
};

/// Tema claro: cartões brancos sobre cinza frio, cores das FANs e da
/// temperatura mais escuras para manter o contraste com o fundo.
pub const LIGHT: Palette = Palette {
    accent: Color32::from_rgb(214, 36, 48),
    fans: [
        Color32::from_rgb(2, 132, 199),
        Color32::from_rgb(147, 51, 234),
    ],
    cool: Color32::from_rgb(22, 163, 74),
    warm: Color32::from_rgb(217, 119, 6),
    hot: Color32::from_rgb(220, 38, 38),
    bg: Color32::from_rgb(236, 238, 242),
    header: Color32::from_rgb(250, 250, 252),
    card: Color32::from_rgb(255, 255, 255),
    card_stroke: Color32::from_rgb(218, 222, 228),
    track: Color32::from_rgb(228, 231, 236),
    tick: Color32::from_rgb(196, 201, 209),
    text: Color32::from_rgb(24, 27, 33),
    weak: Color32::from_rgb(98, 105, 116),
    segment: Color32::from_rgb(244, 245, 248),
    segment_hover: Color32::from_rgb(230, 233, 238),
    toggle_off: Color32::from_rgb(196, 201, 209),
    shade: Color32::from_black_alpha(10),
    marker: Color32::from_black_alpha(150),
    now: Color32::from_rgb(24, 27, 33),
    knob_stroke: Color32::from_rgb(160, 166, 176),
    extreme_bg: Color32::from_rgb(249, 250, 251),
    widget: [
        Color32::from_rgb(228, 231, 236),
        Color32::from_rgb(216, 220, 227),
        Color32::from_rgb(204, 209, 217),
    ],
    hover_stroke: Color32::from_rgb(170, 176, 186),
};

/// A paleta do tema em uso nesta parte da janela.
pub fn palette(ui: &egui::Ui) -> &'static Palette {
    of(ui.visuals().dark_mode)
}

pub fn of(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

pub fn apply(ctx: &egui::Context) {
    for (theme, palette) in [(Theme::Dark, &DARK), (Theme::Light, &LIGHT)] {
        ctx.style_mut_of(theme, |style| configure(style, palette));
    }
    ctx.set_theme(Theme::Dark);
}

fn configure(style: &mut egui::Style, p: &Palette) {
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
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card;
    visuals.window_stroke = Stroke::new(1.0, p.card_stroke);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.extreme_bg_color = p.extreme_bg;
    visuals.faint_bg_color = p.card;
    visuals.override_text_color = Some(p.text);
    visuals.weak_text_color = Some(p.weak);
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.slider_trailing_fill = true;
    let radius = CornerRadius::same(6);
    for (state, fill) in [
        (&mut visuals.widgets.inactive, p.widget[0]),
        (&mut visuals.widgets.hovered, p.widget[1]),
        (&mut visuals.widgets.active, p.widget[2]),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.corner_radius = radius;
    }
    visuals.widgets.noninteractive.corner_radius = radius;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.card_stroke);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.hover_stroke);
}

/// Moldura dos blocos da janela.
pub fn card(ui: &egui::Ui) -> egui::Frame {
    let p = palette(ui);
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.card_stroke))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

/// Título de um bloco, em maiúsculas pequenas como no NitroSense.
pub fn title(ui: &mut egui::Ui, text: &str) {
    let weak = palette(ui).weak;
    ui.label(
        RichText::new(text.to_uppercase())
            .size(12.0)
            .strong()
            .color(weak)
            .extra_letter_spacing(1.2),
    );
}

/// Faixa colorida de aviso, com título e detalhe.
pub fn banner(ui: &mut egui::Ui, color: Color32, title: &str, detail: &str) {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(color.gamma_multiply(if dark { 0.16 } else { 0.10 }))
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
