//! Colors and the small pieces every surface shares. Sizes are logical pixels times the scale `s`.
use crate::canvas::{Align, Area, Canvas, Color, Rect, WHITE};
use crate::text::{self, Face, Font};

pub const PAPER: Color = Color(0xfff4dd);
pub const CARD: Color = Color(0xfffdf7);
pub const INK: Color = Color(0x29241e);
pub const MUTED: Color = Color(0x837866);
pub const LINE: Color = Color(0xe8ddc8);
pub const ORANGE: Color = Color(0xff7146);
pub const ROSE: Color = Color(0xffc6d4);
pub const FRAME: Color = Color(0xc6b79c);
pub const FIELD: Color = Color(0xfffaf1);
pub const FIELD_LINE: Color = Color(0xd5c7ad);
pub const SEARCH: Color = Color(0xf6f0e3);
pub const HOVER: Color = Color(0xf9ecd6);
pub const RIM: Color = Color(0x725849);
pub const HOT: Color = Color(0xbf4722);
pub const HINT: Color = Color(0x79694f);
pub const SUNDAY: Color = Color(0xcf6154);
pub const SATURDAY: Color = Color(0x5d8db3);
pub const PLACEHOLDER: Color = Color(0x757575);

pub fn px(value: f32, s: f32) -> i32 {
    (value * s).round() as i32
}

pub fn font(s: f32, css: f32, weight: i32, sample: &str) -> Font {
    text::font(s, css, weight, Face::Ui, false, sample)
}

pub fn mono(s: f32, css: f32) -> Font {
    text::font(s, css, 400, Face::Mono, false, "")
}

pub fn weekday_color(weekday: u32) -> Color {
    match weekday {
        0 => SUNDAY,
        6 => SATURDAY,
        _ => INK,
    }
}

/// The pale version of a category color, for event backgrounds.
pub fn category_light(id: &str, color: Color) -> Color {
    match id {
        "work" => Color(0xfff0e3),
        "meeting" => Color(0xeaf6fe),
        "deadline" => Color(0xffedf2),
        "personal" => Color(0xf0f8e9),
        _ => color.mix(WHITE, 0.8),
    }
}

pub fn check_box(g: &Canvas, a: Area, radius: f32, on: bool, hover: bool, s: f32) {
    let (fill, border) = match (on, hover) {
        (true, true) => (0xffd6b9, 0xd98d64),
        (true, false) => (0xffe1ca, 0xe7a27e),
        (false, true) => (0xfff0df, 0xdf9871),
        (false, false) => (0xfffaf1, 0xcbb99d),
    };
    g.boxed(a, radius, Color(fill), Color(border), 1.2 * s);
    if on {
        g.icon("checkmark", a, Color(0xa95736), 1.9);
    }
}

/// A key name such as `N` in a small frame.
pub fn key_cap(g: &Canvas, label: &str, r: Rect, css: f32, primary: bool, s: f32) {
    let (fill, border, ink) = if primary {
        (ORANGE.mix(WHITE, 0.31), ORANGE.mix(Color(0x8e442c), 0.36), Color(0x51311f))
    } else {
        (SEARCH.mix(WHITE, 0.31), Color(0xd6c9b0), Color(0x6e604d))
    };
    g.boxed(r.f(), 4.0 * s, fill, border, s);
    g.text(label, mono(s, css), r, ink, Align::Center);
}

pub fn focus_ring(g: &Canvas, a: Area, radius: f32, s: f32) {
    g.outline(a.grown(3.0 * s), radius + 3.0 * s, ORANGE, 2.0 * s);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Normal,
    Primary,
    Danger,
    Small,
    Close,
    /// Smaller letters, for the many buttons of the settings and lists.
    Medium,
    MediumPrimary,
    /// Only words, like a link.
    Plain,
}

impl ButtonKind {
    fn primary(self) -> bool {
        matches!(self, ButtonKind::Primary | ButtonKind::MediumPrimary)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    pub hover: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
}

/// Space around a button for its shadow and its movement: before and after it.
pub fn button_margins(kind: ButtonKind, s: f32) -> (i32, i32) {
    let (lead, trail) = if kind.primary() { (1.0, 3.0) } else { (0.0, 1.0) };
    ((lead * s).ceil() as i32, (trail * s).ceil() as i32)
}

struct ButtonStyle {
    css: f32,
    pad: (f32, f32),
    min: f32,
}

fn button_style(kind: ButtonKind) -> ButtonStyle {
    match kind {
        ButtonKind::Small => ButtonStyle { css: 10.0, pad: (12.0, 7.0), min: 36.0 },
        ButtonKind::Close => ButtonStyle { css: 13.0, pad: (6.0, 6.0), min: 30.0 },
        ButtonKind::Medium | ButtonKind::MediumPrimary => ButtonStyle { css: 11.0, pad: (14.0, 10.0), min: 38.0 },
        ButtonKind::Plain => ButtonStyle { css: 10.0, pad: (4.0, 4.0), min: 24.0 },
        _ => ButtonStyle { css: 13.0, pad: (14.0, 10.0), min: 38.0 },
    }
}

/// Room for an icon before the label.
const ICON: f32 = 21.0;

/// Size with margins.
pub fn icon_button_size(kind: ButtonKind, label: &str, icon: &str, s: f32) -> (i32, i32) {
    let (w, h) = button_size(kind, label, s);
    (w + if icon.is_empty() { 0 } else { px(ICON, s) }, h)
}

pub fn button_size(kind: ButtonKind, label: &str, s: f32) -> (i32, i32) {
    let style = button_style(kind);
    let (lead, trail) = button_margins(kind, s);
    let h = (style.min * s).max(style.pad.1 * 2.0 * s + text::css(style.css) * 1.3 * s + 2.0 * s);
    let w = if kind == ButtonKind::Close {
        style.min * s
    } else {
        text::width(label, font(s, style.css, 700, label)) as f32 + (style.pad.0 * 2.0 + 3.0) * s
    };
    let h = if kind == ButtonKind::Close { style.min * s } else { h };
    (w.ceil() as i32 + lead + trail, h.ceil() as i32 + lead + trail)
}

pub fn button(g: &Canvas, kind: ButtonKind, label: &str, r: Rect, look: Look, s: f32) {
    icon_button(g, kind, label, "", r, look, s);
}

pub fn icon_button(g: &Canvas, kind: ButtonKind, label: &str, icon: &str, r: Rect, look: Look, s: f32) {
    let (lead, trail) = button_margins(kind, s);
    let mut a = Rect::new(r.x + lead, r.y + lead, r.w - lead - trail, r.h - lead - trail).f();
    let shade = |c: Color| if look.disabled { c.over(CARD, 0.55) } else { c };
    let hover = look.hover && !look.disabled;
    let mut ink = INK;
    match kind {
        ButtonKind::Close => {
            g.fill(a, a.h / 2.0, Color(if hover { 0xe8dcc4 } else { 0xf1e9da }));
            let size = 17.0 * s;
            g.icon("close", Area::new(a.x + (a.w - size) / 2.0, a.y + (a.h - size) / 2.0, size, size), ink, 1.8);
        }
        ButtonKind::Plain => ink = if hover { HOT } else { Color(0x79694f) },
        ButtonKind::Primary | ButtonKind::MediumPrimary => {
            let (lift, shadow) = match (look.pressed, hover) {
                (true, _) => (2.0, 0.0),
                (false, true) => (-1.0, 3.0),
                (false, false) => (0.0, 2.0),
            };
            a = a.moved(lift * s, lift * s);
            if shadow > 0.0 {
                g.fill(a.moved(shadow * s, shadow * s), 9.0 * s, shade(RIM));
            }
            g.boxed(a, 9.0 * s, shade(if hover { Color(0xff865f) } else { ORANGE }), shade(RIM), 1.5 * s);
        }
        _ => {
            if look.pressed {
                a = a.moved(s, s);
            }
            let (mut fill, mut border) = (CARD, Color(0x9d8d73));
            if kind == ButtonKind::Danger {
                (fill, border, ink) = (Color(0xfff4ef), Color(0xbd6656), Color(0xb64238));
            }
            g.boxed(a, 9.0 * s, shade(if hover { HOVER } else { fill }), shade(border), 1.5 * s);
        }
    }
    if kind != ButtonKind::Close {
        let mut r = Rect::new(a.x.round() as i32, a.y.round() as i32, a.w as i32, a.h as i32);
        let f = font(s, button_style(kind).css, if kind == ButtonKind::Plain { 400 } else { 700 }, label);
        if !icon.is_empty() {
            let (side, room) = (15.0 * s, px(ICON, s));
            let x = r.x + (r.w - text::width(label, f) - room) / 2;
            g.icon(icon, Area::new(x as f32, a.y + (a.h - side) / 2.0, side, side), shade(ink), 1.8);
            r = Rect::ltrb(x + room, r.y, r.right(), r.bottom());
        }
        g.text(label, f, r, shade(ink), if icon.is_empty() { Align::Center } else { Align::Left });
    }
    if look.focused {
        g.outline(a.grown(-s), 8.0 * s, if kind.primary() { INK } else { ORANGE }, 2.0 * s);
    }
}

/// A scrolled region: where it is, how tall its contents are and how far down it shows.
#[derive(Debug, Clone, Copy, Default)]
pub struct Scroll {
    pub area: Rect,
    pub content: i32,
    pub offset: i32,
    /// Where a wheel movement is still gliding to.
    pub target: Option<f64>,
    pub position: f64,
    pub hover: bool,
    /// Pointer and offset when the bar was grabbed.
    pub grab: Option<(i32, i32)>,
}

impl Scroll {
    pub fn max(&self) -> i32 {
        (self.content - self.area.h).max(0)
    }
    pub fn needed(&self) -> bool {
        self.content > self.area.h + 1
    }
    pub fn place(&mut self, area: Rect, content: i32) {
        self.area = area;
        self.content = content;
        self.offset = self.offset.clamp(0, self.max());
    }
    pub fn jump(&mut self, offset: i32) {
        self.offset = offset.clamp(0, self.max());
        self.target = None;
    }
    pub fn track(&self, s: f32) -> Rect {
        if !self.needed() {
            return Rect::default();
        }
        let w = px(12.0, s);
        Rect::new(self.area.right() - w, self.area.y, w, self.area.h)
    }
    pub fn thumb(&self, s: f32) -> Area {
        let t = self.track(s).f();
        let room = (t.h - 12.0 * s).max(1.0);
        let h = room.min((32.0 * s).max(room * self.area.h as f32 / self.content.max(1) as f32));
        let y = t.y + 6.0 * s + (room - h) * self.offset as f32 / self.max().max(1) as f32;
        Area::new(t.x + 3.0 * s, y, t.w - 6.0 * s, h)
    }
    /// Starts gliding by `pixels`. False when it cannot move that way.
    pub fn glide(&mut self, pixels: f64) -> bool {
        if !self.needed() {
            return false;
        }
        let from = self.target.unwrap_or(f64::from(self.offset));
        let to = (from + pixels).clamp(0.0, f64::from(self.max()));
        if (to - from).abs() < 0.5 {
            return self.target.is_some();
        }
        if self.target.is_none() {
            self.position = f64::from(self.offset);
        }
        self.target = Some(to);
        true
    }
    /// Moves a glide on by `ms`; true while it is still moving.
    pub fn step(&mut self, ms: f64) -> bool {
        let Some(target) = self.target else { return false };
        self.position += (target - self.position) * (1.0 - (-ms / 38.0).exp());
        if (target - self.position).abs() < 1.0 {
            self.position = target;
            self.target = None;
        }
        self.offset = (self.position.round() as i32).clamp(0, self.max());
        self.target.is_some()
    }
    pub fn drag(&mut self, y: i32, s: f32) {
        if let Some((from, offset)) = self.grab {
            let travel = (self.area.h as f32 - 12.0 * s - self.thumb(s).h).max(1.0);
            self.jump(offset + ((y - from) as f32 * self.max() as f32 / travel) as i32);
        }
    }
    pub fn paint(&self, g: &Canvas, s: f32) {
        if !self.needed() {
            return;
        }
        let t = self.track(s).f();
        g.fill(Area::new(t.x, t.y + 6.0 * s, t.w, (t.h - 12.0 * s).max(1.0)), t.w / 2.0, Color(0xfaf1df));
        let thumb = self.thumb(s);
        let color = if self.grab.is_some() {
            0xc18b60
        } else if self.hover {
            0xd7a275
        } else {
            0xcfb99a
        };
        g.fill(thumb, thumb.w / 2.0, Color(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glide_reaches_its_target_and_adds_up() {
        let mut scroll = Scroll::default();
        scroll.place(Rect::new(0, 0, 100, 200), 1000);
        assert!(scroll.glide(100.0) && scroll.glide(100.0));
        let mut steps = 0;
        while scroll.step(16.0) {
            steps += 1;
        }
        assert_eq!(scroll.offset, 200);
        assert!((3..30).contains(&steps), "{steps}");
        assert!(!scroll.glide(-0.1));
        scroll.glide(5000.0);
        while scroll.step(16.0) {}
        assert_eq!(scroll.offset, 800);
        assert!(!scroll.glide(10.0));
    }
}
