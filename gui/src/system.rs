//! Instalação do serviço e do driver, e a integração do app com a sessão.
//!
//! O app roda direto do AppImage (ou de `target/release`). Só o serviço e o
//! driver vão para o sistema, com a senha de administrador. Na conta do usuário
//! ficam o atalho do menu e as units que abrem o app pela tecla N.

use nitrofan_common::KEY_FILE;
use std::{
    fs, io,
    io::{BufRead, BufReader},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const UNIT: &str = "/etc/systemd/system/nitrofand.service";
const SERVICE: &str = "nitrofand.service";
const KEY_PATH_UNIT: &str = "nitrofan-key.path";
const KEY_SERVICE_UNIT: &str = "nitrofan-key.service";
const ICON: &str = include_str!("../../dist/nitrofan.svg");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    Linuwu,
    Sense,
}

impl Driver {
    pub const ALL: [Driver; 2] = [Driver::Linuwu, Driver::Sense];

    pub fn name(self) -> &'static str {
        match self {
            Driver::Linuwu => "acer-wmi-linuwu",
            Driver::Sense => "Linuwu-Sense",
        }
    }

    fn argument(self) -> &'static str {
        match self {
            Driver::Linuwu => "linuwu",
            Driver::Sense => "sense",
        }
    }

    fn dkms(self) -> &'static str {
        match self {
            Driver::Linuwu => "acer-wmi-linuwu",
            Driver::Sense => "linuwu-sense",
        }
    }
}

/// Uma operação pedida na tela de configurações avançadas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    InstallService,
    RemoveService,
    Start,
    Stop,
    /// Iniciar o serviço junto com o computador.
    Boot(bool),
    InstallDriver(Driver),
    RemoveDrivers,
}

/// Como estão o serviço e o driver agora.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub model: String,
    pub installed: bool,
    pub active: bool,
    pub enabled: bool,
    /// Registrados no DKMS, na ordem de [`Driver::ALL`].
    pub drivers: [bool; 2],
    /// O driver em uso; `None` é o original do kernel.
    pub loaded: Option<Driver>,
}

pub fn snapshot() -> Snapshot {
    let systemctl = |verb| {
        Command::new("systemctl")
            .args([verb, "--quiet", SERVICE])
            .status()
            .is_ok_and(|status| status.success())
    };
    let drivers = Driver::ALL.map(|driver| {
        // Cada versão registrada no DKMS tem um atalho `source`.
        fs::read_dir(Path::new("/var/lib/dkms").join(driver.dkms()))
            .is_ok_and(|dir| dir.flatten().any(|e| e.path().join("source").exists()))
    });
    let device = Path::new("/sys/devices/platform/acer-wmi");
    let loaded = if Path::new("/sys/module/linuwu_sense").exists() {
        Some(Driver::Sense)
    } else if drivers[0]
        && ["nitro_sense", "predator_sense"]
            .iter()
            .any(|dir| device.join(dir).exists())
    {
        Some(Driver::Linuwu)
    } else {
        None
    };
    Snapshot {
        model: fs::read_to_string("/sys/class/dmi/id/product_name")
            .unwrap_or_default()
            .trim()
            .to_string(),
        installed: Path::new(UNIT).exists(),
        active: systemctl("is-active"),
        enabled: systemctl("is-enabled"),
        drivers,
        loaded,
    }
}

/// A pasta com os instaladores: dentro do AppImage ou a raiz do código.
fn payload() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    exe.ancestors()
        .find(|dir| dir.join("install.sh").exists() && dir.join("install-driver.sh").exists())
        .map(Path::to_path_buf)
        .ok_or_else(|| "instaladores não encontrados; use o AppImage".into())
}

/// O AppImage em execução, se for o caso.
fn appimage() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Um terminal aberto por outro AppImage também herda estas variáveis.
    exe.starts_with(std::env::var_os("APPDIR")?)
        .then(|| std::env::var_os("APPIMAGE").map(PathBuf::from))?
}

/// O que executar para abrir o app.
fn app_path() -> Result<PathBuf, String> {
    match appimage() {
        Some(path) => Ok(path),
        None => std::env::current_exe().map_err(|e| e.to_string()),
    }
}

/// Executa a operação, entregando cada linha de saída a `log`.
pub fn run(task: Task, log: &mut dyn FnMut(String)) -> Result<(), String> {
    let systemctl = |verb: &str, log: &mut dyn FnMut(String)| {
        command(
            Command::new("pkexec").args(["systemctl", verb, SERVICE]),
            log,
        )
    };
    match task {
        Task::InstallService => {
            service_script(&[], log)?;
            integrate().map_err(|e| format!("serviço instalado, mas o atalho falhou: {e}"))
        }
        Task::RemoveService => {
            service_script(&["--uninstall"], log)?;
            unintegrate().map_err(|e| format!("serviço removido, mas o atalho ficou: {e}"))
        }
        Task::Start => systemctl("start", log),
        Task::Stop => systemctl("stop", log),
        Task::Boot(on) => systemctl(if on { "enable" } else { "disable" }, log),
        Task::InstallDriver(driver) => command(
            Command::new(payload()?.join("install-driver.sh"))
                .args(["--driver", driver.argument()]),
            log,
        ),
        Task::RemoveDrivers => command(
            Command::new(payload()?.join("install-driver.sh")).arg("--uninstall"),
            log,
        ),
    }
}

/// Copia o instalador para fora do AppImage, porque o root não lê a montagem,
/// e o executa. A cópia fica numa pasta que só este usuário acessa.
fn service_script(args: &[&str], log: &mut dyn FnMut(String)) -> Result<(), String> {
    let source = payload()?;
    let base = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR não definido")?;
    let copy = PathBuf::from(base).join(format!("nitrofan-install-{}", std::process::id()));
    let _ = fs::remove_dir_all(&copy);
    let copied = (|| -> io::Result<()> {
        fs::DirBuilder::new().mode(0o700).create(&copy)?;
        for file in [
            "install.sh",
            "target/release/nitrofand",
            "dist/nitrofand.service",
        ] {
            let target = copy.join(file);
            fs::create_dir_all(target.parent().expect("dentro da cópia"))?;
            fs::copy(source.join(file), target)?;
        }
        Ok(())
    })();
    let result = copied
        .map_err(|e| format!("não foi possível preparar a instalação: {e}"))
        .and_then(|()| {
            command(
                Command::new("pkexec")
                    .arg("/bin/sh")
                    .arg(copy.join("install.sh"))
                    .args(args),
                log,
            )
        });
    let _ = fs::remove_dir_all(&copy);
    result
}

/// Roda o comando juntando as saídas.
fn command(command: &mut Command, log: &mut dyn FnMut(String)) -> Result<(), String> {
    let (reader, writer) = io::pipe().map_err(|e| e.to_string())?;
    let errors = writer.try_clone().map_err(|e| e.to_string())?;
    let program = command.get_program().to_string_lossy().into_owned();
    command.stdin(Stdio::null()).stdout(writer).stderr(errors);
    let mut child = command
        .spawn()
        .map_err(|e| format!("não foi possível executar {program}: {e}"))?;
    // Solta as pontas de escrita, senão a leitura nunca termina.
    command.stdout(Stdio::null()).stderr(Stdio::null());
    for line in BufReader::new(reader).split(b'\n') {
        let Ok(line) = line else { break };
        log(String::from_utf8_lossy(&line).into_owned());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) => Ok(()),
        Some(126) if program == "pkexec" => Err("autenticação cancelada".into()),
        _ => Err(format!("a operação falhou ({status})")),
    }
}

/// Os arquivos que o app mantém na conta do usuário.
fn user_files(config: &Path, data: &Path, app: &Path) -> [(PathBuf, String); 4] {
    let app = app.to_string_lossy();
    // Aspas e `%` têm significado próprio nos dois formatos.
    let quoted = app
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    let exec = quoted.replace('`', "\\`").replace('$', "\\$");
    let unit_exec = quoted.replace('$', "$$");
    [
        (
            data.join("applications/nitrofan.desktop"),
            format!(
                "[Desktop Entry]\nType=Application\nName=NitroFan\n\
                 Comment=Controle das FANs do Acer Nitro\nExec=\"{exec}\"\nIcon=nitrofan\n\
                 Categories=Settings;HardwareSettings;\nStartupWMClass=nitrofan\n"
            ),
        ),
        (
            data.join("icons/hicolor/scalable/apps/nitrofan.svg"),
            ICON.to_string(),
        ),
        (
            config.join("systemd/user").join(KEY_PATH_UNIT),
            format!(
                "[Unit]\nDescription=NitroFan, espera a tecla N\n\n\
                 [Path]\nPathChanged={KEY_FILE}\nTriggerLimitIntervalSec=0\n\n\
                 [Install]\nWantedBy=default.target\n"
            ),
        ),
        (
            config.join("systemd/user").join(KEY_SERVICE_UNIT),
            format!(
                "[Unit]\nDescription=NitroFan, abre a janela pela tecla N\n\
                 # A remoção do arquivo, ao remover o serviço, também dispara o path.\n\
                 ConditionPathExists={KEY_FILE}\nStartLimitIntervalSec=0\n\n\
                 [Service]\nType=oneshot\n\
                 ExecStart=systemd-run --user --collect --quiet \"{unit_exec}\"\n"
            ),
        ),
    ]
}

fn user_dirs() -> io::Result<(PathBuf, PathBuf)> {
    let dir = |variable: &str, fallback: &str| {
        std::env::var_os(variable)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(fallback)))
            .ok_or_else(|| io::Error::other("HOME não definido"))
    };
    Ok((
        dir("XDG_CONFIG_HOME", ".config")?,
        dir("XDG_DATA_HOME", ".local/share")?,
    ))
}

fn user_systemctl(args: &[&str]) -> io::Result<()> {
    let status = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other(format!("systemctl --user {}: {status}", args.join(" "))))
}

/// Cria o atalho do menu e liga a espera pela tecla N.
fn integrate() -> io::Result<()> {
    let (config, data) = user_dirs()?;
    let app = app_path().map_err(io::Error::other)?;
    for (path, text) in user_files(&config, &data, &app) {
        fs::create_dir_all(path.parent().expect("tem pasta"))?;
        fs::write(path, text)?;
    }
    // Sobra da bandeja das versões anteriores.
    let _ = fs::remove_file(config.join("autostart/nitrofan-tray.desktop"));
    user_systemctl(&["daemon-reload"])?;
    user_systemctl(&["enable", "--quiet", KEY_PATH_UNIT])?;
    user_systemctl(&["restart", KEY_PATH_UNIT])
}

fn unintegrate() -> io::Result<()> {
    let (config, data) = user_dirs()?;
    let _ = user_systemctl(&["disable", "--quiet", "--now", KEY_PATH_UNIT]);
    for (path, _) in user_files(&config, &data, Path::new("")) {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    user_systemctl(&["daemon-reload"])
}

/// Ao abrir: com o serviço instalado, mantém o atalho e a tecla N apontando
/// para este app, que pode ter sido movido ou atualizado.
pub fn refresh_integration() {
    if !Path::new(UNIT).exists() {
        return;
    }
    let outdated = || -> io::Result<bool> {
        let (config, data) = user_dirs()?;
        let app = app_path().map_err(io::Error::other)?;
        let files = user_files(&config, &data, &app);
        let missing = files.iter().any(|(path, _)| !path.exists());
        // Uma compilação de teste não toma o lugar do AppImage.
        let changed = appimage().is_some()
            && files
                .iter()
                .any(|(path, text)| fs::read_to_string(path).ok().as_ref() != Some(text));
        Ok(missing || changed)
    };
    let result = outdated().and_then(|outdated| {
        if outdated {
            integrate()
        } else {
            user_systemctl(&["start", KEY_PATH_UNIT])
        }
    });
    if let Err(e) = result {
        eprintln!("nitrofan: não foi possível preparar a tecla N: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_files_point_to_the_app() {
        let files = user_files(
            Path::new("/c"),
            Path::new("/d"),
            Path::new("/home/a b/100%/Nitro$Fan.AppImage"),
        );
        assert!(
            files[0]
                .1
                .contains("Exec=\"/home/a b/100%%/Nitro\\$Fan.AppImage\"")
        );
        assert!(
            files[3]
                .1
                .contains("--quiet \"/home/a b/100%%/Nitro$$Fan.AppImage\"")
        );
        assert_eq!(files[2].0, Path::new("/c/systemd/user/nitrofan-key.path"));
    }

    #[test]
    fn command_collects_both_outputs() {
        let mut lines = Vec::new();
        let result = command(
            Command::new("sh").args(["-c", "echo um; echo dois >&2; exit 3"]),
            &mut |line| lines.push(line),
        );
        assert!(result.is_err());
        assert_eq!(lines, ["um", "dois"]);
    }
}
