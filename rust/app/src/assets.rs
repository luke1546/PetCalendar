//! The pictures and fonts inside the exe, in the same zip files 4.x uses.
use miniz_oxide::inflate::decompress_to_vec_with_limit;
use std::sync::OnceLock;

pub struct Zip(&'static [u8]);

pub const FONTS: Zip = Zip(include_bytes!("../../../desktop/fonts.zip"));
pub const EMOJI: Zip = Zip(include_bytes!("../../../desktop/emoji.zip"));
pub const PETS: Zip = Zip(include_bytes!("../../../desktop/pets.zip"));

/// The sound of a reminder: a short bell, as a WAV file.
pub fn sound() -> &'static [u8] {
    static SOUND: OnceLock<Vec<u8>> = OnceLock::new();
    SOUND.get_or_init(|| {
        const RATE: u32 = 22_050;
        let samples = RATE * 28 / 100;
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + samples * 2).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        for n in [16, 1 | 1 << 16, RATE, RATE * 2, 2 | 16 << 16] {
            wav.extend(n.to_le_bytes());
        }
        wav.extend(b"data");
        wav.extend((samples * 2).to_le_bytes());
        for i in 0..samples {
            let t = f64::from(i) / f64::from(RATE);
            let tone = |hz: f64| (2.0 * std::f64::consts::PI * hz * t).sin();
            let value = 5500.0 * (t / 0.015).min(1.0) * (-12.0 * t).exp() * (tone(880.0) + 0.35 * tone(1320.0));
            wav.extend((value.round() as i16).to_le_bytes());
        }
        wav
    })
}

struct Entry {
    name: &'static str,
    method: u32,
    packed: usize,
    size: usize,
    at: usize,
}

impl Zip {
    fn number(&self, at: usize, bytes: usize) -> Option<usize> {
        let part = self.0.get(at..at + bytes)?;
        Some(part.iter().rev().fold(0, |n, b| n << 8 | usize::from(*b)))
    }

    /// The list at the end of the file.
    fn entries(&self) -> Option<Vec<Entry>> {
        let end = self.0.windows(4).rposition(|w| w == b"PK\x05\x06")?;
        let (count, mut at) = (self.number(end + 10, 2)?, self.number(end + 16, 4)?);
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let length = self.number(at + 28, 2)?;
            entries.push(Entry {
                name: std::str::from_utf8(self.0.get(at + 46..at + 46 + length)?).ok()?,
                method: self.number(at + 10, 2)? as u32,
                packed: self.number(at + 20, 4)?,
                size: self.number(at + 24, 4)?,
                at: self.number(at + 42, 4)?,
            });
            at += 46 + length + self.number(at + 30, 2)? + self.number(at + 32, 2)?;
        }
        Some(entries)
    }

    /// The first file that cannot be unpacked.
    pub fn broken(&self) -> Option<&'static str> {
        let Some(entries) = self.entries().filter(|e| !e.is_empty()) else { return Some("") };
        entries.iter().map(|e| e.name).find(|n| self.read(n).is_none_or(|d| d.is_empty()))
    }

    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.entries()?.into_iter().find(|e| e.name == name)?;
        let from = e.at + 30 + self.number(e.at + 26, 2)? + self.number(e.at + 28, 2)?;
        let data = self.0.get(from..from + e.packed)?;
        let data = if e.method == 0 { data.to_vec() } else { decompress_to_vec_with_limit(data, e.size).ok()? };
        (data.len() == e.size).then_some(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_inside_can_be_unpacked() {
        for zip in [FONTS, EMOJI, PETS] {
            assert_eq!(zip.broken(), None);
        }
        assert!(FONTS.read("nothing").is_none());
    }
}
