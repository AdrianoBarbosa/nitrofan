//! Conversa com o serviço numa thread separada, para a janela nunca travar.

use nitrofan_common::{HISTORY, Reply, Request, SOCKET, Sample, Status, TICK_SECS};
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Shared {
    pub status: Option<Status>,
    pub history: VecDeque<Sample>,
    pub error: Option<String>,
    /// Quantos `SetConfig` já foram respondidos ou falharam.
    pub done: u64,
}

pub fn spawn(ctx: eframe::egui::Context) -> (Arc<Mutex<Shared>>, mpsc::Sender<Request>) {
    let shared = Arc::new(Mutex::new(Shared::default()));
    let (sender, commands) = mpsc::channel();
    let worker = shared.clone();
    thread::spawn(move || run(&worker, &commands, &ctx));
    (shared, sender)
}

fn run(shared: &Mutex<Shared>, commands: &mpsc::Receiver<Request>, ctx: &eframe::egui::Context) {
    let tick = Duration::from_secs(TICK_SECS);
    let mut connection: Option<BufReader<UnixStream>> = None;
    let mut next = Instant::now();
    loop {
        let command = match commands.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(command) => Some(command),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        let timed = command.is_none();
        if timed {
            next = Instant::now() + tick;
        }
        // Na primeira conversa busca o histórico guardado pelo serviço.
        let fresh = connection.is_none();
        let request = command.unwrap_or(Request::Get { history: fresh });
        let outcome = exchange(&mut connection, &request);

        let mut shared = shared.lock().unwrap();
        if matches!(request, Request::SetConfig(_)) {
            shared.done += 1;
        }
        match outcome {
            Ok(Ok(mut status)) => {
                let history = std::mem::take(&mut status.history);
                if !history.is_empty() {
                    shared.history = history.into();
                } else if timed {
                    if shared.history.len() == HISTORY {
                        shared.history.pop_front();
                    }
                    shared.history.push_back(status.sample);
                }
                shared.status = Some(status);
                shared.error = None;
                // Depois de um comando na primeira conexão, ainda falta o histórico.
                if fresh && !matches!(request, Request::Get { .. }) {
                    connection = None;
                }
            }
            Ok(Err(refused)) => shared.error = Some(refused),
            Err(e) => {
                connection = None;
                shared.status = None;
                shared.error = Some(format!("sem conexão com o serviço nitrofand: {e}"));
            }
        }
        drop(shared);
        ctx.request_repaint();
    }
}

pub fn exchange(
    connection: &mut Option<BufReader<UnixStream>>,
    request: &Request,
) -> io::Result<Reply> {
    if connection.is_none() {
        let stream = UnixStream::connect(SOCKET)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        *connection = Some(BufReader::new(stream));
    }
    let reader = connection.as_mut().expect("conectado acima");
    let mut bytes = serde_json::to_vec(request)?;
    bytes.push(b'\n');
    reader.get_mut().write_all(&bytes)?;
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::Error::other("o serviço fechou a conexão"));
    }
    Ok(serde_json::from_str(&line)?)
}
