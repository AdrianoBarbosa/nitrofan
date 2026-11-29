//! Janela no estilo NitroSense.

mod client;
mod widgets;

use client::Shared;
use eframe::egui::{self, Color32, RichText};
use nitrofan_common::{CPU, Config, GPU, MIN_DUTY, Mode, Request, Status};
use std::sync::{Arc, Mutex, mpsc};

pub const ACCENT: Color32 = Color32::from_rgb(230, 45, 55);
pub const SECOND: Color32 = Color32::from_rgb(60, 170, 240);
const NAMES: [&str; 2] = ["CPU", "GPU"];

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("nitrofan")
            .with_inner_size([820.0, 860.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "NitroFan",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            cc.egui_ctx.all_styles_mut(|style| {
                style.visuals.selection.bg_fill = ACCENT;
                style.visuals.selection.stroke.color = Color32::WHITE;
                style.spacing.item_spacing = egui::vec2(10.0, 8.0);
                style.spacing.button_padding = egui::vec2(14.0, 6.0);
            });
            let (shared, commands) = client::spawn(cc.egui_ctx.clone());
            Ok(Box::new(App {
                shared,
                commands,
                draft: Config::default(),
                dragging: false,
                sent: Config::default(),
                sent_count: 0,
                curve_fan: CPU,
                dragged: None,
            }))
        }),
    )
}

struct App {
    shared: Arc<Mutex<Shared>>,
    commands: mpsc::Sender<Request>,
    /// Configuração em edição; segue a do serviço quando não há edição.
    draft: Config,
    dragging: bool,
    /// Último valor enviado, para não repetir o pedido a cada quadro.
    sent: Config,
    sent_count: u64,
    curve_fan: usize,
    dragged: Option<usize>,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let shared = self.shared.clone();
        let shared = shared.lock().unwrap();
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    if let Some(error) = &shared.error {
                        ui.colored_label(ACCENT, error);
                    }
                    let Some(status) = &shared.status else {
                        ui.spinner();
                        return;
                    };
                    // Há comandos sem resposta: o valor da tela ainda é o mais novo.
                    let pending = self.sent_count > shared.done;
                    if !self.dragging && !pending {
                        self.draft = status.config.clone();
                    }
                    if let Some(error) = &status.error {
                        ui.colored_label(ACCENT, error);
                    }
                    if status.overheat {
                        ui.colored_label(ACCENT, "Temperatura alta: FANs forçadas no máximo");
                    }
                    self.gauges(ui, status);
                    ui.separator();
                    self.controls(ui, status, pending);
                    ui.separator();
                    widgets::history(ui, &shared.history);
                });
        });
    }
}

impl App {
    fn gauges(&self, ui: &mut egui::Ui, status: &Status) {
        ui.columns(2, |columns| {
            for (fan, ui) in columns.iter_mut().enumerate() {
                widgets::gauge(
                    ui,
                    NAMES[fan],
                    status.sample.temp[fan],
                    status.sample.rpm[fan],
                );
            }
        });
    }

    fn controls(&mut self, ui: &mut egui::Ui, status: &Status, pending: bool) {
        let mut dragging = false;

        ui.horizontal(|ui| {
            ui.label(RichText::new("Modo").strong());
            for (mode, label) in [
                (Mode::Auto, "Auto"),
                (Mode::Max, "Máximo"),
                (Mode::Manual, "Manual"),
                (Mode::Curve, "Curva"),
            ] {
                ui.selectable_value(&mut self.draft.mode, mode, label);
            }
        });

        match self.draft.mode {
            Mode::Manual => {
                for fan in [CPU, GPU] {
                    let slider = egui::Slider::new(&mut self.draft.manual[fan], MIN_DUTY..=100)
                        .suffix("%")
                        .text(NAMES[fan]);
                    let response = ui.add(slider);
                    dragging |= response.dragged();
                }
            }
            Mode::Curve => {
                ui.horizontal(|ui| {
                    for fan in [CPU, GPU] {
                        ui.selectable_value(&mut self.curve_fan, fan, NAMES[fan]);
                    }
                    ui.weak("arraste os pontos");
                    if ui.button("Restaurar padrão").clicked() {
                        self.draft.curves[self.curve_fan] =
                            Config::default().curves[self.curve_fan].clone();
                    }
                });
                let fan = self.curve_fan;
                widgets::curve_editor(
                    ui,
                    &mut self.draft.curves[fan],
                    &mut self.dragged,
                    status.sample.temp[fan],
                );
                dragging |= self.dragged.is_some();
            }
            Mode::Auto => {
                ui.weak("O firmware do notebook controla as FANs.");
            }
            Mode::Max => {
                ui.weak("As duas FANs na velocidade máxima.");
            }
        }

        ui.horizontal(|ui| {
            ui.label(RichText::new("Perfil de energia").strong());
            for profile in &status.profiles {
                let selected = *profile == status.profile;
                if ui
                    .selectable_label(selected, profile_label(profile))
                    .clicked()
                    && !selected
                {
                    let _ = self.commands.send(Request::SetProfile(profile.clone()));
                }
            }
        });
        ui.checkbox(&mut self.draft.cool_boost, "CoolBoost");

        // Envia quando o usuário solta o controle, não a cada pixel arrastado.
        if !dragging {
            self.draft.sanitize();
            let current = if pending { &self.sent } else { &status.config };
            if self.draft != *current {
                let _ = self.commands.send(Request::SetConfig(self.draft.clone()));
                self.sent = self.draft.clone();
                self.sent_count += 1;
            }
        }
        self.dragging = dragging;
    }
}

fn profile_label(profile: &str) -> &str {
    match profile {
        "low-power" => "Economia",
        "quiet" => "Silencioso",
        "balanced" => "Equilibrado",
        "balanced-performance" => "Desempenho",
        "performance" => "Turbo",
        other => other,
    }
}
