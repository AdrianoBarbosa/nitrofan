//! Tecla N (a do NitroSense), em notebooks onde ela chega como tecla comum do
//! teclado. Só essa tecla é observada; todo o resto é descartado na hora.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::PathBuf,
};

const KEYBOARD: &str = "AT Translated Set 2 keyboard";
/// `KEY_PRESENTATION`, o que o scancode 0xf5 gera no AN515-57.
const NITRO_KEY: u16 = 425;
const EV_KEY: u16 = 1;
const PRESSED: i32 = 1;
/// `struct input_event`: dois `long` de horário, tipo, código e valor.
const TIME: usize = 2 * size_of::<usize>();
const EVENT: usize = TIME + 8;

/// O teclado interno, se ele declarar a tecla.
pub fn find() -> Option<PathBuf> {
    fs::read_dir("/sys/class/input")
        .ok()?
        .flatten()
        .find_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !name.starts_with("event") {
                return None;
            }
            let device = entry.path().join("device");
            let model = fs::read_to_string(device.join("name")).ok()?;
            let keys = fs::read_to_string(device.join("capabilities/key")).ok()?;
            (model.trim() == KEYBOARD && has_bit(&keys, NITRO_KEY.into()))
                .then(|| PathBuf::from("/dev/input").join(name))
        })
}

/// O sysfs lista palavras em hexadecimal, a mais significativa primeiro.
fn has_bit(bitmap: &str, bit: usize) -> bool {
    let word = usize::BITS as usize;
    bitmap
        .split_whitespace()
        .rev()
        .nth(bit / word)
        .and_then(|hex| usize::from_str_radix(hex, 16).ok())
        .is_some_and(|value| value & (1 << (bit % word)) != 0)
}

fn is_press(event: &[u8]) -> bool {
    let field = |at: usize| u16::from_ne_bytes([event[at], event[at + 1]]);
    let value = i32::from_ne_bytes(event[TIME + 4..EVENT].try_into().expect("4 bytes"));
    // Repetição por tecla segurada tem valor 2 e é ignorada.
    field(TIME) == EV_KEY && field(TIME + 2) == NITRO_KEY && value == PRESSED
}

/// Chama `pressed` a cada toque. Só retorna se a leitura falhar.
pub fn listen(path: &PathBuf, mut pressed: impl FnMut()) -> io::Result<()> {
    let mut keyboard = File::open(path)?;
    let mut buffer = [0; EVENT * 64];
    loop {
        let read = keyboard.read(&mut buffer)?;
        if read == 0 {
            return Err(io::Error::other("o teclado foi desconectado"));
        }
        for event in buffer[..read].as_chunks::<EVENT>().0 {
            if is_press(event) {
                pressed();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: u16, code: u16, value: i32) -> Vec<u8> {
        let mut bytes = vec![0; TIME];
        bytes.extend(kind.to_ne_bytes());
        bytes.extend(code.to_ne_bytes());
        bytes.extend(value.to_ne_bytes());
        bytes
    }

    #[test]
    fn only_the_nitro_key_press_counts() {
        assert!(is_press(&event(1, 425, 1)));
        assert!(!is_press(&event(1, 425, 0)));
        assert!(!is_press(&event(1, 425, 2)));
        assert!(!is_press(&event(1, 30, 1)));
        assert!(!is_press(&event(4, 425, 1)));
    }

    #[test]
    fn reads_capability_bitmap() {
        let word = usize::BITS as usize;
        let mut words = vec!["0".to_string(); 425 / word + 1];
        words[0] = format!("{:x}", 1usize << (425 % word));
        assert!(has_bit(&words.join(" "), 425));
        assert!(!has_bit(&words.join(" "), 424));
        assert!(!has_bit("3", 425));
    }
}
