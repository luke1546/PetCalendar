//! A speech bubble above a pet.
use super::draw::{self, line, round, Ink};
use super::layer::{Layer, Picture};
use super::pet::Id;
use crate::canvas::{Align, Area, Canvas, Color, Rect};
use crate::panel::{self, pt, Proc};
use crate::theme::px;
use petcalendar_core::Result;
use serde_json::{json, Value};
use tiny_skia::{Path, PathBuilder, Pixmap};
use windows::core::w;

/// What a bubble is for. A later one covers the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    /// Everyday words.
    Chatter,
    /// Something a pet says about being petted, fed and the like.
    Note,
    /// Two pets greeting each other.
    Meeting,
    /// Today's schedule and the like.
    Schedule,
    Alarm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Close,
    Body,
    Open,
    Snooze,
    Dismiss,
}

/// The pet a bubble hangs above.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    /// Where the bubble ends.
    pub top: i32,
    pub fur: Color,
    pub species: &'static str,
    pub work: Rect,
    pub s: f32,
}

pub struct Bubble {
    pub layer: Layer,
    pub owner: Id,
    pub role: Role,
    /// When it goes away by itself, in milliseconds.
    pub until: i64,
    pub words: String,
    count: usize,
    has_event: bool,
    /// How much is typed already, in bytes.
    typed: usize,
    next_letter: f64,
    hover: Option<Part>,
    press: Option<Part>,
    /// What the layout was made for.
    fits: Option<(Anchor, bool)>,
    w: i32,
    h: i32,
    body: i32,
    tail: (i32, bool),
    paper: Option<Pixmap>,
    dirty: bool,
    pub moves: u32,
    pub layouts: u32,
}

const TEXT: Color = Color(0x43332a);

impl Bubble {
    pub fn new(owner: Id, role: Role, proc: Proc) -> Bubble {
        let title = if role < Role::Schedule { "데스크톱 펫 · 잡담" } else { "데스크톱 펫 · 말풍선" };
        Bubble {
            layer: Layer::new(w!("PetCalendarBubble"), title, false, proc),
            owner,
            role,
            until: i64::MAX,
            words: String::new(),
            count: 0,
            has_event: false,
            typed: 0,
            next_letter: 0.0,
            hover: None,
            press: None,
            fits: None,
            w: 1,
            h: 1,
            body: 0,
            tail: (0, true),
            paper: None,
            dirty: true,
            moves: 0,
            layouts: 0,
        }
    }

    pub fn present(&mut self, words: &str, role: Role, count: usize, has_event: bool) {
        if self.words != words {
            (self.words, self.typed) = (words.to_owned(), 0);
            self.fits = None;
        }
        if (self.role, self.count, self.has_event) != (role, count, has_event) {
            if (self.role == Role::Alarm) != (role == Role::Alarm) {
                self.fits = None;
            }
            (self.role, self.count, self.has_event) = (role, count, has_event);
            self.dirty = true;
        }
    }
    pub fn restyle(&mut self) {
        self.fits = None;
    }
    fn alarm(&self) -> bool {
        self.role == Role::Alarm
    }

    fn colors(&self) -> [Color; 4] {
        let fur = self.fits.map_or(Color(0xe29f5c), |f| f.0.fur);
        let fill = Color(0xfffdf8).mix(fur, 0.25);
        [fill, Color(0xb29d85).mix(fur, 0.30), Color(0x694c3b).mix(fur, 0.35), fur]
    }

    fn measure(&mut self, a: &Anchor) {
        self.layouts += 1;
        let s = a.s;
        let font = pt(s, 11.0, 400, "");
        let pad = px(if self.alarm() { 16.0 } else { 12.0 }, s);
        let beside = pad * 2 + px(24.0, s);
        let most = px(290.0, s).min(a.work.w - 12).max(1);
        let natural = draw::message(&self.words, font, (most - beside).max(1), None).0;
        self.w = if self.alarm() { most } else { (natural + beside).max(px(80.0, s)).min(most) };
        let height = draw::message(&self.words, font, (self.w - beside).max(1), None).1;
        let room = px(230.0, s).min((a.work.h - 130).max(font.height));
        self.body = (height + px(2.0, s)).min(room).max(font.height);
        self.h = if self.alarm() { px(62.0, s) } else { pad * 2 } + self.body + px(16.0, s);
    }

    /// Puts it above its pet, or below when there is no room.
    pub fn follow(&mut self, a: Anchor) {
        let same = |f: &(Anchor, bool)| f.1 == self.alarm() && (f.0.s, f.0.work.w, f.0.work.h) == (a.s, a.work.w, a.work.h);
        let fits = self.fits.as_ref().is_some_and(same);
        if self.fits.is_none_or(|f| (f.0.fur, f.0.species) != (a.fur, a.species)) {
            self.dirty = true;
            self.paper = None;
        }
        if !fits {
            self.measure(&a);
            self.dirty = true;
            self.paper = None;
        }
        self.fits = Some((a, self.alarm()));
        let (s, center) = (a.s, a.x.round() as i32);
        let above = a.top - self.h >= a.work.y;
        let bottom = (a.y - a.size * 0.875).round() as i32 + a.size.round() as i32;
        let x = (center - self.w / 2).min(a.work.right() - self.w - 6).max(a.work.x + 6);
        let y = if above { a.top - self.h } else { bottom };
        let y = y.min(a.work.bottom() - self.h - 6).max(a.work.y + 6);
        let tail = (center - x).min(self.w - px(24.0, s)).max(px(24.0, s));
        if self.tail != (tail, above) {
            self.tail = (tail, above);
            self.dirty = true;
            self.paper = None;
        }
        if self.dirty {
            self.draw(x, y);
        } else {
            if (x, y) != (self.layer.at.x, self.layer.at.y) {
                self.moves += 1;
            }
            self.layer.move_to(x, y);
            self.layer.show();
        }
    }

    /// Types on. Returns whether more is to come.
    pub fn type_on(&mut self, now: f64) -> bool {
        if self.typed >= self.words.len() || !self.layer.shown {
            return false;
        }
        if now >= self.next_letter {
            self.next_letter = now + 0.03;
            let next = self.words[self.typed..].char_indices().nth(2).map_or(self.words.len(), |(i, _)| self.typed + i);
            self.typed = next;
            self.draw(self.layer.at.x, self.layer.at.y);
        }
        self.typed < self.words.len()
    }

    fn parts(&self) -> Vec<(Part, Rect)> {
        let s = self.fits.map_or(1.0, |f| f.0.s);
        let top = if self.tail.1 { 0 } else { px(16.0, s) };
        let pad = px(if self.alarm() { 16.0 } else { 12.0 }, s);
        let mut parts = vec![
            (Part::Close, Rect::new(self.w - px(28.0, s), top + px(6.0, s), px(22.0, s), px(22.0, s))),
            (Part::Body, Rect::new(pad, top + pad, (self.w - pad * 2 - px(24.0, s)).max(1), self.body)),
        ];
        if self.alarm() {
            // The last one has the longest words: `확인 · 다음 2개`.
            let (y, w) = (top + pad + self.body + px(6.0, s), self.w - pad * 2);
            let mut x = pad;
            for (part, share) in [(Part::Open, 32), (Part::Snooze, 27), (Part::Dismiss, 41)] {
                let w = (w * share / 100).max(1);
                parts.push((part, Rect::new(x, y, w, px(30.0, s))));
                x += w;
            }
        }
        parts
    }
    pub fn button(&self, part: Part) -> Rect {
        self.parts().into_iter().find(|p| p.0 == part).map_or(Rect::default(), |p| p.1)
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Part> {
        self.parts().into_iter().find(|p| p.1.has(x, y)).map(|p| p.0)
    }

    pub fn hovered(&self) -> bool {
        let (x, y) = panel::cursor();
        self.layer.shown && self.layer.at.has(x, y)
    }
    fn redraw(&mut self) {
        if self.layer.shown {
            self.draw(self.layer.at.x, self.layer.at.y);
        }
    }
    pub fn pointed(&mut self, part: Option<Part>) {
        if self.hover != part {
            self.hover = part;
            self.redraw();
        }
    }
    pub fn press(&mut self, part: Option<Part>) {
        self.press = part;
        self.redraw();
    }
    /// What was clicked, if the button went up where it went down.
    pub fn release(&mut self, part: Option<Part>) -> Option<Part> {
        let pressed = self.press.take();
        self.redraw();
        pressed.filter(|p| Some(*p) == part)
    }

    fn card(&self, s: f32) -> (Area, [(f32, f32); 3]) {
        let (w, h, tail) = (self.w as f32, self.h as f32, px(16.0, s) as f32);
        let card = Area::new(1.0, if self.tail.1 { 1.0 } else { tail }, w - 2.0, h - tail - 2.0);
        let (base, tip) = if self.tail.1 { (h - tail - 2.0, h - 1.0) } else { (card.y, 1.0) };
        let (x, side) = (self.tail.0 as f32, px(9.0, s) as f32);
        (card, [(x - side, base), (x, tip), (x + side, base)])
    }

    /// The bubble without its words.
    fn make_paper(&self, s: f32) -> Pixmap {
        let [fill, edge, accent, _] = self.colors();
        let (card, tail) = self.card(s);
        let mut image = draw::blank(self.w, self.h);
        let mut ink = Ink(&mut image);
        let lines = |points: &[(f32, f32)], close: bool| -> Path {
            let mut p = PathBuilder::new();
            p.move_to(points[0].0, points[0].1);
            points[1..].iter().for_each(|q| p.line_to(q.0, q.1));
            if close {
                p.close();
            }
            p.finish().expect("a tail has a shape")
        };
        let (shape, thin) = (round(card, px(18.0, s) as f32), line(px(1.0, s) as f32));
        ink.fill(&shape, fill, 255);
        ink.stroke(&shape, edge, 255, &thin);
        ink.fill(&lines(&tail, true), fill, 255);
        ink.stroke(&lines(&[tail[0], tail[2]], false), fill, 255, &line(px(3.0, s) as f32));
        ink.stroke(&lines(&tail, false), edge, 255, &thin);
        // A little paw.
        let (x, y) = (15.0 * s, card.y + card.h - 6.0 * s);
        ink.oval(Area::new(x - 2.6 * s, y - 1.8 * s, 5.2 * s, 3.8 * s), accent, 95);
        for i in 0..3 {
            let up = if i == 1 { s } else { 0.0 };
            ink.oval(Area::new(x + (i as f32 - 1.0) * 3.0 * s - s, y - 5.0 * s - up, 2.2 * s, 2.7 * s), accent, 95);
        }
        if self.alarm() {
            ink.oval(Area::new(self.w as f32 - 10.0 * s, card.y + card.h - 9.0 * s, 3.0 * s, 3.0 * s), accent, 255);
        }
        image
    }

    fn picture(&mut self) -> Picture {
        let s = self.fits.map_or(1.0, |f| f.0.s);
        if self.paper.is_none() {
            self.paper = Some(self.make_paper(s));
        }
        let mut picture = Picture::from_pixmap(self.paper.as_ref().expect("made above"));
        let [fill, _, accent, fur] = self.colors();
        let g = Canvas::new(self.w, self.h);
        let all = Rect::new(0, 0, self.w, self.h);
        g.begin(all);
        g.rect(all, fill);
        let font = pt(s, 11.0, 400, "");
        let parts = self.parts();
        for (part, r) in &parts {
            if *part == Part::Body {
                g.push(*r, 0);
                draw::message(&self.words[..self.typed], font, r.w, Some((&g, (r.x, r.y), TEXT)));
                g.pop();
                continue;
            }
            let more = format!("확인 · 다음 {}개", self.count.saturating_sub(1));
            let words = match part {
                Part::Close => "×",
                Part::Open if self.has_event => "일정 보기",
                Part::Open => "캘린더 보기",
                Part::Snooze => "미루기 ▾",
                _ if self.count > 1 => &more,
                _ => "확인했어!",
            };
            if self.press == Some(*part) {
                g.fill(r.f(), 6.0 * s, fill.mix(fur, 0.22));
            } else if self.hover == Some(*part) {
                g.fill(r.f(), 6.0 * s, fill.mix(fur, 0.12));
            }
            g.text(words, font, *r, accent, Align::Center);
        }
        let from = g.pixels();
        let w = self.w;
        let to = picture.pixels();
        for (_, r) in parts {
            let r = r.cut(all);
            for at in (r.y..r.bottom()).flat_map(|y| (r.x..r.right()).map(move |x| (y * w + x) as usize)) {
                if to[at] >> 24 == 255 {
                    to[at] = from[at] | 0xff00_0000;
                }
            }
        }
        picture
    }

    fn draw(&mut self, x: i32, y: i32) {
        self.dirty = false;
        let picture = self.picture();
        self.layer.draw(x, y, &picture);
    }

    pub fn capture(&mut self, path: &str) -> Result<()> {
        let mut picture = self.picture();
        let (w, h) = (picture.w, picture.h);
        panel::save_png(path, w, h, picture.pixels(), true)
    }

    pub fn inspect(&self) -> Value {
        let [fill, edge, _, fur] = self.colors().map(|c| format!("#{:06X}", c.0));
        let (s, species) = self.fits.map_or((1.0, "cat"), |f| (f.0.s, f.0.species));
        let at = self.layer.at;
        json!({"visible": self.layer.shown, "text": self.words, "alarm": self.alarm(), "window": self.layer.hwnd.0 as i64,
            "dpi": (s * 96.0) as i32, "species": species, "fill": fill, "edge": edge, "fur": fur, "followMoves": self.moves,
            "layoutPasses": self.layouts, "x": at.x, "y": at.y, "width": self.w, "height": self.h})
    }
}
