//! Medidores, editor de curva e gráficos.

use crate::{ACCENT, SECOND};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Sense, Stroke, vec2};
use egui_plot::{Legend, Line, Plot, PlotPoint, PlotPoints, Points, VLine};
use nitrofan_common::{CPU, GPU, HISTORY, MIN_DUTY, Sample, TICK_SECS, duty_at};
use std::{collections::VecDeque, f32::consts::PI};

/// Arco de temperatura com o RPM da FAN.
pub fn gauge(ui: &mut egui::Ui, name: &str, temp: Option<u8>, rpm: u16) {
    let size = vec2(ui.available_width(), 190.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center() + vec2(0.0, 8.0);
    let text = ui.visuals().strong_text_color();
    let weak = ui.visuals().weak_text_color();

    // Arco de 270 graus, aberto embaixo.
    let arc = |fraction: f32, color: Color32| {
        let points: Vec<Pos2> = (0..=64)
            .map(|i| {
                let angle = PI * (0.75 + 1.5 * fraction * i as f32 / 64.0);
                center + 82.0 * vec2(angle.cos(), angle.sin())
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(10.0, color)));
    };
    arc(1.0, ui.visuals().faint_bg_color.gamma_multiply(2.0));
    if let Some(temp) = temp {
        let color = if temp >= 80 { ACCENT } else { SECOND };
        arc((f32::from(temp) / 100.0).min(1.0), color);
    }

    let label = |offset: f32, value: String, size: f32, color: Color32| {
        painter.text(
            center + vec2(0.0, offset),
            Align2::CENTER_CENTER,
            value,
            FontId::proportional(size),
            color,
        );
    };
    label(-34.0, name.into(), 16.0, weak);
    let temp = temp.map_or("--".into(), |t| format!("{t} °C"));
    label(0.0, temp, 38.0, text);
    label(34.0, format!("{rpm} RPM"), 18.0, text);
}

/// Curva temperatura x velocidade com pontos arrastáveis.
pub fn curve_editor(
    ui: &mut egui::Ui,
    curve: &mut [(u8, u8)],
    dragged: &mut Option<usize>,
    temp: Option<u8>,
) {
    let line: Vec<[f64; 2]> = (0..=100u8)
        .map(|t| [f64::from(t), f64::from(duty_at(curve, t))])
        .collect();
    let dots: Vec<[f64; 2]> = curve
        .iter()
        .map(|&(t, d)| [f64::from(t), f64::from(d)])
        .collect();

    Plot::new("curve")
        .height(230.0)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .allow_double_click_reset(false)
        .include_x(20.0)
        .include_x(100.0)
        .include_y(0.0)
        .include_y(105.0)
        .x_axis_label("°C")
        .y_axis_label("%")
        .show(ui, |plot| {
            plot.line(Line::new("curva", PlotPoints::from(line)).color(ACCENT));
            plot.points(
                Points::new("pontos", PlotPoints::from(dots))
                    .radius(7.0)
                    .color(ACCENT),
            );
            if let Some(temp) = temp {
                plot.vline(VLine::new("agora", f64::from(temp)).color(SECOND));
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

/// Temperatura e RPM dos últimos minutos.
pub fn history(ui: &mut egui::Ui, samples: &VecDeque<Sample>) {
    type Value = fn(&Sample, usize) -> Option<f64>;
    let charts: [(&str, f64, Value); 2] = [
        ("Temperatura (°C)", 100.0, |s, i| s.temp[i].map(f64::from)),
        ("Velocidade (RPM)", 6500.0, |s, i| Some(f64::from(s.rpm[i]))),
    ];
    let window = (HISTORY as u64 * TICK_SECS) as f64 / 60.0;

    for (title, top, value) in charts {
        ui.strong(title);
        Plot::new(title)
            .height(160.0)
            .legend(Legend::default())
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .allow_boxed_zoom(false)
            .include_x(-window)
            .include_x(0.0)
            .include_y(0.0)
            .include_y(top)
            .x_axis_label("minutos")
            .show(ui, |plot| {
                for (fan, name, color) in [(CPU, "CPU", ACCENT), (GPU, "GPU", SECOND)] {
                    let points: Vec<[f64; 2]> = samples
                        .iter()
                        .rev()
                        .enumerate()
                        .filter_map(|(age, sample)| {
                            let minutes = (age as u64 * TICK_SECS) as f64 / 60.0;
                            Some([-minutes, value(sample, fan)?])
                        })
                        .collect();
                    plot.line(Line::new(name, PlotPoints::from(points)).color(color));
                }
            });
    }
}
