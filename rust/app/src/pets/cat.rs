//! The cat. Its drawings are not played one after the other: a tail that bends, springs, lids and gliding
//! paws bring them to life, worked out anew for every picture. The numbers are places in a drawing of 157
//! pixels. `rust/cat` holds the workshop: the drawings are made there, and the motions can be tried out.
use super::art::Frame;
use super::layer::Picture;
use super::motion::{Motion, Pose, Random};
use crate::canvas::Rect;
use std::cell::RefCell;
use std::f32::consts::PI;

pub const CELL: i32 = 157;
/// The room around a drawing, for the tail and the paws.
const W: usize = 260;
const H: usize = 230;
const OX: i32 = 52;
const OY: i32 = 52;
const GROUND: f32 = 137.0;
/// The middle of the picture, which stands at the place of the pet.
const MIDDLE: f32 = 130.0;
/// The pictures of one step.
const STEPS: usize = 32;
/// How many drawings `cat.png` has. Parts of them follow.
pub const DRAWINGS: usize = 67 + STEPS;
const SITTING: usize = 64;
const WALKING: usize = 65;
const TAPPING: usize = 65 + STEPS;
const PAW: usize = 66 + STEPS;
const SIT_TAIL: usize = DRAWINGS;
const SIT_BODY: usize = DRAWINGS + 1;
const TAP_BODY: usize = DRAWINGS + 2;
const WALK_TAIL: usize = DRAWINGS + 3;
const SEATS: usize = DRAWINGS + 4;

type Point = (f32, f32);
/// Left, top, right, bottom.
type Eye = [i32; 4];
const SIT_EYE: &[Eye] = &[[111, 62, 128, 83]];
const WALK_EYE: &[Eye] = &[[127, 69, 141, 86]];
const LOW_EYE: &[Eye] = &[[111, 95, 127, 115]];
const HELD_EYES: &[Eye] = &[[63, 34, 81, 52], [88, 34, 105, 52]];

/// Something done while sitting: a drawing, for how long, how far it is moved, and where paw and head are.
struct Key {
    drawing: usize,
    time: f32,
    right: f32,
    paw: Point,
    head: Point,
}
const fn key(drawing: usize, time: f32, right: f32, paw: Point, head: Point) -> Key {
    Key { drawing, time, right, paw, head }
}
static KEYS: [Key; 7] = [
    key(20, 0.2, 10.0, (117.0, 98.0), (0.0, 0.0)),
    key(23, 0.2, 12.0, (114.0, 99.0), (-1.0, 6.0)),
    key(21, 0.17, 10.0, (122.0, 95.0), (1.0, 1.0)),
    key(22, 0.24, 10.0, (120.0, 93.0), (-1.0, 4.0)),
    key(60, 0.17, 7.0, (118.0, 98.0), (0.0, 0.0)),
    key(61, 0.2, 7.0, (127.0, 81.0), (0.0, 0.0)),
    key(59, 0.2, 8.0, (130.0, 85.0), (0.0, 0.0)),
];
/// Licking the paw, then rubbing the face.
const GROOM: &[usize] = &[0, 1, 0, 1, 0, 1, 2, 3, 2, 3, 2, 3];
const PETTED: &[usize] = &[4, 5, 4, 6];
/// In the air: a drawing, how steep it is, and the middle of its body.
const AIR: [(usize, f32, Point); 4] =
    [(35, 30.0, (71.0, 82.0)), (36, 6.0, (82.0, 95.0)), (40, -8.0, (82.0, 86.0)), (41, -14.0, (75.0, 86.0))];

/// How long these take before something else comes.
pub const EATING: f64 = 3.3;
pub const STRETCHING: f64 = 2.45;
pub const STALKING: f64 = 1.68;
pub const CATCHING: f64 = 8.0;
pub const ROLLING: f64 = 9.0;
pub const BOXING: f64 = 6.1;
pub const DRINKING: f64 = 7.0;

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let v = ((v - a) / (b - a)).clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// From nothing to all and back within the time it takes.
fn shown(age: f32, whole: f64) -> f32 {
    smooth(0.0, 0.25, age) * (1.0 - smooth(whole as f32 - 0.25, whole as f32, age))
}

// ---- Things to play with ----
/// Where the butterfly is.
fn butterfly(age: f32) -> Point {
    let p = age * PI / 2.0;
    (156.0 + 32.0 * p.cos(), 48.0 + 30.0 * (2.0 * p - PI).cos())
}
/// How far the ball of wool has rolled.
fn wool(age: f32) -> f32 {
    let z = age % 3.0;
    141.0 + 53.0 * smooth(0.55, 1.35, z) * (1.0 - smooth(1.7, 2.85, z))
}
/// How far the box is down.
fn dropped(age: f32) -> f32 {
    smooth(0.0, 0.28, age) * (1.0 - smooth(5.8, 6.1, age))
}
/// How far the cat looks out of its box: it ducks, peeps, pops up, ducks, and is up when the box goes.
fn peeping(age: f32) -> f32 {
    match age {
        a if a < 0.9 => 1.0 - smooth(0.27, 0.42, a),
        a if a < 2.0 => 0.34 * smooth(0.9, 1.1, a),
        a if a < 2.3 => 0.34 * (1.0 - smooth(2.0, 2.2, a)),
        a if a < 4.9 => smooth(2.3, 2.55, a) * (1.0 + 0.12 * ((a - 2.55) * 14.0).sin() * (-(a - 2.3) * 5.0).exp()),
        a if a < 5.4 => 1.0 - smooth(4.9, 5.15, a),
        a => smooth(5.45, 5.7, a),
    }
}

// ---- Drawings ----
type Dot = [f32; 4];
type Rgb = [f32; 3];

fn dot(p: u32) -> Dot {
    p.to_be_bytes().map(f32::from)
}
fn put_back(d: Dot) -> u32 {
    u32::from_be_bytes(d.map(|v| (v + 0.5) as u8))
}

impl Frame {
    fn at(&self, x: i32, y: i32) -> u32 {
        let a = self.area;
        if x < a.x || y < a.y || x >= a.right() || y >= a.bottom() {
            return 0;
        }
        self.pixels[((y - a.y) * a.w + x - a.x) as usize]
    }
    /// The color between four pixels; None where it is empty.
    #[inline]
    fn sample(&self, x: f32, y: f32) -> Option<Dot> {
        let (left, top) = (x.floor(), y.floor());
        let (ix, iy) = (left as i32, top as i32);
        let a = self.area;
        if ix < a.x - 1 || iy < a.y - 1 || ix >= a.right() || iy >= a.bottom() {
            return None;
        }
        let four = if ix >= a.x && iy >= a.y && ix + 1 < a.right() && iy + 1 < a.bottom() {
            let i = ((iy - a.y) * a.w + ix - a.x) as usize;
            let (upper, lower) = (&self.pixels[i..i + 2], &self.pixels[i + a.w as usize..][..2]);
            [upper[0], upper[1], lower[0], lower[1]]
        } else {
            [self.at(ix, iy), self.at(ix + 1, iy), self.at(ix, iy + 1), self.at(ix + 1, iy + 1)]
        };
        if four == [0; 4] {
            return None;
        }
        let (fx, fy) = (x - left, y - top);
        let part = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
        let mut sum = [0.0; 4];
        for (p, part) in four.into_iter().zip(part) {
            for (sum, v) in sum.iter_mut().zip(dot(p)) {
                *sum += v * part;
            }
        }
        (sum[0] > 1.0).then_some(sum)
    }
    /// The part of a drawing where `keep` is true.
    fn only(&self, keep: impl Fn(i32, i32) -> bool) -> Frame {
        let a = self.area;
        let place = |i: usize| (a.x + i as i32 % a.w, a.y + i as i32 / a.w);
        let pixels = self.pixels.iter().enumerate().map(|(i, p)| if keep(place(i).0, place(i).1) { *p } else { 0 }).collect();
        Frame { area: a, pixels }
    }
    /// The same with its lids closed that far: over both eyes at once.
    fn blink(&self, eyes: &[Eye], shut: f32) -> Frame {
        let mut to = Frame { area: self.area, pixels: self.pixels.clone() };
        let a = self.area;
        for &[l, t, r, b] in eyes {
            let (middle, center) = (mix(t as f32, b as f32, 0.62), (l + r) as f32 / 2.0);
            for y in t..=b {
                let (from, until) = (dot(self.at(l, y)), dot(self.at(r, y)));
                for x in l + 1..r {
                    let part = (x - l) as f32 / (r - l) as f32;
                    let mut c: Dot = std::array::from_fn(|i| mix(from[i], until[i], part));
                    if shut < 0.85 {
                        let sy = middle + (y as f32 - middle) / (1.0 - shut);
                        if sy >= t as f32 && sy <= b as f32 {
                            c = self.sample(x as f32, sy).unwrap_or(c);
                        }
                    } else {
                        let u = (x as f32 - center) / ((r - l) as f32 / 2.0 - 1.5);
                        let line = middle + 2.6 * (1.0 - u * u) - 1.0;
                        if u.abs() <= 1.0 && (y as f32 - line).abs() < 1.3 {
                            c = [c[0], 38.0, 14.0, 10.0];
                        }
                    }
                    if x >= a.x && x < a.right() && y >= a.y && y < a.bottom() {
                        to.pixels[((y - a.y) * a.w + x - a.x) as usize] = put_back(c);
                    }
                }
            }
        }
        to
    }
}

/// Cuts the drawings into the parts that move by themselves.
pub fn parts(drawings: &mut Vec<Frame>) {
    let body = |x: i32, y: i32| x >= 60 || y <= 60;
    let mut more = vec![
        drawings[0].only(|x, y| x < 61 && y > 60 && y < 129),
        drawings[SITTING].only(body),
        drawings[TAPPING].only(body),
        drawings[11].only(|x, y| x + y < 131 && x < 58),
    ];
    for k in &KEYS {
        more.push(drawings[k.drawing].only(|x, y| y < 60 || x >= if y < 92 { 53 } else { 60 - k.right as i32 }));
    }
    drawings.append(&mut more);
}

// ---- Drawing ----
struct Paper(Vec<Dot>);

impl Paper {
    fn over(&mut self, x: i32, y: i32, c: Dot) {
        let (x, y) = (x + OX, y + OY);
        if x < 0 || y < 0 || x >= W as i32 || y >= H as i32 {
            return;
        }
        let to = &mut self.0[y as usize * W + x as usize];
        let rest = 1.0 - c[0] / 255.0;
        for (to, c) in to.iter_mut().zip(c) {
            *to = c + *to * rest;
        }
    }
    /// Draws within left, top, right and bottom. `back` tells where a drawn point comes from.
    fn warp(&mut self, from: &Frame, [left, top, right, bottom]: [i32; 4], back: impl Fn(f32, f32) -> Point) {
        for y in top.max(-OY)..bottom.min(H as i32 - OY) {
            for x in left.max(-OX)..right.min(W as i32 - OX) {
                let (sx, sy) = back(x as f32, y as f32);
                if let Some(c) = from.sample(sx, sy) {
                    self.over(x, y, c);
                }
            }
        }
    }
    /// Draws along a line that bends: every pixel keeps its place along and beside it.
    fn bend(&mut self, from: &Frame, line: &Spine, base: Point, bend: impl Fn(f32) -> f32, reach: f32) {
        let (old, new) = (line.lay(line.base, |_| 0.0), line.lay(base, bend));
        let edge = |pick: fn(&Point) -> f32, start: f32, better: fn(f32, f32) -> f32| new.points.iter().map(pick).fold(start, better);
        let area = [
            (edge(|p| p.0, 1e9, f32::min) - reach).floor() as i32,
            (edge(|p| p.1, 1e9, f32::min) - reach).floor() as i32,
            (edge(|p| p.0, -1e9, f32::max) + reach).ceil() as i32,
            (edge(|p| p.1, -1e9, f32::max) + reach).ceil() as i32,
        ];
        let last = line.angles.len() - 1;
        // How far a point is from one piece, squared, and where along it. The first and the last go on forever.
        let near = |i: usize, x: f32, y: f32| {
            let (a, b) = (new.points[i], new.points[i + 1]);
            let d = (b.0 - a.0, b.1 - a.1);
            let mut t = ((x - a.0) * d.0 + (y - a.1) * d.1) / (line.step * line.step);
            if i > 0 {
                t = t.max(0.0);
            }
            if i < last {
                t = t.min(1.0);
            }
            ((a.0 + d.0 * t - x).powi(2) + (a.1 + d.1 * t - y).powi(2), t)
        };
        let source = |x: f32, y: f32, pieces: &[(usize, f32)]| {
            let (mut best, mut part, mut along) = (1e9, 0, 0.0);
            for (i, _) in pieces {
                let (far, t) = near(*i, x, y);
                if far < best {
                    (best, part, along) = (far, *i, t);
                }
            }
            if best > reach * reach || along < -reach / line.step || along > 1.0 + reach / line.step {
                return (-9.0, -9.0);
            }
            let place = |l: &Laid| {
                let (a, b, c) = (l.points[part], l.points[part + 1], along.clamp(0.0, 1.0));
                ((mix(a.0, b.0, along), mix(a.1, b.1, along)), mix(l.turns[part], l.turns[part + 1], c).sin_cos())
            };
            let ((nx, ny), (sin, cos)) = place(&new);
            let beside = -(x - nx) * sin + (y - ny) * cos;
            let ((ox, oy), (sin, cos)) = place(&old);
            (ox - sin * beside, oy + cos * beside)
        };
        // Square by square, looking only at the pieces that can be the nearest somewhere in it.
        const SIDE: i32 = 8;
        let half = SIDE as f32 / 2.0;
        let corner = half * 1.42 + 0.1;
        let mut pieces: Vec<(usize, f32)> = Vec::with_capacity(last + 1);
        for top in (area[1]..area[3]).step_by(SIDE as usize) {
            for left in (area[0]..area[2]).step_by(SIDE as usize) {
                let (x, y) = (left as f32 + half, top as f32 + half);
                pieces.clear();
                pieces.extend((0..=last).map(|i| (i, near(i, x, y).0.sqrt())));
                let nearest = pieces.iter().fold(f32::MAX, |n, p| n.min(p.1));
                if nearest > reach + corner {
                    continue;
                }
                pieces.retain(|p| p.1 <= nearest + 2.0 * corner);
                let square = [left, top, (left + SIDE).min(area[2]), (top + SIDE).min(area[3])];
                self.warp(from, square, |x, y| source(x, y, &pieces));
            }
        }
    }
    /// An oval, with a line around it of some color and width. `color` gets the place in it, from -1 to 1.
    fn blob(&mut self, at: Point, r: Point, line: Option<(Rgb, f32)>, turn: f32, show: f32, color: impl Fn(f32, f32) -> Rgb) {
        let (reach, (sin, cos)) = (r.0.max(r.1).ceil() as i32 + 2, turn.sin_cos());
        for y in at.1 as i32 - reach..=at.1 as i32 + reach {
            for x in at.0 as i32 - reach..=at.0 as i32 + reach {
                let (dx, dy) = (x as f32 - at.0, y as f32 - at.1);
                let (u, v) = ((dx * cos + dy * sin) / r.0, (dy * cos - dx * sin) / r.1);
                let far = (u.hypot(v) - 1.0) * r.0.min(r.1);
                let alpha = (0.5 - far).clamp(0.0, 1.0) * show;
                if alpha > 0.0 {
                    let mut c = color(u, v);
                    if let Some((line, width)) = line {
                        let part = (far + width + 0.5).clamp(0.0, 1.0);
                        c = std::array::from_fn(|i| mix(c[i], line[i], part));
                    }
                    self.over(x, y, [255.0 * alpha, c[0] * alpha, c[1] * alpha, c[2] * alpha]);
                }
            }
        }
    }
    /// Fills what has a color within left, top, right and bottom.
    fn block(&mut self, [left, top, right, bottom]: [i32; 4], show: f32, color: impl Fn(f32, f32) -> Option<Rgb>) {
        for y in top..bottom {
            for x in left..right {
                if let Some(c) = color(x as f32, y as f32) {
                    self.over(x, y, [255.0 * show, c[0] * show, c[1] * show, c[2] * show]);
                }
            }
        }
    }
    fn butterfly(&mut self, (x, y): Point, age: f32, show: f32) {
        const LINE: Option<(Rgb, f32)> = Some(([42.0, 52.0, 110.0], 1.3));
        const THIN: Option<(Rgb, f32)> = Some(([42.0, 52.0, 110.0], 1.2));
        let f = 0.25 + 0.75 * (age * 17.0).sin().abs();
        for side in [-1.0, 1.0] {
            self.blob((x + side * 4.6 * f, y - 3.0), (5.4 * f, 5.6), LINE, -side * 0.4, show, |_, _| [92.0, 132.0, 222.0]);
        }
        for side in [-1.0, 1.0] {
            self.blob((x + side * 3.4 * f, y + 3.6), (3.8 * f, 3.8), THIN, 0.0, show, |_, _| [158.0, 190.0, 246.0]);
        }
        self.blob((x, y), (1.3, 5.4), None, 0.0, show, |_, _| [50.0, 36.0, 40.0]);
    }
    fn wool(&mut self, x: f32, show: f32) {
        // The thread it leaves behind.
        for i in 0..((x - 145.0) / 0.8).max(0.0) as i32 {
            let at = 141.0 + i as f32 * 0.8;
            self.blob((at, 135.2 + (at * 0.35).sin() * 0.8), (1.0, 1.0), None, 0.0, show, |_, _| [196.0, 58.0, 84.0]);
        }
        let (sin, cos) = ((x - 141.0) / 9.5).sin_cos();
        self.blob((x, 127.0), (9.8, 9.8), Some(([96.0, 24.0, 44.0], 1.8)), 0.0, show, |x, y| {
            let (u, v) = (x * cos + y * sin, y * cos - x * sin);
            if ((u * u * 0.6 + v) * 13.0).sin() > 0.72 || ((v * v * 0.5 - u) * 12.0).sin() > 0.86 {
                [176.0, 44.0, 72.0]
            } else if y < -0.35 {
                [250.0, 128.0, 146.0]
            } else {
                [232.0, 88.0, 112.0]
            }
        });
    }
    /// A box of cardboard in front of the cat.
    fn carton(&mut self, down: f32, shake: f32) {
        const LINE: Rgb = [92.0, 58.0, 32.0];
        let (show, up) = (smooth(0.0, 0.5, down), ((1.0 - down) * 95.0).round());
        let (top, bottom) = (95.0 - up, 137.0 - up);
        self.block([53, top as i32, 144, bottom as i32], show, |x, y| {
            let x = x - shake;
            Some(match x {
                x if !(54.0..142.0).contains(&x) => return None,
                x if x < 56.0 || x >= 140.0 || y < top + 2.0 || y >= bottom - 2.0 => LINE,
                x if (x - 98.0).abs() < 6.0 && y < top + 18.0 => [232.0, 206.0, 158.0],
                _ if y < top + 7.0 => [176.0, 126.0, 76.0],
                x if x > 126.0 => [188.0, 138.0, 86.0],
                _ => [206.0, 156.0, 100.0],
            })
        });
        // Its two open flaps.
        for side in [-1.0, 1.0] {
            self.block([30, top as i32 - 2, 166, top as i32 + 14], show, |x, y| {
                let q = (x - shake - 98.0) * side - 43.0;
                let c = y - top - q * 0.5;
                if !(0.0..=17.0).contains(&q) || !(0.0..=5.5).contains(&c) {
                    None
                } else if !(1.4..=4.2).contains(&c) || q > 15.6 {
                    Some(LINE)
                } else {
                    Some([222.0, 176.0, 120.0])
                }
            });
        }
    }
    /// A biscuit, with a piece gone for every bite.
    fn biscuit(&mut self, cx: i32, cy: i32, bites: i32) {
        const CHIPS: [Point; 4] = [(2.5, -3.0), (4.0, 2.5), (-1.0, 3.5), (-3.5, -1.0)];
        if bites > 2 {
            return;
        }
        for iy in -9..=9 {
            for ix in -9..=9 {
                let (x, y) = (ix as f32, iy as f32);
                let mut far = x.hypot(y) - 8.0;
                if bites > 0 {
                    far = far.max(if bites > 1 { 8.0 - (x + 5.0).hypot(y + 4.0) } else { 6.0 - (x + 7.0).hypot(y + 6.0) });
                }
                let alpha = (0.5 - far).clamp(0.0, 1.0);
                if alpha <= 0.0 {
                    continue;
                }
                let [r, g, b] = if far + 1.7 > 0.0 {
                    [62.0, 32.0, 18.0]
                } else if CHIPS.iter().any(|p| (x - p.0).hypot(y - p.1) < 1.4) {
                    [110.0, 58.0, 30.0]
                } else if iy < -2 {
                    [232.0, 178.0, 104.0]
                } else {
                    [214.0, 152.0, 80.0]
                };
                self.over(cx + ix, cy + iy, [255.0 * alpha, r * alpha, g * alpha, b * alpha]);
            }
        }
    }
}

/// A line through a part that bends, in short pieces of the same length.
struct Spine {
    base: Point,
    angles: Vec<f32>,
    step: f32,
}
struct Laid {
    points: Vec<Point>,
    turns: Vec<f32>,
}

impl Spine {
    fn new(points: &[Point]) -> Spine {
        const N: usize = 28;
        let mut lengths = vec![0.0];
        for p in points.windows(2) {
            lengths.push(lengths[lengths.len() - 1] + (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1));
        }
        let total = lengths[lengths.len() - 1];
        let at = |i: usize| {
            let l = total * i as f32 / N as f32;
            let k = (1..points.len() - 1).find(|k| lengths[*k] >= l).unwrap_or(points.len() - 1);
            let t = (l - lengths[k - 1]) / (lengths[k] - lengths[k - 1]);
            (mix(points[k - 1].0, points[k].0, t), mix(points[k - 1].1, points[k].1, t))
        };
        let line: Vec<Point> = (0..=N).map(at).collect();
        let mut angles: Vec<f32> = line.windows(2).map(|p| (p[1].1 - p[0].1).atan2(p[1].0 - p[0].0)).collect();
        for i in 1..N {
            while angles[i] - angles[i - 1] > PI {
                angles[i] -= 2.0 * PI;
            }
            while angles[i] - angles[i - 1] < -PI {
                angles[i] += 2.0 * PI;
            }
        }
        for _ in 0..4 {
            angles = (0..N).map(|i| (angles[i.saturating_sub(1)] + 2.0 * angles[i] + angles[(i + 1).min(N - 1)]) / 4.0).collect();
        }
        Spine { base: points[0], angles, step: total / N as f32 }
    }
    fn lay(&self, base: Point, bend: impl Fn(f32) -> f32) -> Laid {
        let n = self.angles.len();
        let angles: Vec<f32> = self.angles.iter().enumerate().map(|(i, a)| a + bend((i as f32 + 0.5) / n as f32)).collect();
        let mut points = vec![base];
        for (i, a) in angles.iter().enumerate() {
            points.push((points[i].0 + a.cos() * self.step, points[i].1 + a.sin() * self.step));
        }
        let turns = (0..=n).map(|i| (angles[i.saturating_sub(1)] + angles[i.min(n - 1)]) / 2.0).collect();
        Laid { points, turns }
    }
}

// ---- Springs ----
#[derive(Clone, Copy)]
struct Spring {
    pull: f32,
    brake: f32,
    x: f32,
    v: f32,
}
const fn spring(pull: f32, brake: f32) -> Spring {
    Spring { pull, brake, x: 0.0, v: 0.0 }
}
impl Spring {
    fn step(&mut self, dt: f32, to: f32) -> f32 {
        self.v += ((to - self.x) * self.pull - self.v * self.brake) * dt;
        self.x += self.v * dt;
        self.x
    }
}
/// Joints from the root to the tip, each dragged along by the one before.
struct Chain {
    joints: Vec<Spring>,
    pull: f32,
}
impl Chain {
    fn step(&mut self, dt: f32, want: impl Fn(f32) -> f32, kick: f32) {
        let (mut before, n) = (0.0, self.joints.len() as f32);
        for (i, s) in self.joints.iter_mut().enumerate() {
            let u = (i + 1) as f32 / n;
            s.v += ((before - s.x) * self.pull + kick * u) * dt;
            before = s.step(dt, want(u));
        }
    }
    fn at(&self, u: f32) -> f32 {
        let f = u * self.joints.len() as f32;
        let i = f as usize;
        let before = if i > 0 { self.joints[i - 1].x } else { 0.0 };
        mix(before, self.joints[i.min(self.joints.len() - 1)].x, f - i as f32)
    }
}

// ---- The cat ----
pub struct Rig {
    random: Random,
    time: f32,
    pose: Pose,
    age: f32,
    /// A drawing between two poses, and for how much longer.
    between: Option<(usize, f32)>,
    /// Let go just now, still as it was held.
    dropped: bool,
    gait: f32,
    /// Pixels on the screen for one of a drawing.
    k: f32,
    place: Option<f32>,
    vx: f32,
    vy: f32,
    pitch: f32,
    shut: f32,
    next_blink: f32,
    blink_at: f32,
    next_ear: f32,
    far_ear: bool,
    look: f32,
    next_look: f32,
    /// Where the pointer is, when it looks there.
    watch: Option<f32>,
    pointer: ((i32, i32), f32),
    ear: Spring,
    squash: Spring,
    head: Spring,
    nod: Spring,
    tail: Chain,
    hang: Chain,
    sit_spine: Spine,
    walk_spine: Spine,
    hang_spine: Spine,
}

fn sits(p: Pose) -> bool {
    matches!(p, Pose::Idle | Pose::Tap | Pose::Doze | Pose::Groom | Pose::Pet | Pose::Catch | Pose::Roll | Pose::Box)
}
fn low(p: Pose) -> bool {
    matches!(p, Pose::Loaf | Pose::Knead | Pose::Eat | Pose::Drink)
}
fn walks(p: Pose) -> bool {
    matches!(p, Pose::Walk | Pose::Sneak)
}
fn calm(p: Pose) -> bool {
    sits(p) || low(p) || walks(p) || p == Pose::Sleep
}

impl Rig {
    pub fn new(seed: u64) -> Rig {
        Rig {
            random: Random::new(seed),
            time: 0.0,
            pose: Pose::Idle,
            age: 0.0,
            between: None,
            dropped: false,
            gait: 0.0,
            k: 0.5,
            place: None,
            vx: 0.0,
            vy: 0.0,
            pitch: 0.0,
            shut: 0.0,
            next_blink: 1.2,
            blink_at: -9.0,
            next_ear: 2.0,
            far_ear: false,
            look: 0.0,
            next_look: 2.0,
            watch: None,
            pointer: ((0, 0), -9.0),
            ear: spring(420.0, 16.0),
            squash: spring(330.0, 17.0),
            head: spring(90.0, 11.0),
            nod: spring(70.0, 10.0),
            tail: Chain { joints: vec![spring(46.0, 6.5); 6], pull: 60.0 },
            hang: Chain { joints: vec![spring(60.0, 4.2); 5], pull: 70.0 },
            sit_spine: Spine::new(&[(63.0, 121.0), (56.0, 118.0), (49.0, 112.0), (43.0, 102.0), (41.0, 90.0), (43.0, 80.0), (48.0, 72.0)]),
            walk_spine: Spine::new(&[(53.0, 75.0), (46.0, 67.0), (43.0, 58.0), (42.0, 48.0), (41.0, 39.0), (35.0, 33.0), (29.0, 33.0)]),
            hang_spine: Spine::new(&[(78.0, 42.0), (78.0, 64.0), (78.0, 86.0), (78.0, 108.0), (78.0, 137.0)]),
        }
    }
    fn part(&mut self) -> f32 {
        self.random.part() as f32
    }

    fn change(&mut self, to: Pose) {
        let from = std::mem::replace(&mut self.pose, to);
        self.age = 0.0;
        self.between = None;
        if calm(from) && calm(to) {
            self.squash.v -= if sits(from) && sits(to) || walks(from) && walks(to) { 0.5 } else { 1.1 };
            // A drawing that belongs between the two.
            self.between = match (from, to) {
                (_, Pose::Sleep) => Some((45, 0.18)),
                (Pose::Sleep, _) => Some((33, 0.18)),
                _ if sits(from) && sits(to) || walks(from) && walks(to) || low(from) || low(to) => None,
                _ => Some((47, 0.13)),
            };
        }
        self.dropped = from == Pose::Held && to == Pose::Fall;
        match to {
            Pose::Rise => self.pitch = 30.0,
            Pose::Fall if from != Pose::Rise => self.pitch = -8.0,
            Pose::Land => {
                let hit = (self.vy / 720.0).clamp(0.15, 1.0);
                self.squash.v = -4.0 * hit;
                self.tail.joints.iter_mut().enumerate().for_each(|(i, s)| s.v += hit * i as f32 * 0.9);
            }
            _ => {}
        }
    }

    /// Looks at the pointer when it moves nearby. True when the cat has to turn around for it.
    pub fn notice(&mut self, m: &Motion, at: (i32, i32)) -> bool {
        if self.pointer.0 != at {
            self.pointer = (at, self.time);
        }
        self.watch = None;
        if m.pose != Pose::Idle || self.time - self.pointer.1 > 1.5 {
            return false;
        }
        let (dx, up) = ((f64::from(at.0) - m.x) as f32 / self.k, (m.y - f64::from(at.1)) as f32 / self.k - 95.0);
        if dx.hypot(up) > 560.0 {
            return false;
        }
        self.watch = Some((-up.atan2(dx.abs().max(56.0))).clamp(-0.27, 0.17));
        dx * (m.direction as f32) < -40.0
    }

    /// Lives on for `dt` seconds beside the pet's own motion.
    pub fn step(&mut self, m: &Motion, dt: f64, k: f32) {
        self.k = k;
        if self.pose != m.pose {
            self.change(m.pose);
        }
        let mut left = (dt as f32).min(0.25);
        while left > 1e-5 {
            let step = left.min(1.0 / 240.0);
            self.moment(m, step);
            left -= step;
        }
    }
    fn moment(&mut self, m: &Motion, dt: f32) {
        self.time += dt;
        self.age += dt;
        let (t, old) = (self.time, self.vx);
        // A held cat has no speed of its own: it follows the hand.
        if self.pose == Pose::Held {
            let to = (m.x / f64::from(self.k)) as f32;
            let place = self.place.unwrap_or(to);
            let next = mix(place, to, 1.0 - (-28.0 * dt).exp());
            self.vx = mix(self.vx, (next - place) / dt, 0.35);
            self.place = Some(next);
        } else {
            (self.vx, self.place) = (m.vx as f32 / self.k, None);
        }
        self.vy = m.vy as f32 / self.k;
        let push = ((self.vx - old) / dt * 1.25).clamp(-9000.0, 9000.0) * m.direction as f32;

        if let Some((_, left)) = &mut self.between {
            *left -= dt;
            if *left <= 0.0 {
                self.between = None;
            }
        }
        if matches!(self.pose, Pose::Rise | Pose::Fall) {
            let to = (-self.vy / 8.8).clamp(-16.0, 32.0);
            self.pitch += (to - self.pitch) * (1.0 - (-14.0 * dt).exp());
        }
        if t > self.next_blink {
            self.blink_at = t;
            self.next_blink = t + if self.part() < 0.18 { 0.32 } else { 2.2 + self.part() * 3.6 };
        }
        self.shut = match t - self.blink_at {
            b if b < 0.07 => b / 0.07,
            b if b < 0.12 => 1.0,
            b if b < 0.24 => 1.0 - (b - 0.12) / 0.12,
            _ => 0.0,
        };
        // Dozing: the eyes close, the head sinks, and it wakes with a start.
        let (z, dozing) = (self.age % 3.4, self.pose == Pose::Doze);
        if dozing {
            self.shut = self.shut.max(smooth(0.2, 1.5, z) * (1.0 - smooth(2.62, 2.7, z)));
            if z >= 2.65 && z - dt < 2.65 {
                self.head.v -= 2.2;
                self.squash.v += 0.5;
            }
        }
        if t > self.next_ear {
            self.ear.v += 9.0;
            self.far_ear = self.part() < 0.5;
            self.next_ear = t + 2.0 + self.part() * 5.0;
        }
        if t > self.next_look {
            self.look = (self.part() - 0.5) * 0.13;
            self.next_look = t + 1.5 + self.part() * 3.0;
        }
        let head = match self.pose {
            Pose::Idle => self.watch.unwrap_or(self.look),
            Pose::Knead => 0.07,
            Pose::Catch => {
                let (x, y) = butterfly(self.age);
                (y - 78.0).atan2((x - 104.0).max(30.0)).clamp(-0.27, 0.17)
            }
            Pose::Roll => 0.17 - 0.1 * smooth(150.0, 194.0, wool(self.age)),
            Pose::Box if self.age > 2.9 && self.age < 4.6 => 0.13 * ((self.age - 2.9) * 3.7).sin(),
            Pose::Doze if z < 2.65 => 0.2 * smooth(0.5, 2.5, z),
            Pose::Doze => -0.07 * (1.0 - smooth(2.8, 3.3, z)),
            _ => 0.0,
        };
        self.ear.step(dt, 0.0);
        self.squash.step(dt, 0.0);
        self.head.step(dt, head);
        let walking = walks(self.pose);
        if walking {
            // The paws keep to the ground; only behind the toy the steps get longer.
            self.gait = (self.gait + (self.vx.abs() / 43.3).min(2.8) * dt).fract();
        }
        let quiet = 0.55 + 0.45 * (t * 0.43).sin() * (t * 0.29 + 1.0).sin();
        let gait = self.gait * 2.0 * PI;
        let sway = |u: f32| {
            if walking {
                0.2 * u.powf(1.3) * (gait - u * 2.2).sin()
            } else {
                (0.34 * quiet + 0.08) * u.powf(1.5) * (t * 2.0 - u * 2.4).sin()
            }
        };
        self.tail.step(dt, sway, (-push * 0.02).clamp(-14.0, 14.0));
        self.hang.step(dt, |u| 0.05 * u * (t * 2.6 - u).sin(), (push * 0.022).clamp(-60.0, 60.0));
        self.nod.step(dt, if walking { (gait * 2.0).sin() * 1.5 } else { 0.0 });
    }

    /// The least empty rows above the head while it stands, in pixels of the screen.
    pub fn height(k: f32) -> i32 {
        ((GROUND - 29.0) * k).round() as i32
    }
    /// Draws it into a picture that belongs at the returned distance from its place.
    pub fn draw(&self, drawings: &[Frame], direction: i32, picture: Option<Picture>) -> (Picture, (i32, i32)) {
        thread_local! {
            static PAPER: RefCell<Paper> = RefCell::new(Paper(vec![[0.0; 4]; W * H]));
        }
        let (w, h) = ((W as f32 * self.k / 2.0).ceil() as i32 * 2, (H as f32 * self.k).ceil() as i32);
        let mut picture = picture.filter(|p| (p.w, p.h) == (w, h)).unwrap_or_else(|| Picture::new(w, h));
        PAPER.with_borrow_mut(|paper| {
            paper.0.fill([0.0; 4]);
            self.paint(paper, drawings);
            shrink(&paper.0, picture.pixels(), (w as usize, h as usize), self.k, direction < 0);
        });
        (picture, (-w / 2, -((GROUND + OY as f32) * self.k).round() as i32))
    }

    fn paint(&self, out: &mut Paper, drawings: &[Frame]) {
        const ALL: [i32; 4] = [-10, -20, CELL + 10, CELL + 4];
        let (t, a) = (self.time, self.age);
        if self.pose == Pose::Held || self.dropped && a < 0.09 {
            let held = drawings[48].blink_if(HELD_EYES, self.shut);
            let bend = |u| smooth(0.12, 0.5, u) * self.hang.at(u);
            return out.bend(held.as_ref().unwrap_or(&drawings[48]), &self.hang_spine, (78.0, 42.0), bend, 64.0);
        }
        let press = self.squash.x.clamp(-0.28, 0.2);
        let (tall, wide) = (1.0 + press, 1.0 - press * 0.6);
        let mut still = |n: usize| out.warp(&drawings[n], ALL, |x, y| (78.0 + (x - 78.0) / wide, GROUND - (GROUND - y) / tall));
        if let Some((n, _)) = self.between {
            return still(n);
        }
        match self.pose {
            Pose::Crouch => still(match a {
                a if a < 0.07 => 33,
                a if a < 0.2 => 32,
                _ => 34,
            }),
            Pose::Land => still(match a {
                a if a < 0.08 => 44,
                a if a < 0.19 => 45,
                _ => 47,
            }),
            Pose::Rise | Pose::Fall => {
                let off = |d: &&(usize, f32, Point)| (d.1 - self.pitch).abs();
                let best = AIR.iter().min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(&AIR[0]);
                let (sin, cos) = ((self.pitch - best.1) * PI / 180.0).sin_cos();
                let middle = best.2;
                out.warp(&drawings[best.0], [-20, -20, CELL + 20, CELL + 15], |x, y| {
                    let (x, y) = (x - 78.0, y - 86.0);
                    (middle.0 + x * cos - y * sin, middle.1 + x * sin + y * cos)
                });
            }
            // The back goes up slowly, trembles, and comes down.
            Pose::Stretch if a < 0.22 => still(45),
            Pose::Stretch if a > 2.3 => still(47),
            Pose::Stretch => {
                let up = smooth(0.22, 1.1, a) * (1.0 - smooth(1.8, 2.3, a));
                let shake = if a > 1.0 && a < 1.7 { (a * 70.0).sin() * 0.35 } else { 0.0 };
                out.warp(&drawings[44], ALL, |x, y| {
                    let h = ((GROUND - y) / 90.0).clamp(0.0, 1.0);
                    let high = mix(1.0, 0.88 + 0.2 * up, smooth(0.0, 0.35, h));
                    (78.0 + (x - 78.0) / (1.05 - 0.08 * up) + shake * h, GROUND - (GROUND - y) / high)
                });
            }
            // The rump wiggles twice, then it is off.
            Pose::Stalk if a > 1.62 => still(34),
            Pose::Stalk => {
                let once = |from: f32, to: f32| smooth(from, from + 0.1, a) * (1.0 - smooth(to, to + 0.1, a));
                let d = 3.4 * (once(0.35, 0.8) + once(1.02, 1.5)) * (a * 25.0).sin();
                let down = 1.0 - 0.09 * smooth(0.0, 0.3, a);
                out.warp(&drawings[33], ALL, |x, y| {
                    let h = smooth(4.0, 32.0, GROUND - y);
                    let lift = d.abs() * 0.35 * h * (1.0 - smooth(60.0, 95.0, x));
                    (x - d * h * (1.0 - smooth(66.0, 104.0, x)), GROUND - (GROUND - y) / down - lift)
                });
            }
            Pose::Loaf => {
                let (b, e, wave) = (0.5 + 0.5 * (t * 1.9).sin(), self.ear.x * 4.0, 3.2 * (t * 1.3).sin());
                let shut = drawings[33].blink_if(LOW_EYE, self.shut);
                out.warp(shut.as_ref().unwrap_or(&drawings[33]), ALL, |x, y| {
                    let (h, tail) = (GROUND - y, 1.0 - smooth(40.0, 50.0, x));
                    let ear = smooth(100.0, 106.0, x) * (1.0 - smooth(70.0, 84.0, y));
                    let waved = if tail > 0.0 { wave * (h / 70.0).clamp(0.0, 1.0).powf(1.5) * tail } else { 0.0 };
                    (78.0 + (x - 78.0) / wide - waved + e * ear, GROUND - h / (tall * mix(1.0, 1.0 + 0.03 * b, 1.0 - tail)))
                });
            }
            Pose::Eat => self.eat(out, drawings, tall, wide),
            Pose::Groom => self.act(out, drawings, GROOM, tall, wide),
            Pose::Pet => self.act(out, drawings, PETTED, tall, wide),
            Pose::Sleep => {
                let up = (1.0 + 0.045 * (0.5 + 0.5 * (t * 1.7).sin())) * tall;
                out.warp(&drawings[28], ALL, |x, y| {
                    (78.0 + (x - 78.0) / wide, GROUND - (GROUND - y) / mix(tall, up, 1.0 - smooth(96.0, 112.0, x)))
                });
            }
            Pose::Drink => self.drink(out, drawings, tall, wide),
            Pose::Walk | Pose::Sneak => self.walk(out, drawings, tall, wide),
            Pose::Idle | Pose::Knead | Pose::Tap | Pose::Doze | Pose::Catch | Pose::Roll | Pose::Box | Pose::Held => {
                self.sit(out, drawings, tall, wide)
            }
        }
    }

    /// How steep the near paw is held while it does something, in degrees.
    fn paw(&self) -> Option<f32> {
        let a = self.age;
        match self.pose {
            // Two taps and a short wait, again and again.
            Pose::Tap => {
                let z = a % 1.5;
                let hit = |at: f32| smooth(at, at + 0.1, z) * (1.0 - smooth(at + 0.12, at + 0.3, z));
                Some(mix(48.0, 13.0, smooth(0.0, 0.2, a)) + 22.0 * (hit(0.3) + hit(0.62)))
            }
            Pose::Catch => {
                let z = a % 2.0;
                let snatch = 14.0 * smooth(0.88, 0.96, z) * (1.0 - smooth(1.0, 1.12, z));
                (z > 0.55 && z < 1.5).then(|| mix(78.0, 20.0, smooth(0.55, 0.8, z)) - snatch + 58.0 * smooth(1.2, 1.5, z))
            }
            Pose::Roll => match a % 3.0 {
                z if z < 0.42 => Some(mix(80.0, 34.0, smooth(0.05, 0.3, z))),
                z if z < 1.0 => Some(mix(34.0, 72.0, smooth(0.42, 0.55, z)) + 8.0 * smooth(0.7, 0.95, z)),
                _ => None,
            },
            _ => None,
        }
    }

    fn sit(&self, out: &mut Paper, drawings: &[Frame], tall: f32, wide: f32) {
        let knead = self.pose == Pose::Knead;
        let press = if knead { (self.age * 6.6).sin() } else { 0.0 };
        let (near, far) = (5.0 * press.max(0.0), 5.0 * (-press).max(0.0));
        let b = 0.5 + 0.5 * (self.time * 2.5).sin();
        let (paw, down) = (self.paw(), if self.pose == Pose::Box { dropped(self.age) } else { 0.0 });
        let inside = down > 0.95;
        let sunk = if inside { 64.5 * (1.0 - peeping(self.age)) } else { 0.0 };
        let body = &drawings[if paw.is_some() { TAP_BODY } else { SIT_BODY }];
        let shut = body.blink_if(SIT_EYE, self.shut);
        let (turn, e) = (self.head.x, self.ear.x * 7.0);
        if !inside {
            self.sit_tail(out, drawings, tall, wide);
        }
        let bottom = if inside { GROUND as i32 } else { CELL };
        out.warp(shut.as_ref().unwrap_or(body), [40, -10, CELL, bottom], |mut x, mut y| {
            y -= sunk;
            if knead {
                let lift = match x {
                    x if !(93.5..=127.0).contains(&x) => 0.0,
                    x if x < 109.5 => near,
                    _ => far,
                };
                if lift > 0.0 && y > 104.0 {
                    y = if y >= 124.0 - lift { y + lift } else { 104.0 + (y - 104.0) * 20.0 / (20.0 - lift) };
                }
                x -= press * 2.4 * smooth(6.0, 60.0, GROUND - y);
                y -= press.abs() * 1.4 * smooth(20.0, 60.0, GROUND - y);
            }
            y = GROUND - (GROUND - y) / (tall * (1.0 + 0.013 * b));
            x = 90.0 + (x - 90.0) / wide;
            if y > 88.0 {
                let chest = smooth(88.0, 104.0, y) * (1.0 - smooth(116.0, 132.0, y));
                x = 92.0 + (x - 92.0) / (1.0 + 0.022 * b * chest);
            }
            let nape = smooth(82.0, 108.0, x);
            let h = 1.0 - smooth(mix(58.0, 84.0, nape), mix(100.0, 94.0, nape), y);
            if h > 0.0 {
                let (sin, cos) = (turn * h).sin_cos();
                let (dx, dy) = (x - 104.0, y - 88.0);
                (x, y) = (104.0 + dx * cos + dy * sin, 88.0 - dx * sin + dy * cos);
            }
            if y < 48.0 {
                let ear = if self.far_ear { 130.0 } else { 102.0 };
                let w = (1.0 - smooth(30.0, 48.0, y)) * (1.0 - smooth(8.0, 17.0, (x - ear).abs()));
                x += if self.far_ear { -e } else { e } * w;
                y += e.abs() * 0.35 * w;
            }
            (x, y)
        });
        if let Some(angle) = paw {
            let (sin, cos) = (angle * PI / 180.0).sin_cos();
            out.warp(&drawings[PAW], [80, 40, CELL + 18, CELL], |x, y| {
                let y = GROUND - (GROUND - y) / (tall * (1.0 + 0.013 * b)) - 107.0;
                let x = 90.0 + (x - 90.0) / wide - 112.0;
                (112.0 + x * cos + y * sin, 107.0 - x * sin + y * cos)
            });
        }
        match self.pose {
            // It always gets away.
            Pose::Catch => out.butterfly(butterfly(self.age), self.age, shown(self.age, CATCHING)),
            Pose::Roll => out.wool(wool(self.age), shown(self.age, ROLLING)),
            Pose::Box => {
                let up = peeping(self.age);
                out.carton(down, if inside && up > 0.02 && up < 0.3 { (self.age * 40.0).sin() * 0.8 } else { 0.0 });
            }
            _ => {}
        }
    }
    fn sit_tail(&self, out: &mut Paper, drawings: &[Frame], tall: f32, wide: f32) {
        let base = (90.0 + (63.0 - 90.0) * wide, GROUND - (GROUND - 121.0) * tall);
        out.bend(&drawings[SIT_TAIL], &self.sit_spine, base, |u| self.tail.at(u), 14.0);
    }

    /// Plays the drawings of something done while sitting. Paw and head glide from one to the next.
    fn act(&self, out: &mut Paper, drawings: &[Frame], order: &[usize], tall: f32, wide: f32) {
        const GLIDE: f32 = 0.075;
        let round: f32 = order.iter().map(|k| KEYS[*k].time).sum();
        let (mut t, mut i) = (self.age % round, 0);
        while i + 1 < order.len() && t >= KEYS[order[i]].time {
            t -= KEYS[order[i]].time;
            i += 1;
        }
        let n = order.len();
        let (now, next, last) = (&KEYS[order[i]], &KEYS[order[(i + 1) % n]], &KEYS[order[(i + n - 1) % n]]);
        let (other, part) = if t < GLIDE && self.age >= now.time {
            (last, 1.0 - smooth(0.0, 1.0, t / GLIDE * 0.5 + 0.5))
        } else if t > now.time - GLIDE {
            (next, smooth(0.0, 1.0, (t - now.time + GLIDE) / GLIDE * 0.5))
        } else {
            (now, 0.0)
        };
        let paw = ((other.paw.0 + other.right - now.paw.0 - now.right) * part, (other.paw.1 - now.paw.1) * part);
        let head = ((other.head.0 - now.head.0) * part, (other.head.1 - now.head.1) * part);
        let at = (now.paw.0 + now.right + paw.0, now.paw.1 + paw.1);
        let breath = 1.0 + 0.012 * (0.5 + 0.5 * (self.time * 2.5).sin());
        self.sit_tail(out, drawings, tall, wide);
        out.warp(&drawings[SEATS + order[i]], [-10, -20, CELL + 20, CELL + 4], |x, y| {
            let (x, y) = (90.0 + (x - 90.0) / wide, GROUND - (GROUND - y) / (tall * breath));
            let p = 1.0 - smooth(10.0, 24.0, (x - at.0).hypot(y - at.1));
            let h = (1.0 - smooth(84.0, 97.0, y)) * (1.0 - p);
            (x - paw.0 * p - head.0 * h - now.right, y - paw.1 * p - head.1 * h)
        });
    }

    /// Sniffs at the biscuit, then three times: a bite, and chewing.
    fn eat(&self, out: &mut Paper, drawings: &[Frame], tall: f32, wide: f32) {
        let a = self.age;
        let n = if a < 0.5 { -1 } else { ((a - 0.5) / 0.85) as i32 };
        let z = if n < 0 { 0.0 } else { (a - 0.5) % 0.85 };
        let on = (0..3).contains(&n);
        let bites = if n < 0 { 0 } else { (n + i32::from(z > 0.2 || n > 2)).min(3) };
        let dip = if on { smooth(0.0, 0.17, z) * (1.0 - smooth(0.24, 0.42, z)) } else { 0.0 };
        let chew = if on && z > 0.36 { ((z - 0.36) * 36.0).sin() } else { 0.0 };
        let sniff = if n < 0 { (a * 25.0).sin() * 0.02 } else { 0.0 };
        let turn = 0.05 + 0.2 * dip + sniff + chew * 0.016;
        out.biscuit(138, 129, bites);
        let shut = drawings[33].blink_if(LOW_EYE, if on && z > 0.3 && z < 0.8 { 1.0 } else { self.shut });
        out.warp(shut.as_ref().unwrap_or(&drawings[33]), [-10, 20, CELL + 10, CELL + 4], |x, y| {
            let (x, y) = (78.0 + (x - 78.0) / wide, GROUND - (GROUND - y) / tall);
            let h = smooth(80.0, 104.0, x) * (1.0 - smooth(118.0, 126.0, y - (x - 100.0) * 0.35));
            let ((sin, cos), dx, dy) = ((turn * h).sin_cos(), x - 88.0, y - 98.0);
            (88.0 + dx * cos + dy * sin, 98.0 - dx * sin + dy * cos - smooth(108.0, 116.0, y) * h * chew * 0.7)
        });
    }

    /// Laps milk from a bowl.
    fn drink(&self, out: &mut Paper, drawings: &[Frame], tall: f32, wide: f32) {
        const LINE: Rgb = [40.0, 52.0, 84.0];
        let (z, show) = (self.age % 3.6, shown(self.age, DRINKING));
        let on = smooth(0.3, 0.55, z) * (1.0 - smooth(3.0, 3.25, z));
        let lap = (self.age * 21.0).sin();
        let turn = 0.07 + on * (0.15 + 0.035 * lap);
        out.blob((142.0, 128.0), (15.0, 4.4), Some((LINE, 1.8)), 0.0, show, |_, y| {
            if y > -0.35 {
                [250.0, 247.0, 238.0]
            } else {
                [62.0, 104.0, 150.0]
            }
        });
        if on > 0.8 && lap > -0.2 {
            let line = Some(([150.0, 52.0, 66.0], 1.0));
            out.blob((132.0, 123.0 + lap * 1.5), (2.3, 3.6), line, -0.3, 1.0, |_, _| [238.0, 112.0, 122.0]);
        }
        let shut = drawings[33].blink_if(LOW_EYE, self.shut);
        out.warp(shut.as_ref().unwrap_or(&drawings[33]), [-10, 20, CELL + 10, CELL + 4], |x, y| {
            let (x, y) = (78.0 + (x - 78.0) / wide, GROUND - (GROUND - y) / tall);
            let h = smooth(80.0, 104.0, x) * (1.0 - smooth(118.0, 126.0, y - (x - 100.0) * 0.35));
            let ((sin, cos), dx, dy) = ((turn * h).sin_cos(), x - 88.0, y - 98.0);
            (88.0 + dx * cos + dy * sin, 98.0 - dx * sin + dy * cos)
        });
        // The near side of the bowl.
        out.block([124, 127, 161, 137], show, |x, y| {
            let (f, d) = ((y - 127.0) / 10.0, (x - 142.0).abs());
            let edge = 16.0 * (1.0 - 0.32 * f * f);
            if d > edge || y < 126.8 + 4.4 * (1.0 - (d / 15.0).powi(2)).max(0.0).sqrt() {
                None
            } else if d > edge - 1.8 || y >= 135.0 {
                Some(LINE)
            } else if y > 130.0 && y < 133.0 && ((x + 2.0) / 5.0) as i32 % 2 != 0 {
                Some([226.0, 238.0, 250.0])
            } else {
                Some([96.0, 150.0, 196.0])
            }
        });
    }

    /// The finished picture of this moment of the step; tail, nodding, ears and eyes are alive.
    fn walk(&self, out: &mut Paper, drawings: &[Frame], tall: f32, wide: f32) {
        // Creeping is a low walk with the tail held out.
        let creep = if self.pose == Pose::Sneak { smooth(0.0, 0.4, self.age) } else { 0.0 };
        let (tall, wide) = (tall * (1.0 - 0.12 * creep), wide * (1.0 + 0.03 * creep));
        let gait = self.gait * 2.0 * PI;
        let (bob, sway) = ((gait * 2.0 + 0.6).sin() * 1.1, gait.sin() * 0.012);
        let base = (72.0 + (53.0 - 72.0) * wide, GROUND - (GROUND - (75.0 + bob + (53.0 - 72.0) * sway)) * tall);
        out.bend(&drawings[WALK_TAIL], &self.walk_spine, base, |u| self.tail.at(u) - 1.05 * creep * smooth(0.0, 0.35, u), 14.0);
        let body = &drawings[WALKING + (self.gait * STEPS as f32) as usize % STEPS];
        let shut = body.blink_if(WALK_EYE, self.shut);
        let (nod, e) = (self.nod.x, self.ear.x * 5.0);
        out.warp(shut.as_ref().unwrap_or(body), [-10, 0, CELL + 10, CELL + 4], |x, y| {
            let (x, mut y) = (72.0 + (x - 72.0) / wide, GROUND - (GROUND - y) / tall);
            y -= nod * smooth(84.0, 104.0, x) * (1.0 - smooth(92.0, 104.0, y))
                + 6.0 * creep * smooth(80.0, 104.0, x) * (1.0 - smooth(98.0, 124.0, y));
            let w = (1.0 - smooth(46.0, 62.0, y)) * smooth(98.0, 106.0, x) * (1.0 - smooth(116.0, 122.0, x));
            (x + e * w, y + e.abs() * 0.3 * w)
        });
    }
}

impl Frame {
    fn blink_if(&self, eyes: &[Eye], shut: f32) -> Option<Frame> {
        (shut >= 0.03).then(|| self.blink(eyes, shut))
    }
}

/// For each pixel of a smaller or larger row the pixels it is made of: the first, and the part of each.
fn weights(count: usize, limit: usize, back: impl Fn(f32) -> f32, k: f32) -> Vec<(usize, Vec<f32>)> {
    // Averages while it gets smaller; goes from one to the next while it gets larger.
    let half = (0.5 / k).max(0.5);
    let one = |i: usize| {
        let center = back(i as f32 + 0.5);
        let (from, to) = (center - half, center + half);
        let first = from.floor().max(0.0) as usize;
        let last = (to.ceil().max(0.0) as usize).min(limit);
        let mut parts: Vec<f32> =
            (first..last.max(first)).map(|s| ((s as f32 + 1.0).min(to) - (s as f32).max(from)).max(0.0) / (2.0 * half)).collect();
        parts.truncate(limit.saturating_sub(first));
        (first.min(limit), parts)
    };
    (0..count).map(one).collect()
}

/// Brings the paper to the size of the screen, looking left when `mirrored`.
fn shrink(from: &[Dot], to: &mut [u32], (w, h): (usize, usize), k: f32, mirrored: bool) {
    let half = w as f32 / 2.0;
    let across = weights(w, W, |x| MIDDLE + if mirrored { half - x } else { x - half } / k, k);
    let down = weights(h, H, |y| y / k, k);
    let empty = |row: &[Dot]| row.iter().all(|d| d[0] == 0.0);
    // First every row by itself, then the rows together.
    let rows: Vec<Option<Vec<Dot>>> = from
        .chunks_exact(W)
        .map(|row| {
            (!empty(row)).then(|| {
                let sum = |(first, parts): &(usize, Vec<f32>)| {
                    let mut sum = [0.0; 4];
                    for (d, part) in row[*first..].iter().zip(parts) {
                        sum.iter_mut().zip(d).for_each(|(s, v)| *s += v * part);
                    }
                    sum
                };
                across.iter().map(sum).collect()
            })
        })
        .collect();
    for ((first, parts), line) in down.iter().zip(to.chunks_exact_mut(w)) {
        let used: Vec<(&Vec<Dot>, f32)> =
            rows[*first..].iter().zip(parts).filter_map(|(row, part)| row.as_ref().map(|r| (r, *part))).collect();
        if used.is_empty() {
            line.fill(0);
            continue;
        }
        for (x, to) in line.iter_mut().enumerate() {
            let mut sum = [0.0; 4];
            for (row, part) in &used {
                sum.iter_mut().zip(row[x]).for_each(|(s, v)| *s += v * part);
            }
            let alpha = sum[0].min(255.0);
            *to = if alpha < 1.0 { 0 } else { put_back(sum.map(|v| v.min(alpha))) };
        }
    }
}

/// The sitting cat for a window, with its feet where those of the other pets are.
pub fn portrait(drawings: &[Frame], size: i32) -> Frame {
    let mut rig = Rig::new(1);
    rig.k = size as f32 / SHARE;
    let (mut picture, (left, top)) = rig.draw(drawings, 1, None);
    let (w, h) = (picture.w, picture.h);
    let area = Rect::new(0, 0, size, size);
    let mut pixels = vec![0; (size * size) as usize];
    let (dx, dy) = (size / 2 + left, (f64::from(size) * 0.875).round() as i32 + top);
    for (i, p) in picture.pixels().iter().enumerate().filter(|(_, p)| **p != 0) {
        let (x, y) = (i as i32 % w + dx, i as i32 / w + dy);
        if x >= 0 && y >= 0 && x < size && y < size && h > 0 {
            pixels[(y * size + x) as usize] = *p;
        }
    }
    Frame { area, pixels }
}
/// How much of a drawing the size of a pet stands for, as with the pictures of the others.
pub const SHARE: f32 = 170.29;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pets::art::{cat_sprites, palettes};
    use crate::pets::motion::{find, Surface};
    use std::rc::Rc;
    use std::time::Instant;

    const ALL: [Pose; 22] = [
        Pose::Idle,
        Pose::Walk,
        Pose::Groom,
        Pose::Sleep,
        Pose::Crouch,
        Pose::Rise,
        Pose::Fall,
        Pose::Land,
        Pose::Held,
        Pose::Pet,
        Pose::Stretch,
        Pose::Stalk,
        Pose::Loaf,
        Pose::Knead,
        Pose::Eat,
        Pose::Tap,
        Pose::Doze,
        Pose::Sneak,
        Pose::Catch,
        Pose::Roll,
        Pose::Box,
        Pose::Drink,
    ];

    fn standing(size: f64) -> Motion {
        let floor = Surface { id: (-1, 0), anchor: 0.0, left: 0.0, right: 1920.0, y: 1040.0, floor: true };
        let mut m = Motion::new(3, find("cat").unwrap());
        m.set_world(Rc::new(vec![floor.clone()]), Rc::new(vec![Rect::new(0, 0, 1920, 1040)]));
        m.size = size;
        m.reset(500.0, &floor);
        m
    }

    /// Set `PETCAL_CAT_PICTURES` to a folder to look at them.
    #[test]
    fn every_pose_is_whole_at_every_moment() {
        let drawings = cat_sprites(&palettes("cat")[0]).unwrap().frames;
        let folder = std::env::var_os("PETCAL_CAT_PICTURES").map(std::path::PathBuf::from);
        for size in [96.0, 64.0, 288.0] {
            let k = size as f32 / SHARE;
            let mut rig = Rig::new(5);
            let mut m = standing(size);
            for pose in ALL {
                let (mut strip, mut slowest, mut one) = (Vec::new(), 0.0f64, (0, 0));
                for i in 0..if size == 96.0 { 60 } else { 6 } {
                    let long = matches!(pose, Pose::Catch | Pose::Roll | Pose::Box | Pose::Drink);
                    let dt = if size != 96.0 {
                        0.3
                    } else if long {
                        0.1
                    } else {
                        0.05
                    };
                    m.pose = pose;
                    m.vx = match pose {
                        Pose::Walk => 44.0 * size / 96.0,
                        Pose::Sneak => 18.0 * size / 96.0,
                        _ => 0.0,
                    };
                    m.vy = if pose == Pose::Rise { -300.0 } else { 200.0 };
                    m.x = 500.0 + if pose == Pose::Held { (f64::from(i) * 0.4).sin() * 80.0 } else { 0.0 };
                    rig.step(&m, dt, k);
                    let start = Instant::now();
                    let (mut picture, at) = rig.draw(&drawings, if i % 2 == 0 { 1 } else { -1 }, None);
                    slowest = slowest.max(start.elapsed().as_secs_f64());
                    one = (picture.w as usize, picture.h as usize);
                    let (w, h) = one;
                    let pixels = picture.pixels();
                    let seen = pixels.iter().filter(|p| **p >> 24 > 128).count() as f32 / k / k;
                    assert!((3500.0..11000.0).contains(&seen), "{pose:?} {seen}");
                    let edge = (0..w).any(|x| pixels[x] >> 24 > 0 || pixels[(h - 1) * w + x] >> 24 > 0)
                        || (0..h).any(|y| pixels[y * w] >> 24 > 0 || pixels[y * w + w - 1] >> 24 > 0);
                    assert!(!edge, "{pose:?} is cut off");
                    let feet = pixels.iter().rposition(|p| *p >> 24 > 128).unwrap() / w;
                    if !matches!(pose, Pose::Held | Pose::Rise | Pose::Fall) {
                        assert!((feet as i32 + 1 + at.1).abs() <= 4 + (k * 4.0) as i32, "{pose:?} stands at {}", feet as i32 + 1 + at.1);
                    }
                    if i % 6 == 0 {
                        strip.push(pixels.to_vec());
                    }
                }
                println!("{size} {pose:?}: {:.2} ms", slowest * 1000.0);
                if let Some(folder) = &folder {
                    let mut raw = Vec::new();
                    strip.iter().flatten().for_each(|p| raw.extend(p.to_be_bytes()));
                    std::fs::write(folder.join(format!("{size}-{pose:?}-{}-{}.raw", one.0, one.1)), raw).unwrap();
                }
            }
        }
    }

    #[test]
    fn every_coat_is_a_different_one() {
        let folder = std::env::var_os("PETCAL_CAT_PICTURES").map(std::path::PathBuf::from);
        let mut seen: Vec<Vec<u32>> = Vec::new();
        for (i, palette) in palettes("cat").iter().enumerate() {
            let mut picture = portrait(&cat_sprites(palette).unwrap().frames, 192);
            if let Some(folder) = &folder {
                let raw: Vec<u8> = picture.pixels.iter().flat_map(|p| p.to_be_bytes()).collect();
                std::fs::write(folder.join(format!("coat{i}-Coat-192-192.raw")), raw).unwrap();
            }
            assert!(!seen.contains(&picture.pixels), "{}", palette.name);
            seen.push(std::mem::take(&mut picture.pixels));
        }
    }

    #[test]
    fn it_turns_to_a_pointer_behind_it_but_not_to_one_far_away() {
        let (mut rig, m) = (Rig::new(1), standing(96.0));
        rig.step(&m, 0.1, 96.0 / SHARE);
        assert!(rig.notice(&m, (380, 1000)));
        assert!(!rig.notice(&m, (640, 1000)) && rig.watch.is_some());
        assert!(!rig.notice(&m, (1800, 100)) && rig.watch.is_none());
    }
}
