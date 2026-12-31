//! Fonts, text measuring and line breaking. GDI draws the text, so it looks as it did in 4.x and
//! exactly like the text inside the native input boxes.
use petcalendar_core::model::Settings;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Ui,
    Mono,
    Consolas,
}

/// A font ready to draw with. The handle lives as long as the app.
#[derive(Clone, Copy)]
pub struct Font {
    pub handle: HFONT,
    pub id: u32,
    /// Height of the character cell.
    pub height: i32,
    /// Line height as the layout counts it (not rounded).
    pub line: f32,
    pub ascent: f32,
}

/// The fonts the user can choose: key, name, family and how much larger than its size it is drawn.
pub const FONTS: [(&str, &str, &str, f32); 3] = [
    ("default", "기본 (맑은 고딕)", "", 1.0),
    ("jua", "주아 · 동글동글", "Jua", 1.0),
    ("childfund", "초록우산어린이 · 아이 손글씨", "Childfund Hangul Compact Test", 1.12),
];
const FILES: [&str; 3] = ["", "Jua-Regular.ttf", "SDChildfundkorea-Compact.ttf"];

type FontKey = (&'static str, bool, bool, i32);

/// A small, fast hash for looking up short texts many times in each paint. All keys are our own.
#[derive(Default, Clone, Copy)]
pub struct Hash(u64);
pub type Quick = std::hash::BuildHasherDefault<Hash>;

impl std::hash::Hasher for Hash {
    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            self.write_u64(u64::from_le_bytes(word));
        }
    }
    fn write_u64(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_u32(&mut self, word: u32) {
        self.write_u64(u64::from(word));
    }
    fn write_u8(&mut self, byte: u8) {
        self.write_u64(u64::from(byte));
    }
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
}

struct Engine {
    dc: HDC,
    fonts: HashMap<FontKey, Font, Quick>,
    /// Line height and ascent of a face, as parts of its size.
    faces: HashMap<(&'static str, bool), (f32, f32)>,
    widths: HashMap<u32, HashMap<Box<str>, i32, Quick>, Quick>,
    wraps: HashMap<(u32, i32, Box<str>), Rc<[String]>, Quick>,
    selected: u32,
    text_scale: i32,
    bold: bool,
    mono: &'static str,
    /// Which of `FONTS` is used, and which could be loaded.
    chosen: usize,
    loaded: [Option<bool>; 3],
}

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine::new());
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn hangul(c: char) -> bool {
    matches!(c, '\u{ac00}'..='\u{d7af}' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}')
}

impl Engine {
    fn new() -> Engine {
        let dc = unsafe { CreateCompatibleDC(None) };
        let mut engine = Engine {
            dc,
            fonts: HashMap::default(),
            faces: HashMap::new(),
            widths: HashMap::default(),
            wraps: HashMap::default(),
            selected: 0,
            text_scale: 0,
            bold: false,
            mono: "Consolas",
            chosen: 0,
            loaded: [Some(true), None, None],
        };
        if engine.installed("Cascadia Code") {
            engine.mono = "Cascadia Code";
        }
        engine
    }

    fn installed(&self, name: &str) -> bool {
        let handle = create(name, false, false, 12);
        let mut found = [0u16; 32];
        unsafe {
            let old = SelectObject(self.dc, handle.into());
            GetTextFaceW(self.dc, Some(&mut found));
            SelectObject(self.dc, old);
            let _ = DeleteObject(handle.into());
        }
        let end = found.iter().position(|c| *c == 0).unwrap_or(found.len());
        String::from_utf16_lossy(&found[..end]).eq_ignore_ascii_case(name)
    }

    /// Read from a very large font, where rounding to pixels does not matter.
    fn proportions(&mut self, face: &'static str, bold: bool) -> (f32, f32) {
        if let Some(known) = self.faces.get(&(face, bold)) {
            return *known;
        }
        // GDI reports this font's taller Windows box instead of the line height it is designed for.
        if face == "Cascadia Code" {
            return (1.1621, 0.9277);
        }
        const SIZE: i32 = 2000;
        let handle = create(face, bold, false, SIZE);
        let mut m = TEXTMETRICW::default();
        unsafe {
            let old = SelectObject(self.dc, handle.into());
            let _ = GetTextMetricsW(self.dc, &mut m);
            SelectObject(self.dc, old);
            let _ = DeleteObject(handle.into());
        }
        let found = (m.tmHeight as f32 / SIZE as f32, m.tmAscent as f32 / SIZE as f32);
        self.faces.insert((face, bold), found);
        found
    }

    fn font(&mut self, key: FontKey, px: f32) -> Font {
        if let Some(font) = self.fonts.get(&key) {
            return *font;
        }
        let (line, ascent) = self.proportions(key.0, key.1);
        let handle = create(key.0, key.1, key.2, key.3);
        let mut m = TEXTMETRICW::default();
        unsafe {
            SelectObject(self.dc, handle.into());
            let _ = GetTextMetricsW(self.dc, &mut m);
        }
        let id = self.fonts.len() as u32 + 1;
        self.selected = id;
        let font = Font { handle, id, height: m.tmHeight, line: px * line, ascent: px * ascent };
        self.fonts.insert(key, font);
        font
    }

    fn select(&mut self, font: Font) {
        if self.selected != font.id {
            unsafe { SelectObject(self.dc, font.handle.into()) };
            self.selected = font.id;
        }
    }

    fn width(&mut self, text: &str, font: Font) -> i32 {
        if text.is_empty() {
            return 0;
        }
        if let Some(w) = self.widths.get(&font.id).and_then(|m| m.get(text)) {
            return *w;
        }
        self.select(font);
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        let _ = unsafe { GetTextExtentPoint32W(self.dc, &units, &mut size) };
        let cache = self.widths.entry(font.id).or_default();
        if cache.len() > 4000 {
            cache.clear();
        }
        cache.insert(text.into(), size.cx);
        size.cx
    }

    /// Breaks lines the way Korean text does in 4.x: at spaces and between Hangul syllables; long
    /// Latin words break anywhere.
    fn wrap(&mut self, text: &str, font: Font, width: i32) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.replace('\r', "").split('\n') {
            if self.width(paragraph.trim_end(), font) <= width {
                lines.push(paragraph.trim_end().to_owned());
                continue;
            }
            let mut line = String::new();
            for unit in units(paragraph) {
                let mut candidate = line.clone();
                candidate.push_str(&unit);
                if line.is_empty() && self.width(&unit, font) <= width || self.width(candidate.trim_end(), font) <= width {
                    line = candidate;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(line.trim_end().to_owned());
                    line.clear();
                }
                if unit == " " {
                    continue;
                }
                for c in unit.chars() {
                    line.push(c);
                    if line.chars().count() > 1 && self.width(&line, font) > width {
                        line.pop();
                        lines.push(std::mem::take(&mut line));
                        line.push(c);
                    }
                }
            }
            lines.push(line.trim_end().to_owned());
        }
        lines
    }
}

/// Pieces a line may be broken between.
fn units(paragraph: &str) -> Vec<String> {
    let mut units: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in paragraph.chars() {
        if c == ' ' {
            if !word.is_empty() {
                units.push(std::mem::take(&mut word));
            }
            units.push(" ".into());
        } else if hangul(c) {
            if word.chars().last().is_some_and(|l| !"([{‘“".contains(l)) {
                units.push(std::mem::take(&mut word));
            }
            word.push(c);
            units.push(std::mem::take(&mut word));
        } else if word.is_empty() && ".,!?)]}:;·’”。、".contains(c) && units.last().is_some_and(|u| u != " ") {
            units.last_mut().unwrap().push(c);
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        units.push(word);
    }
    units
}

fn create(face: &str, bold: bool, strike: bool, px: i32) -> HFONT {
    let face = wide(face);
    unsafe {
        CreateFontW(
            -px,
            0,
            0,
            0,
            if bold { 700 } else { 400 },
            0,
            0,
            u32::from(strike),
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            PCWSTR(face.as_ptr()),
        )
    }
}

/// Unpacks one of our fonts once and makes it known to this process. Windows then maps the file instead
/// of holding a copy of it in memory.
fn load(at: usize) -> bool {
    let Some(data) = crate::assets::FONTS.read(FILES[at]) else { return false };
    let file = crate::identity::home().join("fonts").join(FILES[at]);
    if std::fs::metadata(&file).is_ok_and(|m| m.len() != data.len() as u64) || !file.exists() {
        let _ = file.parent().map(std::fs::create_dir_all);
        if petcalendar_core::store::write_bytes(&file, &data).is_err() && !file.exists() {
            return false;
        }
    }
    let path = wide(&file.to_string_lossy());
    unsafe { AddFontResourceExW(PCWSTR(path.as_ptr()), FR_PRIVATE, None) > 0 }
}

/// Takes the font, text size and weight from the settings.
pub fn configure(settings: &Settings) {
    let at = FONTS.iter().position(|f| f.0 == settings.font_family).unwrap_or(0);
    let known = ENGINE.with_borrow(|e| e.loaded[at]);
    let loaded = known.unwrap_or_else(|| load(at));
    ENGINE.with_borrow_mut(|e| {
        e.text_scale = settings.text_scale;
        e.bold = settings.bold_text;
        e.loaded[at] = Some(loaded);
        e.chosen = if loaded { at } else { 0 };
    });
}

/// A layout size in logical pixels with the text size setting added.
pub fn css(size: f32) -> f32 {
    ENGINE.with_borrow(|e| size + (1 + e.text_scale) as f32 * 4.0 / 3.0)
}

pub fn font(scale: f32, size: f32, weight: i32, face: Face, strike: bool, sample: &str) -> Font {
    let px = css(size) * scale;
    ENGINE.with_borrow_mut(|e| {
        if face == Face::Ui && e.chosen > 0 {
            // These have one weight; they are thickened only when asked for.
            let (family, px) = (FONTS[e.chosen].2, px * FONTS[e.chosen].3);
            return e.font((family, e.bold, strike, (px - 0.01).ceil() as i32), px);
        }
        let weight = if e.bold && face == Face::Ui { weight.max(700) } else { weight };
        let latin = !sample.is_empty() && !sample.chars().any(hangul);
        let (name, bold) = match face {
            Face::Mono => (e.mono, weight >= 600),
            Face::Consolas => ("Consolas", weight >= 600),
            Face::Ui if weight >= 800 && latin => ("Segoe UI Black", false),
            Face::Ui if weight == 600 && latin => ("Segoe UI Semibold", false),
            Face::Ui => ("Segoe UI", weight >= 600),
        };
        // Rounded up, as .NET did when it drew the text of 4.x.
        e.font((name, bold, strike, (px - 0.01).ceil() as i32), px)
    })
}

pub fn width(text: &str, font: Font) -> i32 {
    ENGINE.with_borrow_mut(|e| e.width(text, font))
}

pub fn spaced_width(text: &str, font: Font, spacing: f32) -> f32 {
    width(text, font) as f32 + spacing * (text.chars().count().max(1) - 1) as f32
}

pub fn wrap(text: &str, font: Font, max: i32) -> Rc<[String]> {
    let max = max.max(1);
    ENGINE.with_borrow_mut(|e| {
        let key = (font.id, max, text.into());
        if let Some(lines) = e.wraps.get(&key) {
            return lines.clone();
        }
        if e.wraps.len() > 3000 {
            e.wraps.clear();
        }
        let lines: Rc<[String]> = e.wrap(text, font, max).into();
        e.wraps.insert(key, lines.clone());
        lines
    })
}

/// The start of `text` that fits in `max`, with `...` when it was cut.
pub fn fit(text: &str, font: Font, max: i32) -> String {
    if width(text, font) <= max {
        return text.to_owned();
    }
    let room = max - width("...", font);
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut count = 0;
    ENGINE.with_borrow_mut(|e| {
        e.select(font);
        let mut size = SIZE::default();
        let at = PCWSTR(units.as_ptr());
        let _ = unsafe { GetTextExtentExPointW(e.dc, at, units.len() as i32, room.max(0), Some(&mut count), None, &mut size) };
    });
    if (0xd800..0xdc00).contains(units[..count as usize].last().unwrap_or(&0)) {
        count -= 1;
    }
    let mut cut = String::from_utf16_lossy(&units[..count as usize]);
    cut.push_str("...");
    cut
}

pub const EDIT_CLASS: PCWSTR = w!("EDIT");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_fit_and_lose_nothing() {
        let f = font(1.0, 11.0, 400, Face::Ui, false, "");
        let text = "분기 보고서(3분기) 수치를 다시 확인하고, supercalifragilisticexpialidocious 같은 긴 단어도 넣기";
        for max in [40, 90, 200] {
            let lines = wrap(text, f, max);
            assert!(lines.iter().all(|l| width(l, f) <= max), "{max}: {lines:?}");
            let squash = |s: &str| s.replace(' ', "");
            assert_eq!(squash(&lines.concat()), squash(text));
        }
        assert_eq!(wrap("가\n\n나", f, 100).len(), 3);
    }

    #[test]
    fn cut_text_fits() {
        let f = font(1.0, 11.0, 700, Face::Ui, false, "");
        let cut = fit("아주 긴 일정 제목입니다 🐶🐶🐶", f, 80);
        assert!(cut.ends_with("...") && width(&cut, f) <= 80);
        assert_eq!(fit("짧음", f, 80), "짧음");
    }
}
