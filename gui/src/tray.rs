//! Ícone na bandeja. Roda num processo próprio (`nitrofan --tray`), porque no
//! Wayland a janela não pode ser escondida e reaberta.

use crate::{client, instance};
use ksni::{
    Tray,
    blocking::TrayMethods,
    menu::{MenuItem, RadioGroup, RadioItem, StandardItem},
};
use nitrofan_common::{CPU, GPU, KeyAction, Mode, Request, Status, TICK_SECS};
use std::{
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::mpsc,
    thread,
    time::Duration,
};

const MODES: [(Mode, &str); 4] = [
    (Mode::Auto, "Auto"),
    (Mode::Max, "Máximo"),
    (Mode::Manual, "Manual"),
    (Mode::Curve, "Curva"),
];

const INSTALLED: &str = "/usr/local/bin/nitrofan";

enum Action {
    Open,
    SetMode(Mode),
    Quit,
}

struct Icon {
    status: Option<Status>,
    actions: mpsc::Sender<Action>,
}

impl Icon {
    fn send(&self, action: Action) {
        let _ = self.actions.send(action);
    }
}

impl Tray for Icon {
    fn id(&self) -> String {
        "nitrofan".into()
    }

    fn title(&self) -> String {
        "NitroFan".into()
    }

    fn icon_name(&self) -> String {
        "nitrofan".into()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(Action::Open);
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        let description = match &self.status {
            Some(status) => [(CPU, "CPU"), (GPU, "GPU")]
                .map(|(fan, name)| {
                    let temp = status.sample.temp[fan].map_or("--".into(), |t| t.to_string());
                    format!("{name}: {temp} °C, {} RPM", status.sample.rpm[fan])
                })
                .join("\n"),
            None => "Sem conexão com o serviço".into(),
        };
        ksni::ToolTip {
            title: "NitroFan".into(),
            description,
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mode = self.status.as_ref().map(|status| status.config.mode);
        let selected = MODES
            .iter()
            .position(|&(m, _)| Some(m) == mode)
            .unwrap_or(0);
        // Só neste caso a tecla N depende do ícone; as outras ações são do serviço.
        let opens_by_key = self
            .status
            .as_ref()
            .is_some_and(|status| status.has_key && status.config.key_action == KeyAction::OpenApp);
        let quit = if opens_by_key {
            "Sair (a tecla N deixa de abrir)"
        } else {
            "Sair"
        };
        vec![
            StandardItem {
                label: "Abrir NitroFan".into(),
                activate: Box::new(|icon: &mut Self| icon.send(Action::Open)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            RadioGroup {
                selected,
                select: Box::new(|icon: &mut Self, i| icon.send(Action::SetMode(MODES[i].0))),
                options: MODES
                    .iter()
                    .map(|&(_, label)| RadioItem {
                        label: label.into(),
                        enabled: mode.is_some(),
                        ..Default::default()
                    })
                    .collect(),
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: quit.into(),
                activate: Box::new(|icon: &mut Self| icon.send(Action::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// Religa o ícone quando a janela abre. Se já houver um, a trava encerra o novo.
///
/// Usa só o binário instalado: o de dentro do AppImage some junto com a montagem.
pub fn start() {
    if !Path::new(INSTALLED).exists() {
        return;
    }
    // Numa unit própria, para o ícone não ser encerrado junto com a janela.
    let started = Command::new("systemd-run")
        .args(["--user", "--collect", "--quiet", INSTALLED, "--tray"])
        .status()
        .is_ok_and(|status| status.success());
    if !started
        && let Err(e) = Command::new(INSTALLED)
            .arg("--tray")
            .process_group(0)
            .spawn()
    {
        eprintln!("não foi possível ligar o ícone na bandeja: {e}");
    }
}

/// Depois de uma reinstalação o caminho do processo atual deixa de existir.
fn executable() -> PathBuf {
    std::env::current_exe()
        .ok()
        .filter(|path| path.exists())
        .unwrap_or_else(|| "nitrofan".into())
}

/// Pede a abertura da janela quando o serviço avisa que a tecla N foi apertada.
fn watch_key(actions: mpsc::Sender<Action>) {
    thread::spawn(move || {
        let mut connection = None;
        let mut seen = None;
        loop {
            // Sem um valor conhecido, o serviço responde na hora.
            let request = Request::WaitKey {
                seen: seen.unwrap_or(u64::MAX),
            };
            match client::exchange(&mut connection, &request) {
                Ok(Ok(status)) => {
                    // Um valor menor significa que o serviço reiniciou.
                    if seen.is_some_and(|last| status.open_requests > last)
                        && actions.send(Action::Open).is_err()
                    {
                        return;
                    }
                    seen = Some(status.open_requests);
                }
                // Serviço parado ou antigo: tenta de novo sem pressa.
                _ => {
                    connection = None;
                    seen = None;
                    thread::sleep(Duration::from_secs(TICK_SECS));
                }
            }
        }
    });
}

pub fn run() {
    let Some(_lock) = instance::lock("nitrofan-tray.lock") else {
        eprintln!("o ícone do NitroFan já está na bandeja");
        return;
    };
    let (actions, inbox) = mpsc::channel();
    watch_key(actions.clone());
    let icon = Icon {
        status: None,
        actions,
    };
    // No login o painel pode demorar; o ícone aparece quando ele subir.
    let handle = match icon.assume_sni_available(true).spawn() {
        Ok(handle) => handle,
        Err(e) => {
            eprintln!("não foi possível criar o ícone na bandeja: {e}");
            return;
        }
    };

    let mut connection = None;
    let mut window: Option<Child> = None;
    let mut status: Option<Status> = None;
    loop {
        let mut request = Request::Get { history: false };
        match inbox.recv_timeout(Duration::from_secs(TICK_SECS)) {
            Ok(Action::Open) => {
                // Não abre uma segunda janela.
                let open = window
                    .as_mut()
                    .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
                if !open {
                    window = Command::new(executable())
                        .spawn()
                        .map_err(|e| eprintln!("não foi possível abrir a janela: {e}"))
                        .ok();
                }
            }
            Ok(Action::SetMode(mode)) => {
                if let Some(status) = &status {
                    let mut config = status.config.clone();
                    config.mode = mode;
                    request = Request::SetConfig(config);
                }
            }
            Ok(Action::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        // Recolhe a janela já fechada.
        if let Some(child) = &mut window {
            let _ = child.try_wait();
        }

        // Atualiza a configuração antes de mudar o modo, para não sobrescrever
        // o que foi ajustado na janela desde a última leitura.
        if let Request::SetConfig(config) = &mut request
            && let Ok(Ok(now)) = client::exchange(&mut connection, &Request::Get { history: false })
        {
            let mode = config.mode;
            *config = now.config;
            config.mode = mode;
        }
        status = match client::exchange(&mut connection, &request) {
            Ok(Ok(status)) => Some(status),
            Ok(Err(_)) => status,
            Err(_) => {
                connection = None;
                None
            }
        };
        let latest = status.clone();
        if handle.update(move |icon| icon.status = latest).is_none() {
            break;
        }
    }
    handle.shutdown().wait();
}
