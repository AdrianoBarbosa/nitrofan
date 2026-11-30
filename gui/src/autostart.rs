//! "Iniciar com o sistema": liga ou desliga o ícone da bandeja no login.
//!
//! A instalação põe um atalho em `/etc/xdg/autostart`. Pela especificação XDG,
//! cada usuário o desliga com um arquivo de mesmo nome contendo `Hidden=true`,
//! sem precisar de root.

use std::{io, path::PathBuf};

const NAME: &str = "nitrofan-tray.desktop";
const HIDDEN: &str = "[Desktop Entry]\nType=Application\nName=NitroFan (bandeja)\nHidden=true\n";

pub struct Autostart {
    system: PathBuf,
    user: PathBuf,
}

impl Autostart {
    pub fn new(system: PathBuf, user: PathBuf) -> Self {
        Self { system, user }
    }

    /// `None` sem o atalho instalado, quando não há o que ligar.
    pub fn installed() -> Option<Self> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        let system = PathBuf::from("/etc/xdg/autostart").join(NAME);
        system
            .exists()
            .then(|| Self::new(system, config.join("autostart").join(NAME)))
    }

    /// O arquivo do usuário, quando existe, vale no lugar do instalado.
    pub fn enabled(&self) -> bool {
        let text =
            std::fs::read_to_string(&self.user).or_else(|_| std::fs::read_to_string(&self.system));
        text.is_ok_and(|text| !hidden(&text))
    }

    pub fn set(&self, on: bool) -> io::Result<()> {
        if on {
            match std::fs::remove_file(&self.user) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            if let Some(dir) = self.user.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&self.user, HIDDEN)
        }
    }
}

fn hidden(text: &str) -> bool {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .any(|(key, value)| key.trim() == "Hidden" && value.trim() == "true")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_off_and_on_per_user() {
        let dir = std::env::temp_dir().join(format!("nitrofan-autostart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let system = dir.join(NAME);
        std::fs::write(&system, "[Desktop Entry]\nExec=nitrofan --tray\n").unwrap();
        let user = dir.join("user").join(NAME);
        let autostart = Autostart::new(system, user.clone());

        assert!(autostart.enabled());
        autostart.set(false).unwrap();
        assert!(!autostart.enabled());
        autostart.set(true).unwrap();
        assert!(autostart.enabled() && !user.exists());
        // Ligar de novo sem nada para apagar não é erro.
        autostart.set(true).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
