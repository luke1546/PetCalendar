//! Icons and other free shapes, written as SVG path data and turned into coverage masks.
use crate::canvas::Mask;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

/// Path data of an icon and the size of the square it is drawn in.
pub fn icon(name: &str) -> (&'static str, f32) {
    let data = match name {
        "repeat" => "M20 7h-5m5 0V2M4 17h5m-5 0v5M20 7a8 8 0 0 0-14-3M4 17a8 8 0 0 0 14 3",
        "flag" => "M5 22V3m0 1c5-4 9 4 14 0v11c-5 4-9-4-14 0",
        "left" => "m14 5-7 7 7 7",
        "right" => "m9 5 7 7-7 7",
        "plus" => "M12 5v14M5 12h14",
        "close" => "m6 6 12 12M18 6 6 18",
        "minimize" => "M5 12h14",
        "maximize" => "M5 5h14v14H5Z",
        "restore" => "M8 8h11v11H8ZM5 16V5h11",
        "search" => "m21 21-5-5M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0Z",
        "bell" => "M18 8a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9ZM10 21h4",
        "settings" => "m9 3 .5-1h5l.5 3 2 1.2 2.8-1 2.5 4.3-2.3 2v2.4l2.3 2-2.5 4.3-2.8-1-2 1.2-.5 3h-5l-.5-3L7 19.2l-2.8 1-2.5-4.3 2.3-2v-2.4l-2.3-2 2.5-4.3 2.8 1L9 5ZM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z",
        "trash" => "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7",
        "chevron" => "m6 9 6 6 6-6",
        "sleep" => "M3 12h8l-8 8h8M11 8h6l-6 6h6M17 3h5l-5 5h5",
        "note" => "M5 3h14v12l-6 6H5ZM13 21v-6h6M8 7h8m-8 4h6",
        "clock" => "M12 7v5l3 2M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z",
        "download" => "M12 3v12m-5-5 5 5 5-5M4 15v5a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-5",
        "upload" => "M12 16V4m-5 5 5-5 5 5M4 15v5a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-5",
        "checkmark" => return ("m3.7 8 2.8 2.8 5.8-5.6", 16.0),
        _ => "M8 2v4m8-4v4M3 10h18M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Zm3 10h2m4 0h2m-8 4h2",
    };
    (data, 24.0)
}

/// A rounded rectangle whose top left corner is at (`at`, `at`).
pub fn round(w: f32, h: f32, radius: f32, at: f32) -> String {
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.01);
    let (sw, sh) = (w - 2.0 * r, h - 2.0 * r);
    format!(
        "M{} {at}h{sw}a{r} {r} 0 0 1 {r} {r}v{sh}a{r} {r} 0 0 1-{r} {r}h{}a{r} {r} 0 0 1-{r}-{r}v{}a{r} {r} 0 0 1 {r}-{r}Z",
        at + r,
        -sw,
        -sh
    )
}

/// Draws a path scaled by `k` with its origin at `origin`, turned around the middle of `size`.
/// `stroke` is the line width and dash length in pixels; without it the path is filled.
pub fn mask(
    data: &str,
    (w, h): (i32, i32),
    origin: (f32, f32),
    size: (f32, f32),
    k: f32,
    degrees: f32,
    stroke: Option<(f32, Option<f32>)>,
) -> Mask {
    let mut pixels = Pixmap::new(w as u32, h as u32).expect("a shape has a size");
    let turn = Transform::from_rotate_at(degrees, origin.0 + size.0 / 2.0, origin.1 + size.1 / 2.0);
    let place = Transform::from_scale(k, k).post_translate(origin.0, origin.1).post_concat(turn);
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    paint.anti_alias = true;
    if let Some(path) = parse(data).and_then(|p| p.transform(place)) {
        match stroke {
            None => pixels.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None),
            Some((width, dash)) => {
                let stroke = Stroke {
                    width,
                    line_cap: if dash.is_some() { LineCap::Butt } else { LineCap::Round },
                    line_join: LineJoin::Round,
                    dash: dash.and_then(|d| StrokeDash::new(vec![d, d / 3.0], 0.0)),
                    ..Stroke::default()
                };
                pixels.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
    }
    Mask { w, h, data: pixels.data().chunks_exact(4).map(|p| p[3]).collect() }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b',')) {
            self.at += 1;
        }
    }
    fn number(&mut self) -> f32 {
        self.skip();
        let start = self.at;
        if matches!(self.bytes.get(self.at), Some(b'-' | b'+')) {
            self.at += 1;
        }
        let mut dot = false;
        while let Some(b) = self.bytes.get(self.at) {
            if !b.is_ascii_digit() && (*b != b'.' || dot) {
                break;
            }
            dot |= *b == b'.';
            self.at += 1;
        }
        std::str::from_utf8(&self.bytes[start..self.at]).unwrap().parse().unwrap_or(0.0)
    }
    /// Arc flags may be written without a space after them.
    fn flag(&mut self) -> bool {
        self.skip();
        self.at += 1;
        self.bytes.get(self.at - 1) == Some(&b'1')
    }
    fn more(&mut self) -> bool {
        self.skip();
        matches!(self.bytes.get(self.at), Some(b'0'..=b'9' | b'-' | b'+' | b'.'))
    }
}

/// Understands M L H V C S A Z, absolute and relative.
fn parse(data: &str) -> Option<Path> {
    let mut r = Reader { bytes: data.as_bytes(), at: 0 };
    let mut path = PathBuilder::new();
    let ((mut x, mut y), mut start, mut control) = ((0f32, 0f32), (0f32, 0f32), None);
    loop {
        r.skip();
        let Some(mut command) = r.bytes.get(r.at).copied() else { break };
        r.at += 1;
        if command.eq_ignore_ascii_case(&b'z') {
            path.close();
            (x, y) = start;
            continue;
        }
        while r.more() {
            let (ox, oy) = if command.is_ascii_lowercase() { (x, y) } else { (0.0, 0.0) };
            let mut next = None;
            match command.to_ascii_uppercase() {
                b'M' => {
                    (x, y) = (r.number() + ox, r.number() + oy);
                    start = (x, y);
                    path.move_to(x, y);
                    // Further points are lines.
                    command = if command == b'm' { b'l' } else { b'L' };
                }
                b'L' => {
                    (x, y) = (r.number() + ox, r.number() + oy);
                    path.line_to(x, y);
                }
                b'H' => {
                    x = r.number() + ox;
                    path.line_to(x, y);
                }
                b'V' => {
                    y = r.number() + oy;
                    path.line_to(x, y);
                }
                c @ (b'C' | b'S') => {
                    let first = if c == b'C' {
                        (r.number() + ox, r.number() + oy)
                    } else {
                        control.map_or((x, y), |(cx, cy)| (2.0 * x - cx, 2.0 * y - cy))
                    };
                    let second = (r.number() + ox, r.number() + oy);
                    (x, y) = (r.number() + ox, r.number() + oy);
                    path.cubic_to(first.0, first.1, second.0, second.1, x, y);
                    next = Some(second);
                }
                b'A' => {
                    let (rx, ry, turn) = (r.number(), r.number(), r.number());
                    let (large, sweep) = (r.flag(), r.flag());
                    let to = (r.number() + ox, r.number() + oy);
                    arc(&mut path, (x, y), to, (rx, ry), turn, large, sweep);
                    (x, y) = to;
                }
                other => unreachable!("path command {}", other as char),
            }
            control = next;
        }
    }
    path.finish()
}

fn arc(path: &mut PathBuilder, from: (f32, f32), to: (f32, f32), radii: (f32, f32), degrees: f32, large: bool, sweep: bool) {
    let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
    let (x0, y0, x1, y1) = (f64::from(from.0), f64::from(from.1), f64::from(to.0), f64::from(to.1));
    let (dx, dy) = ((x0 - x1) / 2.0, (y0 - y1) / 2.0);
    let (px, py) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let (mut rx, mut ry) = (f64::from(radii.0).abs(), f64::from(radii.1).abs());
    if rx == 0.0 || ry == 0.0 || (px == 0.0 && py == 0.0) {
        return path.line_to(to.0, to.1);
    }
    let grow = (px / rx).powi(2) + (py / ry).powi(2);
    if grow > 1.0 {
        rx *= grow.sqrt();
        ry *= grow.sqrt();
    }
    let base = (rx * py).powi(2) + (ry * px).powi(2);
    let k = (((rx * ry).powi(2) - base) / base).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cx, cy) = (k * rx * py / ry, -k * ry * px / rx);
    let (mx, my) = (cos * cx - sin * cy + (x0 + x1) / 2.0, sin * cx + cos * cy + (y0 + y1) / 2.0);
    let begin = ((py - cy) / ry).atan2((px - cx) / rx);
    let mut turn = ((-py - cy) / ry).atan2((-px - cx) / rx) - begin;
    if sweep && turn < 0.0 {
        turn += std::f64::consts::TAU;
    } else if !sweep && turn > 0.0 {
        turn -= std::f64::consts::TAU;
    }
    let parts = (turn.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0);
    let step = turn / parts;
    let pull = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |a: f64, dx: f64, dy: f64| {
        let (x, y) = (rx * (a.cos() + dx), ry * (a.sin() + dy));
        ((mx + x * cos - y * sin) as f32, (my + x * sin + y * cos) as f32)
    };
    for i in 0..parts as i32 {
        let (a, b) = (begin + f64::from(i) * step, begin + f64::from(i + 1) * step);
        let c1 = point(a, -a.sin() * pull, a.cos() * pull);
        let c2 = point(b, b.sin() * pull, -b.cos() * pull);
        let end = point(b, 0.0, 0.0);
        path.cubic_to(c1.0, c1.1, c2.0, c2.1, end.0, end.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circle_of_arcs_is_round_and_centered() {
        let bounds = parse("M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z").unwrap().compute_tight_bounds().unwrap();
        for (got, want) in [(bounds.left(), 3.0), (bounds.top(), 3.0), (bounds.right(), 21.0), (bounds.bottom(), 21.0)] {
            assert!((got - want).abs() < 0.05, "{got} {want}");
        }
    }

    #[test]
    fn every_icon_draws_something() {
        for name in ["repeat", "flag", "left", "search", "bell", "settings", "trash", "sleep", "note", "clock", "calendar"] {
            let (data, view) = icon(name);
            let mask = mask(data, (24, 24), (0.0, 0.0), (24.0, 24.0), 24.0 / view, 0.0, Some((1.8, None)));
            assert!(mask.data.iter().filter(|c| **c > 128).count() > 10, "{name}");
        }
    }
}
