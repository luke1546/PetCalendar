//! What pets do beside telling the schedule: they play with a toy, greet each other, sleep on a cushion
//! and say something when they are petted, fed or liked more.
use super::bubble::Role;
use super::draw;
use super::layer::{Layer, Picture};
use super::motion::{clamp, Motion, Pose, Surface};
use super::pet::{Id, Pet};
use super::{event, Pets};
use crate::canvas::Rect;
use crate::focus;
use petcalendar_core::date::Moment;
use petcalendar_core::pets as words;
use petcalendar_core::pets::Stats;
use petcalendar_core::zone::{epoch_ms, now_local, today};
use std::collections::{HashMap, HashSet};
use windows::core::w;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// A pet's day so far.
#[derive(Default)]
struct Day {
    from: f64,
    meets: i32,
    petted: i32,
    played: i32,
    level_up: usize,
    slept: bool,
    quiet_until: i64,
}

struct Meeting {
    a: Id,
    b: Id,
    start: i64,
    line: usize,
    replied: bool,
}

pub struct Bed {
    pub layer: Layer,
    picture: Picture,
    s: f64,
    grab: Option<i32>,
    dragging: bool,
    area: Rect,
}

struct Toy {
    layer: Layer,
    picture: Option<Picture>,
    s: f64,
}

#[derive(Default)]
pub struct Life {
    date: String,
    days: HashMap<Id, Day>,
    meeting: Option<Meeting>,
    met: HashMap<(Id, Id), i64>,
    next_meeting: i64,
    next_walk: i64,
    /// Two pets on their way to each other.
    expected: Option<(Id, Id)>,
    pub bed: Option<Bed>,
    pub bed_time: bool,
    sleepers: HashSet<Id>,
    /// Woken or carried away: left alone until morning.
    excused: HashSet<Id>,
    toy: Option<Toy>,
    pub toy_pet: Option<Id>,
    next_jump: i64,
}

const GREETINGS: [&str; 4] = ["{0} 안녕! 🐾", "{0}, 산책 중이야?", "{0}, 같이 놀자!", "{0}, 오늘 뭐 했어?"];
const REPLIES: [&str; 4] = ["{0} 반가워! 😊", "응! 날씨가 좋아서 ☀️", "좋아! 잡아봐라~ 🏃", "나는 낮잠 잤어 💤"];

/// Greetings that already end the name with a comma would show two.
fn greet(line: &str, name: &str) -> String {
    let call = words::call(name);
    let call = if line.starts_with("{0},") { call.trim_end_matches(',') } else { &call };
    line.replace("{0}", call)
}

/// From the pointer to the outline of a pet.
pub fn toy_distance(m: &Motion, at: (i32, i32)) -> f64 {
    let (px, py) = (f64::from(at.0), f64::from(at.1));
    let x = clamp(px, m.x - m.size / 2.0, m.x + m.size / 2.0);
    let y = clamp(py, m.y - m.size * 0.875, m.y + m.size * 0.125);
    (px - x).hypot(py - y)
}

fn pair(a: Id, b: Id) -> (Id, Id) {
    (a.min(b), a.max(b))
}

/// Seconds since the user did anything.
fn idle() -> f64 {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return 0.0;
        }
        f64::from(GetTickCount().wrapping_sub(info.dwTime)) / 1000.0
    }
}

impl Bed {
    fn new() -> Bed {
        let layer = Layer::new(w!("PetCalendarBed"), "펫 캘린더 · 펫 침대", false, event);
        Bed { layer, picture: Picture::new(1, 1), s: 0.0, grab: None, dragging: false, area: Rect::default() }
    }
    fn place(&mut self, area: Rect, center: f64, s: f64) {
        self.area = area;
        if (s - self.s).abs() > 0.01 {
            self.s = s;
            self.picture = Picture::from_pixmap(&draw::bed(s as f32));
            self.layer.at.w = 0;
        }
        if !self.dragging {
            self.move_to(center.round() as i32 - self.picture.w / 2);
        }
    }
    fn move_to(&mut self, left: i32) {
        let x = left.min(self.area.right() - self.picture.w).max(self.area.x);
        let y = self.area.bottom() - (f64::from(self.picture.h) * 0.62).round() as i32;
        if self.layer.at.w == 0 {
            self.layer.draw(x, y, &self.picture);
        } else {
            self.layer.move_to(x, y);
        }
    }
    pub fn pressed(&mut self, x: i32) {
        self.grab = Some(x - self.layer.at.x);
        unsafe { SetCapture(self.layer.hwnd) };
    }
    pub fn pointed(&mut self, x: i32) {
        if let Some(grab) = self.grab {
            self.dragging = true;
            self.move_to(x - grab);
        }
    }
    /// Where it was put, as a part of the width of the screen.
    pub fn released(&mut self) -> Option<f64> {
        self.grab.take()?;
        let _ = unsafe { ReleaseCapture() };
        let middle = self.layer.at.x + self.picture.w / 2 - self.area.x;
        std::mem::take(&mut self.dragging).then(|| (f64::from(middle) / f64::from(self.area.w.max(1))).clamp(0.05, 0.95))
    }
}

impl Toy {
    fn show(&mut self, at: (i32, i32), s: f64) {
        let (x, y) = (at.0 + (4.0 * s) as i32, at.1 + (10.0 * s) as i32);
        if self.picture.is_none() || (self.s - s).abs() > 0.01 {
            self.s = s;
            let picture = self.picture.insert(Picture::from_pixmap(&draw::toy(s as f32)));
            self.layer.draw(x, y, picture);
        } else {
            self.layer.move_to(x, y);
            self.layer.show();
        }
    }
}

impl Pets {
    pub(super) fn start_life(&mut self) {
        let date = today().key();
        if self.life.date != date {
            self.life.date = date;
            self.life.days.clear();
        }
    }
    pub(super) fn stop_life(&mut self) {
        self.bubbles.retain(|b| b.role != Role::Note);
        self.end_toy();
        self.life.toy = None;
        self.end_meeting();
        self.wake_sleepers();
        self.life.bed = None;
    }
    /// A pet is gone.
    pub(super) fn forget(&mut self, id: Id) {
        if self.life.toy_pet == Some(id) {
            self.end_toy();
        }
        if self.life.meeting.as_ref().is_some_and(|m| m.a == id || m.b == id) {
            self.end_meeting();
        }
        self.life.days.remove(&id);
        self.life.sleepers.remove(&id);
        self.life.excused.remove(&id);
        self.life.met.retain(|k, _| k.0 != id && k.1 != id);
        self.bubbles.retain(|b| b.owner != id);
    }

    fn day(&mut self, id: Id) -> &mut Day {
        let from = self.pet(id).map_or(0.0, |p| p.m.distance);
        self.life.days.entry(id).or_insert_with(|| Day { from, ..Day::default() })
    }
    /// Today in numbers, for the diary.
    pub(super) fn stats(&self, id: Id) -> Stats {
        let (Some(day), Some(pet)) = (self.life.days.get(&id), self.pet(id)) else { return Stats::default() };
        let steps = ((pet.m.distance - day.from) / (pet.m.unit() * 9.0).max(1.0)).max(0.0) as i64;
        Stats { steps, meets: day.meets, slept: day.slept, level_up: day.level_up }
    }

    /// Everything that needs no more than a look now and then. Returns the milliseconds until the next.
    pub(super) fn live(&mut self) -> i64 {
        self.start_life();
        for id in self.ids() {
            self.day(id);
        }
        if focus::active() {
            self.end_meeting();
            if self.life.bed_time {
                self.wake_sleepers();
            }
        } else {
            self.go_to_bed();
            if self.life.toy_pet.is_none() {
                self.meet();
            }
        }
        let now = epoch_ms();
        self.bubbles.retain(|b| b.role != Role::Note || now < b.until);
        let busy = self.life.meeting.is_some() || self.bubbles.iter().any(|b| b.role == Role::Note);
        if busy {
            100
        } else {
            400
        }
    }

    // ---- Words ----
    /// A short line from one pet, in place of its last one.
    pub(super) fn speak(&mut self, id: Id, text: &str, seconds: i64) {
        if text.is_empty() || self.pet(id).is_none_or(|p| p.silent()) {
            return;
        }
        self.make_room(id);
        self.bubbles.retain(|b| b.role != Role::Note || b.owner != id);
        self.say(id, Role::Note, text, 0, false).until = epoch_ms() + seconds * 1000;
        self.next_life = 0.0;
    }
    /// Whether it is saying something of its own.
    pub(super) fn talks(&self, id: Id) -> bool {
        let now = epoch_ms();
        self.bubbles.iter().any(|b| b.role == Role::Note && b.owner == id && now < b.until)
    }
    /// A line that fits the kind of pet and how well it knows the user.
    pub(super) fn line(&mut self, id: Id, situation: &str) -> String {
        let Some((kind, level)) = self.pet(id).map(|p| (p.m.kind.id, p.level())) else { return String::new() };
        let random = &mut self.random;
        self.voice.say(kind, level, situation, &mut |n| random.below(n))
    }
    pub(super) fn hush(&mut self, id: Id) {
        self.bubbles.retain(|b| b.role != Role::Note || b.owner != id);
        if self.life.meeting.as_ref().is_some_and(|m| m.a == id || m.b == id) {
            self.end_meeting();
        }
    }
    pub(super) fn petted(&mut self, id: Id) {
        let now = epoch_ms();
        if self.pet(id).is_none() || self.talks(id) || now < self.day(id).quiet_until {
            return;
        }
        self.day(id).quiet_until = now + 12_000;
        let line = self.line(id, "pet");
        self.speak(id, &line, 4);
        self.day(id).petted += 1;
        if self.day(id).petted <= 5 {
            self.award(id, 1);
        }
    }
    pub(super) fn leveled_up(&mut self, id: Id, level: usize) {
        self.day(id).level_up = level;
        let Some(kind) = self.pet(id).map(|p| p.m.kind.id) else { return };
        let text = format!("{}\n💕 {} 사이가 됐어요!", self.voice.level_up(kind, level), words::level_name(level));
        self.speak(id, &text, 8);
        if let Some(pet) = self.pet_mut(id).filter(|p| !p.m.held) {
            pet.m.sleeping = false;
            pet.m.jump();
        }
    }

    // ---- The toy ----
    /// The nearest pet within 50 pixels of the pointer takes it up and keeps it up to 110 pixels away.
    /// The real pointer is left alone.
    pub(super) fn play(&mut self, pointer: (i32, i32), now: i64, pressed: bool) {
        if !self.prefs.toy_enabled || focus::active() || self.life.bed_time || self.list.is_empty() || pressed {
            return self.end_toy();
        }
        let dpi = self.world.monitor_at(f64::from(pointer.0), f64::from(pointer.1)).dpi;
        let sleepers = &self.life.sleepers;
        let free = |p: &&Pet| p.ready() && !p.hold && !(p.m.goal.is_some() && p.m.goal_sleep) && !sleepers.contains(&p.id);
        let near = |p: &&Pet| toy_distance(&p.m, pointer);
        let keeps = self.list.iter().find(|p| Some(p.id) == self.life.toy_pet).filter(free).filter(|p| near(p) <= 110.0 * dpi);
        let closest = || {
            let all = self.list.iter().filter(free).filter(|p| near(p) <= 50.0 * dpi);
            all.min_by(|a, b| near(a).total_cmp(&near(b)))
        };
        let next = keeps.or_else(closest).map(|p| p.id);
        if next != self.life.toy_pet {
            self.end_toy();
            let Some(id) = next else { return };
            self.end_meeting();
            self.life.toy_pet = Some(id);
            self.life.next_jump = 0;
            // Only now and then: a line every time the toy comes near was too chatty.
            if self.random.below(100) < 4 {
                let line = self.line(id, "toy");
                self.speak(id, &line, 4);
            }
            self.day(id).played += 1;
            if self.day(id).played <= 3 {
                self.award(id, 2);
            }
        }
        let Some(id) = self.life.toy_pet else { return };
        let toy = self.life.toy.get_or_insert_with(|| Toy {
            layer: Layer::new(w!("PetCalendarToy"), "펫 캘린더 · 장난감", true, event),
            picture: None,
            s: 1.0,
        });
        toy.show(pointer, dpi);
        let may_jump = now >= self.life.next_jump;
        let Some(pet) = self.pet_mut(id) else { return };
        if pet.m.sleeping {
            pet.m.wake();
        }
        pet.m.toy = Some(pointer.0.into());
        if may_jump && jump_for_toy(&mut pet.m, pointer, dpi) {
            self.life.next_jump = now + 1400;
        }
    }
    pub(super) fn end_toy(&mut self) {
        if let Some(toy) = &mut self.life.toy {
            toy.layer.hide();
        }
        if let Some(pet) = self.life.toy_pet.take().and_then(|id| self.pet_mut(id)) {
            pet.m.stop_toy();
        }
    }
    pub(super) fn raise_toy(&self) {
        if let Some(toy) = &self.life.toy {
            toy.layer.raise();
        }
    }

    // ---- Meetings ----
    fn can_meet(p: &Pet) -> bool {
        let calm = matches!(p.m.pose, Pose::Idle | Pose::Walk | Pose::Groom | Pose::Loaf | Pose::Knead);
        !p.silent() && p.ready() && !p.hold && p.m.support.is_some() && !p.m.sleeping && p.m.goal.is_none() && calm
    }
    fn meet(&mut self) {
        let now = epoch_ms();
        if let Some(m) = &self.life.meeting {
            let (a, b, age, line, replied) = (m.a, m.b, now - m.start, m.line, m.replied);
            if [a, b].into_iter().any(|id| self.pet(id).is_none_or(|p| p.m.held)) {
                return self.end_meeting();
            }
            if !replied && age > 1400 {
                self.bubbles.retain(|x| x.role != Role::Meeting);
                let name = self.pet(a).map(call_name).unwrap_or_default();
                self.say(b, Role::Meeting, &greet(REPLIES[line], &name), 0, false);
                if let Some(m) = &mut self.life.meeting {
                    m.replied = true;
                }
            }
            if age > 5200 {
                self.end_meeting();
                let jumps = self.random.part() < 0.35;
                if let Some(pet) = self.pet_mut(a).filter(|p| jumps && p.m.kind.jumps() && !p.m.held) {
                    pet.m.jump();
                }
            }
            return;
        }
        if now < self.life.next_meeting || self.list.len() < 2 {
            return;
        }
        let free: Vec<(Id, f64, f64, f64)> =
            self.list.iter().filter(|p| Self::can_meet(p)).map(|p| (p.id, p.m.x, p.m.y, p.m.size)).collect();
        let pairs: Vec<_> = free.iter().enumerate().flat_map(|(i, a)| free[i + 1..].iter().map(move |b| (*a, *b))).collect();
        for (a, b) in &pairs {
            let dx = (a.1 - b.1).abs();
            if (a.2 - b.2).abs() > 2.0 || dx < 8.0 || dx > (a.3 + b.3) * 0.55 {
                continue;
            }
            let key = pair(a.0, b.0);
            if self.life.met.get(&key).is_some_and(|until| now < *until) {
                continue;
            }
            // Not every brush-past turns into a chat.
            if self.life.expected != Some(key) && self.random.part() > 0.6 {
                self.life.met.insert(key, now + 30_000);
                continue;
            }
            self.life.expected = None;
            self.life.met.insert(key, now + 240_000);
            self.life.next_meeting = now + 40_000;
            return self.greet_each_other(a.0, b.0, now);
        }
        // Pets spread over a wide desktop rarely bump into each other, so now and then the two nearest
        // walk over to say hello.
        if now < self.life.next_walk {
            return;
        }
        self.life.next_walk = now + 15_000;
        if self.random.part() > 0.5 {
            return;
        }
        let apart = |p: &&((Id, f64, f64, f64), (Id, f64, f64, f64))| (p.0 .1 - p.1 .1).abs();
        let nearest = pairs
            .iter()
            .filter(|p| (p.0 .2 - p.1 .2).abs() <= 2.0 && apart(p) < 500.0)
            .filter(|p| self.life.met.get(&pair(p.0 .0, p.1 .0)).is_none_or(|until| now >= *until))
            .min_by(|p, q| apart(p).total_cmp(&apart(q)));
        let Some((a, b)) = nearest else { return };
        let (middle, gap) = ((a.1 + b.1) / 2.0, (a.3 + b.3) * 0.2);
        let gap = if a.1 < b.1 { -gap } else { gap };
        for (id, goal) in [(a.0, middle + gap), (b.0, middle - gap)] {
            if let Some(pet) = self.pet_mut(id) {
                (pet.m.goal, pet.m.goal_sleep) = (Some(goal), false);
            }
        }
        self.life.expected = Some(pair(a.0, b.0));
    }
    fn greet_each_other(&mut self, a: Id, b: Id, now: i64) {
        let (Some(ax), Some(bx)) = (self.pet(a).map(|p| p.m.x), self.pet(b).map(|p| p.m.x)) else { return };
        let ahead = if bx > ax { 1 } else { -1 };
        for (id, direction) in [(a, ahead), (b, -ahead)] {
            if let Some(pet) = self.pet_mut(id) {
                pet.hold(true);
                pet.m.direction = direction;
            }
        }
        let line = self.random.below(GREETINGS.len());
        let name = self.pet(b).map(call_name).unwrap_or_default();
        self.life.meeting = Some(Meeting { a, b, start: now, line, replied: false });
        self.say(a, Role::Meeting, &greet(GREETINGS[line], &name), 0, false);
        for id in [a, b] {
            self.day(id).meets += 1;
            if self.day(id).meets <= 3 {
                self.award(id, 1);
            }
        }
    }
    pub(super) fn end_meeting(&mut self) {
        let Some(m) = self.life.meeting.take() else { return };
        self.bubbles.retain(|b| b.role != Role::Meeting);
        for id in [m.a, m.b] {
            if let Some(pet) = self.pet_mut(id) {
                pet.hold(false);
            }
        }
    }

    // ---- The bed ----
    pub(super) fn wake_sleepers(&mut self) {
        for id in std::mem::take(&mut self.life.sleepers) {
            if let Some(pet) = self.pet_mut(id) {
                pet.m.goal = None;
                if pet.m.sleeping {
                    pet.m.wake();
                }
            }
        }
        self.life.excused.clear();
        self.life.bed_time = false;
    }
    fn go_to_bed(&mut self) {
        if !self.prefs.bed_enabled || self.list.is_empty() {
            self.life.bed = None;
            if self.life.bed_time {
                self.wake_sleepers();
            }
            return;
        }
        let monitor = self.world.primary();
        let (area, dpi) = (monitor.work, monitor.dpi);
        let center = f64::from(area.x) + f64::from(area.w) * self.prefs.bed_fraction.clamp(0.05, 0.95);
        let new = self.life.bed.is_none();
        let bed = self.life.bed.get_or_insert_with(Bed::new);
        bed.place(area, center, dpi);
        let (dragging, width) = (bed.dragging, f64::from(bed.picture.w));
        if new {
            // Pets and their names stay in front of the cushion.
            self.next_raise = 0.0;
        }
        let night = is_night(now_local()) || self.force_bed;
        if dragging || !(night || idle() >= 600.0) {
            if self.life.bed_time {
                self.wake_sleepers();
            }
            return;
        }
        self.life.bed_time = true;
        let mut place = 0;
        for id in self.ids() {
            if self.life.excused.contains(&id) {
                continue;
            }
            let Some(pet) = self.pet(id) else { continue };
            if self.life.sleepers.contains(&id) {
                if !pet.m.sleeping && pet.m.goal.is_none() {
                    self.life.excused.insert(id);
                } else {
                    place += 1;
                }
                continue;
            }
            if pet.m.held || pet.hold || pet.hidden || !pet.m.reaches(center) {
                continue;
            }
            let side = if place % 2 == 1 { -1.0 } else { 1.0 };
            let offset = side * width * 0.4 * f64::from((place + 1) / 2);
            place += 1;
            if let Some(pet) = self.pet_mut(id) {
                pet.m.sleeping = false;
                (pet.m.goal, pet.m.goal_sleep) = (Some(center + offset), true);
            }
            self.life.sleepers.insert(id);
            self.day(id).slept = true;
        }
    }
}

fn is_night(now: Moment) -> bool {
    now.hour() >= 23 || now.hour() < 6
}

fn call_name(p: &Pet) -> String {
    let name = p.name.trim();
    if name.is_empty() {
        p.m.kind.name.into()
    } else {
        name.into()
    }
}

/// Jumps to a place nearer to the toy, or up at it.
fn jump_for_toy(m: &mut Motion, at: (i32, i32), dpi: f64) -> bool {
    if !m.kind.jumps() || m.pose == Pose::Crouch {
        return false;
    }
    let Some(here) = m.here().cloned() else { return false };
    let (x, y) = (f64::from(at.0), f64::from(at.1));
    let (dx, dy) = (x - m.x, y - (m.y - m.size * 0.375));
    let pad = here.pad(m.size);
    let edge = if dx < 0.0 { m.x <= here.left + pad + 12.0 * dpi } else { m.x >= here.right - pad - 12.0 * dpi };
    if dy.abs() <= 35.0 * dpi && !edge {
        return false;
    }
    let current = dx.hypot(dy);
    let size = m.size;
    let target = |s: &Surface| {
        let pad = s.pad(size);
        let to = clamp(x, s.left + pad, s.right - pad);
        (to, s.y, (to - x).hypot(s.y - size * 0.375 - y))
    };
    let mut targets: Vec<_> = m.surfaces.iter().filter(|s| s.id != here.id).map(target).collect();
    targets.retain(|t| t.2 < current - 16.0 * dpi);
    targets.sort_by(|a, b| a.2.total_cmp(&b.2));
    if targets.into_iter().any(|t| m.jump_toward(t.0, t.1)) {
        return true;
    }
    dy < -35.0 * dpi && m.jump_toward(clamp(x, here.left + pad, here.right - pad), m.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_called_without_two_commas() {
        assert_eq!(greet(GREETINGS[0], "호두"), "호두야 안녕! 🐾");
        assert_eq!(greet(GREETINGS[1], "Max"), "Max, 산책 중이야?");
        assert_eq!(greet(GREETINGS[2], "별"), "별아, 같이 놀자!");
    }

    #[test]
    fn nights_are_from_eleven_to_six() {
        let at = |h| today().at(h, 30);
        assert!(is_night(at(23)) && is_night(at(5)) && !is_night(at(6)) && !is_night(at(22)));
    }
}
