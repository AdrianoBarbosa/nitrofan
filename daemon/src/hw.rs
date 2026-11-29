//! Acesso ao driver acer-wmi pelo sysfs.

use crate::control::Target;
use nitrofan_common::Sample;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const DEVICE: &str = "/sys/devices/platform/acer-wmi";
const COOL_BOOST: &str = "/sys/devices/platform/acer-wmi/nitro_sense/cool_boost";
const PROFILE: &str = "/sys/firmware/acpi/platform_profile";
const PROFILE_CHOICES: &str = "/sys/firmware/acpi/platform_profile_choices";

pub struct Hardware {
    hwmon: PathBuf,
}

impl Hardware {
    pub fn open() -> io::Result<Self> {
        let hwmon = fs::read_dir(format!("{DEVICE}/hwmon"))?
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.join("pwm1_enable").exists())
            .ok_or_else(|| io::Error::other("o driver acer-wmi não expõe o controle das FANs"))?;
        Ok(Self { hwmon })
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
    pub fn apply(&self, fan: usize, target: Target, refresh: bool) -> io::Result<()> {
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
