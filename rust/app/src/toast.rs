//! Short messages in the bottom right corner.
use crate::canvas::{Align, Area, Color, Rect};
use crate::text::{self, css, Font};
use crate::theme::*;
use crate::ui::{Action, Painter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Error,
}

/// The undo button of a message.
#[derive(Debug, Clone)]
pub struct Undo {
    /// The change it takes back.
    pub entry: u64,
    /// Shown once it is taken back.
    pub done: &'static str,
}

/// Somewhere a message leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Update,
    Download,
}

impl Link {
    fn label(self) -> &'static str {
        match self {
            Link::Update => "지금 업데이트",
            Link::Download => "다운로드",
        }
    }
}

pub struct Toast {
    pub id: u64,
    pub title: String,
    pub detail: String,
    pub tone: Tone,
    pub undo: Option<Undo>,
    pub link: Option<Link>,
    pub rect: Rect,
}

impl Toast {
    fn button(&self) -> Option<&'static str> {
        self.link.map(Link::label).or(self.undo.as_ref().map(|_| "되돌리기"))
    }
    fn fonts(&self, s: f32) -> (Font, Font) {
        (font(s, 12.0, 700, &self.title), font(s, 11.0, 400, &self.detail))
    }
    fn cross(s: f32) -> Font {
        font(s, 17.0, 400, "×")
    }
    fn button_width(&self, s: f32) -> i32 {
        let close = text::width("×", Self::cross(s));
        self.button().map_or(close, |label| close + px(10.0, s) + text::width(label, font(s, 12.0, 700, label)))
    }
    /// Everything beside the words.
    fn frame(&self, s: f32) -> i32 {
        px(34.0 + 3.0 + 20.0 + 24.0, s) + self.button_width(s)
    }
    fn width(&self, s: f32, max: i32) -> i32 {
        let (title, detail) = self.fonts(s);
        let words = self.detail.split('\n').map(|l| text::width(l, detail)).max().unwrap_or(0).max(text::width(&self.title, title));
        (self.frame(s) + words).min(px(390.0, s)).min(max)
    }
    fn height(&self, s: f32, width: i32) -> i32 {
        let (title, detail) = self.fonts(s);
        let mut h = title.line * 1.15;
        if !self.detail.is_empty() {
            h += 4.0 * s + text::wrap(&self.detail, detail, width - self.frame(s)).len() as f32 * css(11.0) * 1.7 * s;
        }
        (h.max(20.0 * s) + 31.0 * s).round() as i32
    }

    /// Stacks the messages upwards from the corner of `area`.
    pub fn layout(toasts: &mut [Toast], area: Rect, s: f32) {
        let width = toasts.iter().map(|t| t.width(s, area.w - px(40.0, s))).max().unwrap_or(0);
        let mut bottom = area.bottom() - px(22.0, s);
        for t in toasts.iter_mut().rev() {
            let h = t.height(s, width);
            t.rect = Rect::new(area.right() - px(20.0, s) - width, bottom - h, width, h);
            bottom -= h + px(9.0, s);
        }
    }

    pub fn paint(&self, p: &mut Painter) {
        let (s, r) = (p.s, self.rect);
        p.covers.push(Rect::new(r.x, r.y, r.w + px(2.0, s), r.h + px(2.0, s)));
        p.g.fill(r.f().moved(2.0 * s, 2.0 * s), 12.0 * s, FRAME);
        let fill = Color(if self.tone == Tone::Error { 0xffd5ca } else { 0xfffdf7 });
        p.g.boxed(r.f(), 12.0 * s, fill, FRAME, 1.5 * s);
        let (mut x, y) = (r.x + px(18.5, s), r.y + px(15.5, s));
        let icon = if self.tone == Tone::Error { "flag" } else { "bell" };
        p.g.icon(icon, Area::new(x as f32, y as f32, 20.0 * s, 20.0 * s), INK, 1.8);
        x += px(32.0, s);
        let (title, detail) = self.fonts(s);
        let (w, h) = (r.w - self.frame(s), (title.line * 1.15).round() as i32);
        p.g.label(&self.title, title, Rect::new(x, y, w, h), INK, Align::Left);
        if !self.detail.is_empty() {
            p.g.paragraph(&self.detail, detail, Rect::new(x, y + h + px(4.0, s), w, 0), css(11.0) * 1.7 * s, INK, Align::Left);
        }
        let cross = Self::cross(s);
        let (right, top, grow) = (r.right() - px(18.5, s), r.y + px(12.0, s), px(4.0, s));
        let cw = text::width("×", cross);
        let close = Rect::new(right - cw, top, cw, cross.line.round() as i32);
        // The message itself catches clicks meant for nothing under it.
        p.hit(Action::ToastBody(self.id), r);
        let action = Action::ToastClose(self.id);
        p.g.text("×", cross, close, if p.hover(&action) { HOT } else { MUTED }, Align::Left);
        p.hit(action, close.grown(grow));
        if let Some(label) = self.button() {
            let f = font(s, 12.0, 700, label);
            let b = Rect::new(right - self.button_width(s), top, text::width(label, f), close.h);
            let action = Action::ToastAction(self.id);
            p.g.text(label, f, b, if p.hover(&action) { HOT } else { INK }, Align::Left);
            p.hit(action, b.grown(grow));
        }
    }
}
