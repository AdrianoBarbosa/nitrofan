//! Clica na janela sem abrir tela, para testar os botões como o usuário os usa.

use super::*;
use crate::system::{Driver, Snapshot};
use eframe::egui::{Event, PointerButton, Pos2, RawInput, Shape, epaint::ClippedShape};

struct Window {
    ctx: egui::Context,
    app: App,
    commands: mpsc::Receiver<Request>,
    status: Status,
    /// Desenha a janela inteira (cabeçalho e configurações) e não só o painel.
    full: bool,
}

fn find(shapes: &[ClippedShape], label: &str) -> Option<Pos2> {
    shapes.iter().find_map(|clipped| match &clipped.shape {
        Shape::Text(text) if text.galley.text() == label => {
            Some(text.pos + text.galley.size() / 2.0)
        }
        _ => None,
    })
}

impl Window {
    fn new() -> Self {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let (sender, commands) = mpsc::channel();
        let status = Status {
            profiles: ["quiet", "balanced", "balanced-performance", "performance"]
                .map(String::from)
                .to_vec(),
            profile: "balanced".into(),
            has_cool_boost: true,
            version: env!("CARGO_PKG_VERSION").into(),
            ..Status::default()
        };
        let mut advanced = Advanced::default();
        advanced.frozen = true;
        let app = App {
            shared: Arc::default(),
            commands: sender,
            draft: status.config.clone(),
            dragging: false,
            sent: Config::default(),
            sent_count: 0,
            curve_fan: CPU,
            dragged: None,
            appearance: Appearance::new(Choice::System, None),
            settings_open: false,
            advanced_open: false,
            advanced,
        };
        Self {
            ctx,
            app,
            commands,
            status,
            full: false,
        }
    }

    /// A janela inteira com as configurações abertas.
    fn with_settings(has_key: bool) -> Self {
        let mut window = Self::new();
        window.status.has_key = has_key;
        window.app.settings_open = true;
        window.full = true;
        window
    }

    fn frame(&mut self, events: Vec<Event>) -> Vec<ClippedShape> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 700.0))),
            events,
            ..RawInput::default()
        };
        let (app, status, full) = (&mut self.app, &self.status, self.full);
        let shared = Shared {
            status: Some(status.clone()),
            ..Shared::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| {
            if full {
                app.show(ui, &shared);
            } else {
                let mut dragging = false;
                app.dashboard(ui, &shared, status, &mut dragging);
            }
        });
        output.textures_delta.clear();
        output.shapes
    }

    /// Clica no texto e devolve os pedidos que seriam enviados ao serviço.
    fn click(&mut self, label: &str) -> Vec<Request> {
        self.frame(Vec::new());
        let at = find(&self.frame(Vec::new()), label).expect(label);
        self.click_at(at)
    }

    fn click_at(&mut self, at: Pos2) -> Vec<Request> {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        if self.full {
            // A janela inteira já chama sync() sozinha; um quadro a mais
            // mostra se algum pedido se repete.
            self.frame(Vec::new());
        } else {
            let status = self.status.clone();
            self.app.sync(&status, false, false);
        }
        self.commands.try_iter().collect()
    }
}

#[test]
fn mode_button_changes_only_the_mode() {
    for (label, mode) in [
        ("Máximo", Mode::Max),
        ("Manual", Mode::Manual),
        ("Curva", Mode::Curve),
    ] {
        let sent = Window::new().click(label);
        assert!(
            matches!(&sent[..], [Request::SetConfig(c)] if c.mode == mode),
            "{label}: {sent:?}"
        );
    }
}

#[test]
fn profile_button_changes_only_the_profile() {
    for (label, profile) in [
        ("Silencioso", "quiet"),
        ("Desempenho", "balanced-performance"),
        ("Turbo", "performance"),
    ] {
        let sent = Window::new().click(label);
        assert!(
            matches!(&sent[..], [Request::SetProfile(p)] if p == profile),
            "{label}: {sent:?}"
        );
    }
}

/// Arrasta do ponto `from` até `to` e devolve os pedidos enviados.
fn drag(window: &mut Window, from: Pos2, to: Pos2) -> Vec<Request> {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    window.frame(vec![Event::PointerMoved(from)]);
    window.frame(vec![button(from, true)]);
    for step in 1..=5 {
        let at = from + (to - from) * (step as f32 / 5.0);
        window.frame(vec![Event::PointerMoved(at)]);
    }
    window.frame(vec![button(to, false)]);
    window.frame(Vec::new());
    let status = window.status.clone();
    window.app.sync(&status, false, false);
    window.commands.try_iter().collect()
}

#[test]
fn manual_slider_changes_the_speed() {
    let mut window = Window::new();
    window.status.config.mode = Mode::Manual;
    window.app.draft = window.status.config.clone();
    window.frame(Vec::new());
    let shapes = window.frame(Vec::new());
    // As alças são os círculos grandes do bloco da esquerda; a primeira é a CPU.
    let handle = shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            Shape::Circle(c) if c.radius > 10.0 && c.center.x < 540.0 => Some(c.center),
            _ => None,
        })
        .expect("alça do controle");
    let sent = drag(&mut window, handle, handle + vec2(60.0, 0.0));
    assert!(
        matches!(&sent[..], [Request::SetConfig(c)] if c.manual[CPU] > 50 && c.manual[GPU] == 50),
        "{sent:?}"
    );
}

#[test]
fn curve_point_can_be_dragged() {
    let mut window = Window::new();
    window.status.config.mode = Mode::Curve;
    window.app.draft = window.status.config.clone();
    window.frame(Vec::new());
    let shapes = window.frame(Vec::new());
    // Os pontos da curva são os círculos dentro do bloco da esquerda.
    let mut dots: Vec<Pos2> = shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Circle(c) if c.radius >= 5.0 && c.center.x < 540.0 && c.center.y > 300.0 => {
                Some(c.center)
            }
            _ => None,
        })
        .collect();
    dots.sort_by(|a, b| a.x.total_cmp(&b.x));
    let third = *dots.get(dots.len() / 2).expect("pontos da curva");
    let sent = drag(&mut window, third, third + vec2(0.0, -30.0));
    assert!(
        matches!(&sent[..], [Request::SetConfig(c)]
            if c.curves[CPU] != Config::default().curves[CPU]),
        "{} pontos, {sent:?}",
        dots.len()
    );
}

#[test]
fn gear_opens_and_closes_the_settings() {
    let mut window = Window::new();
    window.full = true;
    window.frame(Vec::new());
    window.frame(Vec::new());
    let gear = window
        .ctx
        .read_response(egui::Id::unique(GEAR))
        .expect("engrenagem")
        .rect
        .center();
    assert!(window.click_at(gear).is_empty());
    assert!(window.app.settings_open);
    window.frame(Vec::new());
    assert!(find(&window.frame(Vec::new()), "Configurações").is_some());
    assert!(window.click_at(gear).is_empty());
    assert!(!window.app.settings_open);
}

#[test]
fn theme_button_changes_only_the_theme() {
    for (label, choice, theme) in [
        ("Escuro", Choice::Dark, egui::Theme::Dark),
        ("Claro", Choice::Light, egui::Theme::Light),
    ] {
        let mut window = Window::with_settings(true);
        let sent = window.click(label);
        assert!(sent.is_empty(), "{label}: {sent:?}");
        assert_eq!(window.app.appearance.choice(), choice, "{label}");
        assert_eq!(window.ctx.theme(), theme, "{label}");
        assert_eq!(window.app.draft, window.status.config, "{label}");
        assert!(window.app.settings_open, "{label}");
    }
    // De volta ao sistema, que sem resposta do portal fica escuro.
    let mut window = Window::with_settings(true);
    window.app.appearance = Appearance::new(Choice::Light, None);
    let sent = window.click("Sistema");
    assert!(sent.is_empty(), "{sent:?}");
    assert_eq!(window.app.appearance.choice(), Choice::System);
    assert_eq!(window.ctx.theme(), egui::Theme::Dark);
}

#[test]
fn key_action_changes_only_the_key_action() {
    for (label, action) in [
        ("Trocar o modo das FANs", KeyAction::CycleMode),
        ("Trocar o perfil de energia", KeyAction::CycleProfile),
        ("Não fazer nada", KeyAction::Nothing),
    ] {
        let mut window = Window::with_settings(true);
        let expected = Config {
            key_action: action,
            ..window.status.config.clone()
        };
        let sent = window.click(label);
        assert!(
            matches!(&sent[..], [Request::SetConfig(c)] if *c == expected),
            "{label}: {sent:?}"
        );
        assert_eq!(window.app.appearance.choice(), Choice::System, "{label}");
    }
}

#[test]
fn current_key_action_sends_nothing() {
    let sent = Window::with_settings(true).click("Abrir o NitroFan");
    assert!(sent.is_empty(), "{sent:?}");
}

#[test]
fn key_setting_needs_the_key() {
    let mut window = Window::with_settings(false);
    window.frame(Vec::new());
    let shapes = window.frame(Vec::new());
    assert!(find(&shapes, "Claro").is_some());
    assert!(find(&shapes, "TECLA N").is_none());
    assert!(find(&shapes, "Abrir o NitroFan").is_none());
}

#[test]
fn light_theme_still_drives_the_mode_buttons() {
    let mut window = Window::new();
    window.app.appearance = Appearance::new(Choice::Light, None);
    window.full = true;
    let sent = window.click("Manual");
    assert!(
        matches!(&sent[..], [Request::SetConfig(c)] if c.mode == Mode::Manual
            && c.key_action == KeyAction::OpenApp),
        "{sent:?}"
    );
    assert_eq!(window.ctx.theme(), egui::Theme::Light);
}

/// As configurações avançadas abertas sobre um estado fixo.
fn advanced(snapshot: Snapshot) -> Window {
    let mut window = Window::with_settings(true);
    window.app.advanced.snapshot = snapshot;
    window.click("Avançado: serviço e driver");
    assert!(window.app.advanced_open);
    window
}

fn running() -> Snapshot {
    Snapshot {
        installed: true,
        active: true,
        enabled: true,
        drivers: [true, false],
        loaded: Some(Driver::Linuwu),
        ..Snapshot::default()
    }
}

#[test]
fn removals_and_driver_switch_ask_twice() {
    for (label, confirm, task) in [
        (
            "Remover serviço",
            "Confirmar: remover serviço",
            Task::RemoveService,
        ),
        ("Parar", "Confirmar: parar", Task::Stop),
        (
            "Usar Linuwu-Sense",
            "Confirmar: usar linuwu-sense",
            Task::InstallDriver(Driver::Sense),
        ),
    ] {
        let mut window = advanced(running());
        window.click(label);
        assert_eq!(window.app.advanced.requested, None, "{label}");
        window.click(confirm);
        assert_eq!(window.app.advanced.requested, Some(task), "{label}");
    }
}

#[test]
fn installing_needs_one_click() {
    let mut window = advanced(Snapshot::default());
    window.click("Instalar serviço");
    assert_eq!(window.app.advanced.requested, Some(Task::InstallService));
    let mut window = advanced(running());
    window.click("Reinstalar acer-wmi-linuwu");
    assert_eq!(
        window.app.advanced.requested,
        Some(Task::InstallDriver(Driver::Linuwu))
    );
}

#[test]
fn stopped_service_can_be_started() {
    let mut window = advanced(Snapshot {
        active: false,
        ..running()
    });
    window.click("Iniciar");
    assert_eq!(window.app.advanced.requested, Some(Task::Start));
}
