//! Tipos trocados entre o serviço (root) e a interface, e a lógica das curvas.

use serde::{Deserialize, Serialize};

pub const SOCKET: &str = "/run/nitrofan/sock";
/// O serviço grava aqui quando a tecla N pede a janela. Uma unit `path` do
/// systemd do usuário observa o arquivo e abre o app.
pub const KEY_FILE: &str = "/run/nitrofan/key";
/// Intervalo entre leituras do serviço, em segundos.
pub const TICK_SECS: u64 = 2;
/// Amostras guardadas para os gráficos (10 minutos).
pub const HISTORY: usize = 300;
/// Menor velocidade aceita nos modos manual e curva.
pub const MIN_DUTY: u8 = 20;

/// Índices dos vetores `[CPU, GPU]`.
pub const CPU: usize = 0;
pub const GPU: usize = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Auto,
    Max,
    Manual,
    Curve,
}

/// O que a tecla N (a do NitroSense) faz.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyAction {
    /// Abre a janela, pela unit do usuário que observa [`KEY_FILE`].
    #[default]
    OpenApp,
    CycleMode,
    CycleProfile,
    Nothing,
}

/// Pontos `(temperatura °C, velocidade %)`.
pub type Curve = Vec<(u8, u8)>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    pub manual: [u8; 2],
    pub curves: [Curve; 2],
    pub cool_boost: bool,
    pub key_action: KeyAction,
}

impl Default for Config {
    fn default() -> Self {
        let curve = vec![(40, 25), (55, 35), (65, 50), (75, 70), (85, 100)];
        Self {
            mode: Mode::Auto,
            manual: [50, 50],
            curves: [curve.clone(), curve],
            cool_boost: false,
            key_action: KeyAction::OpenApp,
        }
    }
}

impl Config {
    /// Corrige valores fora dos limites, venham eles do disco ou do socket.
    pub fn sanitize(&mut self) {
        for duty in &mut self.manual {
            *duty = (*duty).clamp(MIN_DUTY, 100);
        }
        for curve in &mut self.curves {
            curve.truncate(16);
            if curve.len() < 2 {
                *curve = Config::default().curves[CPU].clone();
            }
            curve.sort_by_key(|p| p.0);
            // A velocidade nunca diminui quando a temperatura sobe.
            let mut floor = MIN_DUTY;
            for point in curve.iter_mut() {
                point.0 = point.0.min(100);
                point.1 = point.1.clamp(floor, 100);
                floor = point.1;
            }
        }
    }
}

/// Interpolação linear entre os pontos de uma curva ordenada.
pub fn duty_at(curve: &[(u8, u8)], temp: u8) -> u8 {
    let (Some(first), Some(last)) = (curve.first(), curve.last()) else {
        return 100;
    };
    if temp <= first.0 {
        return first.1;
    }
    for pair in curve.windows(2) {
        let ((t0, d0), (t1, d1)) = (pair[0], pair[1]);
        if temp <= t1 && t1 > t0 {
            let step = i32::from(temp) - i32::from(t0);
            let rise = i32::from(d1) - i32::from(d0);
            return (i32::from(d0) + rise * step / i32::from(t1 - t0)) as u8;
        }
    }
    last.1
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Sample {
    /// °C; `None` quando o sensor não respondeu.
    pub temp: [Option<u8>; 2],
    pub rpm: [u16; 2],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Status {
    pub sample: Sample,
    pub config: Config,
    pub profile: String,
    pub profiles: Vec<String>,
    /// A proteção de temperatura está forçando as FANs no máximo.
    pub overheat: bool,
    /// Só alguns modelos têm CoolBoost.
    pub has_cool_boost: bool,
    /// O serviço está escutando o teclado em busca da tecla N.
    pub has_key: bool,
    /// Versão do serviço; vazia nos anteriores à 0.2.
    #[serde(default)]
    pub version: String,
    pub error: Option<String>,
    /// Preenchido apenas quando pedido.
    pub history: Vec<Sample>,
}

/// Cada pedido é uma linha JSON, e a resposta é sempre um `Reply`.
#[derive(Debug, Serialize, Deserialize)]
pub enum Request {
    Get { history: bool },
    SetConfig(Config),
    SetProfile(String),
}

pub type Reply = Result<Status, String>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_and_clamps_to_ends() {
        let curve = [(40, 20), (60, 60), (80, 100)];
        assert_eq!(duty_at(&curve, 10), 20);
        assert_eq!(duty_at(&curve, 50), 40);
        assert_eq!(duty_at(&curve, 60), 60);
        assert_eq!(duty_at(&curve, 95), 100);
        assert_eq!(duty_at(&[], 50), 100);
    }

    #[test]
    fn sanitize_enforces_limits() {
        let mut config = Config {
            manual: [0, 250],
            curves: [vec![(80, 30), (40, 90)], vec![(50, 0)]],
            ..Config::default()
        };
        config.sanitize();
        assert_eq!(config.manual, [MIN_DUTY, 100]);
        assert_eq!(config.curves[CPU], vec![(40, 90), (80, 90)]);
        assert_eq!(config.curves[GPU], Config::default().curves[GPU]);
    }
}
