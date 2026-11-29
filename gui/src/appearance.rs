//! Escolha do tema (escuro, claro ou o do sistema), salva por usuário.
//!
//! No Wayland o winit não informa o tema do sistema, então o modo "Sistema"
//! pergunta ao portal XDG numa thread separada, a cada poucos segundos, para
//! uma troca de tema no Plasma valer na hora.

use eframe::egui::{Context, Theme};
use std::{
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    Dark,
    Light,
    #[default]
    System,
}

impl Choice {
    pub const ALL: [(Choice, &'static str); 3] = [
        (Choice::Dark, "Escuro"),
        (Choice::Light, "Claro"),
        (Choice::System, "Sistema"),
    ];

    fn key(self) -> &'static str {
        match self {
            Choice::Dark => "dark",
            Choice::Light => "light",
            Choice::System => "system",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Choice::ALL
            .iter()
            .map(|(choice, _)| *choice)
            .find(|choice| choice.key() == text.trim())
    }
}

/// O que o portal disse por último: ainda nada, escuro ou claro.
const UNKNOWN: u8 = 0;
const DARK: u8 = 1;
const LIGHT: u8 = 2;
const POLL: Duration = Duration::from_secs(3);

pub struct Appearance {
    choice: Choice,
    /// Onde a escolha fica salva; `None` não salva (testes).
    path: Option<PathBuf>,
    system: Arc<AtomicU8>,
    /// A thread só consulta o portal enquanto a escolha é "Sistema".
    wanted: Arc<AtomicBool>,
    poller: Option<thread::Thread>,
}

impl Appearance {
    /// Lê a escolha salva e começa a acompanhar o tema do sistema.
    pub fn load(ctx: &Context) -> Self {
        let path = config_path();
        let choice = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| Choice::parse(&text))
            .unwrap_or_default();
        let mut appearance = Self::new(choice, path);
        appearance.poller = Some(spawn_poller(
            ctx.clone(),
            appearance.system.clone(),
            appearance.wanted.clone(),
        ));
        appearance
    }

    /// Sem disco e sem portal, para os testes.
    pub fn new(choice: Choice, path: Option<PathBuf>) -> Self {
        Self {
            choice,
            path,
            system: Arc::new(AtomicU8::new(UNKNOWN)),
            wanted: Arc::new(AtomicBool::new(choice == Choice::System)),
            poller: None,
        }
    }

    pub fn choice(&self) -> Choice {
        self.choice
    }

    pub fn set(&mut self, choice: Choice) {
        if choice == self.choice {
            return;
        }
        self.choice = choice;
        self.wanted
            .store(choice == Choice::System, Ordering::Relaxed);
        if choice == Choice::System
            && let Some(poller) = &self.poller
        {
            poller.unpark();
        }
        if let Some(path) = &self.path {
            let saved = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(path, format!("{}\n", choice.key())));
            if let Err(error) = saved {
                eprintln!("nitrofan: não foi possível salvar o tema: {error}");
            }
        }
    }

    /// O tema do sistema; escuro enquanto o portal não responde.
    pub fn system_dark(&self) -> bool {
        self.system.load(Ordering::Relaxed) != LIGHT
    }

    pub fn dark(&self) -> bool {
        match self.choice {
            Choice::Dark => true,
            Choice::Light => false,
            Choice::System => self.system_dark(),
        }
    }

    /// Troca o tema da janela quando a escolha ou o sistema mudam.
    pub fn apply(&self, ctx: &Context) {
        let theme = if self.dark() {
            Theme::Dark
        } else {
            Theme::Light
        };
        if ctx.theme() != theme {
            ctx.set_theme(theme);
        }
    }
}

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("nitrofan").join("theme"))
}

fn spawn_poller(ctx: Context, system: Arc<AtomicU8>, wanted: Arc<AtomicBool>) -> thread::Thread {
    thread::spawn(move || {
        loop {
            if wanted.load(Ordering::Relaxed)
                && let Some(value) = query_portal()
                && system.swap(value, Ordering::Relaxed) != value
            {
                ctx.request_repaint();
            }
            thread::park_timeout(POLL);
        }
    })
    .thread()
    .clone()
}

/// Pergunta `color-scheme` ao portal: 1 é escuro, 2 é claro e 0 é "sem
/// preferência", tratado como escuro.
fn query_portal() -> Option<u8> {
    let output = Command::new("busctl")
        .args([
            "--user",
            "--json=short",
            "call",
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "ReadOne",
            "ss",
            "org.freedesktop.appearance",
            "color-scheme",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let scheme = parse_scheme(std::str::from_utf8(&output.stdout).ok()?)?;
    Some(if scheme == 2 { LIGHT } else { DARK })
}

/// A resposta vem como `{"type":"v","data":[{"type":"u","data":1}]}`, às
/// vezes com variantes dentro de variantes. Procura o primeiro inteiro.
fn parse_scheme(json: &str) -> Option<u64> {
    fn walk(value: &serde_json::Value) -> Option<u64> {
        match value {
            serde_json::Value::Number(n) => n.as_u64(),
            serde_json::Value::Array(items) => items.iter().find_map(walk),
            serde_json::Value::Object(map) => map.get("data").and_then(walk),
            _ => None,
        }
    }
    walk(&serde_json::from_str(json).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_portal_answer() {
        assert_eq!(
            parse_scheme(r#"{"type":"v","data":[{"type":"u","data":1}]}"#),
            Some(1)
        );
        assert_eq!(
            parse_scheme(r#"{"type":"v","data":[{"type":"v","data":{"type":"u","data":2}}]}"#),
            Some(2)
        );
        assert_eq!(parse_scheme("lixo"), None);
    }

    #[test]
    fn choice_round_trips() {
        for (choice, _) in Choice::ALL {
            assert_eq!(Choice::parse(&format!("{}\n", choice.key())), Some(choice));
        }
        assert_eq!(Choice::parse("roxo"), None);
    }

    #[test]
    fn saves_the_choice() {
        let dir = std::env::temp_dir().join(format!("nitrofan-theme-{}", std::process::id()));
        let path = dir.join("nitrofan").join("theme");
        let mut appearance = Appearance::new(Choice::System, Some(path.clone()));
        appearance.set(Choice::Light);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "light\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
