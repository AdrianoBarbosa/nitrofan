//! Uma janela e um ícone por sessão.

use eframe::egui::{Context, UserAttentionType, ViewportCommand};
use std::{
    fs::File,
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    thread,
};

fn runtime_file(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name))
}

/// Trava exclusiva, que vale enquanto o arquivo viver.
pub fn lock(name: &str) -> Option<File> {
    let file = File::create(runtime_file(name)?).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

/// O que a janela segura enquanto está aberta.
pub struct Window {
    _lock: Option<File>,
    listener: Option<UnixListener>,
}

/// `None` quando já há uma janela aberta, que então é chamada para a frente.
pub fn window() -> Option<Window> {
    let (Some(_), Some(socket)) = (
        runtime_file("nitrofan-window.lock"),
        runtime_file("nitrofan-window.sock"),
    ) else {
        // Sem diretório de sessão não há como saber; melhor abrir assim mesmo.
        return Some(Window {
            _lock: None,
            listener: None,
        });
    };
    let Some(lock) = lock("nitrofan-window.lock") else {
        let _ = UnixStream::connect(socket);
        return None;
    };
    // Sobra de uma janela anterior; só quem tem a trava mexe no socket.
    let _ = std::fs::remove_file(&socket);
    Some(Window {
        _lock: Some(lock),
        listener: UnixListener::bind(socket).ok(),
    })
}

impl Window {
    /// Atende quem tentar abrir outra janela.
    pub fn listen(&self, ctx: Context) {
        let Some(Ok(listener)) = self.listener.as_ref().map(UnixListener::try_clone) else {
            return;
        };
        thread::spawn(move || {
            for _ in listener.incoming().flatten() {
                // No Wayland o compositor pode só destacar a janela na barra.
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                    UserAttentionType::Informational,
                ));
                ctx.request_repaint();
            }
        });
    }
}
