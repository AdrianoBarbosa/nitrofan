//! Acesso ao driver acer-wmi pelo sysfs.

use crate::control::Target;
use nitrofan_common::Sample;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

const DEVICE: &str = "/sys/devices/platform/acer-wmi";
const COOL_BOOST: &str = "/sys/devices/platform/acer-wmi/nitro_sense/cool_boost";
const PROFILE: &str = "/sys/firmware/acpi/platform_profile";
const PROFILE_CHOICES: &str = "/sys/firmware/acpi/platform_profile_choices";

/// No Linuwu-Sense, só uma em tantas reescritas periódicas é feita.
const SENSE_REFRESH: u32 = 3;

/// Como as FANs são controladas, conforme o driver carregado.
enum Fans {
    /// `acer-wmi-linuwu`: a interface padrão `pwm` do hwmon.
    Pwm,
    /// Linuwu-Sense: um arquivo `fan_speed` com `cpu,gpu` em porcentagem,
    /// em que 0 é automático. O contador espaça as reescritas.
    Sense(PathBuf, AtomicU32),
}

pub struct Hardware {
    hwmon: PathBuf,
    fans: Fans,
}

impl Hardware {
    pub fn open() -> io::Result<Self> {
        Self::at(Path::new(DEVICE))
    }

    fn at(device: &Path) -> io::Result<Self> {
        let hwmon = |file: &str| {
            fs::read_dir(device.join("hwmon"))
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .find(|path| path.join(file).exists())
        };
        if let Some(hwmon) = hwmon("pwm1_enable") {
            return Ok(Self {
                hwmon,
                fans: Fans::Pwm,
            });
        }
        let speed = ["nitro_sense", "predator_sense"]
            .map(|dir| device.join(dir).join("fan_speed"))
            .into_iter()
            .find(|path| path.exists());
        match (speed, hwmon("fan1_input")) {
            (Some(speed), Some(hwmon)) => Ok(Self {
                hwmon,
                fans: Fans::Sense(speed, AtomicU32::new(0)),
            }),
            _ => Err(io::Error::other(
                "nenhum driver carregado expõe o controle das FANs",
            )),
        }
    }

    fn read(&self, name: &str) -> Option<i64> {
        fs::read_to_string(self.hwmon.join(name))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    fn write(&self, name: &str, value: i64) -> io::Result<()> {
        fs::write(self.hwmon.join(name), value.to_string())
            .map_err(|e| io::Error::new(e.kind(), format!("{name}={value}: {e}")))
    }

    pub fn sample(&self) -> Sample {
        let temp = |name| {
            // Zero ou negativo significa sensor desligado.
            self.read(name)
                .filter(|&milli| milli > 0)
                .map(|milli| (milli / 1000).min(255) as u8)
        };
        let rpm = |name| self.read(name).unwrap_or(0).clamp(0, 65535) as u16;
        Sample {
            temp: [temp("temp1_input"), temp("temp2_input")],
            rpm: [rpm("fan1_input"), rpm("fan2_input")],
        }
    }

    /// Escreve só o que difere do estado atual. Com `refresh`, reescreve tudo,
    /// porque o firmware pode ignorar um valor ou voltar ao automático sozinho
    /// (por exemplo depois de suspender).
    pub fn apply(&self, targets: [Target; 2], refresh: bool) -> io::Result<()> {
        match &self.fans {
            Fans::Pwm => (0..2).try_for_each(|fan| self.apply_pwm(fan, targets[fan], refresh)),
            Fans::Sense(speed, refreshes) => {
                // O driver registra no log do kernel cada escrita.
                let refresh = refresh
                    && refreshes
                        .fetch_add(1, Ordering::Relaxed)
                        .is_multiple_of(SENSE_REFRESH);
                apply_sense(speed, targets, refresh)
            }
        }
    }

    fn apply_pwm(&self, fan: usize, target: Target, refresh: bool) -> io::Result<()> {
        let n = fan + 1;
        let enable = format!("pwm{n}_enable");
        let (mode, duty) = match target {
            Target::Max => (0, None),
            Target::Duty(percent) => (1, Some(i64::from(percent) * 255 / 100)),
            Target::Auto => (2, None),
        };
        // Em automático não há o que reforçar.
        let refresh = refresh && mode != 2;
        let changed = self.read(&enable) != Some(mode);
        if changed || refresh {
            self.write(&enable, mode)?;
        }
        if let Some(duty) = duty {
            let pwm = format!("pwm{n}");
            // O driver arredonda para porcentagem, então há folga na comparação.
            let differs = self.read(&pwm).is_none_or(|now| (now - duty).abs() > 4);
            if changed || refresh || differs {
                self.write(&pwm, duty)?;
            }
        }
        Ok(())
    }

    pub fn profile(&self) -> String {
        fs::read_to_string(PROFILE)
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    pub fn profiles(&self) -> Vec<String> {
        let choices = fs::read_to_string(PROFILE_CHOICES).unwrap_or_default();
        choices.split_whitespace().map(String::from).collect()
    }

    pub fn set_profile(&self, profile: &str) -> io::Result<()> {
        if !self.profiles().iter().any(|p| p == profile) {
            return Err(io::Error::other("perfil desconhecido"));
        }
        fs::write(PROFILE, profile)
    }

    pub fn has_cool_boost(&self) -> bool {
        Path::new(COOL_BOOST).exists()
    }

    pub fn set_cool_boost(&self, on: bool) -> io::Result<()> {
        if !self.has_cool_boost() {
            return Ok(());
        }
        let value = if on { "1" } else { "0" };
        if fs::read_to_string(COOL_BOOST)?.trim() != value {
            fs::write(COOL_BOOST, value)?;
        }
        Ok(())
    }
}

fn apply_sense(speed: &Path, targets: [Target; 2], refresh: bool) -> io::Result<()> {
    let [cpu, gpu] = targets.map(|target| match target {
        Target::Auto => 0,
        Target::Max => 100,
        Target::Duty(percent) => percent,
    });
    let value = format!("{cpu},{gpu}");
    let refresh = refresh && targets != [Target::Auto; 2];
    if refresh || fs::read_to_string(speed)?.trim() != value {
        fs::write(speed, &value)
            .map_err(|e| io::Error::new(e.kind(), format!("fan_speed={value}: {e}")))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um dispositivo falso, com os arquivos dados.
    fn device(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nitrofan-hw-{name}-{}", std::process::id()));
        for (file, text) in files {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    #[test]
    fn drives_the_pwm_interface() {
        let dir = device(
            "pwm",
            &[
                ("hwmon/hwmon1/pwm1_enable", "2"),
                ("hwmon/hwmon1/pwm1", "0"),
                ("hwmon/hwmon1/pwm2_enable", "2"),
                ("hwmon/hwmon1/pwm2", "0"),
            ],
        );
        let hardware = Hardware::at(&dir).unwrap();
        hardware
            .apply([Target::Duty(40), Target::Max], false)
            .unwrap();
        assert_eq!(hardware.read("pwm1_enable"), Some(1));
        assert_eq!(hardware.read("pwm1"), Some(102));
        assert_eq!(hardware.read("pwm2_enable"), Some(0));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn drives_the_linuwu_sense_interface() {
        let dir = device(
            "sense",
            &[
                ("hwmon/hwmon1/fan1_input", "2000"),
                ("nitro_sense/fan_speed", "0,0\n"),
            ],
        );
        let hardware = Hardware::at(&dir).unwrap();
        let speed = dir.join("nitro_sense/fan_speed");
        for (targets, value) in [
            ([Target::Duty(40), Target::Duty(55)], "40,55"),
            ([Target::Max; 2], "100,100"),
            ([Target::Auto; 2], "0,0"),
        ] {
            hardware.apply(targets, false).unwrap();
            assert_eq!(fs::read_to_string(&speed).unwrap(), value);
        }
        assert_eq!(hardware.sample().rpm[0], 2000);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_a_driver_without_fan_control() {
        let dir = device("none", &[("hwmon/hwmon1/fan1_input", "2000")]);
        assert!(Hardware::at(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
