//! One pet on the desktop: its window, its name and what the mouse does with it.
use super::art::{self, Art, Palette, Sprites};
use super::bubble::Anchor;
use super::cat::{self, Rig};
use super::clock::MOVING;
use super::draw;
use super::layer::{Layer, Picture};
use super::motion::{Motion, Pose, Species};
use super::world::World;
use crate::panel::Proc;
use petcalendar_core::pets::{self as words, Record, SILENT};
use std::sync::Arc;
use windows::core::w;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The window of a pet, which also names it for everything outside.
pub type Id = i64;

struct Press {
    at: (i32, i32),
    /// From the pointer to the pet.
    grab: (f64, f64),
    dragging: bool,
}

struct Tag {
    layer: Layer,
    picture: Picture,
    s: f64,
}

pub enum Click {
    Once,
    Twice,
}

pub struct Pet {
    pub id: Id,
    pub layer: Layer,
    pub m: Motion,
    pub palette: Palette,
    pub name: String,
    pub personality: i32,
    pub affinity: i32,
    pub fed_at: String,
    /// Stands still because it is talking.
    pub hold: bool,
    /// Something covers the whole screen.
    pub hidden: bool,
    pub menu: bool,
    pub dpi: f64,
    /// Where on the floor it is put, as a part of the width.
    place: f64,
    /// What moves the cat; the others have a picture for every moment.
    rig: Option<Rig>,
    sprites: Option<Arc<Sprites>>,
    picture: Option<Picture>,
    drawn: Option<(usize, i32, i32)>,
    /// When the picture of the cat was made; it is as good as new for a while.
    pub drawn_at: f64,
    tag: Option<Tag>,
    press: Option<Press>,
    samples: Vec<((i32, i32), f64)>,
    last_click: (f64, (i32, i32)),
    resting: bool,
    was_sleeping: bool,
}

impl Pet {
    pub fn new(kind: &'static Species, palette: Palette, place: f64, proc: Proc) -> Pet {
        let layer = Layer::new(w!("PetCalendarPet"), "", false, proc);
        let id = layer.hwnd.0 as i64;
        Pet {
            id,
            layer,
            m: Motion::new(id as u64 ^ petcalendar_core::zone::epoch_ms() as u64, kind),
            palette,
            name: String::new(),
            personality: 2,
            affinity: 0,
            fed_at: String::new(),
            hold: false,
            hidden: false,
            menu: false,
            dpi: 1.0,
            place,
            rig: kind.lively().then(|| Rig::new(id as u64 ^ 77)),
            sprites: None,
            picture: None,
            drawn: None,
            drawn_at: f64::NEG_INFINITY,
            tag: None,
            press: None,
            samples: Vec::new(),
            last_click: (f64::NEG_INFINITY, (0, 0)),
            resting: false,
            was_sleeping: false,
        }
    }

    pub fn record(&self) -> Record {
        Record {
            species: self.m.kind.id.into(),
            palette: self.palette.name.into(),
            name: self.name.clone(),
            fed_at: self.fed_at.clone(),
            personality: self.personality,
            affinity: self.affinity,
        }
    }
    pub fn silent(&self) -> bool {
        self.personality == SILENT
    }
    pub fn level(&self) -> usize {
        words::level(self.affinity)
    }
    pub fn dragging(&self) -> bool {
        self.press.as_ref().is_some_and(|p| p.dragging)
    }
    /// Free to say something.
    pub fn ready(&self) -> bool {
        !self.hidden && !self.dragging() && !self.m.held && !self.menu
    }
    pub fn stands(&self) -> bool {
        self.m.support.is_some() && self.m.pose != Pose::Crouch
    }
    pub fn hold(&mut self, on: bool) {
        if on && !self.hold && self.m.support.is_some() && matches!(self.m.pose, Pose::Walk | Pose::Stalk | Pose::Sneak) {
            self.m.vx = 0.0;
            self.m.set_pose(Pose::Idle);
        }
        self.hold = on;
    }

    // ---- Place ----
    fn at(&self) -> (f64, f64) {
        (self.m.x, self.m.y - 1.0)
    }
    fn resize(&mut self, world: &World, dip: i32) {
        let (x, y) = self.at();
        self.dpi = world.monitor_at(x, y).dpi;
        self.m.size = (f64::from(dip) * self.m.kind.scale * self.dpi).clamp(32.0, 512.0);
    }
    /// Takes what is around it as it is now. True when it was carried along.
    pub fn look_around(&mut self, world: &World, dip: i32) -> bool {
        let size = self.m.size;
        self.resize(world, dip);
        let moved = self.m.set_world(world.surfaces(self.m.size), world.screens.clone());
        if moved || self.m.size != size {
            self.drawn_at = f64::NEG_INFINITY;
        }
        let (x, y) = self.at();
        if !self.m.held && !world.monitors.iter().any(|m| m.bounds.has(x as i32, y as i32)) {
            self.home(world, dip);
        }
        let (x, y) = self.at();
        self.hidden = world.covered(x, y);
        if self.hidden {
            self.layer.hide();
            if let Some(tag) = &mut self.tag {
                tag.layer.hide();
            }
        }
        moved
    }
    pub fn home(&mut self, world: &World, dip: i32) {
        self.cancel_drag(false);
        let (floor, area) = (world.floor(world.primary()), world.primary().work);
        self.m.set_world(world.surfaces(self.m.size), world.screens.clone());
        self.m.reset(f64::from(area.x) + f64::from(area.w) * self.place, &floor);
        self.resize(world, dip);
        self.drawn = None;
        self.drawn_at = f64::NEG_INFINITY;
    }
    /// Falls from the middle of the screen.
    pub fn drop_in(&mut self, world: &World) {
        let area = world.primary().work;
        self.m.grab();
        (self.m.x, self.m.y) = (f64::from(area.x) + f64::from(area.w) / 2.0, f64::from(area.y) + f64::from(area.h) / 2.0);
        self.m.release(0.0, 0.0);
    }

    // ---- Time ----
    pub fn pulse(&mut self, dt: f64, now: f64, rest: bool, pointer: (i32, i32)) {
        if self.hidden || self.menu {
            return;
        }
        self.live(dt, now, rest, pointer);
        if let Some(rig) = &mut self.rig {
            rig.step(&self.m, dt, self.m.size as f32 / cat::SHARE);
            if rig.notice(&self.m, pointer) {
                self.m.turn();
            }
        }
    }
    fn live(&mut self, dt: f64, now: f64, rest: bool, pointer: (i32, i32)) {
        if let Some(press) = self.press.as_ref().filter(|p| p.dragging) {
            (self.m.x, self.m.y) = (f64::from(pointer.0) + press.grab.0, f64::from(pointer.1) + press.grab.1);
            self.samples.push((pointer, now));
            self.samples.retain(|s| now - s.1 <= 0.12);
        }
        if rest && !self.m.held && self.m.support.is_some() && self.m.pose != Pose::Land {
            if !std::mem::replace(&mut self.resting, true) {
                self.was_sleeping = self.m.sleeping;
            }
            return self.m.rest(dt);
        }
        if std::mem::take(&mut self.resting) && !self.was_sleeping {
            self.m.wake();
        }
        // Small steps, so that motion is even at any frame rate.
        let free = !rest && self.press.is_none() && !self.hold;
        let mut left = dt;
        while left > 1e-6 {
            let step = left.min(1.0 / 120.0);
            self.m.step(step, free);
            left -= step;
        }
    }

    /// Microseconds until there is something new to see.
    pub fn pace(&self) -> u32 {
        let calm = 125_000;
        if self.dragging() || self.m.held {
            return MOVING;
        }
        if self.hidden || self.menu {
            return calm;
        }
        if self.rig.is_some() {
            return match self.m.pose {
                Pose::Sleep => 100_000,
                Pose::Idle | Pose::Loaf | Pose::Doze => 40_000,
                Pose::Groom | Pose::Pet | Pose::Knead | Pose::Tap | Pose::Eat => 30_000,
                Pose::Catch | Pose::Roll | Pose::Box | Pose::Drink => 30_000,
                _ => MOVING,
            }
            .max(MOVING);
        }
        let fps = match self.m.pose {
            Pose::Idle => 4.0,
            Pose::Sleep => 3.0,
            Pose::Groom | Pose::Pet => 8.0,
            _ => return MOVING,
        };
        let rate = fps * self.m.kind.tempo();
        let left = (1.0 - (self.m.age * rate).fract()) / rate;
        ((left * 1e6) as u32 + 1000).clamp(MOVING, calm)
    }

    // ---- Pictures ----
    /// Drawing a cat takes a while, so one that sits still is not drawn as often as another one walks.
    pub fn due(&self, now: f64) -> bool {
        // Half a frame early is better than half a frame late.
        !self.layer.shown || self.rig.is_none() || now - self.drawn_at + 0.008 >= f64::from(self.pace()) / 1e6
    }
    pub fn lively(&self) -> bool {
        self.rig.is_some()
    }
    fn size(&self) -> i32 {
        self.m.size.round() as i32
    }
    pub fn draw(&mut self, art: &mut Art) {
        if self.hidden {
            return;
        }
        let wanted = if self.rig.is_some() { cat::CELL } else { self.size() };
        if self.sprites.as_ref().is_none_or(|s| s.size != wanted) {
            if let Some(sprites) = art.get(self.m.kind, &self.palette, wanted) {
                self.sprites = Some(sprites);
            }
        }
        // Until the new size is there the old one stays.
        let Some(sprites) = &self.sprites else { return };
        if let Some(rig) = &self.rig {
            let (picture, (left, top)) = rig.draw(&sprites.frames, self.m.direction, self.picture.take());
            self.layer.draw(self.m.x.round() as i32 + left, self.m.y.round() as i32 + top, &picture);
            self.picture = Some(picture);
            return self.place_tag();
        }
        let size = sprites.size;
        let x = (self.m.x - f64::from(size) / 2.0).round() as i32;
        let y = (self.m.y - f64::from(size) * 0.875).round() as i32;
        let look = (self.m.frame(), self.m.direction, size);
        if self.drawn != Some(look) || !self.layer.shown {
            let picture = self.picture.take().filter(|p| p.w == size).unwrap_or_else(|| Picture::new(size, size));
            let picture = self.picture.insert(picture);
            let frame = &sprites.frames[look.0];
            let pixels = picture.pixels();
            pixels.fill(0);
            for (i, row) in frame.pixels.chunks_exact(frame.area.w.max(1) as usize).enumerate() {
                let start = ((frame.area.y + i as i32) * size) as usize;
                let line = &mut pixels[start..start + size as usize];
                if look.1 < 0 {
                    let right = (size - frame.area.x) as usize;
                    line[..right].iter_mut().rev().zip(row).for_each(|(to, from)| *to = *from);
                } else {
                    line[frame.area.x as usize..][..row.len()].copy_from_slice(row);
                }
            }
            self.layer.draw(x, y, picture);
            self.drawn = Some(look);
        } else {
            self.layer.move_to(x, y);
        }
        self.place_tag();
    }

    pub fn retitle(&mut self) {
        let name = if self.name.is_empty() { self.m.kind.name } else { &self.name };
        self.layer.title(&format!("펫 캘린더 · 데스크톱 펫 · {name} · {}", self.palette.name));
        self.retag();
    }
    /// Draws the name anew: it, the hearts, the font or the monitor changed.
    pub fn retag(&mut self) {
        if self.name.is_empty() {
            self.tag = None;
            return;
        }
        let text = format!("{}{}", self.name, words::hearts(self.level()));
        let picture = Picture::from_pixmap(&draw::tag(&text, self.dpi as f32));
        let layer = self.tag.take().map(|t| t.layer).unwrap_or_else(|| {
            extern "system" fn none(
                h: windows::Win32::Foundation::HWND,
                m: u32,
                w: windows::Win32::Foundation::WPARAM,
                l: windows::Win32::Foundation::LPARAM,
            ) -> windows::Win32::Foundation::LRESULT {
                unsafe { DefWindowProcW(h, m, w, l) }
            }
            Layer::new(w!("PetCalendarTag"), "", true, none)
        });
        self.tag = Some(Tag { layer, picture, s: self.dpi });
        let tag = self.tag.as_mut().expect("just set");
        tag.layer.at.w = 0;
    }
    fn place_tag(&mut self) {
        if self.tag.as_ref().is_some_and(|t| (t.s - self.dpi).abs() > 0.01) {
            self.retag();
        }
        let head = if self.rig.is_some() {
            self.m.y.round() as i32 - Rig::height(self.m.size as f32 / cat::SHARE)
        } else {
            (self.m.y - self.m.size * 0.875).round() as i32 + self.sprites.as_ref().map_or(0, |s| s.head)
        };
        let Some(tag) = &mut self.tag else { return };
        let x = self.m.x.round() as i32 - tag.picture.w / 2;
        let y = head - tag.picture.h - (2.0 * tag.s).round() as i32;
        if tag.layer.at.w == 0 {
            tag.layer.draw(x, y, &tag.picture);
        } else {
            tag.layer.move_to(x, y);
            tag.layer.show();
        }
    }
    pub fn raise_tag(&self) {
        if let Some(tag) = &self.tag {
            tag.layer.raise();
        }
    }

    pub fn anchor(&self, world: &World) -> Anchor {
        let (x, y) = self.at();
        let monitor = world.monitor_at(x, y);
        let head = (self.m.y - self.m.size * 0.875).round() as i32;
        let top = self.tag.as_ref().filter(|t| t.layer.shown).map_or(head, |t| head.min(t.layer.at.y - 2));
        Anchor {
            x: self.m.x,
            y: self.m.y,
            size: self.m.size,
            top,
            fur: art::fur(self.m.kind.id, &self.palette),
            species: self.m.kind.id,
            work: monitor.work,
            s: monitor.dpi as f32,
        }
    }

    // ---- The mouse ----
    pub fn pressed(&mut self, at: (i32, i32)) {
        let grab = (self.m.x - f64::from(at.0), self.m.y - f64::from(at.1));
        self.press = Some(Press { at, grab, dragging: false });
        unsafe { SetCapture(self.layer.hwnd) };
    }
    pub fn pointed(&mut self, at: (i32, i32), now: f64) {
        let Some(press) = &mut self.press else { return };
        if !press.dragging && (at.0 - press.at.0).abs() + (at.1 - press.at.1).abs() > 5 {
            press.dragging = true;
            self.samples = vec![(press.at, now - 0.02)];
            self.m.grab();
        }
    }
    pub fn released(&mut self, at: (i32, i32), now: f64, rest: bool) -> Option<Click> {
        let press = self.press.take()?;
        let _ = unsafe { ReleaseCapture() };
        self.drawn = None;
        if press.dragging {
            self.last_click.0 = f64::NEG_INFINITY;
            (self.m.x, self.m.y) = (f64::from(at.0) + press.grab.0, f64::from(at.1) + press.grab.1);
            // Thrown as fast as it was moved lately.
            let first = self.samples.iter().find(|s| now - s.1 <= 0.1).copied();
            let speed = first.filter(|f| now - f.1 >= 0.008).map_or((0.0, 0.0), |(from, then)| {
                let k = 0.65 / (now - then);
                (f64::from(at.0 - from.0) * k, f64::from(at.1 - from.1) * k)
            });
            self.let_go(speed, rest);
            return None;
        }
        self.m.wake();
        let near = |a: i32, b: i32, metric| (a - b).abs() <= unsafe { GetSystemMetrics(metric) } / 2;
        let (then, place) = self.last_click;
        let quick = (now - then) * 1000.0 <= f64::from(unsafe { GetDoubleClickTime() });
        let twice = quick && near(at.0, place.0, SM_CXDOUBLECLK) && near(at.1, place.1, SM_CYDOUBLECLK);
        self.last_click = (if twice { f64::NEG_INFINITY } else { now }, at);
        Some(if twice { Click::Twice } else { Click::Once })
    }
    fn let_go(&mut self, speed: (f64, f64), rest: bool) {
        let (vx, vy) = if rest { (0.0, 0.0) } else { speed };
        self.m.release(vx, vy);
        if rest {
            self.resting = false;
        }
        self.samples.clear();
    }
    pub fn cancel_drag(&mut self, rest: bool) {
        if let Some(press) = self.press.take() {
            if press.dragging {
                self.let_go((0.0, 0.0), rest);
            }
            let _ = unsafe { ReleaseCapture() };
        }
    }
}
