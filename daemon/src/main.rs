//! Serviço root: controla as FANs e atende a interface por um socket Unix.

mod control;
mod hw;
mod key;

use control::{Controller, Target};
use hw::Hardware;
use nitrofan_common::{
    Config, HISTORY, KeyAction, Mode, Reply, Request, SOCKET, Sample, Status, TICK_SECS,
};
use signal_hook::{consts::TERM_SIGNALS, iterator::Signals};
use std::{
    collections::VecDeque,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

const CONFIG: &str = "/var/lib/nitrofan/config.json";
/// A cada quantas leituras os valores são reescritos mesmo sem mudança.
const REFRESH_EVERY: u32 = 10;
/// Tempo máximo de um `WaitKey`, menor que o limite de leitura dos clientes.
const KEY_WAIT: Duration = Duration::from_secs(3);
/// Acorda quem espera a tecla N.
static KEY_PRESSED: Condvar = Condvar::new();

#[derive(Default)]
struct State {
    config: Config,
    history: VecDeque<Sample>,
    overheat: bool,
    error: Option<String>,
    has_key: bool,
    open_requests: u64,
}

enum Event {
    Changed,
    Quit,
}

fn main() -> io::Result<()> {
    let hardware = Arc::new(Hardware::open()?);
    let state = Arc::new(Mutex::new(State {
        config: load_config(),
        ..State::default()
    }));
    let (events, inbox) = mpsc::channel();

    let mut signals = Signals::new(TERM_SIGNALS)?;
    let quit = events.clone();
    thread::spawn(move || {
        if signals.forever().next().is_some() {
            let _ = quit.send(Event::Quit);
        }
    });

    if let Some(keyboard) = key::find() {
        state.lock().unwrap().has_key = true;
        let (hardware, state, events) = (hardware.clone(), state.clone(), events.clone());
        thread::spawn(move || {
            loop {
                let result = key::listen(&keyboard, || on_key(&hardware, &state, &events));
                if let Err(e) = result {
                    eprintln!("falha ao ler o teclado: {e}");
                }
                thread::sleep(Duration::from_secs(5));
            }
        });
    }

    // As permissões vêm da unit do systemd (Group=wheel, UMask=0007).
    let _ = fs::remove_file(SOCKET);
    let listener = UnixListener::bind(SOCKET)?;
    {
        let (hardware, state) = (hardware.clone(), state.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (hardware, state, events) = (hardware.clone(), state.clone(), events.clone());
                thread::spawn(move || serve(stream, &hardware, &state, &events));
            }
        });
    }

    let mut controller = Controller::default();
    let mut ticks = 0u32;
    let tick = Duration::from_secs(TICK_SECS);
    let mut next = Instant::now();
    loop {
        // Leituras em ritmo fixo; mudanças de configuração aplicam na hora.
        let timed = Instant::now() >= next;
        let sample = hardware.sample();
        let mut state = state.lock().unwrap();
        if timed {
            next = Instant::now() + tick;
            ticks = ticks.wrapping_add(1);
            if state.history.len() == HISTORY {
                state.history.pop_front();
            }
            state.history.push_back(sample);
        }

        let targets = controller.targets(&state.config, sample.temp);
        let refresh = timed && ticks.is_multiple_of(REFRESH_EVERY);
        let fans = (0..2).try_for_each(|fan| hardware.apply(fan, targets[fan], refresh));
        // Só uma falha nas FANs devolve o controle ao firmware.
        if fans.is_err() {
            release(&hardware);
        }
        // O CoolBoost é separado para não desfazer a proteção de temperatura.
        let boost = hardware.set_cool_boost(state.config.cool_boost);
        state.overheat = controller.overheat;
        let error = fans
            .err()
            .map(|e| format!("falha ao controlar as FANs: {e}"))
            .or_else(|| boost.err().map(|e| format!("falha no CoolBoost: {e}")));
        if let Some(error) = &error
            && state.error.as_ref() != Some(error)
        {
            eprintln!("{error}");
        }
        state.error = error;
        drop(state);

        match inbox.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Event::Quit) => break,
            Ok(Event::Changed) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    release(&hardware);
    let _ = fs::remove_file(SOCKET);
    Ok(())
}

/// Executa a ação configurada para a tecla N.
fn on_key(hardware: &Hardware, state: &Mutex<State>, events: &mpsc::Sender<Event>) {
    let mut state = state.lock().unwrap();
    match state.config.key_action {
        KeyAction::OpenApp => {
            state.open_requests += 1;
            KEY_PRESSED.notify_all();
        }
        KeyAction::CycleMode => {
            state.config.mode = match state.config.mode {
                Mode::Auto => Mode::Max,
                Mode::Max => Mode::Manual,
                Mode::Manual => Mode::Curve,
                Mode::Curve => Mode::Auto,
            };
            if let Err(e) = save_config(&state.config) {
                eprintln!("não foi possível salvar: {e}");
            }
            let _ = events.send(Event::Changed);
        }
        KeyAction::CycleProfile => {
            let profiles = hardware.profiles();
            let current = hardware.profile();
            let next = profiles
                .iter()
                .position(|p| *p == current)
                .map_or(0, |i| (i + 1) % profiles.len());
            if let Some(profile) = profiles.get(next)
                && let Err(e) = hardware.set_profile(profile)
            {
                eprintln!("não foi possível trocar o perfil: {e}");
            }
        }
        KeyAction::Nothing => {}
    }
}

/// Devolve as FANs ao firmware.
fn release(hardware: &Hardware) {
    for fan in 0..2 {
        if let Err(e) = hardware.apply(fan, Target::Auto, false) {
            eprintln!("falha ao voltar para automático: {e}");
        }
    }
}

fn load_config() -> Config {
    let mut config: Config = fs::read(CONFIG)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    config.sanitize();
    config
}

fn save_config(config: &Config) -> io::Result<()> {
    let temporary = format!("{CONFIG}.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(config)?)?;
    fs::rename(temporary, CONFIG)
}

fn serve(
    stream: UnixStream,
    hardware: &Hardware,
    state: &Mutex<State>,
    events: &mpsc::Sender<Event>,
) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        // Limita o tamanho de um pedido.
        match (&mut reader).take(16 * 1024).read_line(&mut line) {
            Ok(n) if n > 0 && line.ends_with('\n') => {}
            _ => return,
        }
        let reply: Reply = match serde_json::from_str(&line) {
            Ok(request) => handle(request, hardware, state, events),
            Err(e) => Err(format!("pedido inválido: {e}")),
        };
        let Ok(mut bytes) = serde_json::to_vec(&reply) else {
            return;
        };
        bytes.push(b'\n');
        if writer.write_all(&bytes).is_err() {
            return;
        }
    }
}

fn handle(
    request: Request,
    hardware: &Hardware,
    state: &Mutex<State>,
    events: &mpsc::Sender<Event>,
) -> Reply {
    let mut history = false;
    match request {
        Request::Get { history: wanted } => history = wanted,
        Request::SetConfig(mut config) => {
            config.sanitize();
            let mut state = state.lock().unwrap();
            save_config(&config).map_err(|e| format!("não foi possível salvar: {e}"))?;
            state.config = config;
            let _ = events.send(Event::Changed);
        }
        Request::SetProfile(profile) => {
            hardware.set_profile(&profile).map_err(|e| e.to_string())?;
        }
        Request::WaitKey { seen } => {
            let state = state.lock().unwrap();
            let _unused = KEY_PRESSED
                .wait_timeout_while(state, KEY_WAIT, |state| state.open_requests == seen)
                .unwrap();
        }
    }

    let state = state.lock().unwrap();
    Ok(Status {
        sample: state.history.back().copied().unwrap_or_default(),
        config: state.config.clone(),
        profile: hardware.profile(),
        profiles: hardware.profiles(),
        overheat: state.overheat,
        has_cool_boost: hardware.has_cool_boost(),
        has_key: state.has_key,
        open_requests: state.open_requests,
        error: state.error.clone(),
        history: if history {
            state.history.iter().copied().collect()
        } else {
            Vec::new()
        },
    })
}
