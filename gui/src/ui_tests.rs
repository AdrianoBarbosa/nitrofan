//! Clica na janela sem abrir tela, para testar os botões como o usuário os usa.

use super::*;
use eframe::egui::{Event, PointerButton, Pos2, RawInput, Shape, epaint::ClippedShape};

struct Window {
    ctx: egui::Context,
    app: App,
    commands: mpsc::Receiver<Request>,
    status: Status,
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
            ..Status::default()
        };
        let app = App {
            shared: Arc::default(),
            commands: sender,
            draft: status.config.clone(),
            dragging: false,
            sent: Config::default(),
            sent_count: 0,
            curve_fan: CPU,
            dragged: None,
        };
        Self {
            ctx,
            app,
            commands,
            status,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> Vec<ClippedShape> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 700.0))),
            events,
            ..RawInput::default()
        };
        let (app, status) = (&mut self.app, &self.status);
        let mut output = self.ctx.run_ui(input, |ui| {
            let mut dragging = false;
            app.dashboard(ui, &Shared::default(), status, &mut dragging);
        });
        output.textures_delta.clear();
        output.shapes
    }

    /// Clica no texto e devolve os pedidos que seriam enviados ao serviço.
    fn click(&mut self, label: &str) -> Vec<Request> {
        self.frame(Vec::new());
        let at = find(&self.frame(Vec::new()), label).expect(label);
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        let status = self.status.clone();
        self.app.sync(&status, false, false);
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
