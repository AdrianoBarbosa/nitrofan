//! Medidores, controles segmentados, editor de curva e gráficos.

use crate::theme::{self, Palette};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, vec2,
};
use egui_plot::{
    Axis, AxisHints, GridMark, HoverPosition, Line, LineStyle, Plot, PlotPoint, PlotPoints, Points,
    Span, VLine,
};
use nitrofan_common::{CPU, GPU, HISTORY, MIN_DUTY, Sample, TICK_SECS, duty_at};
use std::{collections::VecDeque, f32::consts::PI, ops::RangeInclusive};

/// Topo das escalas de RPM, um pouco acima do máximo das FANs do Nitro 5.
const RPM_TOP: f64 = 6500.0;

/// Mistura a escala de temperatura: verde, âmbar e vermelho.
fn temp_gradient(p: &Palette, temp: f32) -> Color32 {
    if temp < 60.0 {
        p.cool
            .lerp_to_gamma(p.warm, ((temp - 45.0) / 15.0).clamp(0.0, 1.0))
    } else {
        p.warm
            .lerp_to_gamma(p.hot, ((temp - 70.0) / 15.0).clamp(0.0, 1.0))
    }
}

/// Medidor circular: arco externo com a temperatura, arco interno com o RPM.
pub fn gauge(
    ui: &mut egui::Ui,
    name: &str,
    color: Color32,
    temp: Option<u8>,
    rpm: u16,
    target: &str,
    height: f32,
) {
    let p = theme::palette(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    // O arco de 270 graus ocupa 1 + sen(45°) raios na vertical.
    let radius = ((height - 16.0) / 1.72)
        .min(rect.width() / 2.0 - 12.0)
        .max(30.0);
    let center = Pos2::new(rect.center().x, rect.top() + 8.0 + radius);
    let point = |r: f32, fraction: f32| {
        let angle = PI * (0.75 + 1.5 * fraction);
        center + r * vec2(angle.cos(), angle.sin())
    };
    let arc = |r: f32, from: f32, to: f32, stroke: Stroke| {
        let steps = ((to - from) * 80.0).ceil().max(1.0) as usize;
        let points = (0..=steps)
            .map(|i| point(r, from + (to - from) * i as f32 / steps as f32))
            .collect();
        painter.add(Shape::line(points, stroke));
    };
    let thick = (radius * 0.14).clamp(7.0, 13.0);

    // Trilho e marcas a cada 10 °C.
    arc(radius, 0.0, 1.0, Stroke::new(thick, p.track));
    for i in 0..=10 {
        let fraction = i as f32 / 10.0;
        let (inner, outer) = (radius + thick / 2.0 + 3.0, radius + thick / 2.0 + 7.0);
        painter.line_segment(
            [point(inner, fraction), point(outer, fraction)],
            Stroke::new(1.5, p.tick),
        );
    }
    if let Some(temp) = temp {
        let filled = (f32::from(temp) / 100.0).clamp(0.0, 1.0);
        // Pequenos trechos com a cor da temperatura de cada ponto do arco.
        let pieces = (filled * 40.0).ceil() as usize;
        for i in 0..pieces {
            let from = filled * i as f32 / pieces as f32;
            let to = (filled * (i + 1) as f32 / pieces as f32 + 0.004).min(filled);
            arc(
                radius,
                from,
                to,
                Stroke::new(thick, temp_gradient(p, from * 100.0)),
            );
        }
        painter.circle(
            point(radius, filled),
            thick * 0.62,
            Color32::WHITE,
            Stroke::new(1.0, p.knob_stroke),
        );
    }

    let inner = radius - thick - 6.0;
    let rpm_fraction = (f64::from(rpm) / RPM_TOP).clamp(0.0, 1.0) as f32;
    arc(inner, 0.0, 1.0, Stroke::new(3.0, p.track));
    if rpm_fraction > 0.0 {
        arc(inner, 0.0, rpm_fraction, Stroke::new(3.0, color));
    }

    let text = |pos: Pos2, value: String, size: f32, color: Color32| {
        painter.text(
            pos,
            Align2::CENTER_CENTER,
            value,
            FontId::proportional(size),
            color,
        );
    };
    let big = (radius * 0.44).clamp(20.0, 40.0);
    text(center - vec2(0.0, radius * 0.42), name.into(), 13.0, p.weak);
    match temp {
        Some(temp) => text(center, format!("{temp}°C"), big, p.text),
        None => text(center, "--".into(), big, p.weak),
    }
    text(
        center + vec2(0.0, radius * 0.38),
        format!("{rpm} RPM"),
        14.0,
        color,
    );
    let footer = if temp.is_none() {
        "sem leitura"
    } else {
        target
    };
    text(
        point(radius, 0.0).lerp(point(radius, 1.0), 0.5),
        footer.into(),
        12.0,
        p.weak,
    );
}

/// Botões lado a lado com título e subtítulo. Devolve o índice clicado.
pub fn segmented(
    ui: &mut egui::Ui,
    group: &str,
    items: &[(&str, &str)],
    selected: Option<usize>,
    height: f32,
) -> Option<usize> {
    let p = theme::palette(ui);
    let gap = 6.0;
    let width = ui.available_width();
    let each = (width - gap * (items.len() as f32 - 1.0)) / items.len() as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut clicked = None;
    for (i, (title, subtitle)) in items.iter().enumerate() {
        let cell = Rect::from_min_size(
            rect.min + vec2(i as f32 * (each + gap), 0.0),
            vec2(each, height),
        );
        // Cada grupo precisa de um nome: com IDs iguais, o clique num grupo
        // acionava o botão de mesma posição no outro.
        let id = egui::Id::unique(("segment", group, i));
        let response = ui.interact(cell, id, Sense::click());
        let active = selected == Some(i);
        let fill = if active {
            p.accent
        } else if response.hovered() {
            p.segment_hover
        } else {
            p.segment
        };
        let painter = ui.painter();
        painter.rect(
            cell,
            CornerRadius::same(7),
            fill,
            Stroke::new(1.0, if active { p.accent } else { p.card_stroke }),
            StrokeKind::Inside,
        );
        let sub_color = if active {
            Color32::from_white_alpha(200)
        } else {
            p.weak
        };
        let title_color = if active { Color32::WHITE } else { p.text };
        if subtitle.is_empty() {
            painter.text(
                cell.center(),
                Align2::CENTER_CENTER,
                *title,
                FontId::proportional(14.0),
                title_color,
            );
        } else {
            painter.text(
                cell.center() - vec2(0.0, 8.0),
                Align2::CENTER_CENTER,
                *title,
                FontId::proportional(15.0),
                title_color,
            );
            painter.text(
                cell.center() + vec2(0.0, 10.0),
                Align2::CENTER_CENTER,
                *subtitle,
                FontId::proportional(11.5),
                sub_color,
            );
        }
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Lista de opções uma embaixo da outra, com bolinha de seleção. Devolve o
/// índice clicado. Como em `segmented`, cada grupo tem o seu nome.
pub fn option_list(
    ui: &mut egui::Ui,
    group: &str,
    items: &[&str],
    selected: Option<usize>,
) -> Option<usize> {
    let p = theme::palette(ui);
    let mut clicked = None;
    for (i, title) in items.iter().enumerate() {
        let (cell, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let id = egui::Id::unique(("option", group, i));
        let response = ui.interact(cell, id, Sense::click());
        let active = selected == Some(i);
        let fill = if active {
            p.accent.gamma_multiply(0.14)
        } else if response.hovered() {
            p.segment_hover
        } else {
            p.segment
        };
        let painter = ui.painter();
        painter.rect(
            cell,
            CornerRadius::same(7),
            fill,
            Stroke::new(1.0, if active { p.accent } else { p.card_stroke }),
            StrokeKind::Inside,
        );
        let dot = Pos2::new(cell.left() + 18.0, cell.center().y);
        painter.circle_stroke(
            dot,
            7.0,
            Stroke::new(1.5, if active { p.accent } else { p.weak }),
        );
        if active {
            painter.circle_filled(dot, 3.5, p.accent);
        }
        painter.text(
            Pos2::new(cell.left() + 36.0, cell.center().y),
            Align2::LEFT_CENTER,
            *title,
            FontId::proportional(14.0),
            p.text,
        );
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Desenho de um botão de ícone.
#[derive(Clone, Copy)]
pub enum Icon {
    Gear,
    Close,
}

/// Botão quadrado só com ícone, com dica ao passar o mouse.
pub fn icon_button(
    ui: &mut egui::Ui,
    id: egui::Id,
    icon: Icon,
    active: bool,
    hint: &str,
) -> egui::Response {
    let p = theme::palette(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    let painter = ui.painter();
    if active || response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(7), p.segment_hover);
    }
    let color = if active || response.hovered() {
        p.text
    } else {
        p.weak
    };
    let c = rect.center();
    match icon {
        Icon::Gear => {
            for k in 0..8 {
                let (sin, cos) = (k as f32 * PI / 4.0).sin_cos();
                painter.line_segment([c, c + vec2(cos, sin) * 8.5], Stroke::new(3.2, color));
            }
            painter.circle_filled(c, 6.0, color);
            let hole = if active || response.hovered() {
                p.segment_hover
            } else {
                p.header
            };
            painter.circle_filled(c, 2.6, hole);
        }
        Icon::Close => {
            let d = 5.0;
            painter.line_segment([c - vec2(d, d), c + vec2(d, d)], Stroke::new(1.8, color));
            painter.line_segment([c + vec2(-d, d), c + vec2(d, -d)], Stroke::new(1.8, color));
        }
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint)
}

/// Interruptor liga/desliga.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = vec2(44.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let p = theme::palette(ui);
    let fill = p.toggle_off.lerp_to_gamma(p.accent, t);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), fill);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
    painter.circle_filled(Pos2::new(x, rect.center().y), 9.0, Color32::WHITE);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Bolinha colorida seguida de texto, para estados e legendas.
pub fn dot_label(ui: &mut egui::Ui, color: Color32, text: impl Into<egui::WidgetText>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 4.0, color);
        ui.label(text);
    });
}

/// O símbolo do app desenhado à mão, igual ao ícone dist/nitrofan.svg.
pub fn logo(ui: &mut egui::Ui, size: f32) {
    // Contorno de uma pá no espaço 128x128 do SVG: três curvas de Bézier.
    const BLADE: [[f32; 2]; 10] = [
        [61.0, 52.0],
        [58.0, 38.0],
        [66.0, 24.0],
        [84.0, 21.0],
        [96.0, 24.0],
        [101.0, 34.0],
        [100.0, 44.0],
        [88.0, 40.0],
        [76.0, 44.0],
        [70.0, 55.0],
    ];
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter();
    let accent = theme::palette(ui).accent;
    let s = size / 128.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    painter.rect_filled(
        rect.shrink(4.0 * s),
        CornerRadius::same((28.0 * s) as u8),
        Color32::from_rgb(30, 32, 37),
    );
    painter.circle_stroke(at(64.0, 64.0), 49.0 * s, Stroke::new(10.0 * s, accent));

    let mut outline = Vec::new();
    for curve in BLADE[..].windows(4).step_by(3) {
        for i in 0..8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let x = (0..4).map(|k| weights[k] * curve[k][0]).sum::<f32>();
            let y = (0..4).map(|k| weights[k] * curve[k][1]).sum::<f32>();
            outline.push(vec2(x - 64.0, y - 64.0));
        }
    }
    for blade in 0..4 {
        let (sin, cos) = (blade as f32 * PI / 2.0).sin_cos();
        let turn =
            |v: egui::Vec2| at(64.0, 64.0) + vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos) * s;
        // Leque de triângulos a partir de um ponto interno da pá.
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(turn(vec2(18.0, -30.0)), Color32::from_rgb(244, 245, 247));
        for (i, &point) in outline.iter().enumerate() {
            mesh.colored_vertex(turn(point), Color32::from_rgb(244, 245, 247));
            let next = (i + 1) % outline.len() + 1;
            mesh.add_triangle(0, i as u32 + 1, next as u32);
        }
        painter.add(mesh);
    }
    painter.circle_filled(at(64.0, 64.0), 12.0 * s, accent);
    painter.circle_filled(at(64.0, 64.0), 4.5 * s, Color32::from_rgb(18, 19, 23));
}

/// Curva temperatura x velocidade com pontos arrastáveis.
pub fn curve_editor(
    ui: &mut egui::Ui,
    curve: &mut [(u8, u8)],
    dragged: &mut Option<usize>,
    temp: Option<u8>,
    color: Color32,
    height: f32,
) {
    let p = theme::palette(ui);
    let line: Vec<[f64; 2]> = (20..=100u8)
        .map(|t| [f64::from(t), f64::from(duty_at(curve, t))])
        .collect();
    let dots: Vec<[f64; 2]> = curve
        .iter()
        .map(|&(t, d)| [f64::from(t), f64::from(d)])
        .collect();

    Plot::new("curve")
        .height(height)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .allow_double_click_reset(false)
        .include_x(20.0)
        .include_x(100.0)
        .include_y(0.0)
        .include_y(105.0)
        .show_crosshair(false)
        .custom_x_axes(vec![
            AxisHints::new_x()
                .label_spacing(24.0..=40.0)
                .formatter(|mark, _| format!("{}°", mark.value)),
        ])
        .custom_y_axes(vec![
            AxisHints::new_y()
                .label_spacing(14.0..=22.0)
                .formatter(|mark, _| format!("{}%", mark.value)),
        ])
        .label_formatter(|position| {
            let point = match position {
                HoverPosition::NearDataPoint { position, .. } => position,
                HoverPosition::Elsewhere { position } => position,
            };
            Some(format!("{:.0} °C, {:.0}%", point.x, point.y))
        })
        .show(ui, |plot| {
            // Abaixo do mínimo as FANs não giram com segurança.
            plot.span(
                Span::new("", 0.0..=f64::from(MIN_DUTY))
                    .axis(Axis::Y)
                    .fill(p.shade)
                    .border_width(0.0),
            );
            plot.line(
                Line::new("curva", PlotPoints::from(line))
                    .color(color)
                    .width(2.5)
                    .fill(0.0)
                    .fill_alpha(0.12),
            );
            plot.points(
                Points::new("pontos", PlotPoints::from(dots.clone()))
                    .radius(8.0)
                    .color(color),
            );
            plot.points(
                Points::new("centro", PlotPoints::from(dots))
                    .radius(3.5)
                    .color(p.card),
            );
            if let Some(temp) = temp {
                let now = [f64::from(temp), f64::from(duty_at(curve, temp))];
                plot.vline(
                    VLine::new("agora", now[0])
                        .color(p.marker)
                        .style(LineStyle::dashed_dense()),
                );
                plot.points(Points::new("atual", vec![now]).radius(5.0).color(p.now));
            }

            let response = plot.response();
            let (started, held) = (response.drag_started(), response.dragged());
            // Onde o botão foi pressionado, antes do arrasto começar.
            let origin = plot.ctx().input(|i| i.pointer.press_origin());
            if started && let Some(origin) = origin {
                *dragged = curve
                    .iter()
                    .enumerate()
                    .map(|(i, &(t, d))| {
                        let at = PlotPoint::new(f64::from(t), f64::from(d));
                        (i, plot.screen_from_plot(at).distance(origin))
                    })
                    .filter(|&(_, distance)| distance < 20.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i);
            }
            if !held && !started {
                *dragged = None;
                return;
            }
            if let (Some(i), Some(pointer)) = (*dragged, plot.pointer_coordinate()) {
                move_point(curve, i, pointer.x, pointer.y);
            }
        });
}

/// Move um ponto sem passar dos vizinhos, mantendo a curva crescente.
fn move_point(curve: &mut [(u8, u8)], i: usize, x: f64, y: f64) {
    let min_t = if i == 0 { 0 } else { curve[i - 1].0 + 1 };
    let max_t = curve
        .get(i + 1)
        .map_or(100, |next| next.0.saturating_sub(1));
    let min_d = if i == 0 { MIN_DUTY } else { curve[i - 1].1 };
    let max_d = curve.get(i + 1).map_or(100, |next| next.1);
    curve[i] = (
        (x.round() as u8).min(max_t).max(min_t),
        (y.round() as u8).min(max_d).max(min_d),
    );
}

#[derive(Clone, Copy)]
pub enum Metric {
    Temp,
    Rpm,
}

/// Gráfico dos últimos minutos de uma grandeza, com CPU e GPU.
pub fn history(ui: &mut egui::Ui, samples: &VecDeque<Sample>, metric: Metric, height: f32) {
    let p = theme::palette(ui);
    let window = (HISTORY as u64 * TICK_SECS) as f64 / 60.0;
    let (id, top): (&str, f64) = match metric {
        Metric::Temp => ("history-temp", 100.0),
        Metric::Rpm => ("history-rpm", RPM_TOP),
    };
    let y_format = move |mark: GridMark, _: &RangeInclusive<f64>| match metric {
        Metric::Temp => format!("{}°", mark.value),
        Metric::Rpm if mark.value == 0.0 => "0".into(),
        Metric::Rpm => format!("{}k", mark.value / 1000.0),
    };
    Plot::new(id)
        .height(height)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .include_x(-window)
        .include_x(0.0)
        .include_y(0.0)
        .include_y(top)
        .custom_x_axes(vec![
            AxisHints::new_x()
                .label_spacing(30.0..=50.0)
                .formatter(|mark, _| {
                    if mark.value == 0.0 {
                        "agora".into()
                    } else {
                        format!("{} min", -mark.value)
                    }
                }),
        ])
        .custom_y_axes(vec![
            AxisHints::new_y()
                .label_spacing(14.0..=22.0)
                .min_thickness(34.0)
                .formatter(y_format),
        ])
        .label_formatter(move |position| match position {
            HoverPosition::NearDataPoint {
                plot_name,
                position,
                ..
            } => Some(match metric {
                Metric::Temp => format!("{plot_name}: {:.0} °C", position.y),
                Metric::Rpm => format!("{plot_name}: {:.0} RPM", position.y),
            }),
            HoverPosition::Elsewhere { .. } => None,
        })
        .show(ui, |plot| {
            if let Metric::Temp = metric {
                plot.span(
                    Span::new("", 80.0..=100.0)
                        .axis(Axis::Y)
                        .fill(p.hot.gamma_multiply(0.07))
                        .border_width(0.0),
                );
            }
            for (fan, name, color) in [(CPU, "CPU", p.fan(CPU)), (GPU, "GPU", p.fan(GPU))] {
                let points: Vec<[f64; 2]> = samples
                    .iter()
                    .rev()
                    .enumerate()
                    .filter_map(|(age, sample)| {
                        let minutes = (age as u64 * TICK_SECS) as f64 / 60.0;
                        let value = match metric {
                            Metric::Temp => f64::from(sample.temp[fan]?),
                            Metric::Rpm => f64::from(sample.rpm[fan]),
                        };
                        Some([-minutes, value])
                    })
                    .collect();
                plot.line(
                    Line::new(name, PlotPoints::from(points))
                        .color(color)
                        .width(2.0),
                );
            }
        });
}
