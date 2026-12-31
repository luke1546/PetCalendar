//! The checks of 4.x on speech, the toy, affinity and sending pets away.
use super::life::toy_distance;
use super::motion::{Motion, Surface};
use super::*;
use petcalendar_core::model::{Event, Task};
use petcalendar_core::pets::Summary;

const NOON: &str = "2026-11-10T03:00:00.000Z";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("petcalendar-pets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn record(species: &str, name: &str) -> Record {
    let palette = art::palettes(species)[0].name.into();
    Record { species: species.into(), palette, name: name.into(), personality: 3, ..Record::default() }
}
/// Pets that stand still on the floor and have nothing to tell by themselves.
fn pets(name: &str, records: Vec<Record>) -> Pets {
    let mut p = Pets::open(&folder(name), false);
    p.prefs.pets = records;
    p.prefs.allow_empty = true;
    p.prefs.last_seen = today().key();
    p.prefs.chatter_enabled = false;
    p.prefs.bed_enabled = false;
    p.test_utc = parse_utc(NOON);
    p.enable(true).unwrap();
    quiet(&mut p);
    stand(&mut p);
    p
}
fn quiet(p: &mut Pets) {
    p.speech.quiet_for_tests();
}
fn stand(p: &mut Pets) {
    let world = p.world.clone();
    for pet in &mut p.list {
        pet.home(&world, 96);
        pet.hidden = false;
    }
}
fn later(p: &mut Pets, seconds: i64) {
    p.test_utc = p.test_utc.map(|t| t + seconds * 1000);
    p.talk();
}
fn words_of(p: &Pets, role: Role) -> Option<String> {
    p.bubbles.iter().find(|b| b.role == role).map(|b| b.words.clone())
}
fn note_of(p: &Pets, id: Id) -> String {
    p.bubbles.iter().find(|b| b.role == Role::Note && b.owner == id).map(|b| b.words.clone()).unwrap()
}
fn event_on(id: &str, day: &str, done: bool) -> Arc<Event> {
    let completed_dates = if done { vec![day.into()] } else { Vec::new() };
    Arc::new(Event {
        id: id.into(),
        title: format!("일정 {id}"),
        start_date: day.into(),
        end_date: day.into(),
        repeat: "none".into(),
        category: "work".into(),
        completed_dates,
        ..Event::default()
    })
}
fn state(done: &[(&str, bool)]) -> Arc<State> {
    let events = done.iter().map(|(id, done)| event_on(id, "2026-11-10", *done)).collect();
    Arc::new(State { events, ..State::default() })
}
fn alarm(id: &str, at: i64) -> Alarm {
    Alarm { id: id.into(), event_id: "x".into(), title: "회의".into(), body: "11:00".into(), created_at: at, ..Alarm::default() }
}

#[test]
fn the_schedule_is_told_on_request_and_goes_away() {
    let mut p = pets("summary", vec![record("cat", ""), record("dog", "")]);
    p.state = state(&[("가", false), ("나", false)]);
    p.preview().unwrap();
    assert!(words_of(&p, Role::Schedule).unwrap().contains("일정 가"));
    assert_eq!(p.list.iter().filter(|x| x.hold).count(), 1, "one pet speaks");
    let first = p.list.iter().find(|x| x.hold).unwrap().id;
    p.open_speech();
    assert!(words_of(&p, Role::Schedule).unwrap().contains("일정 나"));
    p.speaker_clicked(first);
    assert!(words_of(&p, Role::Schedule).unwrap().contains("일정 가"));
    later(&mut p, 19);
    assert!(words_of(&p, Role::Schedule).is_some());
    later(&mut p, 2);
    assert!(words_of(&p, Role::Schedule).is_none() && p.list.iter().all(|x| !x.hold));
    p.preview().unwrap();
    assert!(!p.pet(first).unwrap().hold, "the next one speaks");
    p.dismiss_speech();
    p.prefs.summary_interval_minutes = 2;
    p.speech_configured();
    later(&mut p, 119);
    assert!(words_of(&p, Role::Schedule).is_none());
    later(&mut p, 1);
    assert!(words_of(&p, Role::Schedule).is_some(), "told again after two minutes");
}

#[test]
fn reminders_wait_for_a_pet_and_stay() {
    let mut p = pets("alarms", vec![record("cat", ""), record("dog", "")]);
    p.list.iter_mut().for_each(|x| x.m.grab());
    p.set_alerts(vec![alarm("b", 2), alarm("a", 1), alarm("a", 1)]);
    assert!(words_of(&p, Role::Alarm).is_none(), "carried pets do not start speaking");
    p.list[0].m.release(0.0, 0.0);
    let world = p.world.clone();
    p.list[0].home(&world, 96);
    p.talk();
    assert!(words_of(&p, Role::Alarm).unwrap().contains("회의"));
    assert_eq!(p.alarm_shown().as_deref(), Some("a"), "the oldest first");
    p.list[0].m.grab();
    later(&mut p, 3 * 3600);
    assert!(p.list[0].hold && words_of(&p, Role::Alarm).is_some(), "it stays with the pet");
    assert_eq!(p.preview().unwrap_err().status, 409);
    p.set_alerts(vec![alarm("b", 2)]);
    assert_eq!(p.alarm_shown().as_deref(), Some("b"));
    p.set_alerts(Vec::new());
    assert!(words_of(&p, Role::Alarm).is_none() && !p.list[0].hold);
}

#[test]
fn praise_follows_what_is_finished() {
    let mut p = pets("praise", vec![record("cat", "")]);
    let open = state(&[("가", true), ("나", false)]);
    p.state = state(&[("가", true), ("나", true)]);
    p.speech.snacks = 1;
    p.celebrate(true, Some(&open));
    let first = words_of(&p, Role::Schedule).unwrap();
    assert!(first.contains("간식 +1") && p.list[0].m.pose == Pose::Crouch, "{first}");
    p.talk();
    assert_eq!(words_of(&p, Role::Schedule).unwrap(), first, "the line stays the same");
    // Opened again: nothing new is finished any more.
    p.state = open.clone();
    p.talk();
    assert!(words_of(&p, Role::Schedule).is_none());
    stand(&mut p);
    // Praise waits behind a reminder, but only as long as it is true.
    p.set_alerts(vec![alarm("a", 1)]);
    p.state = state(&[("가", true), ("나", true)]);
    p.celebrate(true, Some(&open));
    assert_eq!(p.alarm_shown().as_deref(), Some("a"));
    p.set_alerts(Vec::new());
    assert!(matches!(p.speech.told(), Some(Summary::Celebration(_))));
    p.dismiss_speech();
    stand(&mut p);
    p.set_alerts(vec![alarm("c", 1)]);
    p.celebrate(true, None);
    p.test_utc = p.test_utc.map(|t| t + 86_400_000);
    p.set_alerts(Vec::new());
    assert!(!matches!(p.speech.told(), Some(Summary::Celebration(_))), "not on the next day");
}

#[test]
fn chatter_has_its_own_time_for_each_pet() {
    let mut p = pets("chatter", vec![record("cat", ""), record("cat", "")]);
    p.prefs.chatter_enabled = true;
    p.prefs.summary_enabled = false;
    let ids = p.ids();
    for (mood, (from, to)) in (1..).zip([(60, 120), (180, 300), (300, 600), (600, 1800), (1800, 3600)]) {
        p.list[0].personality = mood;
        p.reset_chatter();
        p.talk();
        let wait = (p.speech.next_chat(ids[0]).unwrap() - p.utc()) / 1000;
        assert!((from..=to).contains(&wait), "{mood}: {wait}");
    }
    p.list[0].personality = 1;
    p.list[1].personality = 5;
    p.reset_chatter();
    p.talk();
    let other = p.speech.next_chat(ids[1]).unwrap();
    let mut last = String::new();
    for _ in 0..4 {
        p.test_utc = p.speech.next_chat(ids[0]);
        p.talk();
        let words = words_of(&p, Role::Chatter).unwrap();
        assert_ne!(words, last);
        last = words;
        later(&mut p, 9);
        assert!(words_of(&p, Role::Chatter).is_some());
        later(&mut p, 1);
        assert!(words_of(&p, Role::Chatter).is_none(), "ten seconds are enough");
        if p.utc() + 60_000 > other {
            break;
        }
    }
    assert_eq!(p.speech.next_chat(ids[1]), Some(other), "the other pet keeps its time");
    later(&mut p, 3 * 3600);
    assert!(words_of(&p, Role::Chatter).is_none(), "nothing is caught up on");
    set_mood(&mut p, ids[0], SILENT);
    assert_eq!(p.speech.next_chat(ids[0]), None);
    // The quietest one waits longer than it takes to be thought asleep, and talks all the same.
    p.reset_chatter();
    p.talk();
    let mut minutes = 0;
    while words_of(&p, Role::Chatter).is_none() {
        minutes += 1;
        assert!(minutes <= 61, "it never talks");
        later(&mut p, 60);
    }
    assert!(minutes >= 30, "{minutes}");
}
fn set_mood(p: &mut Pets, id: Id, mood: i32) {
    p.pet_mut(id).unwrap().personality = mood;
    p.personality_changed(id);
}

#[test]
fn pets_greet_once_in_the_morning_at_night_and_on_holidays() {
    let mut p = pets("greetings", vec![record("cat", "")]);
    p.prefs.chatter_enabled = true;
    p.prefs.summary_enabled = false;
    p.list[0].personality = 1;
    let id = p.list[0].id;
    let zone = petcalendar_core::zone::Zone::local();
    let at = |p: &mut Pets, day: &str, hour: i64| {
        p.reset_chatter();
        p.bubbles.clear();
        p.test_utc = Some(zone.to_utc(Day::parse(day).unwrap().at(hour, 5)).0 * 1000);
        p.talk();
        p.test_utc = p.speech.next_chat(id);
        p.talk();
        words_of(p, Role::Chatter).unwrap()
    };
    assert!(at(&mut p, "2026-07-17", 12).contains("제헌절"));
    let regular = words::Voice::default().chatter("cat", 1);
    assert!(!regular.contains(&at(&mut p, "2026-11-09", 7)));
    assert!(regular.contains(&at(&mut p, "2026-11-09", 8)), "only once a day");
    assert!(at(&mut p, "2026-11-09", 23).contains("아직 안 자냥"));
    assert!(p.list[0].m.pose == Pose::Sleep && !p.list[0].m.sleeping, "only a nap");
}

#[test]
fn the_toy_is_followed_by_the_nearest_pet_only() {
    let mut m = Motion::new(123, motion::find("cat").unwrap());
    (m.x, m.y, m.size) = (200.0, 300.0, 64.0);
    for (at, distance) in [((200, 280), 0.0), ((282, 280), 50.0), ((283, 280), 51.0), ((262, 204), 50.0), ((200, 358), 50.0)] {
        assert!((toy_distance(&m, at) - distance).abs() < 1e-6, "{at:?}");
    }
    let floor = Surface { id: (-1, 0), anchor: 0.0, left: 0.0, right: 2000.0, y: 900.0, floor: true };
    let shelf = Surface { id: (5, 0), anchor: 100.0, left: 100.0, right: 500.0, y: 500.0, floor: false };
    m.set_world(Rc::new(vec![floor.clone(), shelf.clone()]), Rc::new(vec![Rect::new(0, 0, 2000, 1000)]));
    m.reset(200.0, &floor);
    m.toy = Some(400.0);
    m.step(0.1, true);
    let unit = m.unit();
    assert!((m.x - 200.0 - 12.0 * unit).abs() < 1e-6, "120 pixels a second");
    (0..100).for_each(|_| m.step(0.1, true));
    assert!((m.x - 400.0 + 10.0 * unit).abs() < 1e-6, "it stops just before the pointer");
    m.goal = Some(1000.0);
    m.stop_toy();
    assert_eq!((m.toy, m.vx, m.goal), (None, 0.0, Some(1000.0)));
    m.reset(200.0, &shelf);
    m.toy = Some(900.0);
    m.step(1.0, true);
    assert!(m.x > 200.0 && m.x < 500.0, "it stays on the window");
    m.grab();
    assert_eq!(m.toy, None);

    let mut p = pets("toy", vec![record("cat", "A"), record("cat", "B"), record("cat", "C")]);
    p.prefs.toy_enabled = true;
    for (i, pet) in p.list.iter_mut().enumerate() {
        (pet.m.x, pet.m.y, pet.m.size) = (200.0 + i as f64 * 1000.0, 500.0, 64.0);
    }
    let dpi = p.world.monitor_at(200.0, 480.0).dpi;
    let ids = p.ids();
    let now = epoch_ms();
    p.play((232 + (50.0 * dpi) as i32 + 1, 480), now, false);
    assert_eq!(p.life.toy_pet, None);
    p.list[1].m.x = 330.0;
    (p.list[2].m.goal, p.list[2].m.goal_sleep) = (Some(999.0), true);
    p.play((250, 480), now, false);
    assert_eq!(p.life.toy_pet, Some(ids[0]));
    assert!(p.list[0].m.toy.is_some() && p.list[1].m.toy.is_none() && p.list[2].m.toy.is_none());
    assert_eq!(p.list.iter().map(|x| x.affinity).collect::<Vec<_>>(), [2, 0, 0]);
    p.play((310, 480), now, false);
    assert_eq!(p.life.toy_pet, Some(ids[0]), "no flicker between two");
    p.list[1].m.x = 1200.0;
    p.play((232 + (110.0 * dpi) as i32 + 1, 480), now, false);
    assert!(p.life.toy_pet.is_none() && p.list[0].m.toy.is_none());
    assert_eq!(p.list[2].m.goal, Some(999.0));
    p.play((200, 480), now, false);
    p.play((200, 480), now, true);
    assert_eq!(p.life.toy_pet, None, "clicking ends it");
    p.play((200, 480), now, false);
    p.remove(ids[0]);
    assert_eq!(p.life.toy_pet, None);
}

#[test]
fn snacks_and_affinity_are_earned_once() {
    let mut p = pets("snacks", vec![record("cat", "가"), record("dog", "")]);
    p.list[0].affinity = 146;
    let task = |done| Task { id: "t".into(), title: "할 일".into(), done, ..Task::default() };
    let before = State { tasks: vec![task(false)], ..State::default() };
    p.state = Arc::new(State { tasks: vec![task(true)], ..State::default() });
    p.calendar_changed(&before);
    assert_eq!((p.prefs.snacks, p.list[0].affinity, p.list[0].level()), (1, 150, 3));
    p.calendar_changed(&before);
    assert_eq!((p.prefs.snacks, p.list[0].affinity), (1, 150), "the same task counts once");
    let id = p.list[0].id;
    p.feed(id).unwrap();
    assert_eq!((p.prefs.snacks, p.list[0].affinity), (0, 153));
    assert!(note_of(&p, id).contains("남은 간식 0개"));
    p.prefs.snacks = 5;
    p.feed(id).unwrap();
    assert!(note_of(&p, id).contains("10분 뒤에") && p.prefs.snacks == 5);
    assert!(affinity_line(&p.list[0].record()).ends_with("배불러요"));
    assert_eq!(p.feed(1).unwrap_err().status, 404);
}

#[test]
fn sending_the_unnamed_away_keeps_the_rest() {
    let mut p = pets("send", vec![record("cat", "호두"), record("dog", ""), record("squirrel", "")]);
    p.send_unnamed().unwrap();
    assert_eq!(p.list.len(), 1);
    let saved = Preferences::read(&p.path).unwrap().unwrap();
    assert!(saved.enabled && saved.allow_empty && saved.pets.len() == 1 && saved.pets[0].name == "호두");
    p.list[0].name.clear();
    p.send_unnamed().unwrap();
    assert!(p.enabled && p.list.is_empty() && !p.can_notify() && p.art.bytes() == 0 && !p.speech.running);
    p.enable(false).unwrap();
    p.enable(true).unwrap();
    assert!(p.list.is_empty(), "sent pets do not come back");
    p.add("squirrel").unwrap();
    assert!(p.can_notify() && p.speech.running);
    let id = p.list[0].id;
    p.send_away(id);
    assert!(!p.enabled, "without any the pets are off");
    assert_eq!(p.add("cat").unwrap_err().status, 409);
}

#[test]
fn bubbles_stay_with_their_pet_and_on_the_screen() {
    let mut p = pets("bubbles", vec![record("cat", "호두")]);
    let id = p.list[0].id;
    p.say(id, Role::Chatter, "멍! 같이 있어서 좋아요 🦴", 0, false);
    let (short, layouts) = (p.bubbles[0].layer.at, p.bubbles[0].layouts);
    let work = p.world.primary().work;
    for i in 0..50 {
        p.list[0].m.x = f64::from(work.x) + 400.0 + f64::from(i) * 5.0;
        let anchor = p.list[0].anchor(&p.world);
        p.bubbles[0].follow(anchor);
        assert_eq!(p.bubbles[0].layer.at.bottom(), anchor.top);
    }
    assert!(p.bubbles[0].moves >= 49 && p.bubbles[0].layouts == layouts, "moving measures nothing anew");
    p.say(id, Role::Chatter, "멍!", 0, false);
    assert!(p.bubbles[0].layer.at.w < short.w);
    let long = "회의가 시작돼요! ".repeat(30);
    p.say(id, Role::Alarm, &long, 3, true);
    let at = p.bubbles.iter().find(|b| b.role == Role::Alarm).unwrap().layer.at;
    assert_eq!(at.cut(work), at, "a long reminder stays on the screen");
    let b = p.bubbles.iter_mut().find(|b| b.role == Role::Alarm).unwrap();
    for part in [Part::Close, Part::Body, Part::Open, Part::Snooze, Part::Dismiss] {
        let r = b.button(part);
        assert_eq!(r.cut(Rect::new(0, 0, at.w, at.h)), r, "{part:?}");
        assert_eq!(b.hit(r.x + r.w / 2, r.center_y()), Some(part));
    }
    let mut now = 0.0;
    while b.type_on(now) {
        now += 0.03;
    }
    if let Ok(dir) = std::env::var("SHOTS") {
        b.capture(&format!("{dir}\\bubble.png")).unwrap();
    }
}

#[test]
fn the_diary_is_written_in_the_evening() {
    let mut p = pets("diary", vec![record("cat", "호두")]);
    p.prefs.notices.clear();
    let zone = petcalendar_core::zone::Zone::local();
    p.test_utc = Some(zone.to_utc(Day::parse("2026-11-10").unwrap().at(17, 51)).0 * 1000);
    p.speech.check_notices_for_tests();
    p.talk();
    assert!(words_of(&p, Role::Schedule).unwrap().contains("일기를 썼어요"));
    assert_eq!((p.diary.entries.len(), p.diary.entries[0].pet.as_str()), (1, "호두"));
    assert!(p.prefs.seen("diary:2026-11-10"));
}
