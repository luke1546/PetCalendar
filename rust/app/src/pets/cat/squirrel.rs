//! The squirrel moves with the same springs as the cat, but has drawings and manners of its own: a large tail
//! that waves and flicks, quick looks around, and small fast steps. `rust/cat/squirrel.py` makes the drawings.
use super::*;

/// The size of a drawing in `squirrel.png`, and where it lies among the numbers that are used here.
pub const SHEET: (i32, i32) = (176, 172);
pub const SHIFT: Point = (10.0, 29.0);
/// How much of a drawing the size of a pet stands for.
pub const SHARE: f32 = 192.0;
/// The top of its head while it stands.
pub const TOP: f32 = 1.0;
/// Pixels it goes forward with one step of all its legs.
pub const PACE: f32 = 46.4;

const IDLE: usize = 0;
const SIT_TAIL: usize = 10;
const WALK_TAIL: usize = 11;
const WALKING: usize = 12;
/// The drawings that are used as they are, by their old numbers.
const WHOLE: [usize; 12] = [24, 32, 33, 34, 35, 36, 40, 41, 44, 45, 47, 48];
pub const DRAWINGS: usize = WALKING + STEPS + WHOLE.len();

/// A place as it is in the sheet.
const fn at(x: f32, y: f32) -> Point {
    (x - SHIFT.0, y - SHIFT.1)
}
const fn eye(l: i32, t: i32, r: i32, b: i32) -> Eye {
    [l - SHIFT.0 as i32, t - SHIFT.1 as i32, r - SHIFT.0 as i32, b - SHIFT.1 as i32, r - SHIFT.0 as i32]
}
/// Right beside the far one the face ends.
const SIT_EYES: &[Eye] = &[eye(101, 76, 119, 95), [123, 39, 132, 55, 123]];
const WALK_EYE: &[Eye] = &[eye(123, 87, 140, 105)];
const HELD_EYES: &[Eye] = &[eye(75, 47, 94, 65), eye(110, 47, 128, 65)];

/// The head is where its near eye is.
static KEYS: [Key; 10] = [
    key(0, 0.2, 0.0, at(118.0, 133.0), at(110.0, 86.0)),
    key(1, 0.3, -1.0, at(125.0, 112.0), at(112.0, 80.0)),
    key(2, 0.13, 3.0, at(127.0, 117.0), at(111.0, 97.0)),
    key(3, 0.13, 1.0, at(122.0, 120.0), at(109.0, 102.0)),
    key(4, 0.15, 1.0, at(120.0, 130.0), at(106.0, 111.0)),
    key(5, 0.15, 2.0, at(123.0, 125.0), at(103.0, 108.0)),
    key(6, 0.18, 0.0, at(145.0, 90.0), at(100.0, 76.0)),
    key(7, 0.22, 0.0, at(113.0, 103.0), at(104.0, 83.0)),
    key(8, 0.18, 2.0, at(147.0, 103.0), at(101.0, 77.0)),
    key(9, 0.22, 0.0, at(112.0, 107.0), at(107.0, 81.0)),
];
/// Rubbing its face with both paws, and looking up in between.
const GROOM: &[usize] = &[1, 2, 3, 2, 3, 5, 4, 5, 4, 5, 3];
/// A paw at the cheek, then waving.
const PETTED: &[usize] = &[9, 7, 9, 7, 8, 6, 8, 6];
const AIR: [(usize, f32, Point); 4] =
    [(35, 30.0, at(92.0, 118.0)), (36, 10.0, at(95.0, 120.0)), (40, -8.0, at(95.0, 118.0)), (41, -15.0, at(98.0, 118.0))];

pub(super) fn hang_spine() -> Spine {
    Spine::new(&[at(100.0, 45.0), at(100.0, 90.0), at(100.0, 130.0), at(100.0, 166.0)])
}
fn whole(old: usize) -> usize {
    WALKING + STEPS + WHOLE.iter().position(|n| *n == old).unwrap_or(0)
}

impl Rig {
    pub(super) fn paint_squirrel(&self, out: &mut Paper, drawings: &[Frame]) {
        const ALL: [i32; 4] = [-20, -40, 176, CELL + 4];
        let a = self.age;
        if self.pose == Pose::Held || self.dropped && a < 0.09 {
            let held = &drawings[whole(48)];
            let shut = held.blink_if(HELD_EYES, self.shut);
            let bend = |u| smooth(0.2, 0.9, u) * self.hang.at(u).clamp(-0.5, 0.5);
            return out.bend(shut.as_ref().unwrap_or(held), &self.hang_spine, self.hang_spine.base, bend, 72.0);
        }
        let press = self.squash.x.clamp(-0.28, 0.2);
        let (tall, wide) = (1.0 + press, 1.0 - press * 0.6);
        // The tail lives on in the drawings that are in one piece.
        let wave = self.tail.at(0.8).clamp(-0.25, 0.25) * 40.0;
        let tail = |x: f32, y: f32| x - wave * (1.0 - smooth(12.0, 67.0, y)) * (1.0 - smooth(72.0, 94.0, x));
        let mut still = |n: usize| {
            out.warp(&drawings[whole(n)], ALL, |x, y| {
                let (x, y) = (78.0 + (x - 78.0) / wide, GROUND - (GROUND - y) / tall);
                (tail(x, y), y)
            });
        };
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
                a if a < 0.22 => 45,
                _ => 47,
            }),
            Pose::Rise | Pose::Fall => {
                let off = |d: &&(usize, f32, Point)| (d.1 - self.pitch).abs();
                let best = AIR.iter().min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(&AIR[0]);
                let (sin, cos) = ((self.pitch - best.1) * PI / 180.0).sin_cos();
                let middle = best.2;
                out.warp(&drawings[whole(best.0)], [-40, -45, 190, CELL + 15], |x, y| {
                    let (x, y) = (x - 82.0, y - 88.0);
                    let (x, y) = (middle.0 + x * cos - y * sin, middle.1 + x * sin + y * cos);
                    (tail(x, y), y)
                });
            }
            Pose::Sleep => {
                let up = (1.0 + 0.045 * (0.5 + 0.5 * (self.time * 2.1).sin())) * tall;
                out.warp(&drawings[whole(24)], ALL, |x, y| {
                    (78.0 + (x - 78.0) / wide, GROUND - (GROUND - y) / mix(tall, up, 1.0 - smooth(66.0, 96.0, x)))
                });
            }
            Pose::Groom => self.squirrel_acts(out, drawings, GROOM, tall, wide),
            Pose::Pet => self.squirrel_acts(out, drawings, PETTED, tall, wide),
            Pose::Walk => self.squirrel_walks(out, drawings, tall, wide),
            _ => self.squirrel_sits(out, drawings, tall, wide),
        }
    }

    /// The tail stands nearly upright, so how far it bends depends only on the height above its root: that
    /// is much less work than following a line. `root` is where that is now.
    fn upright(&self, out: &mut Paper, tail: &Frame, drawn: Point, root: Point, tall: f32, wide: f32) {
        const LONG: f32 = 120.0;
        let (half, tip) = (self.tail.at(0.5).clamp(-0.3, 0.3), self.tail.at(1.0).clamp(-0.5, 0.5));
        // The curve through nothing at the root and these two.
        let (a, b) = (4.0 * half - tip, 2.0 * tip - 4.0 * half);
        let box_ = [tail.area.x - 32, tail.area.y - 24, tail.area.right() + 32, tail.area.bottom() + 8];
        out.warp(tail, box_, |x, y| {
            let up = (root.1 - y) / tall;
            let u = (up / LONG).max(0.0);
            let away = (x - root.0) / wide - LONG * u * u * (a / 2.0 + b / 3.0 * u);
            (drawn.0 + away, drawn.1 - up - away * u * (a + b * u))
        });
    }
    fn sitting_tail(&self, out: &mut Paper, drawings: &[Frame], tall: f32, wide: f32) {
        let root = at(62.0, 150.0);
        let now = (82.0 + (root.0 - 82.0) * wide, GROUND - (GROUND - root.1) * tall);
        self.upright(out, &drawings[SIT_TAIL], root, now, tall, wide);
    }

    fn squirrel_sits(&self, out: &mut Paper, drawings: &[Frame], tall: f32, wide: f32) {
        // It breathes faster than a cat.
        let b = 0.5 + 0.5 * (self.time * 3.6).sin();
        let shut = drawings[IDLE].blink_if(SIT_EYES, self.shut);
        let (turn, e) = (self.head.x, self.ear.x * 6.0);
        let neck = at(102.0, 108.0);
        self.sitting_tail(out, drawings, tall, wide);
        out.warp(shut.as_ref().unwrap_or(&drawings[IDLE]), [20, -20, 170, CELL], |x, y| {
            let mut y = GROUND - (GROUND - y) / (tall * (1.0 + 0.015 * b));
            let mut x = 82.0 + (x - 82.0) / wide;
            let h = 1.0 - smooth(70.0, 94.0, y);
            if h > 0.0 {
                let (sin, cos) = (turn * h).sin_cos();
                let (dx, dy) = (x - neck.0, y - neck.1);
                (x, y) = (neck.0 + dx * cos + dy * sin, neck.1 - dx * sin + dy * cos);
            }
            if y < 32.0 {
                let ear = if self.far_ear { 111.0 } else { 76.0 };
                let w = (1.0 - smooth(14.0, 32.0, y)) * (1.0 - smooth(9.0, 17.0, (x - ear).abs()));
                x += if self.far_ear { -e } else { e } * w;
                y += e.abs() * 0.35 * w;
            }
            (x, y)
        });
    }

    fn squirrel_acts(&self, out: &mut Paper, drawings: &[Frame], order: &[usize], tall: f32, wide: f32) {
        let Glide { now, at, paw, head } = self.glide(&KEYS, order);
        let breath = 1.0 + 0.012 * (0.5 + 0.5 * (self.time * 3.6).sin());
        self.sitting_tail(out, drawings, tall, wide);
        out.warp(&drawings[now.drawing], [-10, -30, 176, CELL + 4], |x, y| {
            let (x, y) = (82.0 + (x - 82.0) / wide, GROUND - (GROUND - y) / (tall * breath));
            let p = 1.0 - smooth(10.0, 24.0, (x - at.0).hypot(y - at.1));
            let h = (1.0 - smooth(76.0, 92.0, y)) * (1.0 - p);
            (x - paw.0 * p - head.0 * h - now.right, y - paw.1 * p - head.1 * h)
        });
    }

    fn squirrel_walks(&self, out: &mut Paper, drawings: &[Frame], tall: f32, wide: f32) {
        let gait = self.gait * 2.0 * PI;
        // Up with every pair of legs, and the rump after the chest.
        let bob = |x: f32| (gait * 2.0 + 0.4 - (x - 78.0) * 0.012).sin() * 1.3;
        let root = at(46.0, 131.0);
        let now = (78.0 + (root.0 - 78.0) * wide, GROUND - (GROUND - root.1 - bob(root.0)) * tall);
        self.upright(out, &drawings[WALK_TAIL], root, now, tall, wide);
        let body = &drawings[WALKING + (self.gait * STEPS as f32) as usize % STEPS];
        let shut = body.blink_if(WALK_EYE, self.shut);
        let (nod, e) = (self.nod.x * 0.7, self.ear.x * 5.0);
        out.warp(shut.as_ref().unwrap_or(body), [-10, 0, 176, CELL + 4], |x, y| {
            let (x, mut y) = (78.0 + (x - 78.0) / wide, GROUND - (GROUND - y) / tall);
            // The paws stay on the ground.
            y -= bob(x) * (1.0 - smooth(98.0, 120.0, y)) + nod * smooth(80.0, 100.0, x) * (1.0 - smooth(86.0, 104.0, y));
            let w = (1.0 - smooth(38.0, 56.0, y)) * smooth(88.0, 94.0, x) * (1.0 - smooth(106.0, 112.0, x));
            (x + e * w, y + e.abs() * 0.3 * w)
        });
    }
}
