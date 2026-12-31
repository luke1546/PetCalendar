//! How pets move: walking, jumping between windows, falling, sleeping.
use super::cat::{BOXING, CATCHING, DRINKING, EATING, ROLLING, STALKING, STRETCHING};
use crate::canvas::Rect;
use std::rc::Rc;

#[derive(Debug, PartialEq)]
pub struct Species {
    pub id: &'static str,
    pub name: &'static str,
    pub asset: &'static str,
    pub scale: f64,
    speed: f64,
    jump: f64,
    climb: f64,
    stride: f64,
    tempo: f64,
    /// The coat is colored by its lightness, since it has no hue of its own.
    pub neutral: bool,
    rising: &'static [i32],
    falling: &'static [i32],
}

const fn species(
    (id, name, asset): (&'static str, &'static str, &'static str),
    [scale, speed, jump, climb, stride, tempo]: [f64; 6],
    neutral: bool,
    rising: &'static [i32],
    falling: &'static [i32],
) -> Species {
    Species { id, name, asset, scale, speed, jump, climb, stride, tempo, neutral, rising, falling }
}

pub static ALL: [Species; 7] = [
    species(("cat", "고양이", "meowser"), [1.0, 44.0, 95.0, 240.0, 0.085, 1.0], false, &[36, 37, 38], &[40, 41, 42]),
    species(("dog", "포메라니안", "meowser-pomeranian"), [1.0, 72.0, 100.0, 240.0, 0.085, 1.1], true, &[35, 36, 37], &[40, 41]),
    species(("redPanda", "레서판다", "meowser-red-panda"), [1.5, 56.0, 80.0, 180.0, 0.065, 0.8], false, &[35, 36, 37, 38], &[40, 41]),
    species(("capybara", "카피바라", "meowser-capybara"), [1.25, 40.0, 50.0, 80.0, 0.065, 0.65], false, &[35, 36, 37, 38], &[40, 41]),
    species(("squirrel", "다람쥐", "meowser-squirrel"), [1.0, 88.0, 125.0, 280.0, 0.09, 1.25], false, &[35, 36, 37, 38], &[40, 41]),
    species(("alpaca", "알파카", "meowser-alpaca"), [1.25, 60.0, 85.0, 160.0, 0.075, 0.85], true, &[35, 36, 37], &[40, 41]),
    species(("elephant", "코끼리", "meowser-elephant"), [1.5, 36.0, 0.0, 0.0, 0.055, 0.6], true, &[35, 36, 37, 38], &[40, 41, 42, 43]),
];

pub fn find(id: &str) -> Option<&'static Species> {
    ALL.iter().find(|s| s.id == id)
}

impl Species {
    pub fn jumps(&self) -> bool {
        self.jump > 0.0
    }
    pub fn tempo(&self) -> f64 {
        self.tempo
    }
    /// The cat is alive between its drawings and does more than the others.
    pub fn lively(&self) -> bool {
        self.is("cat")
    }
    fn is(&self, id: &str) -> bool {
        self.id == id
    }
}

/// Good enough to choose steps and lines.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Random {
        Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    /// From 0 up to 1.
    pub fn part(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }
    /// A number below `count`.
    pub fn below(&mut self, count: usize) -> usize {
        ((self.part() * count as f64) as usize).min(count.saturating_sub(1))
    }
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Idle,
    Walk,
    Groom,
    Sleep,
    Crouch,
    Rise,
    Fall,
    Land,
    Held,
    Pet,
    // Only the cat does these.
    Stretch,
    Stalk,
    Loaf,
    Knead,
    Eat,
    Tap,
    Doze,
    /// Creeps along, with a stop now and then.
    Sneak,
    /// Snatches at a butterfly.
    Catch,
    /// Plays with a ball of wool.
    Roll,
    Box,
    Drink,
}

/// Something to stand on: the floor of a monitor or a free part of the top of a window.
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    /// The window or monitor, and which part of it.
    pub id: (i64, u32),
    pub anchor: f64,
    pub left: f64,
    pub right: f64,
    pub y: f64,
    pub floor: bool,
}

impl Surface {
    pub fn pad(&self, size: f64) -> f64 {
        if self.floor {
            0.0
        } else {
            (size * 0.22).min((self.right - self.left) / 3.0)
        }
    }
    pub fn supports(&self, x: f64, size: f64) -> bool {
        let pad = self.pad(size);
        x >= self.left + pad && x <= self.right - pad
    }
    fn middle(&self) -> f64 {
        (self.left + self.right) / 2.0
    }
}

pub struct Motion {
    pub kind: &'static Species,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub size: f64,
    pub age: f64,
    pub distance: f64,
    pub pose: Pose,
    pub direction: i32,
    pub support: Option<(i64, u32)>,
    pub surfaces: Rc<Vec<Surface>>,
    pub screens: Rc<Vec<Rect>>,
    pub sleeping: bool,
    pub held: bool,
    /// A place on the floor to walk to (the bed, a friend), and whether to sleep there.
    pub goal: Option<f64>,
    pub goal_sleep: bool,
    /// The toy this pet follows.
    pub toy: Option<f64>,
    random: Random,
    action_left: f64,
    jump: (f64, f64),
    jump_delay: f64,
    cooldown: f64,
    wanted: i32,
}

/// Like `f64::clamp`, but fine with limits the wrong way round.
pub fn clamp(v: f64, min: f64, max: f64) -> f64 {
    v.min(max).max(min)
}

const GRAVITY: f64 = 1100.0;
/// For how long the cat taps for a reminder.
const TAPPING: f64 = 5.9;

impl Motion {
    pub fn new(seed: u64, kind: &'static Species) -> Motion {
        Motion {
            kind,
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            size: 96.0 * kind.scale,
            age: 0.0,
            distance: 0.0,
            pose: Pose::Idle,
            direction: 1,
            support: None,
            surfaces: Rc::default(),
            screens: Rc::default(),
            sleeping: false,
            held: false,
            goal: None,
            goal_sleep: false,
            toy: None,
            random: Random::new(seed),
            action_left: 2.0,
            jump: (0.0, 0.0),
            jump_delay: 0.0,
            cooldown: 0.0,
            wanted: 1,
        }
    }

    pub fn unit(&self) -> f64 {
        self.size / (96.0 * self.kind.scale)
    }
    pub fn set_pose(&mut self, pose: Pose) {
        if self.pose != pose {
            self.pose = pose;
            self.age = 0.0;
        }
    }
    pub fn here(&self) -> Option<&Surface> {
        self.surfaces.iter().find(|s| Some(s.id) == self.support)
    }
    /// Whether a place on the floor can be walked to from here.
    pub fn reaches(&self, x: f64) -> bool {
        let level = |s: &Surface| s.floor && x >= s.left && x <= s.right && (s.y - self.y).abs() < 2.0;
        self.here().is_some_and(|h| h.floor) && self.surfaces.iter().any(level)
    }

    /// Takes the windows as they are now. True when the one the pet stands on moved.
    pub fn set_world(&mut self, surfaces: Rc<Vec<Surface>>, screens: Rc<Vec<Rect>>) -> bool {
        if Rc::ptr_eq(&surfaces, &self.surfaces) {
            return false;
        }
        let old = self.here().cloned();
        let next = old.as_ref().and_then(|old| {
            let same = |s: &&Surface| s.id.0 == old.id.0 && s.supports(self.x + s.anchor - old.anchor, self.size);
            surfaces.iter().find(same).cloned()
        });
        let (mut moved, mut slip) = (false, false);
        if let (false, Some(old), Some(next)) = (self.held, &old, &next) {
            let (dx, dy) = (next.anchor - old.anchor, next.y - old.y);
            moved = dx != 0.0 || dy != 0.0;
            self.x += dx;
            // A slowly moved window carries the pet. One pulled down drops away under it; one pulled up
            // slides out from under its feet.
            if dy > 8.0 * self.unit() || dy < -12.0 * self.unit() {
                slip = true;
            } else {
                self.y = next.y;
                self.support = Some(next.id);
            }
        }
        self.surfaces = surfaces;
        self.screens = screens;
        if !self.held && self.support.is_some() && (next.is_none() || slip) {
            self.support = None;
            self.sleeping = false;
            self.vy = 0.0;
            self.jump_delay = 0.0;
            self.set_pose(Pose::Fall);
        }
        moved
    }

    pub fn reset(&mut self, x: f64, floor: &Surface) {
        self.x = clamp(x, floor.left + self.size / 2.0, floor.right - self.size / 2.0);
        self.y = floor.y;
        (self.vx, self.vy) = (0.0, 0.0);
        self.support = Some(floor.id);
        self.wanted = self.direction;
        (self.sleeping, self.held) = (false, false);
        self.jump_delay = 0.0;
        self.cooldown = 1.0;
        self.set_pose(Pose::Idle);
        self.action_left = 2.0;
    }
    pub fn wake(&mut self) {
        self.sleeping = false;
        self.action_left = 2.0;
        if self.support.is_some() {
            self.set_pose(Pose::Pet);
        }
    }
    pub fn nap(&mut self) {
        if !self.held && self.support.is_some() {
            (self.vx, self.vy) = (0.0, 0.0);
            self.set_pose(Pose::Sleep);
            self.action_left = 10.0;
        }
    }
    fn sleep(&mut self) {
        self.sleeping = true;
        if self.support.is_some() {
            (self.vx, self.vy) = (0.0, 0.0);
            self.set_pose(Pose::Sleep);
        }
    }
    pub fn rest(&mut self, dt: f64) {
        (self.vx, self.vy) = (0.0, 0.0);
        (self.goal, self.goal_sleep, self.toy) = (None, false, None);
        self.jump_delay = 0.0;
        self.sleeping = true;
        self.set_pose(Pose::Sleep);
        self.age += dt;
    }
    pub fn grab(&mut self) {
        (self.goal, self.toy, self.support) = (None, None, None);
        (self.held, self.sleeping) = (true, false);
        (self.vx, self.vy) = (0.0, 0.0);
        self.jump_delay = 0.0;
        self.set_pose(Pose::Held);
    }
    pub fn release(&mut self, vx: f64, vy: f64) {
        self.held = false;
        if vx.abs() > 1.0 {
            self.direction = if vx < 0.0 { -1 } else { 1 };
        }
        self.wanted = self.direction;
        let unit = self.unit();
        self.vx = clamp(vx, -420.0 * unit, 420.0 * unit);
        self.vy = clamp(vy, -480.0 * unit, 480.0 * unit);
        self.set_pose(Pose::Fall);
    }

    // ---- Jumping ----
    /// The speed that lands on a point, when it can be reached.
    fn trajectory(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let (unit, climb, far) = (self.unit(), self.y - y, (x - self.x).abs());
        if !self.kind.jumps() || climb > self.kind.climb * unit || far > 300.0 * unit || -climb > 300.0 * unit {
            return None;
        }
        let rise = climb.max(0.0) + self.kind.jump * 0.684_210_526_3 * unit;
        let g = GRAVITY * unit;
        let vy = -(2.0 * g * rise).sqrt();
        let time = (-vy + (vy * vy + 2.0 * g * (y - self.y)).sqrt()) / g;
        let vx = (x - self.x) / time;
        (!vx.is_nan() && vx.abs() <= 320.0 * unit).then_some((vx, vy))
    }
    fn headroom(&self, x: f64, y: f64) -> bool {
        let top = y - self.size * 0.9;
        self.screens.iter().any(|r| x >= r.x.into() && x < r.right().into() && top >= r.y.into())
    }
    fn arc_headroom(&self, (vx, vy): (f64, f64)) -> bool {
        let unit = self.unit();
        let apex = -vy / (GRAVITY * unit);
        (0..=12).all(|i| {
            let t = apex * f64::from(i) / 12.0;
            let (x, y) = (self.x + vx * t, self.y + vy * t + GRAVITY / 2.0 * unit * t * t);
            self.screens.iter().any(|r| self.between(r, x) && y - self.size * 0.88 >= r.y.into())
        })
    }
    fn between(&self, r: &Rect, x: f64) -> bool {
        x >= f64::from(r.x) + self.size * 0.25 && x <= f64::from(r.right()) - self.size * 0.25
    }
    fn prepare_jump(&mut self, (vx, vy): (f64, f64)) {
        if vx.abs() > 1.0 {
            self.direction = if vx < 0.0 { -1 } else { 1 };
        }
        self.wanted = self.direction;
        self.jump = (vx, vy);
        self.jump_delay = 0.22 / self.kind.tempo;
        self.vx = 0.0;
        self.set_pose(Pose::Crouch);
    }
    pub fn jump(&mut self) {
        if self.held || self.support.is_none() {
            return;
        }
        self.sleeping = false;
        if !self.kind.jumps() {
            return self.wake();
        }
        let (unit, ahead) = (self.unit(), f64::from(self.direction));
        // Reachable ledges above come first, with a little room for the paws.
        let above = |s: &&Surface| Some(s.id) != self.support && s.y < self.y - 12.0 * unit && s.right - s.left > self.size * 0.65;
        let mut ledges: Vec<&Surface> = self.surfaces.iter().filter(above).collect();
        ledges.sort_by(|a, b| (a.middle() - self.x).abs().total_cmp(&(b.middle() - self.x).abs()));
        let reach = ledges.into_iter().find_map(|s| {
            let x = clamp(self.x + ahead * 100.0 * unit, s.left + self.size * 0.3, s.right - self.size * 0.3);
            self.trajectory(x, s.y).filter(|v| self.headroom(x, s.y) && self.arc_headroom(*v))
        });
        let flat = (ahead * 90.0 * unit, -(2.0 * GRAVITY * unit * self.kind.jump * unit).sqrt());
        match reach.or_else(|| self.arc_headroom(flat).then_some(flat)) {
            Some(speed) => self.prepare_jump(speed),
            None => self.wake(),
        }
    }
    pub fn jump_toward(&mut self, x: f64, y: f64) -> bool {
        if self.held || self.support.is_none() || self.jump_delay > 0.0 || !self.headroom(x, y) {
            return false;
        }
        let Some(speed) = self.trajectory(x, y).filter(|v| self.arc_headroom(*v)) else { return false };
        self.sleeping = false;
        self.prepare_jump(speed);
        true
    }

    // ---- The toy ----
    pub fn stop_toy(&mut self) {
        self.toy = None;
        if self.held || self.support.is_none() {
            return;
        }
        self.vx = 0.0;
        self.jump_delay = 0.0;
        if !self.sleeping {
            self.set_pose(Pose::Idle);
            self.action_left = 0.8;
        }
    }
    fn follow_toy(&mut self, dt: f64, goal: f64) {
        let unit = self.unit();
        let Some((left, right)) = self.here().map(|s| (s.left + s.pad(self.size), s.right - s.pad(self.size))) else {
            self.toy = None;
            return;
        };
        let dx = goal - self.x;
        if dx.abs() > 10.0 * unit {
            self.direction = if dx < 0.0 { -1 } else { 1 };
            self.wanted = self.direction;
        }
        let step = (120.0 * unit * dt).min((dx.abs() - 10.0 * unit).max(0.0)).copysign(dx);
        let mut next = clamp(self.x + step, left, right);
        if !self.inside(next, self.y) {
            next = self.x;
        }
        let moved = next - self.x;
        self.x = next;
        self.distance += moved.abs();
        self.vx = if dt > 0.0 { moved / dt } else { 0.0 };
        self.set_pose(if moved == 0.0 { Pose::Idle } else { Pose::Walk });
        self.action_left = 0.8;
    }

    // ---- A moment of life ----
    pub fn step(&mut self, dt: f64, free: bool) {
        self.age += dt;
        if self.held {
            return;
        }
        self.cooldown = (self.cooldown - dt).max(0.0);
        if self.support.is_none() {
            return self.fly(dt);
        }
        if self.jump_delay > 0.0 {
            self.jump_delay -= dt;
            if self.jump_delay <= 0.0 {
                self.support = None;
                (self.vx, self.vy) = self.jump;
                self.set_pose(Pose::Rise);
            }
            return;
        }
        if self.pose == Pose::Land {
            self.vx *= (-16.0 * dt).exp();
            if self.age < 0.26 / self.kind.tempo {
                return;
            }
            self.set_pose(if self.sleeping { Pose::Sleep } else { Pose::Idle });
            self.action_left = 0.8;
        }
        if self.sleeping {
            self.vx = 0.0;
            return self.set_pose(Pose::Sleep);
        }
        // These come to their end even while it is talking.
        match self.pose {
            Pose::Eat if self.age >= EATING => {
                self.set_pose(Pose::Pet);
                self.action_left = 1.1;
            }
            Pose::Stretch if self.age >= STRETCHING => {
                self.set_pose(Pose::Idle);
                self.action_left = 1.2;
            }
            Pose::Tap if self.age >= TAPPING => {
                self.set_pose(Pose::Idle);
                self.action_left = 1.5;
            }
            Pose::Catch if self.age >= CATCHING => self.sit_a_while(),
            Pose::Roll if self.age >= ROLLING => self.sit_a_while(),
            Pose::Box if self.age >= BOXING => self.sit_a_while(),
            Pose::Drink if self.age >= DRINKING => self.sit_a_while(),
            _ => {}
        }
        if !free {
            self.vx = 0.0;
            return;
        }
        if self.pose == Pose::Stalk && self.toy.is_none() && self.goal.is_none() {
            self.vx = 0.0;
            if self.age >= STALKING {
                self.pounce();
            }
            return;
        }
        if let Some(toy) = self.toy {
            return self.follow_toy(dt, toy);
        }
        if let Some(goal) = self.goal {
            if !self.reaches(goal) {
                self.goal = None;
            } else if (goal - self.x).abs() <= 4.0 * self.unit() {
                self.vx = 0.0;
                self.goal = None;
                if self.goal_sleep {
                    return self.sleep();
                }
                self.set_pose(Pose::Idle);
                self.action_left = 1.5;
                return;
            } else {
                self.wanted = if goal < self.x { -1 } else { 1 };
                self.set_pose(Pose::Walk);
                self.action_left = 1.0;
            }
        }
        self.action_left -= dt;
        if self.action_left <= 0.0 {
            if self.pose == Pose::Doze {
                self.set_pose(Pose::Sleep);
                self.action_left = 8.0 + self.random.part() * 12.0;
            } else if self.pose == Pose::Sleep && self.kind.lively() {
                self.set_pose(Pose::Stretch);
                self.action_left = 4.0;
            } else if matches!(self.pose, Pose::Groom | Pose::Sleep | Pose::Pet | Pose::Loaf | Pose::Knead | Pose::Sneak) {
                self.set_pose(Pose::Idle);
                self.action_left = 0.6;
            } else {
                self.pick_action();
            }
        }
        if !matches!(self.pose, Pose::Walk | Pose::Sneak) {
            self.vx = 0.0;
            return;
        }
        self.walk(dt);
    }

    fn sit_a_while(&mut self) {
        self.set_pose(Pose::Idle);
        self.action_left = 1.5;
    }

    fn walk(&mut self, dt: f64) {
        let unit = self.unit();
        // Stops before turning, so the paws never walk against the body.
        if self.wanted != self.direction && self.vx.abs() < 2.0 * unit {
            self.direction = self.wanted;
            self.vx = 0.0;
        }
        let speed = self.kind.speed * unit;
        let mut target = if self.wanted == self.direction { f64::from(self.direction) * speed } else { 0.0 };
        if self.pose == Pose::Sneak {
            target *= if self.age % 2.6 > 1.9 { 0.0 } else { 0.41 };
        }
        if self.action_left < 0.45 {
            target *= clamp(self.action_left / 0.45, 0.0, 1.0);
        }
        self.vx += clamp(target - self.vx, -speed * 4.0 * dt, speed * 4.0 * dt);
        let next = self.x + self.vx * dt;
        if !self.inside(next, self.y) {
            self.direction = -self.direction;
            self.wanted = self.direction;
            self.vx = 0.0;
            self.action_left = 0.7;
            return self.set_pose(Pose::Idle);
        }
        self.distance += (next - self.x).abs();
        self.x = next;
        if self.here().is_some_and(|s| s.supports(self.x, self.size)) {
            return;
        }
        let beside = |s: &&Surface| s.floor && s.supports(self.x, self.size) && (s.y - self.y).abs() < 2.0;
        self.support = self.surfaces.iter().find(beside).map(|s| s.id);
        if self.support.is_none() {
            self.set_pose(Pose::Fall);
        }
    }

    /// On a monitor, or crossing to the one next to it.
    fn inside(&self, x: f64, y: f64) -> bool {
        let level = |r: &Rect| y > r.y.into() && y <= f64::from(r.bottom()) + 1.0;
        self.screens.iter().any(|r| self.between(r, x) && level(r))
            || self.screens.iter().enumerate().any(|(i, r)| {
                let beside = |(j, q): (usize, &Rect)| j != i && (q.right() == r.x || q.x == r.right()) && level(q);
                x >= r.x.into() && x < r.right().into() && level(r) && self.screens.iter().enumerate().any(beside)
            })
    }

    /// Has the cat do something of its own, when it can.
    pub fn perform(&mut self, pose: Pose) -> bool {
        let can = self.kind.lively() && !self.held && !self.sleeping && self.support.is_some() && self.jump_delay <= 0.0;
        if can {
            self.vx = 0.0;
            self.goal = None;
            self.set_pose(pose);
            self.action_left = 6.0;
        }
        can
    }
    /// Turns around while it stands still.
    pub fn turn(&mut self) {
        self.direction = -self.direction;
        self.wanted = self.direction;
    }
    /// Off after nothing at all: a low and wide jump.
    fn pounce(&mut self) {
        let unit = self.unit();
        let speed = (f64::from(self.direction) * 170.0 * unit, -(2.0 * GRAVITY * unit * 20.0 * unit).sqrt());
        if self.arc_headroom(speed) && self.inside(self.x + speed.0 * 0.4, self.y) {
            self.support = None;
            (self.vx, self.vy) = speed;
            self.set_pose(Pose::Rise);
        } else {
            self.set_pose(Pose::Idle);
            self.action_left = 1.0;
        }
    }

    fn room(&self) -> bool {
        let ahead = self.x + f64::from(self.direction) * self.size * 0.46;
        self.here().is_some_and(|s| ahead >= s.left && ahead <= s.right)
    }

    /// The next thing for the cat to do.
    fn pick_cat_action(&mut self) {
        let mut roll = self.random.part();
        let mut next = Pose::Idle;
        for (pose, part) in [
            (Pose::Walk, 0.32),
            (Pose::Groom, 0.09),
            (Pose::Crouch, 0.07),
            (Pose::Stalk, 0.06),
            (Pose::Loaf, 0.08),
            (Pose::Knead, 0.06),
            (Pose::Doze, 0.08),
            (Pose::Sneak, 0.05),
            (Pose::Catch, 0.04),
            (Pose::Roll, 0.04),
            (Pose::Box, 0.03),
            (Pose::Drink, 0.03),
        ] {
            if roll < part {
                next = pose;
                break;
            }
            roll -= part;
        }
        let more = self.random.part();
        self.action_left = match next {
            Pose::Walk => 2.0 + more * 5.0,
            Pose::Groom => 4.4,
            Pose::Loaf => 6.0 + more * 8.0,
            Pose::Knead => 4.0 + more * 2.0,
            // Nods off twice, then sleeps.
            Pose::Doze => 6.7,
            Pose::Sneak => 5.0 + more * 4.0,
            // These end by themselves.
            Pose::Catch | Pose::Roll | Pose::Box | Pose::Drink => 60.0,
            _ => 1.5 + more * 3.0,
        };
        match next {
            Pose::Walk => self.wanted = if self.random.part() < 0.35 { -self.direction } else { self.direction },
            Pose::Crouch if self.cooldown == 0.0 => {
                self.jump();
                self.action_left = 2.0;
                self.cooldown = 5.0;
                return;
            }
            Pose::Crouch => next = Pose::Idle,
            // The wool and the bowl need ground in front of the cat.
            Pose::Roll | Pose::Drink if !self.room() => {
                self.turn();
                if !self.room() {
                    next = Pose::Idle;
                    self.action_left = 2.0;
                }
            }
            _ => {}
        }
        self.set_pose(next);
    }

    fn pick_action(&mut self) {
        let kind = self.kind;
        if kind.lively() {
            return self.pick_cat_action();
        }
        let roll = self.random.part();
        if kind.is("redPanda") && roll < 0.15 {
            self.set_pose(Pose::Pet);
            self.action_left = 3.6 + self.random.part() * 1.6;
            return;
        }
        let quick = kind.is("squirrel");
        let walking = if kind.is("capybara") {
            0.42
        } else if kind.is("elephant") {
            0.48
        } else {
            0.60
        };
        let jumping = if quick {
            0.22
        } else if kind.is("capybara") {
            0.06
        } else {
            0.10
        };
        if roll < walking {
            self.wanted = if self.random.part() < 0.35 { -self.direction } else { self.direction };
            self.set_pose(Pose::Walk);
            self.action_left = if quick { 1.0 + self.random.part() * 3.0 } else { 2.0 + self.random.part() * 5.0 };
        } else if roll < walking + 0.13 {
            self.set_pose(Pose::Groom);
            self.action_left = 2.5 + self.random.part() * 3.0;
        } else if roll < walking + 0.13 + jumping && self.cooldown == 0.0 {
            self.jump();
            self.action_left = 2.0;
            self.cooldown = if quick { 2.0 } else { 5.0 };
        } else if roll < 0.92 {
            self.set_pose(Pose::Sleep);
            self.action_left = 8.0 + self.random.part() * if kind.is("capybara") { 22.0 } else { 12.0 };
        } else {
            self.set_pose(Pose::Idle);
            self.action_left = 1.5 + self.random.part() * 3.0;
        }
    }

    fn fly(&mut self, dt: f64) {
        let (from_x, from_y) = (self.x, self.y);
        let lowest = self.screens.iter().map(|r| r.bottom()).max();
        self.vy += GRAVITY * self.unit() * dt;
        let (mut x, mut y) = (self.x + self.vx * dt, self.y + self.vy * dt);
        // Not through the gaps between monitors, or over the edge of the desktop.
        if !self.inside(x, lowest.map_or(self.y, |l| self.y.min(l.into()))) {
            x = self.x;
            self.vx *= -0.25;
            self.direction = if self.vx < 0.0 { -1 } else { 1 };
            self.wanted = self.direction;
        }
        let on = |r: &&Rect| {
            self.x >= r.x.into() && self.x < r.right().into() && self.y >= r.y.into() && self.y <= f64::from(r.bottom()) + self.size
        };
        if let Some(top) = self.screens.iter().find(on).map(|r| f64::from(r.y) + self.size * 0.88) {
            if y < top {
                y = top;
                self.vy = self.vy.max(0.0);
            }
        }
        let mut landed: Option<(f64, f64, f64, (i64, u32))> = None;
        if self.vy >= 0.0 && y > from_y {
            for s in self.surfaces.iter().filter(|s| s.y >= from_y - 0.5 && s.y <= y) {
                let t = clamp((s.y - from_y) / (y - from_y), 0.0, 1.0);
                let at = from_x + (x - from_x) * t;
                if landed.is_none_or(|l| t < l.0) && s.supports(at, self.size) {
                    landed = Some((t, at, s.y, s.id));
                }
            }
        }
        if let Some((_, x, y, id)) = landed {
            (self.x, self.y, self.support) = (x, y, Some(id));
            (self.vx, self.vy) = (0.0, 0.0);
            self.set_pose(Pose::Land);
            self.action_left = 0.8;
            self.cooldown = 2.0;
        } else {
            (self.x, self.y) = (x, y);
            self.set_pose(if self.vy < 0.0 { Pose::Rise } else { Pose::Fall });
        }
        // A monitor went away, or it was dropped below one.
        if lowest.is_some_and(|l| self.y > f64::from(l) + self.size * 2.0) {
            let near = |s: &&Surface| (s.middle() - self.x).abs();
            let floor = self.surfaces.iter().filter(|s| s.floor).min_by(|a, b| near(a).total_cmp(&near(b))).cloned();
            if let Some(floor) = floor {
                self.reset(self.x, &floor);
            }
        }
    }

    /// Which picture shows it, for all but the cat.
    pub fn frame(&self) -> usize {
        let at = |fps: f64| (self.age * fps * self.kind.tempo) as i32;
        let frame = match self.pose {
            Pose::Idle => at(4.0) % 8,
            Pose::Walk => 8 + (self.distance / (self.size * self.kind.stride)) as i32 % 8,
            Pose::Groom => 16 + at(8.0) % 8,
            Pose::Sleep => 24 + at(3.0) % 8,
            Pose::Crouch => 32 + at(14.0).min(2),
            Pose::Rise if !self.kind.jumps() => 40,
            Pose::Rise => self.kind.rising[(at(10.0) as usize).min(self.kind.rising.len() - 1)],
            Pose::Fall => self.kind.falling[at(6.0) as usize % self.kind.falling.len()],
            Pose::Land => 44 + at(16.0).min(3),
            Pose::Held => 48 + at(5.0) % 8,
            Pose::Pet => 56 + at(8.0) % 8,
            // The cat has pictures of its own; see cat.rs.
            _ => 0,
        };
        frame as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor() -> Surface {
        Surface { id: (-1, 0), anchor: 0.0, left: 0.0, right: 1920.0, y: 1040.0, floor: true }
    }
    fn ledge(left: f64, right: f64, y: f64) -> Surface {
        Surface { id: (7, 0), anchor: left, left, right, y, floor: false }
    }
    fn world(surfaces: Vec<Surface>) -> (Rc<Vec<Surface>>, Rc<Vec<Rect>>) {
        (Rc::new(surfaces), Rc::new(vec![Rect::new(0, 0, 1920, 1040)]))
    }
    fn pet(id: &str, surfaces: Vec<Surface>) -> Motion {
        let mut m = Motion::new(7, find(id).unwrap());
        let (s, r) = world(surfaces);
        m.set_world(s, r);
        m.reset(500.0, &floor());
        m
    }

    #[test]
    fn everyone_stays_on_the_screen_and_moves() {
        for kind in &ALL {
            let mut m = pet(kind.id, vec![floor(), ledge(400.0, 900.0, 900.0)]);
            let mut poses = Vec::new();
            for _ in 0..120 * 240 {
                m.step(1.0 / 120.0, true);
                assert!(m.x > 0.0 && m.x < 1920.0 && m.y > 0.0 && m.y <= 1040.0, "{} at {} {}", kind.id, m.x, m.y);
                assert!(m.frame() < 64);
                if !poses.contains(&m.pose) {
                    poses.push(m.pose);
                }
            }
            assert!(m.distance > 200.0 && poses.len() >= 4, "{} {poses:?}", kind.id);
            assert_eq!(poses.contains(&Pose::Rise), kind.jumps(), "{}", kind.id);
        }
    }

    #[test]
    fn the_cat_has_a_day_of_its_own() {
        let mut m = pet("cat", vec![floor()]);
        let mut after = Vec::new();
        let mut last = m.pose;
        for _ in 0..120 * 1800 {
            m.step(1.0 / 120.0, true);
            assert!(m.x > 0.0 && m.x < 1920.0 && m.y <= 1040.0);
            if m.pose != last {
                after.push((last, m.pose));
                last = m.pose;
            }
        }
        for step in [(Pose::Doze, Pose::Sleep), (Pose::Sleep, Pose::Stretch), (Pose::Stretch, Pose::Idle), (Pose::Stalk, Pose::Rise)] {
            assert!(after.contains(&step), "{step:?}");
        }
        for pose in [Pose::Loaf, Pose::Knead, Pose::Groom, Pose::Walk, Pose::Sneak, Pose::Catch, Pose::Roll, Pose::Box, Pose::Drink] {
            assert!(after.iter().any(|s| s.1 == pose), "{pose:?}");
        }
        for step in &after {
            if matches!(step.0, Pose::Catch | Pose::Roll | Pose::Box | Pose::Drink | Pose::Sneak) {
                assert!(matches!(step.1, Pose::Idle), "{step:?}");
            }
        }
        assert!(!after.iter().any(|s| matches!(s.1, Pose::Eat | Pose::Tap)), "only when there is a reason");
        assert!(m.perform(Pose::Eat));
        while m.pose == Pose::Eat {
            m.step(1.0 / 120.0, false);
        }
        assert_eq!(m.pose, Pose::Pet);
        assert!(!pet("dog", vec![floor()]).perform(Pose::Eat));
    }

    #[test]
    fn a_thrown_pet_lands_on_the_window_below() {
        let mut m = pet("cat", vec![floor(), ledge(400.0, 900.0, 700.0)]);
        m.grab();
        (m.x, m.y) = (600.0, 300.0);
        m.release(50.0, 0.0);
        while m.support.is_none() {
            m.step(1.0 / 120.0, true);
        }
        assert_eq!((m.support, m.y, m.pose), (Some((7, 0)), 700.0, Pose::Land));
    }

    #[test]
    fn windows_carry_a_pet_or_slip_away() {
        let mut m = pet("cat", vec![floor(), ledge(400.0, 900.0, 700.0)]);
        (m.support, m.x, m.y) = (Some((7, 0)), 600.0, 700.0);
        let (s, r) = world(vec![floor(), ledge(430.0, 930.0, 704.0)]);
        assert!(m.set_world(s, r));
        assert_eq!((m.x, m.y, m.support), (630.0, 704.0, Some((7, 0))));
        let (s, r) = world(vec![floor(), ledge(430.0, 930.0, 800.0)]);
        m.set_world(s, r);
        assert_eq!((m.support, m.pose), (None, Pose::Fall));
    }

    #[test]
    fn goals_are_walked_to_and_slept_at() {
        let mut m = pet("elephant", vec![floor()]);
        (m.goal, m.goal_sleep) = (Some(700.0), true);
        for _ in 0..120 * 20 {
            m.step(1.0 / 120.0, true);
        }
        assert!(m.sleeping && (m.x - 700.0).abs() < 5.0);
        assert!(!pet("cat", vec![floor()]).reaches(3000.0));
    }
}
