//! The pictures of the pets, in every color. A sheet is unpacked on a thread of its own, cut to the
//! size needed and let go again, so only the small pictures stay in memory.
use super::cat;
use super::motion::{find, Random, Species};
use crate::assets::{EMOJI, PETS};
use crate::canvas::{Canvas, Color, Rect};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use tiny_skia::Pixmap;

// ---- Colors ----
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub name: &'static str,
    /// None leaves the pictures as they are.
    pub fur: Option<Color>,
    /// More than one color, for cats and squirrels. `fur` is then the color of what they say.
    special: Option<&'static Special>,
}
/// A coat that goes from one color to the next, from the ears down to the paws.
#[derive(Debug, PartialEq)]
struct Special {
    name: &'static str,
    /// The color of the bubbles.
    fur: u32,
    coat: &'static [u32],
    /// Stripes of a color of their own.
    stripes: Option<u32>,
    /// Where the light falls.
    shine: Option<u32>,
}

const fn dyed(name: &'static str, fur: u32) -> Palette {
    Palette { name, fur: Some(Color(fur)), special: None }
}
const fn plain(name: &'static str) -> Palette {
    Palette { name, fur: None, special: None }
}

const COATS: [Palette; 9] = [
    dyed("회색", 0x949ba6),
    dyed("검정", 0x464c5b),
    dyed("하양", 0xefeadd),
    dyed("초코", 0x895b48),
    dyed("크림", 0xe9cb95),
    dyed("라벤더", 0xb599d7),
    dyed("하늘", 0x77b3de),
    dyed("민트", 0x7dc6ab),
    dyed("분홍", 0xe39cb7),
];

const fn special(name: &'static str, fur: u32, coat: &'static [u32], stripes: Option<u32>, shine: Option<u32>) -> Special {
    Special { name, fur, coat, stripes, shine }
}
static SPECIAL: [Special; 10] = [
    special("오로라", 0xa58bf0, &[0x6fe3c1, 0x67b7ee, 0xa58bf0, 0xf09ad0], None, None),
    special("노을", 0xff9468, &[0xffd071, 0xff9468, 0xe0688f, 0x8a64b8], None, None),
    special("바다", 0x4fb2e0, &[0x9be8ec, 0x4fb2e0, 0x3a72c4], None, None),
    special("무지개", 0x86dc97, &[0xff8f8f, 0xffc56e, 0xf3ea7a, 0x86dc97, 0x7fbcf5, 0xb794f0], None, None),
    special("벚꽃", 0xf79fbe, &[0xffe9ef, 0xffc4d6, 0xf79fbe], Some(0xf0789f), None),
    special("황금", 0xfad64a, &[0xfff06a, 0xfdd835, 0xf5b81c], Some(0xd98a12), Some(0xfffbd0)),
    special("달빛", 0xb9c6e8, &[0xdfe6f7, 0xb9c6e8], Some(0x7f92c9), Some(0xffffff)),
    special("은하수", 0x9fb8ff, &[0x35306f, 0x2b3f86, 0x5a3a90], Some(0x9fb8ff), None),
    special("용암", 0xff7a2a, &[0x4a3a40, 0x40303a], Some(0xff7a2a), None),
    special("네온", 0x3df0c8, &[0x2b3a48, 0x24303e], Some(0x3df0c8), None),
];
/// Those of the squirrel. Its cream parts stay as they are, so its colors are a little stronger.
static SQUIRREL: [Special; 12] = [
    special("오로라", 0xa58bf0, &[0x6fe3c1, 0x67b7ee, 0xa58bf0, 0xf09ad0], None, None),
    special("노을", 0xff9468, &[0xffd071, 0xff9468, 0xe0688f, 0x8a64b8], None, None),
    special("바다", 0x4fb2e0, &[0x9be8ec, 0x4fb2e0, 0x3a72c4], None, None),
    special("무지개", 0x86dc97, &[0xff8f8f, 0xffc56e, 0xf3ea7a, 0x86dc97, 0x7fbcf5, 0xb794f0], None, None),
    special("솜사탕", 0xd9b8ff, &[0xffb3d9, 0xd9b8ff, 0x9fdcff], None, None),
    special("딸기우유", 0xffa3c0, &[0xffd6e2, 0xffb5cb, 0xff9dbb], Some(0xe85a86), None),
    special("황금", 0xfad64a, &[0xfff06a, 0xfdd835, 0xf5b81c], Some(0xc9780a), Some(0xfffbd0)),
    special("단풍", 0xff7a32, &[0xffc23d, 0xff7a32, 0xd1362f], Some(0x8c1f2b), None),
    special("에메랄드", 0x2fc98a, &[0x8ff0b0, 0x2fc98a, 0x0f8f74], Some(0x0b5a50), Some(0xd8ffe6)),
    special("은하수", 0x9fb8ff, &[0x35306f, 0x2b3f86, 0x5a3a90], Some(0x9fb8ff), None),
    special("용암", 0xff7a2a, &[0x5a464c, 0x4a3842], Some(0xff7a2a), None),
    special("네온", 0x3df0c8, &[0x2f4150, 0x283644], Some(0x3df0c8), None),
];

pub fn palettes(species: &str) -> Vec<Palette> {
    let with = |first| -> Vec<Palette> { [plain(first)].into_iter().chain(COATS).collect() };
    let more = |all: &'static [Special]| all.iter().map(|s| Palette { name: s.name, fur: Some(Color(s.fur)), special: Some(s) });
    match species {
        "dog" => vec![plain("하양")],
        "alpaca" => vec![dyed("하양", 0xfafaf6)],
        "capybara" => vec![plain("갈색")],
        "elephant" => vec![plain("기본 회색"), dyed("밝은 회색", 0xb9b9b9)],
        "squirrel" => {
            let dreams = [
                plain("줄무늬"),
                dyed("오로라 민트", 0x77c1ac),
                dyed("벚꽃 로즈", 0xda90aa),
                dyed("달빛 오팔", 0xb1c0db),
                dyed("라벤더 드림", 0xb496da),
                dyed("복숭아 골드", 0xe8b07a),
                dyed("별빛 사파이어", 0x5580bf),
            ];
            dreams.into_iter().chain(COATS[..3].iter().copied()).chain(more(&SQUIRREL)).collect()
        }
        "redPanda" => vec![plain("적갈색")],
        "cat" => with("치즈").into_iter().chain(more(&SPECIAL)).collect(),
        _ => with("치즈"),
    }
}

/// Whether a backup may have a pet of that color. Red pandas had more colors up to 5.0.4; they come back in the one left.
pub fn known(species: &str, name: &str) -> bool {
    palettes(species).iter().any(|p| p.name == name) || species == "redPanda" && COATS.iter().any(|p| p.name == name)
}

/// Colors that no new cat has, because a special one is much like them. Those that have one keep it.
const RETIRED: [&str; 3] = ["분홍", "하늘", "크림"];

/// The colors a new pet can have.
pub fn new_palettes(species: &str) -> Vec<Palette> {
    let mut all = palettes(species);
    all.retain(|p| species != "cat" || !RETIRED.contains(&p.name));
    all
}

/// The color of the speech bubbles of a pet.
pub fn fur(species: &str, palette: &Palette) -> Color {
    palette.fur.unwrap_or(Color(match species {
        "cat" => 0xe29f5c,
        "dog" => 0xefeadd,
        "redPanda" => 0xb95b3e,
        "capybara" => 0x976e4e,
        "squirrel" => 0xac7e4e,
        "alpaca" => 0xfafaf6,
        _ => 0x91979c,
    }))
}

/// Gives every kind or color once before one comes again.
pub struct Bag<T> {
    all: Vec<T>,
    left: Vec<T>,
    last: Option<T>,
}

impl<T: Copy + PartialEq> Bag<T> {
    pub fn new(all: Vec<T>) -> Bag<T> {
        Bag { all, left: Vec::new(), last: None }
    }
    pub fn next(&mut self, random: &mut Random) -> T {
        if self.left.is_empty() {
            self.left = self.all.clone();
            random.shuffle(&mut self.left);
            let end = self.left.len() - 1;
            if end > 0 && self.last == Some(self.left[end]) {
                self.left.swap(0, end);
            }
        }
        let next = self.left.pop().expect("a bag holds something");
        self.last = Some(next);
        next
    }
}

/// Dyes a color of the coat; None for eyes, paws, outlines and the like.
fn dye(kind: &Species, fur: Color, [r, g, b]: [f64; 3]) -> Option<[f64; 3]> {
    let [fr, fg, fb] = [16, 8, 0].map(|s| f64::from(fur.0 >> s & 255));
    let light = r * 0.30 + g * 0.59 + b * 0.11;
    let coat = if kind.neutral {
        light >= 65.0 && !(r > g * 1.22 && r > b * 1.2)
    } else {
        r >= 90.0 && r >= g * 1.17 && g >= b * 1.2 && r - b >= 55.0
    };
    let reference = match (kind.neutral, kind.id) {
        (true, "elephant") => 155.0,
        (true, _) => 225.0,
        _ => 170.0,
    };
    coat.then(|| [fr, fg, fb].map(|f| f * light / reference))
}

fn channels(color: u32) -> [f64; 3] {
    [16, 8, 0].map(|s| f64::from(color >> s & 255))
}
fn blend(a: [f64; 3], b: [f64; 3], part: f64) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
}
impl Special {
    /// The color of the coat that far down, from 0 to 1, where the drawing is that light.
    /// `face` is 1 at the eyes and the mouth, whose lines are no stripes.
    fn color(&self, squirrel: bool, down: f64, light: f64, face: f64) -> [f64; 3] {
        let part = |from: f64, to: f64| {
            let v = ((light - from) / (to - from)).clamp(0.0, 1.0);
            v * v * (3.0 - 2.0 * v)
        };
        // The stripes of the squirrel are darker than those of the cat.
        let (bright, [a, b, c, d], full, glow) = if squirrel {
            (1.12, [48.0, 66.0, 90.0, 112.0], 78.0, (150.0, 185.0))
        } else {
            (1.0, [82.0, 112.0, 128.0, 154.0], 118.0, (165.0, 205.0))
        };
        let last = self.coat.len() - 1;
        let at = down.clamp(0.0, 1.0) * last as f64;
        let i = (at as usize).min(last - 1);
        let mut color = blend(channels(self.coat[i]), channels(self.coat[i + 1]), at - i as f64).map(|v| v * bright * light / 170.0);
        if let Some(stripes) = self.stripes {
            // Darker than the coat, but lighter than the way to an outline.
            let stripe = part(a, b) * (1.0 - part(c, d)) * (1.0 - face);
            color = blend(color, channels(stripes).map(|v| v * (light / full).min(1.15)), stripe);
        }
        if let Some(shine) = self.shine {
            color = blend(color, channels(shine), part(glow.0, glow.1) * 0.75);
        }
        color
    }
}

/// The outlines of the lively ones are soft: the brown between a line and the coat is dyed in part.
fn dye_softly(palette: &Palette, squirrel: bool, fur: Color, down: f64, face: f64, c: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = c;
    let part = |v: f64, from: f64, to: f64| ((v - from) / (to - from)).clamp(0.0, 1.0);
    // White paws and the pink of ears and nose are not that orange.
    let coat = part(r, 45.0, 90.0) * part(r - b, 25.0, 55.0) * part(g / b.max(1.0), 1.17, 1.27) * part(r / g.max(1.0), 1.10, 1.18);
    // Orange as the dye knows it, so that every shade of the coat counts.
    let light = r * 0.30 + g * 0.59 + b * 0.11;
    let coat = if squirrel {
        // The stripes on its back and its outlines belong to the coat, the blush on its cheeks does not.
        let dark = part(r, 45.0, 80.0) * part(r / g.max(1.0), 1.15, 1.3) * (1.0 - part(light, 120.0, 150.0));
        (coat * (1.0 - part(r, 228.0, 242.0))).max(dark)
    } else {
        coat
    };
    let to = palette.special.map_or_else(|| channels(fur.0).map(|f| f * (light / 170.0)), |s| s.color(squirrel, down, light, face));
    blend(c, to, coat)
}

// ---- Sheets ----
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    x: f64,
    top: f64,
    bottom: f64,
    clip_bottom: f64,
    clip_x: Option<f64>,
    clip_width: Option<f64>,
}
#[derive(Deserialize)]
struct Info {
    cell: f64,
    frames: Vec<Place>,
}
struct Sheet {
    atlas: Pixmap,
    info: Info,
    /// Large enough for all frames.
    cell: f64,
}

/// A picture without the empty room around it. Pixels are `0xaarrggbb`, premultiplied.
pub struct Frame {
    pub area: Rect,
    pub pixels: Vec<u32>,
}

/// A pet in one color and size. The cat comes as drawings, which fit every size.
pub struct Sprites {
    pub size: i32,
    pub frames: Vec<Frame>,
    /// Empty rows above the head while it stands.
    pub head: i32,
}

impl Sheet {
    fn open(asset: &str) -> Option<Sheet> {
        let atlas = Pixmap::decode_png(&PETS.read(&format!("{asset}-atlas.png"))?).ok()?;
        let info: Info = serde_json::from_slice(&PETS.read(&format!("{asset}-frames.json"))?).ok()?;
        if info.frames.len() != 64 || info.cell <= 0.0 {
            return None;
        }
        let mut cell = info.cell;
        for f in &info.frames {
            let (center, left) = (f.x + info.cell / 2.0, f.clip_x.unwrap_or(f.x));
            let right = left + f.clip_width.unwrap_or(info.cell);
            cell = cell.max(2.0 * (center - left).max(right - center)).max((f.bottom - f.top + 2.0) / 0.875);
            cell = cell.max((f.clip_bottom - f.bottom + 1.0) / 0.125);
        }
        Some(Sheet { atlas, info, cell })
    }

    fn frame(&self, index: usize, size: i32, kind: &Species, palette: &Palette) -> Frame {
        let f = &self.info.frames[index];
        let ratio = f64::from(size) / self.cell;
        let from_x = f.x - (self.cell - self.info.cell) / 2.0;
        let from_y = f.bottom - self.cell * 0.875;
        let clip_x = f.clip_x.unwrap_or(f.x);
        let clip_right = clip_x + f.clip_width.unwrap_or(self.info.cell);
        let (width, height) = (self.atlas.width() as i32, self.atlas.height() as i32);
        let source = self.atlas.pixels();
        let mut pixels = vec![0u32; (size * size) as usize];
        let mut used: Option<Rect> = None;
        for y in 0..size {
            let sy = (f64::from(y) + 0.5) / ratio + from_y;
            if sy < f.top || sy >= f.clip_bottom || sy < 0.0 || sy as i32 >= height {
                continue;
            }
            for x in 0..size {
                let sx = (f64::from(x) + 0.5) / ratio + from_x;
                if sx < clip_x || sx >= clip_right || sx < 0.0 || sx as i32 >= width {
                    continue;
                }
                let c = source[(sy as i32 * width + sx as i32) as usize];
                let alpha = u32::from(c.alpha());
                if alpha == 0 {
                    continue;
                }
                let mut color = [c.red(), c.green(), c.blue()].map(u32::from);
                if let Some(fur) = palette.fur {
                    let straight = color.map(|v| f64::from((v * 255 / alpha).min(255)));
                    if let Some(dyed) = dye(kind, fur, straight) {
                        color = dyed.map(|v| v.clamp(0.0, 255.0) as u32 * alpha / 255);
                    }
                }
                pixels[(y * size + x) as usize] = alpha << 24 | color[0] << 16 | color[1] << 8 | color[2];
                let dot = Rect::new(x, y, 1, 1);
                used = Some(used.map_or(dot, |u| u.union(dot)));
            }
        }
        let area = used.unwrap_or_default();
        let row = |y: i32| pixels[(y * size + area.x) as usize..][..area.w as usize].iter().copied();
        let pixels = (area.y..area.bottom()).flat_map(row).collect();
        Frame { area, pixels }
    }

    fn sprites(&self, size: i32, kind: &Species, palette: &Palette) -> Sprites {
        let frames: Vec<Frame> = (0..64).map(|i| self.frame(i, size, kind, palette)).collect();
        let first = &frames[0];
        let solid = |row: &[u32]| row.iter().any(|p| p >> 24 > 40);
        let empty = first.pixels.chunks(first.area.w.max(1) as usize).position(solid).unwrap_or(0);
        let head = first.area.y + empty as i32;
        Sprites { size, frames, head }
    }
}

/// Where the colors of a special coat begin and end in a drawing.
const CAT_COAT: (i32, i32) = (35, 132);
const SQUIRREL_COAT: (i32, i32) = (30, 160);

/// The drawings of a lively pet in one color.
pub fn drawings(species: &str, palette: &Palette) -> Option<Sprites> {
    let squirrel = species == "squirrel";
    let file: &[u8] = if squirrel { include_bytes!("squirrel.png") } else { include_bytes!("cat.png") };
    let sheet = Pixmap::decode_png(file).ok()?;
    let (cell_w, cell_h) = if squirrel { cat::squirrel::SHEET } else { (cat::CELL, cat::CELL) };
    let (ears, paws) = if squirrel { SQUIRREL_COAT } else { CAT_COAT };
    let (width, source) = (sheet.width() as i32, sheet.pixels());
    let one = |n: usize| {
        let (left, top) = (n as i32 % 8 * cell_w, n as i32 / 8 * cell_h);
        let at = |x: i32, y: i32| source[((top + y) * width + left + x) as usize];
        let mut area: Option<Rect> = None;
        for y in 0..cell_h {
            for x in (0..cell_w).filter(|x| at(*x, y).alpha() > 0) {
                let dot = Rect::new(x, y, 1, 1);
                area = Some(area.map_or(dot, |a| a.union(dot)));
            }
        }
        let area = area.unwrap_or_default();
        // Only the eyes and the nose of the squirrel are black.
        let mut face = vec![0.0f64; (cell_w * cell_h) as usize];
        if squirrel && palette.special.is_some_and(|s| s.stripes.is_some()) {
            for (x, y) in (0..cell_h).flat_map(|y| (0..cell_w).map(move |x| (x, y))) {
                let c = at(x, y);
                let light = f64::from(c.red()) * 0.30 + f64::from(c.green()) * 0.59 + f64::from(c.blue()) * 0.11;
                if c.alpha() < 200 || light > 36.0 {
                    continue;
                }
                for (i, j) in ((y - 8).max(0)..(y + 9).min(cell_h)).flat_map(|j| ((x - 8).max(0)..(x + 9).min(cell_w)).map(move |i| (i, j)))
                {
                    let near = (3.0 - f64::from(i - x).hypot(f64::from(j - y)) / 3.0).clamp(0.0, 1.0);
                    let spot = &mut face[(j * cell_w + i) as usize];
                    *spot = spot.max(near);
                }
            }
        }
        let color = |x, y| {
            let c = at(x, y);
            let alpha = u32::from(c.alpha());
            let mut color = [c.red(), c.green(), c.blue()].map(u32::from);
            if let Some(fur) = palette.fur.filter(|_| alpha > 0) {
                let straight = color.map(|v| f64::from((v * 255 / alpha).min(255)));
                color = dye_softly(
                    palette,
                    squirrel,
                    fur,
                    f64::from(y - ears) / f64::from(paws - ears),
                    face[(y * cell_w + x) as usize],
                    straight,
                )
                .map(|v| v.clamp(0.0, 255.0) as u32 * alpha / 255);
            }
            alpha << 24 | color[0] << 16 | color[1] << 8 | color[2]
        };
        let pixels = (area.y..area.bottom()).flat_map(|y| (area.x..area.right()).map(move |x| (x, y))).map(|(x, y)| color(x, y)).collect();
        Frame { area, pixels }
    };
    let count = if squirrel { cat::squirrel::DRAWINGS } else { cat::DRAWINGS };
    let mut frames: Vec<Frame> = (0..count).map(one).collect();
    if squirrel {
        let (dx, dy) = cat::squirrel::SHIFT;
        frames.iter_mut().for_each(|f| (f.area.x, f.area.y) = (f.area.x - dx as i32, f.area.y - dy as i32));
    } else {
        cat::parts(&mut frames);
    }
    Some(Sprites { size: cat::CELL, frames, head: 0 })
}

type Key = (&'static str, &'static str, i32);

/// The pictures in use. Those still being made come later through `arrived`.
#[derive(Default)]
pub struct Art {
    ready: HashMap<Key, Arc<Sprites>>,
    asked: Vec<Key>,
}

impl Art {
    /// The pictures of a pet, which are made when they are not there yet.
    pub fn get(&mut self, kind: &'static Species, palette: &Palette, size: i32) -> Option<Arc<Sprites>> {
        let key = (kind.id, palette.name, size);
        let found = self.ready.get(&key).cloned();
        if found.is_none() && !self.asked.contains(&key) {
            self.asked.push(key);
        }
        found
    }

    /// Starts making what was asked for since the last time.
    pub fn make(&mut self, arrived: impl Fn(Key, Sprites) + Send + Clone + 'static) {
        let mut jobs: HashMap<&'static str, Vec<Key>> = HashMap::new();
        for key in &mut self.asked {
            if key.2 > 0 {
                jobs.entry(key.0).or_default().push(*key);
                // Marked as started.
                key.2 = -key.2;
            }
        }
        if jobs.is_empty() {
            return;
        }
        std::thread::spawn(move || {
            for (id, keys) in jobs {
                let Some(kind) = find(id) else { continue };
                if kind.lively() {
                    for key in keys {
                        if let Some(sprites) = palettes(id).iter().find(|p| p.name == key.1).and_then(|p| drawings(id, p)) {
                            arrived(key, sprites);
                        }
                    }
                    continue;
                }
                let Some(sheet) = Sheet::open(kind.asset) else { continue };
                for key in keys {
                    if let Some(palette) = palettes(id).iter().find(|p| p.name == key.1) {
                        arrived(key, sheet.sprites(key.2, kind, palette));
                    }
                }
            }
        });
    }
    pub fn arrived(&mut self, key: Key, sprites: Sprites) {
        self.asked.retain(|k| *k != (key.0, key.1, -key.2));
        self.ready.insert(key, Arc::new(sprites));
    }

    /// Lets go of what no pet uses.
    pub fn tidy(&mut self) {
        self.ready.retain(|_, s| Arc::strong_count(s) > 1);
    }
    pub fn count(&self) -> usize {
        self.ready.len()
    }
    pub fn bytes(&self) -> usize {
        self.ready.values().flat_map(|s| &s.frames).map(|f| f.pixels.len() * 4).sum()
    }
}

fn pixmap(frame: &Frame, size: i32) -> Option<Pixmap> {
    let mut image = Pixmap::new(size as u32, size as u32)?;
    let pixels = image.pixels_mut();
    for (i, p) in frame.pixels.iter().enumerate() {
        let (x, y) = (frame.area.x + i as i32 % frame.area.w, frame.area.y + i as i32 / frame.area.w);
        let [a, r, g, b] = p.to_be_bytes();
        pixels[(y * size + x) as usize] = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, a)?;
    }
    Some(image)
}

/// A standing pet in a window.
pub fn portrait(g: &Canvas, species: &str, r: Rect) {
    type Known = Option<(String, i32, Rc<Pixmap>)>;
    thread_local! {
        static LAST: RefCell<Known> = const { RefCell::new(None) };
    }
    let known = LAST.with_borrow(|l| l.as_ref().filter(|l| l.0 == species && l.1 == r.w).map(|l| l.2.clone()));
    let image = known.or_else(|| {
        let kind = find(species)?;
        let palette = &palettes(species)[0];
        let frame = if kind.lively() {
            cat::portrait(species, &drawings(species, palette)?.frames, r.w)
        } else {
            Sheet::open(kind.asset)?.frame(0, r.w, kind, palette)
        };
        let image = Rc::new(pixmap(&frame, r.w)?);
        LAST.set(Some((species.into(), r.w, image.clone())));
        Some(image)
    });
    if let Some(image) = image {
        g.picture((r.x, r.y), &image);
    }
}

// ---- Emoji ----
/// Makes a picture smaller by averaging, so thin lines stay.
fn shrink(from: &Pixmap, size: i32) -> Option<Pixmap> {
    let (w, h, source) = (from.width() as f64, from.height() as f64, from.pixels());
    let mut to = Pixmap::new(size as u32, size as u32)?;
    let (kx, ky) = (w / f64::from(size), h / f64::from(size));
    for (i, out) in to.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i as i32 % size) as f64 * kx, (i as i32 / size) as f64 * ky);
        let (mut sum, mut total) = ([0.0; 4], 0.0);
        for sy in y as usize..((y + ky).ceil() as usize).min(h as usize) {
            let part_y = (y + ky).min(sy as f64 + 1.0) - y.max(sy as f64);
            for sx in x as usize..((x + kx).ceil() as usize).min(w as usize) {
                let part = part_y * ((x + kx).min(sx as f64 + 1.0) - x.max(sx as f64));
                let c = source[sy * w as usize + sx];
                for (sum, v) in sum.iter_mut().zip([c.red(), c.green(), c.blue(), c.alpha()]) {
                    *sum += f64::from(v) * part;
                }
                total += part;
            }
        }
        let [r, g, b, a] = sum.map(|v| (v / total).round() as u8);
        *out = tiny_skia::PremultipliedColorU8::from_rgba(r.min(a), g.min(a), b.min(a), a)?;
    }
    Some(to)
}

/// The color picture of an emoji; None for ordinary letters and unknown ones.
pub fn emoji(element: &str, size: i32) -> Option<Rc<Pixmap>> {
    type Known = HashMap<(char, i32), Option<Rc<Pixmap>>>;
    thread_local! {
        static KNOWN: RefCell<Known> = RefCell::default();
    }
    let first = element.chars().next().filter(|c| *c as u32 >= 0x203c)?;
    if ('가'..='힣').contains(&first) || size < 1 {
        return None;
    }
    KNOWN.with_borrow_mut(|known| {
        let load = || {
            let image = Pixmap::decode_png(&EMOJI.read(&format!("{:x}.png", first as u32))?).ok()?;
            shrink(&image, size).map(Rc::new)
        };
        known.entry((first, size)).or_insert_with(load).clone()
    })
}

/// Text as the letters people see: an emoji of several signs is one of them.
pub fn elements(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut from, mut joined) = (0, false);
    for (at, c) in text.char_indices() {
        let extends = matches!(c, '\u{fe0f}' | '\u{200d}' | '\u{20e3}' | '\u{300}'..='\u{36f}' | '\u{1f3fb}'..='\u{1f3ff}');
        if at > from && !extends && !joined {
            found.push(&text[from..at]);
            from = at;
        }
        joined = c == '\u{200d}';
    }
    if from < text.len() {
        found.push(&text[from..]);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pets::motion::ALL;

    #[test]
    fn every_pet_can_be_drawn_in_every_color() {
        // One thread for each kind: unpacking is slow in a test build.
        std::thread::scope(|scope| {
            for kind in ALL.iter().filter(|k| !k.lively()) {
                scope.spawn(move || {
                    let sheet = Sheet::open(kind.asset).unwrap();
                    let mut seen: Vec<Vec<u32>> = Vec::new();
                    for palette in palettes(kind.id) {
                        let s = sheet.sprites(64, kind, &palette);
                        assert_eq!(s.frames.len(), 64);
                        assert!(s.frames.iter().all(|f| f.area.w > 15 && f.area.h > 15), "{}", kind.id);
                        let feet = s.frames[0].area.bottom();
                        assert!((54..=58).contains(&feet), "{} stands at {feet}", kind.id);
                        assert!(s.head > 0 && s.head < 40);
                        assert!(!seen.contains(&s.frames[0].pixels), "{} {}", kind.id, palette.name);
                        seen.push(s.frames[0].pixels.clone());
                    }
                });
            }
        });
    }

    #[test]
    fn retired_colors_are_only_for_cats_that_have_one() {
        for name in RETIRED {
            let has = |all: Vec<Palette>| all.iter().any(|p| p.name == name);
            assert!(has(palettes("cat")) && !has(new_palettes("cat")), "{name}");
        }
        assert_eq!((new_palettes("cat").len(), palettes("redPanda").len()), (17, 1));
        assert_eq!(new_palettes("squirrel").len(), 22);
    }

    #[test]
    fn backups_with_removed_colors_are_still_read() {
        let backup = |species: &str, palette: &str| {
            let value =
                serde_json::json!({"enabled": true, "pets": [{"species": species, "palette": palette, "name": "보리", "affinity": 7}]});
            crate::pets::check_backup(&value).map(|p| (p.pets[0].name.clone(), p.pets[0].affinity))
        };
        for p in COATS {
            assert_eq!(backup("redPanda", p.name).unwrap(), ("보리".into(), 7), "{}", p.name);
        }
        assert!(backup("redPanda", "적갈색").is_ok() && backup("cat", "분홍").is_ok() && backup("squirrel", "네온").is_ok());
        assert!(backup("redPanda", "없는 색").is_err() && backup("dog", "크림").is_err());
    }

    #[test]
    fn bags_empty_before_anything_repeats() {
        let mut bag = Bag::new(vec![1, 2, 3, 4]);
        let mut random = Random::new(5);
        let mut last = 0;
        for _ in 0..50 {
            let mut round: Vec<i32> = (0..4).map(|_| bag.next(&mut random)).collect();
            assert_ne!(round[0], last);
            last = round[3];
            round.sort();
            assert_eq!(round, [1, 2, 3, 4]);
        }
    }

    #[test]
    fn emoji_are_single_pictures() {
        assert_eq!(elements("가☀️b👨‍👩‍👧!"), ["가", "☀️", "b", "👨‍👩‍👧", "!"]);
        assert!(emoji("☀️", 18).is_some_and(|e| e.width() == 18));
        assert!(emoji("가", 18).is_none() && emoji("a", 18).is_none());
        // 4.x has no picture for 20 of the emoji the pets use; those are drawn in one color.
        let said = include_str!("../../../core/src/pet-lines.json");
        let source = include_str!("../../../core/src/pets.rs");
        let mut missing = Vec::new();
        for e in elements(said).into_iter().chain(elements(source)) {
            let c = e.chars().next().unwrap() as u32;
            if (0x1f300..0x1fb00).contains(&c) || (0x2600..0x27c0).contains(&c) {
                if emoji(e, 16).is_none() && !missing.contains(&e) {
                    missing.push(e);
                }
            }
        }
        assert!(missing.len() <= 20, "{missing:?}");
    }
}
