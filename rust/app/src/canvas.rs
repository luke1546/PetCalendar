//! The picture of a window: a bitmap both GDI (text) and our own code (shapes) draw into.
use crate::svg;
use crate::text::{self, Font};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn ltrb(l: i32, t: i32, r: i32, b: i32) -> Rect {
        Rect { x: l, y: t, w: r - l, h: b - t }
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn center_y(self) -> i32 {
        self.y + self.h / 2
    }
    pub fn empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn has(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    pub fn moved(self, dx: i32, dy: i32) -> Rect {
        Rect { x: self.x + dx, y: self.y + dy, ..self }
    }
    pub fn grown(self, by: i32) -> Rect {
        Rect { x: self.x - by, y: self.y - by, w: self.w + 2 * by, h: self.h + 2 * by }
    }
    pub fn cut(self, o: Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Rect::new(x, y, (self.right().min(o.right()) - x).max(0), (self.bottom().min(o.bottom()) - y).max(0))
    }
    pub fn meets(self, o: Rect) -> bool {
        !self.cut(o).empty()
    }
    pub fn union(self, o: Rect) -> Rect {
        if self.empty() {
            return o;
        }
        if o.empty() {
            return self;
        }
        Rect::ltrb(self.x.min(o.x), self.y.min(o.y), self.right().max(o.right()), self.bottom().max(o.bottom()))
    }
    pub fn win(self) -> RECT {
        RECT { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
    pub fn f(self) -> Area {
        Area { x: self.x as f32, y: self.y as f32, w: self.w as f32, h: self.h as f32 }
    }
}

/// A rectangle that need not lie on whole pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Area {
        Area { x, y, w, h }
    }
    pub fn grown(self, by: f32) -> Area {
        Area::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
    pub fn moved(self, dx: f32, dy: f32) -> Area {
        Area { x: self.x + dx, y: self.y + dy, ..self }
    }
}

/// `0xrrggbb`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u32);

impl Color {
    pub fn parse(hex: &str) -> Color {
        Color(u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0))
    }
    fn channel(self, shift: u32) -> u32 {
        self.0 >> shift & 255
    }
    /// `amount` of the way to `other`.
    pub fn mix(self, other: Color, amount: f32) -> Color {
        let part = |shift| {
            let (a, b) = (self.channel(shift) as f32, other.channel(shift) as f32);
            ((a + (b - a) * amount) as u32) << shift
        };
        Color(part(16) | part(8) | part(0))
    }
    /// This color at `opacity` over a background.
    pub fn over(self, back: Color, opacity: f32) -> Color {
        back.mix(self, opacity)
    }
    pub fn gdi(self) -> COLORREF {
        COLORREF(self.channel(0) << 16 | self.channel(8) << 8 | self.channel(16))
    }
}

pub const WHITE: Color = Color(0xffffff);
pub const BLACK: Color = Color(0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// How much of each pixel a shape covers.
pub struct Mask {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u8>,
}

struct Bitmap {
    dc: HDC,
    handle: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Bitmap {
    fn new(w: i32, h: i32) -> Bitmap {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let handle = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).expect("a window bitmap");
            let old = SelectObject(dc, handle.into());
            SetBkMode(dc, TRANSPARENT);
            Bitmap { dc, handle, old, bits: bits.cast(), w, h }
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.handle.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

type MaskKey = (Box<str>, [i32; 6]);
type Map<K, V> = HashMap<K, V, text::Quick>;

/// Font, color and background.
type Look = (u32, u32, u32);

/// Text as GDI drew it on one background color.
struct Piece {
    w: i32,
    pixels: Vec<u32>,
}

/// Finished pieces by look, then by text. GDI needs about 0.1 ms for each piece
/// of text, and a calendar shows hundreds that rarely change.
#[derive(Default)]
struct Pieces {
    known: Map<Look, Map<Box<str>, Rc<Piece>>>,
    /// Pixels held in total.
    size: usize,
    scratch: Option<Bitmap>,
}

/// Room around a piece for letters that reach outside their cell.
const OVERHANG: i32 = 4;
const PIECES_LIMIT: usize = 1 << 20;

pub struct Canvas {
    bitmap: Bitmap,
    clip: Cell<Rect>,
    shift: Cell<i32>,
    stack: RefCell<Vec<(Rect, i32)>>,
    /// GDI may still hold text back; it must be written before our code touches the pixels.
    pending: Cell<bool>,
    masks: RefCell<Map<MaskKey, Rc<Mask>>>,
    pieces: RefCell<Pieces>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        let (w, h) = (w.max(1), h.max(1));
        Canvas {
            bitmap: Bitmap::new(w, h),
            clip: Cell::new(Rect::new(0, 0, w, h)),
            shift: Cell::new(0),
            stack: RefCell::default(),
            pending: Cell::new(false),
            masks: RefCell::default(),
            pieces: RefCell::default(),
        }
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) != (self.bitmap.w, self.bitmap.h) {
            self.bitmap = Bitmap::new(w, h);
        }
    }

    pub fn size(&self) -> (i32, i32) {
        (self.bitmap.w, self.bitmap.h)
    }

    /// Starts a paint limited to `dirty`.
    pub fn begin(&self, dirty: Rect) {
        self.stack.borrow_mut().clear();
        self.shift.set(0);
        self.clip.set(dirty.cut(Rect::new(0, 0, self.bitmap.w, self.bitmap.h)));
    }

    pub fn copy_to(&self, dc: HDC, r: Rect) {
        self.flush();
        let _ = unsafe { BitBlt(dc, r.x, r.y, r.w, r.h, Some(self.bitmap.dc), r.x, r.y, SRCCOPY) };
    }

    /// The pixels as `0x??rrggbb`, row by row.
    pub fn pixels(&self) -> &[u32] {
        self.flush();
        unsafe { std::slice::from_raw_parts(self.bitmap.bits, (self.bitmap.w * self.bitmap.h) as usize) }
    }

    fn flush(&self) {
        if self.pending.replace(false) {
            let _ = unsafe { GdiFlush() };
        }
    }

    #[allow(clippy::mut_from_ref)]
    fn row(&self, y: i32, from: i32, to: i32) -> &mut [u32] {
        debug_assert!(y >= 0 && y < self.bitmap.h && from >= 0 && from <= to && to <= self.bitmap.w);
        unsafe {
            let start = self.bitmap.bits.add((y * self.bitmap.w + from) as usize);
            std::slice::from_raw_parts_mut(start, (to - from) as usize)
        }
    }

    // ---- Clipping and scrolling ----
    /// Limits drawing to `area` and moves what is drawn in it by `dy`, until `pop`.
    pub fn push(&self, area: Rect, dy: i32) {
        self.stack.borrow_mut().push((self.clip.get(), self.shift.get()));
        self.clip.set(area.moved(0, self.shift.get()).cut(self.clip.get()));
        self.shift.set(self.shift.get() + dy);
    }
    pub fn pop(&self) {
        let (clip, shift) = self.stack.borrow_mut().pop().expect("push before pop");
        self.clip.set(clip);
        self.shift.set(shift);
    }
    /// Whether anything drawn in `r` could show.
    pub fn shows(&self, r: Rect) -> bool {
        r.moved(0, self.shift.get()).meets(self.clip.get())
    }

    // ---- Shapes ----
    pub fn rect(&self, r: Rect, color: Color) {
        let r = r.moved(0, self.shift.get()).cut(self.clip.get());
        if r.empty() {
            return;
        }
        self.flush();
        for y in r.y..r.bottom() {
            self.row(y, r.x, r.right()).fill(color.0);
        }
    }

    /// Darkens (or tints) everything in `r`.
    pub fn tint(&self, r: Rect, color: Color, opacity: f32) {
        let r = r.moved(0, self.shift.get()).cut(self.clip.get());
        self.flush();
        let cover = (opacity * 255.0) as u32;
        for y in r.y..r.bottom() {
            for pixel in self.row(y, r.x, r.right()) {
                *pixel = blend(*pixel, color.0, cover);
            }
        }
    }

    pub fn fill(&self, a: Area, radius: f32, color: Color) {
        self.corners(a, [radius; 4], color);
    }

    pub fn ellipse(&self, a: Area, color: Color) {
        self.fill(a, a.w.min(a.h) / 2.0, color);
    }

    /// A rectangle with its own radius for each corner: top left, top right, bottom right, bottom left.
    pub fn corners(&self, a: Area, radii: [f32; 4], color: Color) {
        self.under(a, radii, color, Rect::default());
    }

    /// The same, leaving out most of what a box `over` it, with corners of `radius`, will cover anyway.
    pub fn fill_under(&self, a: Area, r: f32, color: Color, over: Area, radius: f32) {
        let (x, y) = (over.x.ceil() as i32 + 1, (over.y + radius).ceil() as i32 + 1);
        let (right, bottom) = ((over.x + over.w).floor() as i32 - 1, (over.y + over.h - radius).floor() as i32 - 1);
        self.under(a, [r; 4], color, Rect::ltrb(x, y, right.max(x), bottom.max(y)));
    }

    fn under(&self, a: Area, radii: [f32; 4], color: Color, hidden: Rect) {
        if a.w <= 0.0 || a.h <= 0.0 {
            return;
        }
        let (a, hidden) = (a.moved(0.0, self.shift.get() as f32), hidden.moved(0, self.shift.get()));
        let clip = self.clip.get();
        let (right, bottom) = (a.x + a.w, a.y + a.h);
        let top = (a.y.floor() as i32).max(clip.y);
        let end = (bottom.ceil() as i32).min(clip.bottom());
        let (x0, x1) = ((a.x.floor() as i32).max(clip.x), (right.ceil() as i32).min(clip.right()));
        if top >= end || x0 >= x1 {
            return;
        }
        self.flush();
        let max = a.w.min(a.h) / 2.0;
        let r = radii.map(|r| r.clamp(0.0, max));
        for y in top..end {
            let cy = y as f32 + 0.5;
            let rows = (bottom.min(cy + 0.5) - a.y.max(cy - 0.5)).clamp(0.0, 1.0);
            let row = self.row(y, x0, x1);
            // The part of the row beside the corners is covered evenly.
            let edge = |upper: f32, lower: f32| {
                let mut e: f32 = 0.0;
                if cy < a.y + upper + 0.5 {
                    e = e.max(upper);
                }
                if cy > bottom - lower - 0.5 {
                    e = e.max(lower);
                }
                e
            };
            let solid_from = ((a.x + edge(r[0], r[3])).ceil() as i32 + 1).clamp(x0, x1);
            let solid_to = ((right - edge(r[1], r[2])).floor() as i32 - 1).clamp(solid_from, x1);
            let mut paint = |from: i32, to: i32| {
                for x in from..to {
                    let cx = x as f32 + 0.5;
                    let cover = (right.min(cx + 0.5) - a.x.max(cx - 0.5)).clamp(0.0, 1.0) * rows;
                    let left = cx < a.x + a.w / 2.0;
                    let upper = cy < a.y + a.h / 2.0;
                    let radius = r[match (left, upper) {
                        (true, true) => 0,
                        (false, true) => 1,
                        (false, false) => 2,
                        (true, false) => 3,
                    }];
                    let dx = if left { a.x + radius - cx } else { cx - right + radius };
                    let dy = if upper { a.y + radius - cy } else { cy - bottom + radius };
                    let round = if dx > 0.0 && dy > 0.0 { (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) } else { 1.0 };
                    let pixel = &mut row[(x - x0) as usize];
                    *pixel = blend(*pixel, color.0, (cover.min(round) * 255.0 + 0.5) as u32);
                }
            };
            paint(x0, solid_from);
            paint(solid_to, x1);
            let solid = &mut row[(solid_from - x0) as usize..(solid_to - x0) as usize];
            if rows > 0.998 && !hidden.empty() && (hidden.y..hidden.bottom()).contains(&y) {
                let at = |x: i32| (x.clamp(solid_from, solid_to) - solid_from) as usize;
                let (from, to) = (at(hidden.x), at(hidden.right()));
                solid[..from].fill(color.0);
                solid[to..].fill(color.0);
            } else if rows > 0.998 {
                solid.fill(color.0);
            } else {
                let cover = (rows * 255.0 + 0.5) as u32;
                solid.iter_mut().for_each(|p| *p = blend(*p, color.0, cover));
            }
        }
    }

    /// A filled box with a border inside its edge.
    pub fn boxed(&self, a: Area, radius: f32, fill: Color, border: Color, width: f32) {
        let (inside, inner) = (a.grown(-width), (radius - width).max(0.0));
        self.fill_under(a, radius, border, inside, inner);
        self.fill(inside, inner, fill);
    }

    /// The outline of a rounded box, inside its edge.
    pub fn outline(&self, a: Area, radius: f32, color: Color, width: f32) {
        let half = width / 2.0;
        let path = svg::round(a.w - width, a.h - width, (radius - half).max(0.0), half);
        self.path(&path, a, 1.0, 0.0, Some((width, None)), color);
    }

    /// A dashed rule, `r.h` thick.
    pub fn dashes(&self, r: Rect, color: Color) {
        let step = r.h.max(1);
        let mut x = r.x;
        while x < r.right() {
            self.rect(Rect::new(x, r.y, (step * 3).min(r.right() - x), r.h), color);
            x += step * 4;
        }
    }

    // ---- Paths ----
    /// Draws an icon of the `view`-unit grid into `a`, as an outline `width` grid units thick.
    pub fn icon(&self, name: &str, a: Area, color: Color, width: f32) {
        let (path, view) = svg::icon(name);
        let k = a.w / view;
        self.path(path, a, k, 0.0, Some(((width * k).max(0.6), None)), color);
    }

    /// Fills a path given in units of 1/`view` of `a`, turned by `degrees` around its middle.
    pub fn shape(&self, path: &str, a: Area, view: f32, degrees: f32, color: Color) {
        self.path(path, a, a.w / view, degrees, None, color);
    }

    /// The same, as an outline `width` units thick.
    pub fn shape_line(&self, path: &str, a: Area, view: f32, degrees: f32, width: f32, color: Color) {
        let k = a.w / view;
        self.path(path, a, k, degrees, Some((width * k, None)), color);
    }

    pub fn dashed_shape(&self, path: &str, a: Area, view: f32, degrees: f32, width: f32, color: Color) {
        let width = width * a.w / view;
        self.path(path, a, a.w / view, degrees, Some((width, Some(width * 3.0))), color);
    }

    fn path(&self, path: &str, a: Area, k: f32, degrees: f32, stroke: Option<(f32, Option<f32>)>, color: Color) {
        let a = a.moved(0.0, self.shift.get() as f32);
        // Shapes are drawn once for each quarter-pixel position and then reused.
        let (x, y) = ((a.x * 4.0).round() / 4.0, (a.y * 4.0).round() / 4.0);
        let (left, top) = (x.floor(), y.floor());
        const MARGIN: i32 = 4;
        let (w, h) = (a.w.ceil() as i32 + 2 * MARGIN + 1, a.h.ceil() as i32 + 2 * MARGIN + 1);
        let (px, py) = (left as i32 - MARGIN, top as i32 - MARGIN);
        if !Rect::new(px, py, w, h).meets(self.clip.get()) {
            return;
        }
        let q = |v: f32| (v * 64.0).round() as i32;
        let (line, dash) = stroke.map_or((-1.0, 0.0), |(w, d)| (w, d.unwrap_or(0.0)));
        let key = (path.into(), [q(x - left) * 256 + q(y - top), q(a.w) * 4096 + q(a.h) % 4096, q(k * 16.0), q(degrees), q(line), q(dash)]);
        let found = self.masks.borrow().get(&key).cloned();
        let mask = found.unwrap_or_else(|| {
            let origin = (MARGIN as f32 + x - left, MARGIN as f32 + y - top);
            let mask = Rc::new(svg::mask(path, (w, h), origin, (a.w, a.h), k, degrees, stroke));
            let mut masks = self.masks.borrow_mut();
            if masks.len() > 600 {
                masks.clear();
            }
            masks.insert(key, mask.clone());
            mask
        });
        self.mask(&mask, px, py, color);
    }

    fn mask(&self, mask: &Mask, x: i32, y: i32, color: Color) {
        let r = Rect::new(x, y, mask.w, mask.h).cut(self.clip.get());
        if r.empty() {
            return;
        }
        self.flush();
        for row in r.y..r.bottom() {
            let from = ((row - y) * mask.w + r.x - x) as usize;
            let cover = &mask.data[from..from + r.w as usize];
            for (pixel, cover) in self.row(row, r.x, r.right()).iter_mut().zip(cover) {
                if *cover > 0 {
                    *pixel = blend(*pixel, color.0, u32::from(*cover));
                }
            }
        }
    }

    /// A picture with see-through parts.
    pub fn picture(&self, at: (i32, i32), image: &tiny_skia::Pixmap) {
        let (w, h) = (image.width() as i32, image.height() as i32);
        let (x, y) = (at.0, at.1 + self.shift.get());
        let r = Rect::new(x, y, w, h).cut(self.clip.get());
        if r.empty() {
            return;
        }
        self.flush();
        for row in r.y..r.bottom() {
            let from = ((row - y) * w + r.x - x) as usize;
            let source = &image.pixels()[from..from + r.w as usize];
            for (pixel, c) in self.row(row, r.x, r.right()).iter_mut().zip(source) {
                let rest = 255 - u32::from(c.alpha());
                let part = |shift: u32, above: u8| (((*pixel >> shift & 255) * rest + 127) / 255 + u32::from(above)).min(255) << shift;
                *pixel = part(16, c.red()) | part(8, c.green()) | part(0, c.blue());
            }
        }
    }

    // ---- Text ----
    /// One line, centered vertically in `r` and cut at its edges.
    pub fn text(&self, text: &str, font: Font, r: Rect, color: Color, align: Align) {
        if text.is_empty() || r.empty() {
            return;
        }
        let r = r.moved(0, self.shift.get());
        let visible = r.cut(self.clip.get());
        if visible.empty() {
            return;
        }
        let x = match align {
            Align::Left => r.x,
            Align::Center => r.x + (r.w - text::width(text, font)) / 2,
            Align::Right => r.right() - text::width(text, font),
        };
        // Odd leftovers round the way 4.x did.
        self.glyphs(text, font, x, r.y + (r.h - font.height).div_euclid(2), visible, color);
    }

    /// The same, ending in `...` when it does not fit.
    pub fn label(&self, text: &str, font: Font, r: Rect, color: Color, align: Align) {
        if !r.empty() && self.shows(r) {
            self.text(&text::fit(text, font, r.w), font, r, color, align);
        }
    }

    /// Text with extra (or less) space between its letters.
    pub fn spaced(&self, text: &str, font: Font, x: f32, r: Rect, color: Color, spacing: f32) {
        if !self.shows(Rect::new(x as i32, r.y, r.w, r.h)) {
            return;
        }
        let visible = self.clip.get();
        let y = r.y + self.shift.get() + (r.h - font.height).div_euclid(2);
        for (n, (at, c)) in text.char_indices().enumerate() {
            if c != ' ' {
                // Whole beginnings are measured, because single letters are reported too wide.
                let before = text::width(&format!("{}|", &text[..at]), font) - text::width("|", font);
                let left = x + before as f32 + spacing * n as f32;
                self.glyphs(c.encode_utf8(&mut [0; 4]), font, left.round() as i32, y, visible, color);
            }
        }
    }

    fn glyphs(&self, text: &str, font: Font, x: i32, y: i32, visible: Rect, color: Color) {
        if !self.reuse(text, font, x, y, visible, color) {
            write(self.bitmap.dc, text, font, x, y, visible, color);
            self.pending.set(true);
        }
    }

    /// Copies a finished piece of text. Smoothed edges depend on what is behind them, so this works only
    /// where the background is one color; false when it is not.
    fn reuse(&self, text: &str, font: Font, x: i32, y: i32, visible: Rect, color: Color) -> bool {
        let (w, h) = (text::width(text, font) + 2 * OVERHANG, font.height);
        let left = x - OVERHANG;
        let r = Rect::new(left, y, w, h).cut(visible).cut(Rect::new(0, 0, self.bitmap.w, self.bitmap.h));
        if r.empty() {
            return true;
        }
        if w > 1000 {
            return false;
        }
        self.flush();
        // Taken from the right, because the letter before may reach in from the left.
        let below = self.row(r.y + r.h / 2, r.right() - 1, r.right())[0] & 0xffffff;
        if below == color.0 {
            return false;
        }
        let piece = self.pieces.borrow_mut().get(text, font, color, below, w, h);
        let part = |row: i32| {
            let from = ((row - y) * piece.w + r.x - left) as usize;
            &piece.pixels[from..from + r.w as usize]
        };
        let even =
            |row: i32| self.row(row, r.x, r.right()).iter().zip(part(row)).all(|(old, new)| *new == below || *old & 0xffffff == below);
        if !(r.y..r.bottom()).all(even) {
            return false;
        }
        for row in r.y..r.bottom() {
            for (old, new) in self.row(row, r.x, r.right()).iter_mut().zip(part(row)) {
                if *new != below {
                    *old = *new;
                }
            }
        }
        true
    }

    /// Wrapped lines `line` high; returns the height of them all.
    pub fn paragraph(&self, text: &str, font: Font, r: Rect, line: f32, color: Color, align: Align) -> i32 {
        let (lines, height) = (text::wrap(text, font, r.w), line.round() as i32);
        for (i, part) in lines.iter().enumerate() {
            self.text(part, font, Rect::new(r.x, r.y + i as i32 * height, r.w, height), color, align);
        }
        lines.len() as i32 * height
    }
}

impl Pieces {
    fn get(&mut self, text: &str, font: Font, color: Color, below: u32, w: i32, h: i32) -> Rc<Piece> {
        let key = (font.id, color.0, below);
        if let Some(piece) = self.known.get(&key).and_then(|m| m.get(text)) {
            return piece.clone();
        }
        if self.size > PIECES_LIMIT {
            self.known.clear();
            self.size = 0;
        }
        if self.scratch.as_ref().is_none_or(|b| b.w < w || b.h < h) {
            let (old_w, old_h) = self.scratch.as_ref().map_or((256, 32), |b| (b.w, b.h));
            self.scratch = Some(Bitmap::new(w.max(old_w), h.max(old_h)));
        }
        let scratch = self.scratch.as_ref().expect("made above");
        // Safety: `w` x `h` fits in the scratch bitmap, and GDI is flushed before the pixels are read.
        let row = |y: i32| unsafe { std::slice::from_raw_parts_mut(scratch.bits.add((y * scratch.w) as usize), w as usize) };
        (0..h).for_each(|y| row(y).fill(below));
        write(scratch.dc, text, font, OVERHANG, 0, Rect::new(0, 0, w, h), color);
        let _ = unsafe { GdiFlush() };
        let pixels: Vec<u32> = (0..h).flat_map(|y| row(y).iter().map(|p| p & 0xffffff)).collect();
        self.size += pixels.len();
        let piece = Rc::new(Piece { w, pixels });
        self.known.entry(key).or_default().insert(text.into(), piece.clone());
        piece
    }
}

fn write(dc: HDC, text: &str, font: Font, x: i32, y: i32, limit: Rect, color: Color) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let limit = limit.win();
    unsafe {
        SelectObject(dc, font.handle.into());
        SetTextColor(dc, color.gdi());
        let at = PCWSTR(units.as_ptr());
        let _ = ExtTextOutW(dc, x, y, ETO_CLIPPED, Some(&limit), at, units.len() as u32, None);
    }
}

fn blend(below: u32, above: u32, cover: u32) -> u32 {
    if cover >= 255 {
        return above;
    }
    let part = |mask: u32| {
        let (b, a) = (u64::from(below & mask), u64::from(above & mask));
        ((b * u64::from(255 - cover) + a * u64::from(cover) + u64::from(mask / 255) * 127) / 255) as u32 & mask
    };
    part(0xff0000) | part(0x00ff00) | part(0x0000ff)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reused text must look exactly like text drawn in place, also when cut or on a mixed background.
    #[test]
    fn reused_text_is_the_same_picture() {
        let font = text::font(1.0, 11.0, 600, text::Face::Ui, true, "");
        let draw = |reuse: bool| {
            let g = Canvas::new(160, 60);
            g.rect(Rect::new(0, 0, 160, 60), Color(0xfffaf0));
            g.rect(Rect::new(60, 30, 100, 30), Color(0xff7043));
            for (y, visible) in [(4, Rect::new(20, 5, 50, 12)), (32, Rect::new(0, 0, 160, 60))] {
                if reuse {
                    g.glyphs("일정 fjW 확인", font, 18, y, visible, Color(0x24507e));
                } else {
                    write(g.bitmap.dc, "일정 fjW 확인", font, 18, y, visible, Color(0x24507e));
                    g.pending.set(true);
                }
            }
            g.pixels().iter().map(|p| p & 0xffffff).collect::<Vec<_>>()
        };
        assert!(draw(true) == draw(false));
    }

    /// The letter before may reach into the room around the next one.
    #[test]
    fn letters_next_to_each_other_are_all_drawn() {
        let (font, color) = (text::font(1.0, 8.0, 700, text::Face::Ui, false, "가"), Color(0x786b59));
        let draw = |reuse: bool| {
            let g = Canvas::new(60, 40);
            g.rect(Rect::new(0, 0, 60, 40), Color(0xfffdf8));
            g.rect(Rect::new(10, 0, 8, 40), color);
            if reuse {
                g.glyphs("한", font, 20, 8, Rect::new(0, 0, 60, 40), color);
            } else {
                write(g.bitmap.dc, "한", font, 20, 8, Rect::new(0, 0, 60, 40), color);
                g.pending.set(true);
            }
            g.pixels().iter().map(|p| p & 0xffffff).collect::<Vec<_>>()
        };
        assert!(draw(true) == draw(false));
    }

    #[test]
    fn leaving_out_covered_parts_changes_nothing() {
        for (x, y, w, h, radius, width) in
            [(3.0, 2.0, 70.0, 50.0, 16.0, 1.0), (2.5, 3.5, 60.0, 21.0, 9.0, 1.5), (4.0, 4.0, 9.0, 40.0, 8.0, 2.25)]
        {
            let (a, inner) = (Area::new(x, y, w, h), radius - width);
            let draw = |whole: bool| {
                let g = Canvas::new(80, 60);
                if whole {
                    g.fill(a, radius, BLACK);
                    g.fill(a.grown(-width), inner, WHITE);
                } else {
                    g.boxed(a, radius, WHITE, BLACK, width);
                }
                g.pixels().to_vec()
            };
            assert!(draw(true) == draw(false), "{w}x{h}");
        }
    }

    #[test]
    fn blending_keeps_channels_apart() {
        assert_eq!(blend(0x102030, 0xffffff, 0), 0x102030);
        assert_eq!(blend(0x102030, 0xa0b0c0, 255), 0xa0b0c0);
        assert_eq!(blend(0x000000, 0xff00ff, 128), 0x800080);
        assert_eq!(blend(0xffffff, 0xffffff, 77), 0xffffff);
    }

    #[test]
    fn shapes_stay_inside_their_box_and_the_clip() {
        let g = Canvas::new(40, 40);
        g.begin(Rect::new(0, 0, 40, 40));
        g.rect(Rect::new(0, 0, 40, 40), WHITE);
        g.push(Rect::new(0, 0, 40, 20), 5);
        g.fill(Area::new(5.0, 5.0, 20.0, 30.0), 6.0, BLACK);
        g.pop();
        let at = |x: i32, y: i32| g.pixels()[(y * 40 + x) as usize] & 0xffffff;
        assert_eq!(at(15, 9), 0xffffff);
        assert_eq!(at(15, 10), 0);
        assert_eq!(at(5, 10), 0xffffff);
        assert_eq!(at(15, 19), 0);
        assert_eq!(at(15, 20), 0xffffff);
        assert_eq!((at(4, 15), at(5, 17), at(24, 17), at(25, 17)), (0xffffff, 0, 0, 0xffffff));
    }
}
