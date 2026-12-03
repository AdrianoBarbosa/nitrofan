//! Janela no estilo NitroSense.

mod advanced;
mod appearance;
mod client;
mod instance;
mod system;
mod theme;
mod widgets;

use advanced::Advanced;
use appearance::{Appearance, Choice};
use client::Shared;
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, UiBuilder, vec2};
use nitrofan_common::{CPU, Config, GPU, KeyAction, MIN_DUTY, Mode, Request, Status, duty_at};
use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
};
use system::Task;
use widgets::{Icon, Metric};

const NAMES: [&str; 2] = ["CPU", "GPU"];
const KEY_ACTIONS: [(KeyAction, &str); 4] = [
    (KeyAction::OpenApp, "Abrir o NitroFan"),
    (KeyAction::CycleMode, "Trocar o modo das FANs"),
    (KeyAction::CycleProfile, "Trocar o perfil de energia"),
    (KeyAction::Nothing, "Não fazer nada"),
];
const MODES: [(Mode, &str, &str); 4] = [
    (Mode::Auto, "Auto", "Firmware decide"),
    (Mode::Max, "Máximo", "100% sempre"),
    (Mode::Manual, "Manual", "Velocidade fixa"),
    (Mode::Curve, "Curva", "Por temperatura"),
];
/// Espaço entre os blocos da janela.
const GAP: f32 = 12.0;

/// Instala ou remove o serviço sem abrir a janela.
fn headless(task: Task) -> ! {
    let result = system::run(task, &mut |line| println!("{line}"));
    if let Err(e) = &result {
        eprintln!("Erro: {e}");
    }
    std::process::exit(i32::from(result.is_err()));
}

fn main() -> eframe::Result {
    match std::env::args().nth(1).as_deref() {
        Some("--install") => headless(Task::InstallService),
        Some("--uninstall") => headless(Task::RemoveService),
        _ => {}
    }
    thread::spawn(system::refresh_integration);
    let Some(window) = instance::window() else {
        eprintln!("o NitroFan já está aberto");
        return Ok(());
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("nitrofan")
            .with_title("NitroFan")
            .with_inner_size([1100.0, 760.0])
            .with_min_inner_size([640.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "NitroFan",
        options,
        Box::new(|cc| {
            window.listen(cc.egui_ctx.clone());
            Ok(Box::new(App::new(&cc.egui_ctx)))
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
    appearance: Appearance,
    settings_open: bool,
    /// A janela de configurações mostra a parte avançada.
    advanced_open: bool,
    advanced: Advanced,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let shared = self.shared.clone();
        let shared = shared.lock().unwrap();
        self.show(ui, &shared);
        self.advanced.start(ui.ctx());
        // Fechar agora mataria a instalação no meio.
        if ui.input(|i| i.viewport().close_requested()) && self.advanced.busy() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.settings_open = true;
            self.advanced_open = true;
        }
    }
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        let appearance = Appearance::load(ctx);
        appearance.apply(ctx);
        let (shared, commands) = client::spawn(ctx.clone());
        Self {
            shared,
            commands,
            draft: Config::default(),
            dragging: false,
            sent: Config::default(),
            sent_count: 0,
            curve_fan: CPU,
            dragged: None,
            appearance,
            settings_open: false,
            advanced_open: false,
            advanced: Advanced::default(),
        }
    }

    /// A janela inteira: cabeçalho, configurações e o painel principal.
    fn show(&mut self, ui: &mut egui::Ui, shared: &Shared) {
        self.appearance.apply(ui.ctx());
        // Há comandos sem resposta: o valor da tela ainda é o mais novo.
        let pending = self.sent_count > shared.done;
        // Antes de tudo, para as edições feitas nas configurações também
        // chegarem ao sync() no fim do quadro.
        if let Some(status) = &shared.status
            && !self.dragging
            && !pending
        {
            self.draft = status.config.clone();
        }

        let p = theme::palette(ui);
        egui::Panel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(p.header)
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .stroke(egui::Stroke::new(1.0, p.card_stroke)),
            )
            .show(ui, |ui| {
                if header(ui, shared, pending, self.settings_open) {
                    self.settings_open = !self.settings_open;
                    self.advanced_open = false;
                }
            });
        self.settings(ui.ctx(), shared.status.as_ref());

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(14))
            .show(ui, |ui| {
                let Some(status) = &shared.status else {
                    if placeholder(ui, shared.error.as_deref()) {
                        self.settings_open = true;
                        self.advanced_open = true;
                    }
                    return;
                };
                alerts(ui, shared, status);

                let mut dragging = false;
                let size = ui.available_size();
                if size.x >= 920.0 && size.y >= 560.0 {
                    self.dashboard(ui, shared, status, &mut dragging);
                } else {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| self.stacked(ui, shared, status, &mut dragging));
                }
                self.sync(status, pending, dragging);
            });
    }

    /// Janela de configurações, aberta pela engrenagem do cabeçalho.
    fn settings(&mut self, ctx: &egui::Context, status: Option<&Status>) {
        if !self.settings_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.settings_open = false;
            return;
        }
        let p = theme::of(ctx.theme() == egui::Theme::Dark);
        let mut close = false;
        // Deixa espaço para o cabeçalho e o título da própria janela.
        let max_height = (ctx.content_rect().height() - 150.0).max(200.0);
        egui::Window::new("Configurações")
            .id(egui::Id::unique("settings-window"))
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::RIGHT_TOP, [-14.0, 62.0])
            .fixed_size([380.0, 0.0])
            .frame(
                egui::Frame::window(&ctx.global_style())
                    .fill(p.card)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal(|ui| {
                    let title = if self.advanced_open {
                        "Avançado"
                    } else {
                        "Configurações"
                    };
                    ui.label(RichText::new(title).size(17.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let id = egui::Id::unique("settings-close");
                        close =
                            widgets::icon_button(ui, id, Icon::Close, false, "Fechar").clicked();
                        if self.advanced_open && ui.button("Voltar").clicked() {
                            self.advanced_open = false;
                        }
                    });
                });
                ui.add_space(2.0);
                egui::ScrollArea::vertical()
                    .id_salt(self.advanced_open)
                    .max_height(max_height)
                    // A janela se ajusta ao conteúdo; sem isto sobrariam poucas linhas.
                    .min_scrolled_height(max_height)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if self.advanced_open {
                            let version = status.map(|s| s.version.as_str());
                            self.advanced.ui(ui, version);
                        } else {
                            self.preferences(ui, status);
                        }
                    });
            });
        if close {
            self.settings_open = false;
        }
    }

    /// Tema e tecla N, com a entrada para a parte avançada.
    fn preferences(&mut self, ui: &mut egui::Ui, status: Option<&Status>) {
        theme::title(ui, "Tema");
        let items = Choice::ALL.map(|(_, label)| (label, ""));
        let selected = Choice::ALL
            .iter()
            .position(|(c, _)| *c == self.appearance.choice());
        if let Some(i) = widgets::segmented(ui, "theme", &items, selected, 34.0) {
            self.appearance.set(Choice::ALL[i].0);
        }
        if self.appearance.choice() == Choice::System {
            let now = if self.appearance.system_dark() {
                "escuro"
            } else {
                "claro"
            };
            ui.weak(format!("Segue o tema do sistema, agora {now}."));
        }

        if status.is_some_and(|s| s.has_key) {
            ui.add_space(8.0);
            theme::title(ui, "Tecla N");
            let items = KEY_ACTIONS.map(|(_, label)| label);
            let selected = KEY_ACTIONS
                .iter()
                .position(|(a, _)| *a == self.draft.key_action);
            if let Some(i) = widgets::option_list(ui, "key-action", &items, selected) {
                self.draft.key_action = KEY_ACTIONS[i].0;
            }
            ui.weak("Em alguns modelos a tecla é tratada pelo driver e esta opção não tem efeito.");
        }

        ui.add_space(8.0);
        if ui.button("Avançado: serviço e driver").clicked() {
            self.advanced_open = true;
        }
    }

    /// Janela grande: duas colunas que ocupam toda a altura, sem rolagem.
    fn dashboard(
        &mut self,
        ui: &mut egui::Ui,
        shared: &Shared,
        status: &Status,
        dragging: &mut bool,
    ) {
        let full = ui.available_rect_before_wrap();
        let left_width = (full.width() * 0.45).clamp(440.0, 540.0);
        let left = Rect::from_min_size(full.min, vec2(left_width, full.height()));
        let right = Rect::from_min_max(full.min + vec2(left_width + GAP, 0.0), full.max);

        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            self.gauges(ui, status, 190.0);
            self.fan_control(ui, status, None, dragging);
        });

        // O bloco de energia fica embaixo e os gráficos dividem o resto. A
        // altura do bloco de energia vem do quadro anterior.
        let id = egui::Id::unique("energy-height");
        let energy_height = ui.data(|d| d.get_temp(id)).unwrap_or(150.0_f32);
        let energy = Rect::from_min_max(
            egui::pos2(right.left(), right.bottom() - energy_height),
            right.max,
        );
        let used = ui
            .scope_builder(UiBuilder::new().max_rect(energy), |ui| {
                self.energy(ui, status)
            })
            .response
            .rect
            .height();
        if (used - energy_height).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, used));
            ui.ctx().request_repaint();
        }

        let chart_height = (right.height() - energy_height - 2.0 * GAP) / 2.0;
        for (i, metric) in [Metric::Temp, Metric::Rpm].into_iter().enumerate() {
            let rect = Rect::from_min_size(
                right.min + vec2(0.0, i as f32 * (chart_height + GAP)),
                vec2(right.width(), chart_height),
            );
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                chart(ui, shared, status, metric, None);
            });
        }
        ui.allocate_rect(full, egui::Sense::hover());
    }

    /// Janela pequena: os blocos um embaixo do outro, com rolagem.
    fn stacked(
        &mut self,
        ui: &mut egui::Ui,
        shared: &Shared,
        status: &Status,
        dragging: &mut bool,
    ) {
        ui.spacing_mut().item_spacing.y = GAP;
        self.gauges(ui, status, 180.0);
        self.fan_control(ui, status, Some(220.0), dragging);
        self.energy(ui, status);
        chart(ui, shared, status, Metric::Temp, Some(170.0));
        chart(ui, shared, status, Metric::Rpm, Some(170.0));
    }

    fn gauges(&self, ui: &mut egui::Ui, status: &Status, height: f32) {
        theme::card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::title(ui, "Temperatura e FANs");
            ui.columns(2, |columns| {
                for (fan, ui) in columns.iter_mut().enumerate() {
                    widgets::gauge(
                        ui,
                        NAMES[fan],
                        theme::palette(ui).fan(fan),
                        status.sample.temp[fan],
                        status.sample.rpm[fan],
                        &target(status, fan),
                        height,
                    );
                }
            });
        });
    }

    /// Escolha do modo e o painel de ajuste do modo escolhido. Sem altura
    /// fixa, o editor de curva ocupa o espaço que sobrar.
    fn fan_control(
        &mut self,
        ui: &mut egui::Ui,
        status: &Status,
        curve_height: Option<f32>,
        dragging: &mut bool,
    ) {
        theme::card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if curve_height.is_none() {
                ui.set_min_height(ui.available_height());
            }
            theme::title(ui, "Modo das FANs");
            let items = MODES.map(|(_, title, subtitle)| (title, subtitle));
            let selected = MODES.iter().position(|m| m.0 == self.draft.mode);
            if let Some(i) = widgets::segmented(ui, "mode", &items, selected, 52.0) {
                self.draft.mode = MODES[i].0;
            }
            ui.add_space(4.0);

            match self.draft.mode {
                Mode::Auto => {
                    ui.label("O firmware do notebook decide a velocidade, como vem de fábrica.");
                    ui.weak("Use Manual ou Curva para escolher você mesmo a velocidade.");
                    ui.weak(
                        "A proteção de temperatura do NitroFan atua só nos modos Manual e Curva.",
                    );
                }
                Mode::Max => {
                    ui.label("As duas FANs giram na velocidade máxima o tempo todo.");
                    ui.weak("Bom para jogos e tarefas pesadas, com mais ruído.");
                }
                Mode::Manual => self.manual(ui, dragging),
                Mode::Curve => self.curve(ui, status, curve_height, dragging),
            }
        });
    }

    fn manual(&mut self, ui: &mut egui::Ui, dragging: &mut bool) {
        ui.add_space(4.0);
        for fan in [CPU, GPU] {
            ui.horizontal(|ui| {
                let color = theme::palette(ui).fan(fan);
                widgets::dot_label(ui, color, RichText::new(NAMES[fan]).strong());
                ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(120.0);
                let slider = egui::Slider::new(&mut self.draft.manual[fan], MIN_DUTY..=100)
                    .suffix("%")
                    .handle_shape(egui::style::HandleShape::Circle);
                *dragging |= ui.add(slider).dragged();
            });
        }
        ui.add_space(4.0);
        ui.weak(
            "Velocidade fixa em porcentagem. Se a temperatura passar do limite seguro, \
             as FANs vão ao máximo sozinhas.",
        );
    }

    fn curve(
        &mut self,
        ui: &mut egui::Ui,
        status: &Status,
        height: Option<f32>,
        dragging: &mut bool,
    ) {
        let fan = self.curve_fan;
        let p = theme::palette(ui);
        ui.horizontal(|ui| {
            for other in [CPU, GPU] {
                let text = RichText::new(NAMES[other]).color(if other == fan {
                    Color32::WHITE
                } else {
                    p.weak
                });
                if ui.selectable_label(other == fan, text).clicked() {
                    self.curve_fan = other;
                }
            }
            if let Some(temp) = status.sample.temp[fan] {
                let duty = duty_at(&self.draft.curves[fan], temp);
                ui.label(RichText::new(format!("agora {temp} °C, alvo {duty}%")).color(p.weak));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Restaurar padrão").clicked() {
                    self.draft.curves[fan] = Config::default().curves[fan].clone();
                }
            });
        });
        let hint = "Arraste os pontos. A velocidade nunca cai quando a temperatura sobe.";
        let height = height.unwrap_or(ui.available_height() - 26.0).max(150.0);
        widgets::curve_editor(
            ui,
            &mut self.draft.curves[fan],
            &mut self.dragged,
            status.sample.temp[fan],
            p.fan(fan),
            height,
        );
        *dragging |= self.dragged.is_some();
        ui.weak(hint);
    }

    fn energy(&mut self, ui: &mut egui::Ui, status: &Status) {
        theme::card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::title(ui, "Perfil de energia");
            if status.profiles.is_empty() {
                ui.weak("Este sistema não oferece perfis de energia.");
            } else {
                let items: Vec<(&str, &str)> = status
                    .profiles
                    .iter()
                    .map(|p| (profile_label(p), ""))
                    .collect();
                let selected = status.profiles.iter().position(|p| *p == status.profile);
                if let Some(i) = widgets::segmented(ui, "profile", &items, selected, 34.0)
                    && Some(i) != selected
                {
                    let _ = self
                        .commands
                        .send(Request::SetProfile(status.profiles[i].clone()));
                }
            }
            if !status.has_cool_boost {
                return;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                widgets::toggle(ui, &mut self.draft.cool_boost);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.strong("CoolBoost");
                    ui.weak("Reforço de ventilação do firmware: resfria mais, com mais ruído.");
                });
            });
        });
    }

    /// Envia quando o usuário solta o controle, não a cada pixel arrastado.
    fn sync(&mut self, status: &Status, pending: bool, dragging: bool) {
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

/// Id da engrenagem do cabeçalho, também usado pelos testes.
const GEAR: &str = "settings-gear";

/// Devolve `true` quando a engrenagem foi clicada.
fn header(ui: &mut egui::Ui, shared: &Shared, pending: bool, settings_open: bool) -> bool {
    let p = theme::palette(ui);
    let mut gear = false;
    ui.horizontal(|ui| {
        widgets::logo(ui, 30.0);
        ui.label(RichText::new("NitroFan").size(20.0).strong());
        ui.weak("Controle das FANs");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let id = egui::Id::unique(GEAR);
            gear =
                widgets::icon_button(ui, id, Icon::Gear, settings_open, "Configurações").clicked();
            ui.add_space(4.0);
            let (color, text) = match (&shared.status, &shared.error) {
                (Some(_), _) => (p.cool, "Conectado"),
                (None, Some(_)) => (p.accent, "Sem conexão"),
                (None, None) => (p.warm, "Conectando"),
            };
            widgets::dot_label(ui, color, RichText::new(text).color(p.weak));
            if pending {
                ui.add(egui::Spinner::new().size(14.0));
                ui.weak("Aplicando");
            }
        });
    });
    gear
}

/// Tela de espera enquanto o serviço não responde.
fn placeholder(ui: &mut egui::Ui, error: Option<&str>) -> bool {
    let mut configure = false;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 110.0).max(16.0));
        theme::card(ui).show(ui, |ui| {
            ui.set_max_width(480.0);
            ui.vertical_centered(|ui| {
                widgets::logo(ui, 56.0);
                ui.add_space(6.0);
                let Some(error) = error else {
                    ui.label(RichText::new("Conectando ao serviço").size(18.0).strong());
                    ui.spinner();
                    return;
                };
                ui.label(
                    RichText::new("Sem conexão com o serviço")
                        .size(18.0)
                        .strong(),
                );
                ui.label(RichText::new(error).color(theme::palette(ui).weak).small());
                ui.add_space(4.0);
                ui.label("O NitroFan precisa do driver e do serviço, que rodam no sistema.");
                configure = ui.button("Configurar serviço e driver").clicked();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak("tentando de novo a cada poucos segundos");
                });
            });
        });
    });
    configure
}

/// Avisos que precisam de atenção, acima de todo o resto.
fn alerts(ui: &mut egui::Ui, shared: &Shared, status: &Status) {
    let p = theme::palette(ui);
    let mut any = false;
    if status.version != env!("CARGO_PKG_VERSION") {
        theme::banner(
            ui,
            p.warm,
            "Serviço de outra versão.",
            "Reinstale em Configurações, Avançado. Até lá a tecla N pode não funcionar.",
        );
        any = true;
    }
    if status.overheat {
        theme::banner(
            ui,
            p.hot,
            "Proteção de temperatura ativa.",
            "As FANs estão no máximo até a temperatura baixar.",
        );
        any = true;
    }
    for error in [&status.error, &shared.error].into_iter().flatten() {
        theme::banner(ui, p.warm, "Atenção:", error);
        any = true;
    }
    if any {
        ui.add_space(GAP - ui.spacing().item_spacing.y);
    }
}

/// Bloco com o gráfico do histórico e os valores atuais no título.
fn chart(ui: &mut egui::Ui, shared: &Shared, status: &Status, metric: Metric, height: Option<f32>) {
    theme::card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if height.is_none() {
            ui.set_min_height(ui.available_height());
        }
        ui.horizontal(|ui| {
            let title = match metric {
                Metric::Temp => "Histórico de temperatura",
                Metric::Rpm => "Histórico de velocidade",
            };
            theme::title(ui, title);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for fan in [GPU, CPU] {
                    let value = match metric {
                        Metric::Temp => {
                            status.sample.temp[fan].map_or("--".into(), |t| format!("{t} °C"))
                        }
                        Metric::Rpm => format!("{} RPM", status.sample.rpm[fan]),
                    };
                    let text = RichText::new(format!("{} {value}", NAMES[fan])).strong();
                    let color = theme::palette(ui).fan(fan);
                    widgets::dot_label(ui, color, text);
                }
            });
        });
        let height = height.unwrap_or(ui.available_height()).max(120.0);
        widgets::history(ui, &shared.history, metric, height);
    });
}

/// O que cada FAN deve fazer agora, mostrado embaixo do medidor.
fn target(status: &Status, fan: usize) -> String {
    let config = &status.config;
    if status.overheat {
        return "máximo, proteção".into();
    }
    match config.mode {
        Mode::Auto => "automático".into(),
        Mode::Max => "alvo 100%".into(),
        Mode::Manual => format!("alvo {}%", config.manual[fan]),
        Mode::Curve => status.sample.temp[fan].map_or(String::new(), |t| {
            format!("alvo {}%", duty_at(&config.curves[fan], t))
        }),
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

#[cfg(test)]
mod ui_tests;
