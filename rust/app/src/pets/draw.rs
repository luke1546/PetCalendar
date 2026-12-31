//! Drawing with see-through parts: name tags, the toy, the bed and the paper of the bubbles.
use super::art;
use crate::canvas::{Align, Area, Canvas, Color, Rect};
use crate::text::{self, Face, Font};
use std::rc::Rc;
use tiny_skia::*;

pub fn paint(color: Color, alpha: u8) -> Paint<'static> {
    let [_, r, g, b] = color.0.to_be_bytes();
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(r, g, b, alpha);
    paint
}
pub fn line(width: f32) -> Stroke {
    Stroke { width, ..Stroke::default() }
}

pub fn round(a: Area, r: f32) -> Path {
    let r = r.min(a.w / 2.0).min(a.h / 2.0);
    let (left, top, right, bottom, k) = (a.x, a.y, a.x + a.w, a.y + a.h, r * 0.447_715);
    let mut p = PathBuilder::new();
    p.move_to(left + r, top);
    p.line_to(right - r, top);
    p.cubic_to(right - k, top, right, top + k, right, top + r);
    p.line_to(right, bottom - r);
    p.cubic_to(right, bottom - k, right - k, bottom, right - r, bottom);
    p.line_to(left + r, bottom);
    p.cubic_to(left + k, bottom, left, bottom - k, left, bottom - r);
    p.line_to(left, top + r);
    p.cubic_to(left, top + k, left + k, top, left + r, top);
    p.close();
    p.finish().expect("a box has a shape")
}

fn oval(a: Area) -> Path {
    let r = tiny_skia::Rect::from_xywh(a.x, a.y, a.w, a.h).expect("an oval has a size");
    PathBuilder::from_oval(r).expect("an oval has a shape")
}

pub struct Ink<'a>(pub &'a mut Pixmap);

impl Ink<'_> {
    pub fn fill(&mut self, path: &Path, color: Color, alpha: u8) {
        self.0.fill_path(path, &paint(color, alpha), FillRule::Winding, Transform::identity(), None);
    }
    pub fn stroke(&mut self, path: &Path, color: Color, alpha: u8, stroke: &Stroke) {
        self.0.stroke_path(path, &paint(color, alpha), stroke, Transform::identity(), None);
    }
    pub fn oval(&mut self, a: Area, color: Color, alpha: u8) {
        self.fill(&oval(a), color, alpha);
    }
    /// Part of the outline of an oval, in degrees clockwise from the right.
    fn arc(&mut self, a: Area, from: f32, sweep: f32, color: Color, alpha: u8, stroke: &Stroke) {
        let mut p = PathBuilder::new();
        for i in 0..=24 {
            let angle = (from + sweep * i as f32 / 24.0).to_radians();
            let (x, y) = (a.x + a.w / 2.0 * (1.0 + angle.cos()), a.y + a.h / 2.0 * (1.0 + angle.sin()));
            if i == 0 {
                p.move_to(x, y)
            } else {
                p.line_to(x, y)
            }
        }
        if let Some(path) = p.finish() {
            self.stroke(&path, color, alpha, stroke);
        }
    }
}

pub fn blank(w: i32, h: i32) -> Pixmap {
    Pixmap::new(w.max(1) as u32, h.max(1) as u32).expect("a picture has a size")
}

// ---- Text with emoji ----
/// Text on one line, or an emoji.
enum Piece<'a> {
    Words(String),
    Emoji(&'a str),
}

/// How much of each pixel letters cover.
fn letters(words: &str, font: Font, w: i32, h: i32) -> Vec<u8> {
    let g = Canvas::new(w, h);
    let all = Rect::new(0, 0, w, h);
    g.begin(all);
    g.rect(all, Color(0));
    g.text(words, font, all, Color(0xffffff), Align::Left);
    let part = |c: &u32| ((c >> 16 & 255) + (c >> 8 & 255) + (c & 255)) / 3;
    g.pixels().iter().map(|c| part(c) as u8).collect()
}

/// A name on a soft pill.
pub fn tag(words: &str, s: f32) -> Pixmap {
    // Always the same size, whatever the text size setting says.
    let font = text::font(s, 10.5 - text::css(0.0), 700, Face::Ui, false, "");
    let side = font.height;
    let mut pieces: Vec<Piece> = Vec::new();
    for e in art::elements(words) {
        if art::emoji(e, side).is_some() {
            pieces.push(Piece::Emoji(e));
        } else if let Some(Piece::Words(w)) = pieces.last_mut() {
            w.push_str(e);
        } else {
            pieces.push(Piece::Words(e.into()));
        }
    }
    let width = |p: &Piece| if let Piece::Words(w) = p { text::width(w, font) } else { side };
    let content: i32 = pieces.iter().map(width).sum();
    let h = side + (7.0 * s).ceil() as i32;
    let w = (content + (16.0 * s).ceil() as i32).max(h);
    let mut image = blank(w, h);
    let border = s.max(1.0);
    let pill = round(Area::new(0.0, 0.0, w as f32, h as f32).grown(-border / 2.0), h as f32);
    let mut ink = Ink(&mut image);
    ink.fill(&pill, Color(0xfffdf7), 215);
    ink.stroke(&pill, Color(0x8c7450), 200, &line(border));
    let (mut x, y) = ((w - content) / 2, (h - side) / 2);
    for piece in &pieces {
        let advance = width(piece);
        match piece {
            Piece::Emoji(e) => {
                if let Some(e) = art::emoji(e, side) {
                    let plain = PixmapPaint::default();
                    image.draw_pixmap(x, y, (*e).as_ref(), &plain, Transform::identity(), None);
                }
            }
            Piece::Words(words) => {
                let cover = letters(words, font, advance, side);
                let ink = [0x4a, 0x3a, 0x26];
                for (i, cover) in cover.iter().enumerate().filter(|c| *c.1 > 0) {
                    let at = (y + i as i32 / advance) * w + x + i as i32 % advance;
                    let pixel = &mut image.pixels_mut()[at as usize];
                    let cover = u32::from(*cover);
                    let over = |below: u8, above: u32| ((u32::from(below) * (255 - cover) + above * cover + 127) / 255) as u8;
                    let alpha = over(pixel.alpha(), 255);
                    let [r, g, b] = [(pixel.red(), ink[0]), (pixel.green(), ink[1]), (pixel.blue(), ink[2])]
                        .map(|(below, above)| over(below, above).min(alpha));
                    *pixel = PremultipliedColorU8::from_rgba(r, g, b, alpha).expect("colors within alpha");
                }
            }
        }
        x += advance;
    }
    image
}

/// Writes a message with color emoji into `r`, or only measures it. Returns the size it takes.
pub fn message(words: &str, font: Font, width: i32, on: Option<(&Canvas, (i32, i32), Color)>) -> (i32, i32) {
    let line = font.height + 2;
    let (mut x, mut y, mut most) = (0, 0, 0);
    let (mut run, mut run_width) = (String::new(), 0);
    let flush = |run: &mut String, run_width: &mut i32, x: &mut i32, y: i32| {
        if let (Some((g, at, color)), false) = (on, run.is_empty()) {
            g.text(run, font, Rect::new(at.0 + *x, at.1 + y, *run_width, line), color, Align::Left);
        }
        *x += std::mem::take(run_width);
        run.clear();
    };
    for e in art::elements(words) {
        if e == "\r" {
            continue;
        }
        if e == "\n" {
            flush(&mut run, &mut run_width, &mut x, y);
            most = most.max(x);
            (x, y) = (0, y + line);
            continue;
        }
        let picture: Option<Rc<Pixmap>> = art::emoji(e, line - 1);
        let advance = if picture.is_some() { line } else { text::width(e, font) };
        if picture.is_some() {
            flush(&mut run, &mut run_width, &mut x, y);
        }
        if x + run_width + advance > width && x + run_width > 0 {
            flush(&mut run, &mut run_width, &mut x, y);
            most = most.max(x);
            (x, y) = (0, y + line);
        }
        if let Some(picture) = picture {
            if let Some((g, at, _)) = on {
                g.picture((at.0 + x, at.1 + y), &picture);
            }
            x += line;
        } else {
            run.push_str(e);
            run_width += advance;
        }
    }
    flush(&mut run, &mut run_width, &mut x, y);
    (most.max(x).min(width), y + line)
}

// ---- Things ----
/// A ball of yarn.
pub fn toy(s: f32) -> Pixmap {
    let side = (36.0 * s).round() as i32;
    let mut image = blank(side, side);
    let mut ink = Ink(&mut image);
    let thread = Color(0xd65c78);
    let mut p = PathBuilder::new();
    p.move_to(s, s);
    p.cubic_to(10.0 * s, 4.0 * s, 6.0 * s, 14.0 * s, 15.0 * s, 17.0 * s);
    ink.stroke(&p.finish().expect("a thread"), thread, 220, &line(1.6 * s));
    let ball = Area::new(12.0 * s, 12.0 * s, 20.0 * s, 20.0 * s);
    ink.oval(ball, Color(0xff9eb2), 255);
    let thin = line(1.4 * s);
    let at = |x: f32, y: f32, w: f32, h: f32| Area::new(ball.x + x * s, ball.y + y * s, w * s, h * s);
    ink.arc(at(3.0, 2.0, 14.0, 16.0), 200.0, 140.0, thread, 230, &thin);
    ink.arc(at(2.0, 5.0, 16.0, 12.0), 20.0, 140.0, thread, 230, &thin);
    let mut p = PathBuilder::new();
    p.move_to(ball.x + 5.0 * s, ball.y + 3.0 * s);
    p.line_to(ball.x + 15.0 * s, ball.y + 17.0 * s);
    ink.stroke(&p.finish().expect("a line"), thread, 230, &thin);
    ink.stroke(&oval(ball), thread, 230, &thin);
    image
}

/// A cushion.
pub fn bed(s: f32) -> Pixmap {
    let (w, h) = ((150.0 * s).round(), (42.0 * s).round());
    let mut image = blank(w as i32, h as i32);
    let mut ink = Ink(&mut image);
    let body = Area::new(2.0 * s, 6.0 * s, w - 4.0 * s, h - 8.0 * s);
    ink.oval(Area::new(body.x + 2.0 * s, body.y + 4.0 * s, body.w - 4.0 * s, body.h - 2.0 * s), Color(0x3c2814), 70);
    ink.oval(body, Color(0xd69670), 255);
    let top = Area::new(body.x + 8.0 * s, body.y + 3.0 * s, body.w - 16.0 * s, body.h * 0.62);
    let ends = [(0.0, (255, 226, 196)), (1.0, (245, 196, 160))];
    let stops = ends.map(|(at, (r, g, b))| GradientStop::new(at, tiny_skia::Color::from_rgba8(r, g, b, 255)));
    let (from, to) = (Point::from_xy(0.0, top.y), Point::from_xy(0.0, top.y + top.h));
    if let Some(shader) = LinearGradient::new(from, to, stops.to_vec(), SpreadMode::Pad, Transform::identity()) {
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        ink.0.fill_path(&oval(top), &paint, FillRule::Winding, Transform::identity(), None);
    }
    let width = 1.2 * s;
    let dots = Stroke { dash: StrokeDash::new(vec![width, width], 0.0), ..line(width) };
    ink.stroke(&oval(Area::new(top.x + 4.0 * s, top.y + 3.0 * s, top.w - 8.0 * s, top.h - 6.0 * s)), Color(0xbe7856), 160, &dots);
    ink.stroke(&oval(body), Color(0x966042), 200, &line(width));
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::pt;

    fn colored(image: &Pixmap, test: impl Fn(u8, u8, u8) -> bool) -> usize {
        image.pixels().iter().filter(|p| p.alpha() == 255 && test(p.red(), p.green(), p.blue())).count()
    }

    #[test]
    fn name_tags_have_letters_and_color_emoji() {
        for s in [1.0, 1.5, 2.0] {
            let plain = tag("호두", s);
            let hearts = tag("호두 💚", s);
            assert!(hearts.width() > plain.width() && hearts.height() == plain.height());
            assert!(colored(&plain, |r, g, b| r < 120 && g < 110 && b < 90) > 10, "ink at {s}");
            assert_eq!(colored(&plain, |r, g, _| g > r.saturating_add(40)), 0);
            assert!(colored(&hearts, |r, g, _| g > r.saturating_add(40)) > 10, "a green heart at {s}");
        }
        assert!(tag("", 1.0).width() >= tag("", 1.0).height());
    }

    #[test]
    fn messages_wrap_and_keep_their_size_while_typed() {
        let f = pt(1.0, 11.0, 400, "");
        let words = "오늘 일정이 없다냥";
        assert_eq!(message(words, f, 1000, None).0, text::width(words, f));
        assert!(message("💛\n💛", f, 60, None).1 > message("💛", f, 60, None).1);
        let (w, h) = message("오늘 할 일이 3개 남았어요! 다음은 11:00 회의예요 🐾", f, 120, None);
        assert!(w <= 120 && h >= 3 * (f.height + 2));
        let g = Canvas::new(60, 40);
        g.begin(Rect::new(0, 0, 60, 40));
        g.rect(Rect::new(0, 0, 60, 40), Color(0xffffff));
        message("💛", f, 60, Some((&g, (0, 0), Color(0))));
        assert!(g.pixels().iter().any(|c| c >> 16 & 255 > 160 && c >> 8 & 255 > 100 && c & 255 < 100));
    }

    #[test]
    fn things_have_a_picture() {
        for s in [1.0, 1.25, 2.0] {
            assert!(colored(&toy(s), |_, _, _| true) > 200);
            assert!(colored(&bed(s), |_, _, _| true) > 2000);
        }
    }
}
