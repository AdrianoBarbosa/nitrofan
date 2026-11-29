//! Decide o que cada FAN deve fazer. Não acessa o hardware, para ser testável.

use nitrofan_common::{CPU, Config, GPU, Mode, duty_at};

/// Acima destes valores (CPU, GPU) as FANs vão ao máximo nos modos manual e curva.
const TRIP: [u8; 2] = [90, 85];
/// E só voltam ao normal abaixo destes.
const CLEAR: [u8; 2] = [80, 75];
/// A curva só reduz a velocidade depois que a temperatura cai esta quantidade.
const HYSTERESIS: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Auto,
    Max,
    Duty(u8),
}

#[derive(Default)]
pub struct Controller {
    held: [u8; 2],
    pub overheat: bool,
}

impl Controller {
    pub fn targets(&mut self, config: &Config, temp: [Option<u8>; 2]) -> [Target; 2] {
        match config.mode {
            Mode::Auto => {
                self.overheat = false;
                return [Target::Auto; 2];
            }
            Mode::Max => {
                self.overheat = false;
                return [Target::Max; 2];
            }
            Mode::Manual | Mode::Curve => {}
        }

        // Sem a temperatura da CPU não há como controlar com segurança.
        let Some(cpu) = temp[CPU] else {
            self.overheat = false;
            return [Target::Auto; 2];
        };
        // A GPU dedicada pode estar suspensa; nesse caso vale a CPU.
        let temp = [cpu, temp[GPU].unwrap_or(cpu)];

        if (0..2).any(|i| temp[i] >= TRIP[i]) {
            self.overheat = true;
        } else if (0..2).all(|i| temp[i] < CLEAR[i]) {
            self.overheat = false;
        }
        if self.overheat {
            return [Target::Max; 2];
        }

        std::array::from_fn(|i| {
            self.held[i] = self.held[i].clamp(temp[i], temp[i].saturating_add(HYSTERESIS));
            Target::Duty(match config.mode {
                Mode::Manual => config.manual[i],
                _ => duty_at(&config.curves[i], self.held[i]),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(mode: Mode) -> Config {
        Config {
            mode,
            manual: [30, 40],
            curves: [vec![(40, 20), (80, 100)], vec![(40, 20), (80, 100)]],
            ..Config::default()
        }
    }

    #[test]
    fn overheat_forces_max_until_cool() {
        let mut c = Controller::default();
        let manual = config(Mode::Manual);
        let low = [Target::Duty(30), Target::Duty(40)];
        assert_eq!(c.targets(&manual, [Some(60), Some(60)]), low);
        assert_eq!(c.targets(&manual, [Some(91), Some(60)]), [Target::Max; 2]);
        assert_eq!(c.targets(&manual, [Some(85), Some(60)]), [Target::Max; 2]);
        assert_eq!(c.targets(&manual, [Some(79), Some(60)]), low);
    }

    #[test]
    fn curve_has_hysteresis() {
        let mut c = Controller::default();
        let curve = config(Mode::Curve);
        let at = |c: &mut Controller, t| c.targets(&curve, [Some(t), Some(t)])[CPU];
        assert_eq!(at(&mut c, 60), Target::Duty(60));
        assert_eq!(at(&mut c, 58), Target::Duty(60));
        assert_eq!(at(&mut c, 50), Target::Duty(46));
    }

    #[test]
    fn missing_sensors() {
        let mut c = Controller::default();
        let curve = config(Mode::Curve);
        assert_eq!(c.targets(&curve, [None, Some(50)]), [Target::Auto; 2]);
        assert_eq!(c.targets(&curve, [Some(60), None]), [Target::Duty(60); 2]);
    }
}
