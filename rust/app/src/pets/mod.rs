//! The desktop pets. They live on the window thread: a clock asks for frames, everything else happens
//! in between. Functions here are for the rest of the app; nothing in this module needs the app itself.
pub mod art;
mod bubble;
mod cat;
mod clock;
mod draw;
mod layer;
mod life;
pub mod motion;
mod pet;
mod speech;
mod world;

use crate::canvas::Rect;
use crate::focus;
use crate::host;
use crate::menu::Menu;
use crate::panel;
use crate::prompt::{self, Prompt};
use crate::shell;
use crate::timer::Timer;
use art::{Art, Bag, Palette};
use bubble::{Bubble, Part, Role};
use clock::{Clock, MOVING, WM_FRAME};
use life::Life;
use motion::{Pose, Random, Species};
use pet::{Click, Id, Pet};
use petcalendar_core::alarms::Alarm;
use petcalendar_core::date::Day;
use petcalendar_core::model::State;
use petcalendar_core::pets::{self as words, Diary, DiaryBook, Preferences, Record, Voice, MOST_PETS, SILENT};
use petcalendar_core::zone::{epoch_ms, iso_utc, today};
use petcalendar_core::{AppError, Result};
use serde_json::{json, Value};
use speech::Speech;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use world::World;

/// For the cats in one frame. The rest of the time is for the mouse and everything else.
const DRAWING: Duration = Duration::from_millis(9);
/// Between two snacks.
const DIGESTION: i64 = 10 * 60_000;
const TALKATIVE: [&str; 6] =
    ["수다쟁이 · 1~2분", "말이 많은 편 · 3~5분", "보통 · 5~10분", "조용한 편 · 10~30분", "과묵함 · 30분~1시간", "말 안 함"];
const SIZES: [(i32, &str); 3] = [(64, "작게"), (96, "보통"), (128, "크게")];

struct Pets {
    path: PathBuf,
    size_path: PathBuf,
    prefs: Preferences,
    diary: DiaryBook,
    enabled: bool,
    list: Vec<Pet>,
    bubbles: Vec<Bubble>,
    state: Arc<State>,
    world: Rc<World>,
    art: Art,
    voice: Voice,
    random: Random,
    species: Bag<&'static str>,
    colors: HashMap<&'static str, Bag<Palette>>,
    /// Size of the pets before scaling: 64, 96 or 128.
    dip: i32,
    life: Life,
    speech: Speech,
    clock: Clock,
    started: Instant,
    last_frame: f64,
    frames: u64,
    next_world: f64,
    /// A carried pet looks around more often until then.
    fast_until: f64,
    next_life: f64,
    next_speech: f64,
    next_raise: f64,
    suspended: bool,
    test_utc: Option<i64>,
    /// `PETCAL_BEDTIME=1` makes it night, for trying out.
    force_bed: bool,
    later: Option<Timer>,
}

thread_local! {
    static PETS: RefCell<Option<Pets>> = const { RefCell::new(None) };
}

/// None while the pets are busy or not there.
fn with<T>(work: impl FnOnce(&mut Pets) -> T) -> Option<T> {
    PETS.with(|p| p.try_borrow_mut().ok()?.as_mut().map(work))
}
fn change(work: impl FnOnce(&mut Pets) -> Result<()>) -> Result<()> {
    with(work).unwrap_or_else(|| Err(AppError::new(409, "잠시 뒤에 다시 해 주세요.")))
}
fn log(result: Result<()>) {
    if let Err(e) = result {
        shell::log(&e.message);
    }
}
fn gone() -> AppError {
    AppError::new(404, "이 펫을 찾지 못했습니다.")
}
fn utc_text(ms: i64) -> String {
    iso_utc(ms)
}
fn parse_utc(text: &str) -> Option<i64> {
    crate::settings::parse_iso(text).map(|m| m.0 * 1000)
}

/// Tells the rest of the app that something about the pets changed.
fn notify() {
    host::send(|app| app.outside_changed());
    // Reminders go to a pet while there is one to tell them.
    host::run_soon(|| shell::route(false, false));
}

impl Pets {
    fn open(dir: &Path, fresh: bool) -> Pets {
        let path = dir.join("pets.json");
        let (prefs, save) = match Preferences::read(&path) {
            Ok(Some(prefs)) => {
                // The toy is switched off once in files from before 3.4.
                let old = std::fs::read_to_string(&path).is_ok_and(|t| !t.contains("toyDefaultOff"));
                (prefs, old)
            }
            Ok(None) => (Preferences { enabled: fresh, toy_default_off: true, ..Preferences::default() }, fresh),
            Err(e) => {
                shell::log(&e.message);
                shell::preserved("펫 설정", petcalendar_core::store::preserve(&path));
                (Preferences { toy_default_off: true, ..Preferences::default() }, false)
            }
        };
        let (diary, broken) = DiaryBook::open(dir);
        if broken {
            shell::preserved("펫 일기", petcalendar_core::store::preserve(&dir.join("pet-diary.json")));
        }
        let size_path = dir.join("pets").join("size.txt");
        let size = std::fs::read_to_string(&size_path).ok().and_then(|t| t.trim().parse().ok());
        let mut voice = Voice::default();
        voice.title.clone_from(&prefs.title);
        let pets = Pets {
            path,
            size_path,
            diary,
            enabled: false,
            list: Vec::new(),
            bubbles: Vec::new(),
            state: shell::state(),
            world: Rc::default(),
            art: Art::default(),
            voice,
            random: Random::new(epoch_ms() as u64 ^ u64::from(std::process::id()) << 32),
            species: Bag::new(words::SPECIES.map(|s| s.0).to_vec()),
            colors: HashMap::new(),
            dip: size.filter(|v| SIZES.iter().any(|s| s.0 == *v)).unwrap_or(96),
            life: Life::default(),
            speech: Speech::default(),
            clock: Clock::new(event),
            started: Instant::now(),
            last_frame: 0.0,
            frames: 0,
            next_world: 0.0,
            fast_until: 0.0,
            next_life: 0.0,
            next_speech: 0.0,
            next_raise: 0.0,
            suspended: false,
            test_utc: None,
            force_bed: std::env::var("PETCAL_BEDTIME").is_ok_and(|v| v == "1"),
            later: None,
            prefs,
        };
        if save {
            log(pets.prefs.save(&pets.path));
        }
        pets
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }
    fn utc(&self) -> i64 {
        self.test_utc.unwrap_or_else(epoch_ms)
    }
    fn ids(&self) -> Vec<Id> {
        self.list.iter().map(|p| p.id).collect()
    }
    fn pet(&self, id: Id) -> Option<&Pet> {
        self.list.iter().find(|p| p.id == id)
    }
    fn pet_mut(&mut self, id: Id) -> Option<&mut Pet> {
        self.list.iter_mut().find(|p| p.id == id)
    }
    fn can_notify(&self) -> bool {
        self.enabled && self.list.iter().any(|p| !p.silent())
    }

    // ---- Saving ----
    fn save(&mut self) -> Result<()> {
        if self.enabled {
            self.prefs.pets = self.list.iter().map(Pet::record).collect();
        }
        self.prefs.save(&self.path)
    }
    /// Saves a change of the preferences, or takes it back.
    fn set(&mut self, change: impl FnOnce(&mut Preferences)) -> Result<()> {
        let old = self.prefs.clone();
        change(&mut self.prefs);
        let result = self.save();
        if result.is_err() {
            self.prefs = old;
        }
        result
    }
    fn mark(&mut self, notice: String) {
        self.prefs.mark(notice);
        log(self.save());
    }
    fn write_diary(&mut self, id: Id, date: &str) {
        let (stats, end) = (self.stats(id), self.line(id, "diaryEnd"));
        let Some(pet) = self.pet(id) else { return };
        let (kind, name) = (pet.m.kind.id, words::display_name(&pet.name, pet.palette.name, pet.m.kind.id));
        log(self.diary.write(&self.state, date, kind, &name, stats, &end));
    }

    // ---- Coming and going ----
    fn enable(&mut self, on: bool) -> Result<()> {
        if on == self.enabled {
            return Ok(());
        }
        if on {
            self.look();
            let saved = self.prefs.pets.clone();
            self.enabled = true;
            if saved.is_empty() && !self.prefs.allow_empty {
                self.spawn(&motion::ALL[0], None, true);
            }
            for r in &saved {
                let Some(kind) = motion::find(&r.species) else { continue };
                let all = art::palettes(kind.id);
                let palette = all.iter().find(|p| p.name == r.palette).unwrap_or(&all[0]);
                self.spawn(kind, Some((*palette, r)), false);
            }
            self.prefs.enabled = true;
            if let Err(e) = self.save() {
                (self.enabled, self.prefs.enabled, self.prefs.pets) = (false, false, saved);
                self.send_all_away();
                return Err(e);
            }
            self.start_life();
            self.welcome();
            if !self.list.is_empty() {
                self.start_speech();
            }
            self.wake();
        } else {
            self.save()?;
            self.set(|p| p.enabled = false).inspect(|()| self.enabled = false)?;
            self.send_all_away();
        }
        notify();
        Ok(())
    }
    /// Lets go of everything on the screen.
    fn send_all_away(&mut self) {
        self.stop_life();
        self.stop_speech();
        self.list.clear();
        self.bubbles.clear();
        self.life = Life::default();
        self.art = Art::default();
        self.clock.pace(0);
    }
    fn spawn(&mut self, kind: &'static Species, saved: Option<(Palette, &Record)>, falls: bool) -> Id {
        let random = &mut self.random;
        let bag = self.colors.entry(kind.id).or_insert_with(|| Bag::new(art::palettes(kind.id)));
        let palette = saved.map_or_else(|| bag.next(random), |s| s.0);
        let mut pet = Pet::new(kind, palette, 0.1 + random.part() * 0.8, event);
        if let Some((_, r)) = saved {
            pet.name = words::clean_name(&r.name);
            pet.affinity = r.affinity.max(0);
            pet.fed_at = r.fed_at.clone();
        }
        let mood = saved.map_or(0, |s| s.1.personality);
        pet.personality = if (1..=SILENT).contains(&mood) { mood } else { 1 + random.below(5) as i32 };
        pet.home(&self.world, self.dip);
        if falls {
            pet.drop_in(&self.world);
        }
        pet.retitle();
        let id = pet.id;
        self.list.push(pet);
        self.next_raise = 0.0;
        id
    }
    fn add(&mut self, id: &str) -> Result<()> {
        if !self.enabled {
            return Err(AppError::new(409, "데스크톱 펫을 먼저 켜 주세요."));
        }
        let id = if id == "random" { self.species.next(&mut self.random) } else { id };
        let kind = motion::find(id).ok_or_else(|| AppError::new(400, "동물 종류를 확인해 주세요."))?;
        if self.list.len() >= MOST_PETS {
            return Err(AppError::new(409, format!("펫은 {MOST_PETS}마리까지 함께할 수 있어요.")));
        }
        self.look();
        let new = self.spawn(kind, None, true);
        if let Err(e) = self.save() {
            self.remove(new);
            return Err(e);
        }
        if !self.speech.running {
            self.start_speech();
        }
        self.wake();
        notify();
        Ok(())
    }
    fn remove(&mut self, id: Id) {
        self.forget(id);
        self.speaker_left(id);
        self.list.retain(|p| p.id != id);
        self.art.tidy();
        if self.list.is_empty() {
            self.stop_life();
            self.stop_speech();
            self.clock.pace(0);
        }
    }
    /// The user sent one away. Without any the pets are switched off.
    fn send_away(&mut self, id: Id) {
        self.remove(id);
        if self.list.is_empty() {
            self.prefs.pets.clear();
            (self.enabled, self.prefs.enabled) = (false, false);
        }
        log(self.save());
        notify();
    }
    fn send_unnamed(&mut self) -> Result<()> {
        let unnamed: Vec<Id> = self.list.iter().filter(|p| p.name.trim().is_empty()).map(|p| p.id).collect();
        if !self.enabled || unnamed.is_empty() {
            return Ok(());
        }
        let old = (self.prefs.pets.clone(), self.prefs.allow_empty);
        self.prefs.pets = self.list.iter().filter(|p| !unnamed.contains(&p.id)).map(Pet::record).collect();
        self.prefs.allow_empty = true;
        if let Err(e) = self.prefs.save(&self.path) {
            (self.prefs.pets, self.prefs.allow_empty) = old;
            return Err(e);
        }
        unnamed.into_iter().for_each(|id| self.remove(id));
        notify();
        Ok(())
    }

    // ---- Affinity and snacks ----
    fn award(&mut self, id: Id, points: i32) {
        let Some(pet) = self.pet_mut(id) else { return };
        let before = pet.level();
        pet.affinity = (pet.affinity + points).min(100_000);
        let after = pet.level();
        if after > before {
            pet.retag();
        }
        log(self.save());
        if after > before {
            self.leveled_up(id, after);
        }
    }
    fn digesting(&self, pet: &Pet) -> i64 {
        parse_utc(&pet.fed_at).map_or(0, |at| at + DIGESTION - epoch_ms()).clamp(0, DIGESTION)
    }
    fn feed(&mut self, id: Id) -> Result<()> {
        let pet = self.pet(id).ok_or_else(gone)?;
        let (kind, wait) = (pet.m.kind.id, self.digesting(pet));
        if self.prefs.snacks <= 0 {
            self.speak(id, "간식이 없어요 🍪\n할 일이나 일정을 끝내면 하나씩 생겨요!", 5);
            return Ok(());
        }
        if wait > 0 {
            let text = format!("{}\n({}분 뒤에 먹을 수 있어요)", self.voice.full(kind), (wait + 59_999) / 60_000);
            self.speak(id, &text, 5);
            return Ok(());
        }
        self.prefs.snacks -= 1;
        if let Some(pet) = self.pet_mut(id) {
            pet.fed_at = iso_utc(epoch_ms());
        }
        let text = format!("{}\n🍪 남은 간식 {}개", self.line(id, "snack"), self.prefs.snacks);
        self.speak(id, &text, 6);
        if let Some(pet) = self.pet_mut(id).filter(|p| !p.m.held && p.m.support.is_some()) {
            pet.m.sleeping = false;
            pet.m.goal = None;
            if !pet.m.perform(Pose::Eat) {
                pet.m.set_pose(Pose::Groom);
            }
        }
        self.award(id, 3);
        notify();
        Ok(())
    }
    /// The first time on a day everyone is a little happier; after days away they missed the user.
    fn welcome(&mut self) {
        let day = today();
        if self.prefs.last_seen == day.key() || self.list.is_empty() {
            return;
        }
        let away = Day::parse(&self.prefs.last_seen).is_some_and(|last| last.add(2).key() <= day.key());
        self.prefs.last_seen = day.key();
        for id in self.ids() {
            self.award(id, 2);
        }
        if away {
            self.later = Some(Timer::once(6000, || {
                with(|p| {
                    if let Some(id) = p.list.iter().find(|p| !p.silent() && !p.hidden).map(|p| p.id) {
                        let line = p.line(id, "longtime");
                        p.speak(id, &line, 7);
                    }
                });
            }));
        }
    }
    fn calendar_changed(&mut self, before: &State) {
        if !self.enabled {
            return;
        }
        let after = self.state.clone();
        let snacks = self.prefs.credit(before, &after);
        if snacks > 0 {
            for id in self.ids() {
                self.award(id, 4 * snacks);
            }
            log(self.save());
            notify();
        }
        self.speech.snacks += snacks;
        if let Some(all) = words::finished(before, &after, &today().key()) {
            self.celebrate(all, Some(before));
        } else if snacks > 0 {
            self.speech.snacks = 0;
            let free = |p: &&Pet| !p.silent() && !p.hidden && !p.hold && !self.talks(p.id);
            if let Some(id) = self.list.iter().find(free).map(|p| p.id) {
                let line = self.line(id, "done1");
                self.speak(id, &format!("{line}\n🍪 간식 +{snacks} (펫 우클릭 → 간식 주기)"), 6);
            }
        }
        self.wake();
    }

    // ---- Bubbles ----
    /// Shows words above a pet. There is one bubble of each kind for a pet.
    fn say(&mut self, id: Id, role: Role, text: &str, count: usize, has_event: bool) -> &mut Bubble {
        // Reminders and the schedule share one.
        let same = |b: &Bubble| b.owner == id && (b.role == role || b.role >= Role::Schedule && role >= Role::Schedule);
        let found = self.bubbles.iter().position(same);
        let at = found.unwrap_or_else(|| {
            self.bubbles.push(Bubble::new(id, role, event));
            self.next_raise = 0.0;
            self.wake();
            self.bubbles.len() - 1
        });
        let anchor = self.pet(id).filter(|p| !p.hidden).map(|p| p.anchor(&self.world));
        let bubble = &mut self.bubbles[at];
        bubble.present(text, role, count, has_event);
        if let Some(anchor) = anchor {
            bubble.follow(anchor);
        }
        bubble
    }

    // ---- Frames ----
    fn look(&mut self) {
        let new = World::capture();
        if self.world.monitors.is_empty() || !new.same(&self.world) {
            self.world = Rc::new(new);
        }
    }
    /// Makes the next frame come at once.
    fn wake(&mut self) {
        if !self.suspended && !self.list.is_empty() {
            self.clock.pace(MOVING);
        }
    }
    fn frame(&mut self) {
        let now = self.now();
        let dt = (now - self.last_frame).clamp(0.0, 0.25);
        self.last_frame = now;
        if self.suspended || self.list.is_empty() {
            return self.clock.pace(0);
        }
        self.frames += 1;
        if now >= self.next_world {
            self.look();
            for pet in &mut self.list {
                if pet.look_around(&self.world, self.dip) {
                    self.fast_until = now + 0.6;
                }
            }
            self.next_world = now + if now < self.fast_until { 0.04 } else { 0.25 };
        }
        let (rest, pointer) = (focus::active(), panel::cursor());
        for pet in &mut self.list {
            pet.pulse(dt, now, rest, pointer);
        }
        if self.prefs.toy_enabled || self.life.toy_pet.is_some() {
            let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0;
            self.play(pointer, epoch_ms(), [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(down));
        }
        if now >= self.next_life {
            self.next_life = now + self.live() as f64 / 1000.0;
        }
        if now >= self.next_speech {
            self.next_speech = now + self.talk() as f64 / 1000.0;
        }
        self.draw_pets(now);
        self.art.make(|key, sprites| {
            host::run_across(move || {
                with(|p| {
                    if p.enabled {
                        p.art.arrived(key, sprites);
                        p.wake();
                    }
                });
            });
        });
        let mut typing = false;
        for bubble in &mut self.bubbles {
            match self.list.iter().find(|p| p.id == bubble.owner && !p.hidden) {
                Some(pet) => {
                    bubble.follow(pet.anchor(&self.world));
                    typing |= bubble.type_on(now);
                }
                None => bubble.layer.hide(),
            }
        }
        if now >= self.next_raise {
            self.next_raise = now + 1.5;
            self.raise();
            self.art.tidy();
        }
        let mut gap = self.list.iter().map(Pet::pace).min().unwrap_or(0);
        if self.prefs.toy_enabled && !rest {
            gap = gap.min(50_000);
        }
        if typing {
            gap = gap.min(30_000);
        }
        self.clock.pace(gap);
    }
    /// Draws those that look different by now. With a crowd of cats not all get their turn in every
    /// frame: first the one in the hand, then those that waited longest.
    fn draw_pets(&mut self, now: f64) {
        let mut turns: Vec<&mut Pet> = self.list.iter_mut().filter(|p| p.due(now)).collect();
        turns.sort_by(|a, b| b.dragging().cmp(&a.dragging()).then(a.drawn_at.total_cmp(&b.drawn_at)));
        let start = Instant::now();
        for pet in turns {
            if pet.lively() && !pet.dragging() && start.elapsed() > DRAWING {
                continue;
            }
            pet.draw(&mut self.art);
            pet.drawn_at = now;
        }
    }
    /// Keeps everything above other windows that want to be on top, in a fixed order.
    fn raise(&mut self) {
        if let Some(bed) = &self.life.bed {
            bed.layer.raise();
        }
        self.list.iter().for_each(|p| p.layer.raise());
        self.list.iter().for_each(Pet::raise_tag);
        self.raise_toy();
        self.bubbles.sort_by_key(|b| b.role);
        self.bubbles.iter().for_each(|b| b.layer.raise());
    }

    // ---- The mouse ----
    fn mouse(&mut self, hwnd: HWND, msg: u32) {
        let (at, now) = (panel::cursor(), self.now());
        let id = hwnd.0 as i64;
        if let Some(pet) = self.pet_mut(id) {
            match msg {
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => pet.pressed(at),
                WM_MOUSEMOVE => pet.pointed(at, now),
                WM_LBUTTONUP => match pet.released(at, now, focus::active()) {
                    Some(Click::Once) => {
                        self.speaker_clicked(id);
                        self.petted(id);
                    }
                    Some(Click::Twice) => self.preview_by(id),
                    None => {}
                },
                WM_CAPTURECHANGED => pet.cancel_drag(focus::active()),
                WM_RBUTTONUP => host::run_soon(move || show_menu(id)),
                WM_CLOSE => return host::run_soon(move || send_away(id)),
                _ => return,
            }
            return self.wake();
        }
        if let Some(bed) = self.life.bed.as_mut().filter(|b| b.layer.hwnd == hwnd) {
            match msg {
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => bed.pressed(at.0),
                WM_MOUSEMOVE => bed.pointed(at.0),
                WM_LBUTTONUP => {
                    if let Some(place) = bed.released() {
                        self.prefs.bed_fraction = place;
                        log(self.save());
                    }
                }
                WM_RBUTTONUP => {
                    let away = || log(configure_life(Some(false), None, None));
                    host::run_soon(move || Menu::new().item("침대 치우기", away).show_at_pointer());
                }
                _ => {}
            }
            return;
        }
        let Some(bubble) = self.bubbles.iter_mut().find(|b| b.layer.hwnd == hwnd) else { return };
        let part = bubble.hit(at.0 - bubble.layer.at.x, at.1 - bubble.layer.at.y);
        match msg {
            WM_MOUSEMOVE => {
                let mut track =
                    TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = unsafe { TrackMouseEvent(&mut track) };
                bubble.pointed(part);
            }
            WM_LEAVE => bubble.pointed(None),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => bubble.press(part),
            WM_LBUTTONUP => {
                let (role, owner) = (bubble.role, bubble.owner);
                let place = (bubble.layer.at.x, bubble.layer.at.y);
                if let Some(part) = bubble.release(part) {
                    self.bubble_clicked(role, owner, part, place);
                }
                self.wake();
            }
            _ => {}
        }
    }
    fn bubble_clicked(&mut self, role: Role, owner: Id, part: Part, place: (i32, i32)) {
        match (role, part) {
            (Role::Meeting, _) => self.end_meeting(),
            (Role::Note | Role::Chatter, _) => self.bubbles.retain(|b| b.role != role || b.owner != owner),
            (_, Part::Body | Part::Open) => self.open_speech(),
            (_, Part::Close | Part::Dismiss) => self.dismiss_speech(),
            (_, Part::Snooze) => {
                let Some(alarm) = self.alarm_shown() else { return };
                let bubble = self.bubbles.iter().find(|b| b.role == role && b.owner == owner);
                let button = bubble.map_or(Rect::default(), |b| b.button(Part::Snooze));
                let (sooner, later) = (alarm.clone(), alarm);
                let menu = Menu::new()
                    .item("5분 미루기", move || shell::snooze(&sooner, 5))
                    .item("10분 미루기", move || shell::snooze(&later, 10));
                host::run_soon(move || menu.show(None, (place.0 + button.x, place.1 + button.bottom()), false));
            }
        }
    }

    // ---- What others see ----
    fn inspect(&self) -> Value {
        let affinity = self.list.iter().map(|p| {
            let level = p.level();
            json!({"name": words::display_name(&p.name, p.palette.name, p.m.kind.id), "level": level,
                "label": words::level_name(level), "percent": words::percent(p.affinity),
                "hearts": words::hearts(level).trim(), "fed": self.digesting(p) > 0})
        });
        let p = &self.prefs;
        json!({"enabled": self.enabled, "count": self.list.len(), "chatterEnabled": p.chatter_enabled,
            "bedEnabled": p.bed_enabled, "toyEnabled": p.toy_enabled, "snacks": p.snacks, "title": p.title,
            "affinity": affinity.collect::<Vec<_>>(), "diaryTime": p.diary_time, "summaryEnabled": p.summary_enabled,
            "summaryIntervalMinutes": p.summary_interval_minutes,
            "species": words::SPECIES.map(|(id, label)| json!({"id": id, "label": label}))})
    }
    fn diagnostic(&self) -> Value {
        let mut kinds: Vec<_> = self.list.iter().map(|p| p.m.kind.id).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let pets = self.list.iter().map(|p| {
            json!({"species": p.m.kind.id, "palette": p.palette.name, "name": p.name, "personality": p.personality,
                "window": p.id, "x": p.m.x, "y": p.m.y, "size": p.m.size, "pose": format!("{:?}", p.m.pose),
                "sleeping": p.m.sleeping, "goal": p.m.goal, "support": p.m.support.map(|s| format!("{}:{}", s.0, s.1)),
                "shown": p.layer.shown})
        });
        json!({"enabled": self.enabled, "count": self.list.len(), "packLoaded": !kinds.is_empty(), "decodedAtlases": kinds.len(),
            "loopCount": self.list.len(), "loopFrames": self.frames, "cacheBytes": self.art.bytes(), "pictures": self.art.count(),
            "speech": self.inspect_speech(), "pets": pets.collect::<Vec<_>>()})
    }
}

const WM_LEAVE: u32 = windows::Win32::UI::Controls::WM_MOUSELEAVE;

/// Messages of all these windows.
extern "system" fn event(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_FRAME => drop(with(|p| {
            p.frame();
            p.clock.done();
        })),
        // Clicking never takes the keyboard from the program in use.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEMOVE | WM_LEAVE | WM_CAPTURECHANGED | WM_CLOSE => {
            with(|p| p.mouse(hwnd, msg));
        }
        WM_SETCURSOR => {
            let cursor = with(|p| {
                if p.life.bed.as_ref().is_some_and(|b| b.layer.hwnd == hwnd) {
                    return IDC_SIZEWE;
                }
                let at = panel::cursor();
                let part = p.bubbles.iter().find(|b| b.layer.hwnd == hwnd);
                let part = part.and_then(|b| b.hit(at.0 - b.layer.at.x, at.1 - b.layer.at.y));
                if part == Some(Part::Body) {
                    IDC_HAND
                } else {
                    IDC_ARROW
                }
            });
            unsafe { SetCursor(LoadCursorW(None, cursor.unwrap_or(IDC_ARROW)).ok()) };
            return LRESULT(1);
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    LRESULT(0)
}

// ---- The menu of a pet. Nothing is borrowed here. ----
fn show_menu(id: Id) {
    let menu = with(|p| {
        let (snacks, dip) = (p.prefs.snacks, p.dip);
        let pet = p.pet_mut(id)?;
        pet.menu = true;
        let kind = format!("{} {}", pet.palette.name, pet.m.kind.name);
        let who = if pet.name.is_empty() { kind } else { format!("{} · {kind}", pet.name) };
        let level = pet.level();
        let percent = if level < 5 { format!(" {}%", words::percent(pet.affinity)) } else { String::new() };
        let mood = pet.personality;
        let mut more = Menu::new().item("랜덤 한 마리", || log(spawn("random"))).line();
        for (id, name) in words::SPECIES {
            more = more.item(name, move || log(spawn(id)));
        }
        let mut moods = Menu::new();
        for (i, words) in (1..).zip(TALKATIVE) {
            moods = moods.check(words, mood == i, move || log(set_personality(id, i)));
        }
        let mut sizes = Menu::new();
        for (size, words) in SIZES {
            sizes = sizes.check(words, dip == size, move || set_size(size));
        }
        Some(
            Menu::new()
                .label(&format!("{who} · {}{percent}{}", words::level_name(level), words::hearts(level)))
                .item("이름 짓기 / 바꾸기", move || ask_name(id))
                .item(&format!("간식 주기 ({snacks}개)"), move || log(feed(id)))
                .sub("펫 추가", more)
                .line()
                .sub("성격", moods)
                .sub("펫 크기", sizes)
                .line()
                .item("이 펫 보내기", move || send_away(id))
                .item("펫 모두 보내기", ask_send),
        )
    });
    let Some(menu) = menu.flatten() else { return };
    // The menu runs what is chosen before it returns.
    host::run_soon(move || {
        menu.show_at_pointer();
        with(|p| {
            if let Some(pet) = p.pet_mut(id) {
                pet.menu = false;
            }
            p.wake();
        });
    });
}

fn send_away(id: Id) {
    with(|p| p.send_away(id));
}

fn ask_name(id: Id) {
    let Some((name, kind)) = with(|p| p.pet(id).map(|p| (p.name.clone(), p.m.kind.name))).flatten() else { return };
    let about = Prompt {
        title: "펫 이름 짓기",
        text: format!("{kind}에게 이름을 지어 주세요 (최대 24자)"),
        edit: Some((name, 24)),
        hint: "비워두면 종류와 색상으로 표시합니다.",
        width: 380.0,
        buttons: vec!["취소", "저장"],
        enter: 1,
        ..Prompt::default()
    };
    let answer = prompt::ask(about, &shell::state().settings);
    if answer.button == 1 {
        if let Err(e) = rename(id, &answer.text) {
            panel::message_box(&e.message, "펫 이름", MB_ICONINFORMATION);
        }
    }
}

fn ask_send() {
    let title = "펫 모두 보내기";
    let count = with(|p| p.list.iter().filter(|p| p.name.trim().is_empty()).count()).unwrap_or(0);
    if count == 0 {
        let words = "이름 없는 펫이 없어 보낼 펫이 없어요.\n이름을 지은 펫은 그대로 남아 있어요.";
        panel::message_box(words, title, MB_ICONINFORMATION);
        return;
    }
    let text = format!(
        "이름 없는 펫 {count}마리를 정말 보내시겠어요?\n\n이름을 지은 펫은 남아 있어요.\n데스크톱 펫 기능은 켜진 상태로 유지됩니다."
    );
    let about = Prompt { title, text, width: 390.0, buttons: vec!["취소", "보내기"], enter: 0, ..Prompt::default() };
    if prompt::ask(about, &shell::state().settings).button == 1 {
        send_unnamed();
    }
}

fn set_size(size: i32) {
    with(|p| {
        p.dip = size;
        p.next_world = 0.0;
        p.wake();
        let folder = p.size_path.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(e) = folder.and_then(|()| std::fs::write(&p.size_path, size.to_string())) {
            shell::log(&format!("펫 크기를 저장하지 못했습니다. {e}"));
        }
    });
}

fn set_personality(id: Id, mood: i32) -> Result<()> {
    change(|p| {
        let pet = p.pet_mut(id).ok_or_else(gone)?;
        let old = std::mem::replace(&mut pet.personality, mood);
        if let Err(e) = p.save() {
            p.pet_mut(id).ok_or_else(gone)?.personality = old;
            return Err(e);
        }
        if mood == SILENT {
            p.hush(id);
        }
        p.personality_changed(id);
        notify();
        Ok(())
    })
}

// ---- For the rest of the app ----
#[derive(Default)]
pub struct Status {
    pub enabled: bool,
    pub summary: bool,
    pub chatter: bool,
    pub bed: bool,
    pub toy: bool,
    pub count: usize,
    /// Minutes between two looks at today's schedule.
    pub interval: i32,
    pub diary_time: String,
    pub title: String,
    pub snacks: i32,
    pub pets: Vec<Record>,
}

pub fn status() -> Status {
    let status = with(|p| Status {
        enabled: p.enabled,
        summary: p.prefs.summary_enabled,
        chatter: p.prefs.chatter_enabled,
        bed: p.prefs.bed_enabled,
        toy: p.prefs.toy_enabled,
        count: p.list.len(),
        interval: p.prefs.summary_interval_minutes,
        diary_time: p.prefs.diary_time.clone(),
        title: p.prefs.title.clone(),
        snacks: p.prefs.snacks,
        pets: p.list.iter().map(Pet::record).collect(),
    });
    status.unwrap_or_else(|| Status { interval: 3, diary_time: "17:50".into(), title: "집사".into(), ..Status::default() })
}

/// A pet in the settings: `• 호두 · 친구 🌟  (12%)  · 배불러요`
pub fn affinity_line(r: &Record) -> String {
    let (name, level) = (words::display_name(&r.name, &r.palette, &r.species), words::level(r.affinity));
    let percent = if level < 5 { format!("  ({}%)", words::percent(r.affinity)) } else { String::new() };
    let fed = parse_utc(&r.fed_at).is_some_and(|at| at + DIGESTION > epoch_ms());
    let full = if fed { "  · 배불러요" } else { "" };
    format!("• {name} · {}{}{percent}{full}", words::level_name(level), words::hearts(level))
}

pub fn start(dir: &Path, fresh: bool) {
    let mut pets = Pets::open(dir, fresh);
    let wanted = pets.prefs.enabled;
    pets.prefs.enabled = false;
    PETS.with(|p| p.replace(Some(pets)));
    if wanted {
        log(enable(true));
    }
}
pub fn stop() {
    let pets = PETS.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.take()));
    if let Some(mut pets) = pets {
        if pets.enabled {
            log(pets.save());
        }
        pets.stop_life();
    }
}
/// Whether a pet can tell a reminder.
pub fn can_notify() -> bool {
    with(|p| p.can_notify()).unwrap_or(false)
}
pub fn alarms(alarms: Vec<Alarm>) {
    with(|p| {
        p.set_alerts(alarms);
        p.wake();
    });
}
pub fn calendar_changed(before: &Arc<State>, after: &Arc<State>) {
    with(|p| {
        p.state = after.clone();
        p.calendar_changed(before);
    });
}
/// The font or the text size changed.
pub fn appearance_changed() {
    with(|p| {
        p.list.iter_mut().for_each(Pet::retag);
        p.bubbles.iter_mut().for_each(Bubble::restyle);
        p.wake();
    });
}
pub fn focus(_on: bool) {
    with(Pets::wake);
}
/// The computer goes to sleep, or woke up.
pub fn suspend(on: bool) {
    with(|p| {
        p.suspended = on;
        if on {
            return p.clock.pace(0);
        }
        p.last_frame = p.now();
        p.next_world = 0.0;
        p.resume_speech();
        p.wake();
    });
}
pub fn enable(on: bool) -> Result<()> {
    change(|p| p.enable(on))
}
pub fn spawn(species: &str) -> Result<()> {
    change(|p| p.add(species))
}
/// Adds a cat, switching the pets on first.
pub fn add_from_tour() -> Result<()> {
    change(|p| {
        if !p.enabled {
            let first = p.prefs.pets.is_empty() && !p.prefs.allow_empty;
            p.enable(true)?;
            if first {
                return Ok(());
            }
        }
        p.add("cat")
    })
}
pub fn home() {
    with(|p| {
        p.look();
        p.list.iter_mut().for_each(|pet| pet.home(&p.world, p.dip));
        p.wake();
    });
}
pub fn configure_speech(on: bool, minutes: i32) -> Result<()> {
    if !(1..=1440).contains(&minutes) {
        return Err(AppError::new(400, "안내 주기는 1~1,440분 사이의 정수로 입력해 주세요."));
    }
    change(|p| {
        p.set(|f| (f.summary_enabled, f.summary_interval_minutes) = (on, minutes))?;
        p.speech_configured();
        notify();
        Ok(())
    })
}
pub fn configure_chatter(on: bool) -> Result<()> {
    change(|p| {
        p.set(|f| f.chatter_enabled = on)?;
        p.reset_chatter();
        notify();
        Ok(())
    })
}
pub fn configure_life(bed: Option<bool>, toy: Option<bool>, diary_time: Option<&str>) -> Result<()> {
    if bed.is_none() && toy.is_none() && diary_time.is_none() {
        return Err(AppError::new(400, "펫 침대·장난감 사용 여부를 확인해 주세요."));
    }
    if diary_time.is_some_and(|t| words::parse_clock(t).is_none()) {
        return Err(AppError::new(400, "일기 쓰는 시간을 확인해 주세요."));
    }
    change(|p| {
        p.set(|f| {
            f.bed_enabled = bed.unwrap_or(f.bed_enabled);
            f.toy_enabled = toy.unwrap_or(f.toy_enabled);
            if let Some(time) = diary_time {
                f.diary_time = time.into();
            }
        })?;
        if !p.prefs.toy_enabled {
            p.end_toy();
        }
        if !p.prefs.bed_enabled {
            p.wake_sleepers();
            p.life.bed = None;
        }
        p.next_life = 0.0;
        p.wake();
        notify();
        Ok(())
    })
}
/// What the pets call the user.
pub fn set_title(title: &str) -> Result<()> {
    let title = words::check_title(title)?;
    change(|p| {
        p.set(|f| f.title.clone_from(&title))?;
        p.voice.title = title;
        notify();
        Ok(())
    })
}
/// Has a pet tell today's schedule now.
pub fn preview() -> Result<()> {
    change(|p| {
        let conflict = |words: &str| Err(AppError::new(409, words));
        if p.enabled && p.list.is_empty() {
            return conflict("펫을 한 마리 추가한 뒤 오늘 일정 안내를 들어 주세요.");
        }
        if p.enabled && !p.can_notify() {
            return conflict("말하는 펫을 한 마리 선택한 뒤 오늘 일정 안내를 들어 주세요.");
        }
        p.preview()?;
        p.wake();
        Ok(())
    })
}
pub fn rename(window: i64, name: &str) -> Result<()> {
    let name = words::check_name(name)?;
    change(|p| {
        let pet = p.pet_mut(window).ok_or_else(gone)?;
        let old = std::mem::replace(&mut pet.name, name);
        let result = p.save();
        let pet = p.pet_mut(window).ok_or_else(gone)?;
        if result.is_err() {
            pet.name = old;
        }
        pet.retitle();
        p.wake();
        notify();
        result
    })
}
pub fn feed(window: i64) -> Result<()> {
    change(|p| {
        p.feed(window)?;
        p.wake();
        Ok(())
    })
}
pub fn send_unnamed() {
    log(change(Pets::send_unnamed));
}

// ---- Backup ----
pub fn backup() -> Preferences {
    with(|p| {
        let mut prefs = p.prefs.clone();
        if p.enabled {
            prefs.pets = p.list.iter().map(Pet::record).collect();
        }
        prefs
    })
    .unwrap_or_default()
}
pub fn check_backup(value: &Value) -> Result<Preferences> {
    Preferences::from_backup(value, |kind, palette| art::palettes(kind).iter().any(|p| p.name == palette))
}
pub fn restore(prefs: Preferences) -> Result<()> {
    change(|p| {
        p.enable(false)?;
        let wanted = prefs.enabled;
        p.voice.title.clone_from(&prefs.title);
        p.prefs = Preferences { enabled: false, ..prefs };
        if wanted {
            return p.enable(true);
        }
        p.save()?;
        notify();
        Ok(())
    })
}
pub fn diary() -> Vec<Diary> {
    with(|p| p.diary.entries.clone()).unwrap_or_default()
}
pub fn restore_diary(entries: Vec<Diary>) -> Result<()> {
    change(|p| p.diary.replace(entries))
}

// ---- For tests ----
pub fn inspect() -> Value {
    with(|p| p.inspect()).unwrap_or_default()
}
pub fn diagnostic() -> Value {
    with(|p| p.diagnostic()).unwrap_or_default()
}
pub fn speech_command(command: &str, utc: Option<&str>, path: &str) -> Result<()> {
    change(|p| {
        match command {
            "tick" => {
                p.test_utc = Some(utc.and_then(parse_utc).ok_or_else(|| AppError::new(400, "시각을 확인해 주세요."))?);
                p.talk();
            }
            "resume" => p.resume_speech(),
            "dismiss" => p.dismiss_speech(),
            "open" => p.open_speech(),
            "capture" => {
                let shown = p.bubbles.iter_mut().max_by_key(|b| b.role).filter(|b| b.layer.shown);
                return shown.ok_or_else(|| AppError::new(409, "말풍선이 표시되지 않았습니다."))?.capture(path);
            }
            _ => return Err(AppError::new(400, "지원하지 않는 말풍선 검사입니다.")),
        }
        p.wake();
        Ok(())
    })
}

#[cfg(test)]
mod tests;
