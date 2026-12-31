//! What the dialogs do, and what the tray, the widget, the notes and the pets ask of the calendar.
use super::{After, App};
use crate::dialog::{Dialog, Kind};
use crate::menu::Menu;
use crate::pages::Page;
use crate::toast::{Link, Tone};
use crate::ui::{Action, Do, Screen};
use crate::update::{self, Progress, Version};
use crate::{files, focus, host, notes, panel, pets, shell, widget};
use petcalendar_core::calendar::{self, Filter};
use petcalendar_core::changes;
use petcalendar_core::model::{Hotkey, Occurrence, State, Task};
use petcalendar_core::rules;
use petcalendar_core::store::new_id;
use petcalendar_core::zone::{epoch_ms, iso_utc};
use petcalendar_core::Result;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::*;

const PROFILE: &str = "https://github.com/luke1546";
const PETS_PROBLEM: &str = "데스크톱 펫을 확인해 주세요";

/// Somewhere in the calendar the other windows lead to.
#[derive(Debug, Clone, PartialEq)]
pub enum Goto {
    Day(String),
    New(String),
    /// A schedule and its date.
    Event(String, String),
    Upcoming,
    Dday,
}

#[derive(Default)]
pub struct Updating {
    checking: bool,
    progress: Option<Progress>,
    /// Found while the window was hidden.
    notice: Option<Version>,
}

impl App {
    // ---- Showing and hiding ----
    pub fn on_screen(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() }
    }

    pub fn hide(&mut self) {
        self.store_draft();
        self.after.push(After::Show(SW_HIDE));
    }
    pub fn hidden(&mut self) {
        self.popup = None;
        self.cancel_drag();
        self.clear_hint();
    }

    /// The window is in front again: tells what happened meanwhile.
    pub fn shown(&mut self) {
        self.tick_clock();
        for (title, body) in std::mem::take(&mut self.deferred) {
            self.toast(&title, &body, Tone::Info, 15_000);
        }
        if let Some(version) = self.updating.notice.take() {
            self.offer_update(version);
        }
    }

    /// Everything has started.
    pub fn ready(&mut self) {
        self.timer(super::TIMER_BACKUP, 20_000);
        let notices = shell::take_notices();
        if !notices.is_empty() {
            self.toast("읽지 못한 파일을 보관했어요", &notices.join("\n"), Tone::Error, 20_000);
        }
        self.move_old_hotkey();
        if !self.prefs.quick_tour_done && self.dialogs.is_empty() {
            self.show_dialog(Dialog::tour());
        }
        if !shell::automated() {
            self.check_updates(false);
        }
    }

    /// Ctrl+Tab was the shortcut once, but browsers and editors need it.
    fn move_old_hotkey(&mut self) {
        let old = self.view.state.settings.hotkey.clone();
        if self.prefs.hotkey_moved {
            return;
        }
        if (old.enabled, old.modifiers, old.key) == (true, 2, 9) {
            let new = Hotkey::default();
            if !shell::hotkey_free(&new) {
                return;
            }
            self.commit(
                move |s| {
                    s.settings.hotkey = new;
                    Ok(())
                },
                |app, saved| {
                    if saved {
                        let detail = "Ctrl + Tab은 브라우저·편집기의 탭 이동에 쓰도록 비워두었어요. 설정에서 다시 바꿀 수 있어요.";
                        app.toast("창 단축키가 Alt + `로 바뀌었어요", detail, Tone::Info, 12_000);
                    }
                },
            );
        }
        self.prefs.hotkey_moved = true;
        self.prefs.save();
    }

    pub fn reminder(&mut self, title: &str, body: &str) {
        if self.on_screen() {
            self.toast(title, body, Tone::Info, 15_000);
        } else if self.deferred.len() < 20 {
            self.deferred.push((title.into(), body.into()));
        }
    }

    // ---- Asked from outside ----
    pub fn go_to(&mut self, to: Goto) {
        if !self.dialogs.is_empty() {
            self.waiting = Some(to);
            return self.say("일정을 선택했어요", "입력창을 닫으면 해당 일정을 보여드릴게요.");
        }
        match to {
            Goto::Upcoming => return self.open_screen(Screen::Upcoming),
            Goto::Dday => return self.open_dday(),
            _ => {}
        }
        self.view.filter = Filter::default();
        self.view.search.set_text("");
        match to {
            Goto::New(day) => {
                self.jump(rules::date(&day));
                self.open_new(rules::date(&day));
            }
            Goto::Event(id, day) => {
                self.jump(rules::date(&day));
                self.open_event(&id, &day, false);
            }
            Goto::Day(day) => self.jump(rules::date(&day)),
            Goto::Upcoming | Goto::Dday => {}
        }
    }
    pub(super) fn open_waiting(&mut self) {
        if let Some(to) = self.waiting.take() {
            self.go_to(to);
        }
    }

    pub fn new_event_from_text(&mut self, title: &str) {
        if !self.dialogs.is_empty() {
            return self.say("열려 있는 창을 먼저 닫아 주세요", "입력 중인 창을 닫은 뒤 다시 보내 주세요.");
        }
        let day = self.view.selected;
        self.open_filled(day, day, None, title);
    }

    pub fn add_task_text(&mut self, title: &str, done: impl FnOnce(&mut App, bool) + 'static) {
        let title = rules::cut(title.trim(), 200).to_owned();
        let task = Task { id: new_id(), title, created_at: iso_utc(epoch_ms()), ..Task::default() };
        let change = move |s: &mut State| {
            s.tasks.push(task);
            Ok(())
        };
        self.commit(change, done);
    }

    /// Why the last change was not saved.
    pub fn last_error(&self) -> String {
        self.failure.clone()
    }

    // ---- Dialogs ----
    fn open_dday(&mut self) {
        self.show_dialog(Dialog::dday(self.hwnd, &self.view));
    }

    pub fn open_screen(&mut self, screen: Screen) {
        let dialog = match screen {
            Screen::Settings | Screen::Notifications => return self.open_settings(screen == Screen::Notifications),
            Screen::Tour => Dialog::tour(),
            Screen::Day(day) => Dialog::day(&self.view, day),
            Screen::Overdue => Dialog::overdue(&self.view),
            Screen::Upcoming => Dialog::upcoming(&self.view),
            Screen::Diary => Dialog::diary(pets::diary()),
            Screen::Help => Dialog::help(&self.view.state.settings),
            Screen::Notes => return self.later(|| notes::request(None)),
            Screen::Focus => return self.show_menu(screen, focus::menu()),
            Screen::Pets => return self.show_menu(screen, pet_menu()),
        };
        self.show_dialog(dialog);
    }

    /// Opens a menu under the button that stands for a screen.
    fn show_menu(&mut self, screen: Screen, menu: Menu) {
        let button = self.hits.iter().find(|h| h.action == Action::Open(screen)).map(|h| h.rect).unwrap_or_default();
        let mut at = POINT { x: button.right(), y: button.bottom() + crate::theme::px(4.0, self.s) };
        let _ = unsafe { ClientToScreen(self.hwnd, &mut at) };
        let owner = self.hwnd;
        self.later(move || menu.show(Some(owner), (at.x, at.y), true));
    }

    fn open_settings(&mut self, notifications: bool) {
        if !self.dialogs.is_empty() {
            return;
        }
        let mut d = Dialog::settings(self.hwnd);
        d.set_hotkey(&self.view.state.settings.hotkey);
        if let Some(group) = d.settings_form().filter(|_| notifications).map(|f| f.notify_group) {
            d.reveal_group(group);
        }
        self.show_dialog(d);
        self.sync_dialogs();
        self.arrange();
    }

    /// Brings what the open dialogs show up to date.
    pub fn sync_dialogs(&mut self) {
        let (settings, update) = (&self.view.state.settings, &self.updating);
        for d in &mut self.dialogs {
            d.sync_page(&self.view);
            if d.settings_form().is_some() {
                d.sync_settings(settings, &self.prefs);
                d.sync_pets(&pets::status());
                d.sync_widget(&widget::settings());
                d.sync_update(update.checking, update.progress.as_ref());
                let (words, bad) = shell::hotkey_words();
                d.hotkey_status(&words, bad);
            }
        }
    }
    /// The same, when something outside the calendar changed.
    pub fn outside_changed(&mut self) {
        if !self.dialogs.is_empty() {
            self.sync_dialogs();
            self.arrange();
        }
    }

    pub(super) fn end_tour(&mut self) {
        self.prefs.quick_tour_done = true;
        self.prefs.save();
        self.close_dialog();
    }
    fn tour_step(&self) -> usize {
        match self.dialogs.last().map(|d| &d.kind) {
            Some(Kind::Page(Page::Tour { step, .. })) => *step,
            _ => 0,
        }
    }
    fn tour_go(&mut self, step: usize) {
        if let Some(d) = self.dialogs.last_mut() {
            d.show_step(step);
        }
        self.arrange();
    }
    fn tour_pet(&mut self) {
        let words = match pets::add_from_tour() {
            Ok(()) => "고양이 한 마리를 데려왔어요!",
            Err(e) => {
                shell::log(&e.message);
                "고양이를 추가하지 못했습니다."
            }
        };
        if let Some(d) = self.dialogs.last_mut() {
            let status = d.main;
            d.set_words(status, words);
        }
        self.arrange();
    }

    // ---- Buttons of the dialogs ----
    pub fn perform(&mut self, what: Do) {
        match what {
            Do::Group(block) => {
                if let Some(d) = self.dialogs.last_mut() {
                    d.open_group(block, None);
                }
                self.arrange();
            }
            Do::AddHere => {
                let (selected, today) = (self.view.selected, self.view.today);
                let day = match self.dialogs.last().map(|d| &d.kind) {
                    Some(Kind::Page(Page::Day(day))) => *day,
                    // The coming week begins today.
                    _ if (today..today.add(7)).contains(&selected) => selected,
                    _ => today,
                };
                self.close_dialog();
                self.jump(day);
                self.open_new(day);
            }
            Do::MoveAll => self.move_missed(None),
            Do::DoneAll => self.complete_missed(),
            Do::MoreDday => {
                if let Some(d) = self.dialogs.last_mut() {
                    d.more_choices();
                    d.sync_page(&self.view);
                }
                self.arrange();
            }
            Do::ClearDday => {
                let change = |s: &mut State| {
                    changes::unpin(s);
                    Ok(())
                };
                self.commit(change, |app, saved| {
                    if saved {
                        app.close_dialog();
                    }
                });
            }
            Do::OpenDday => {
                if let Some(o) = calendar::dday_target(&self.view.state, self.view.today) {
                    self.close_dialog();
                    self.go_to(Goto::Event(o.event.id.clone(), o.start_date));
                }
            }
            Do::TourEnd => self.end_tour(),
            Do::TourBack => self.tour_go(self.tour_step().saturating_sub(1)),
            Do::TourNext if self.tour_step() < 2 => self.tour_go(self.tour_step() + 1),
            Do::TourNext => self.end_tour(),
            Do::TourPet => self.tour_pet(),
            Do::CheckUpdates => self.check_updates(true),
            Do::AddPet => {
                let kind = self.setting(|f| f.species);
                self.pets(pets::spawn(&kind));
            }
            Do::SaveSpeech => self.save_speech(),
            Do::PreviewSpeech => self.pets(pets::preview()),
            Do::OpenDiary => self.open_screen(Screen::Diary),
            Do::SaveTitle => self.save_title(),
            Do::ResetHotkey => {
                if let Some(d) = self.dialogs.last_mut() {
                    d.set_hotkey(&Hotkey::default());
                    d.hotkey_status("기본값을 선택했습니다. ‘단축키 적용’을 누르면 저장됩니다.", false);
                }
                self.arrange();
            }
            Do::SaveHotkey => self.save_hotkey(),
            Do::ToggleWidget => widget::toggle(),
            Do::TogglePopups => self.commit(
                |s| {
                    s.settings.desktop_popups = !s.settings.desktop_popups;
                    Ok(())
                },
                |_, _| {},
            ),
            Do::TestAlarm => {
                self.toast("알림이 잘 도착했어요", "펫 캘린더가 다가오는 일정을 알려드립니다.", Tone::Info, 15_000);
                self.later(shell::test_alarm);
            }
            Do::ExportBackup => self.export_backup(),
            Do::ImportBackup => self.import_backup(),
            Do::ImportIcs => self.choose_ics(),
            Do::ExportIcs => self.export_ics(),
            Do::BackupFolder => self.choose_backup_folder(false),
            Do::BackupNow => self.backup_now(),
            Do::Profile => {
                if !files::browse(PROFILE) {
                    self.complain("GitHub를 열지 못했어요", PROFILE);
                }
            }
        }
    }

    // ---- Missed schedules ----
    fn missed(&self, only: Option<&(String, String)>) -> Vec<Occurrence> {
        let mut items = calendar::overdue(&self.view.state, self.view.today);
        items.retain(|o| only.is_none_or(|(id, day)| o.event.id == *id && o.start_date == *day));
        items
    }

    /// Moves one missed schedule to today, or all of them.
    pub fn move_missed(&mut self, only: Option<(String, String)>) {
        let items = self.missed(only.as_ref());
        let Some(first) = items.first().map(|o| o.event.title.clone()) else { return };
        let (count, today) = (items.len(), self.view.today);
        let key = today.key();
        let change = move |s: &mut State| {
            changes::move_to_today(s, &items, &key);
            Ok(())
        };
        self.commit(change, move |app, saved| {
            if saved {
                app.jump(today);
                let (title, detail) = match count {
                    1 => ("오늘로 옮겼어요".into(), first.as_str()),
                    n => (format!("일정 {n}개를 오늘로 옮겼어요"), "놓친 일정"),
                };
                app.undo_toast(&title, detail, "옮기기를 되돌렸어요");
            }
        });
    }
    pub fn complete_missed(&mut self) {
        let items = self.missed(None);
        let count = items.len();
        if count == 0 {
            return;
        }
        let change = move |s: &mut State| {
            changes::complete(s, &items);
            Ok(())
        };
        self.commit(change, move |app, saved| {
            if saved {
                app.undo_toast(&format!("일정 {count}개를 완료했어요"), "놓친 일정", "완료를 되돌렸어요");
            }
        });
    }
    pub fn missed_count(&self) -> usize {
        self.missed(None).len()
    }

    // ---- Settings ----
    /// The value of a field of the open settings.
    fn setting(&self, field: impl Fn(&crate::settings::SettingsForm) -> usize) -> String {
        self.dialogs.last().and_then(|d| Some(d.value(field(d.settings_form()?)))).unwrap_or_default()
    }

    /// Tells what went wrong with the pets, and shows how things are now.
    fn pets(&mut self, result: Result<()>) {
        if let Err(e) = result {
            self.complain(PETS_PROBLEM, &e.message);
        }
        self.outside_changed();
    }

    pub(super) fn setting_changed(&mut self, i: usize) {
        let Some(d) = self.dialogs.last_mut() else { return };
        let (on, value) = (d.checked(i), d.value(i));
        let Some(f) = d.settings_form_mut() else { return };
        let change: Box<dyn FnOnce(&mut petcalendar_core::model::Settings)> = match i {
            _ if i == f.pets_on => return self.pets(pets::enable(on)),
            _ if i == f.chatter => return self.pets(pets::configure_chatter(on)),
            _ if i == f.bed => return self.pets(pets::configure_life(Some(on), None, None)),
            _ if i == f.toy => return self.pets(pets::configure_life(None, Some(on), None)),
            _ if i == f.diary_time => {
                if !value.is_empty() {
                    self.pets(pets::configure_life(None, None, Some(&value)));
                }
                return;
            }
            _ if i == f.summary => {
                f.speech_dirty = true;
                let minutes = f.minutes;
                d.enable(minutes, on);
                return self.arrange();
            }
            _ if [f.hotkey_on, f.ctrl, f.alt, f.shift, f.key].contains(&i) => {
                d.preview_hotkey();
                return self.arrange();
            }
            _ if i == f.topmost => return widget::configure(Some(on), None, None),
            _ if i == f.locked => return widget::configure(None, Some(on), None),
            _ if i == f.interval => return self.interval_changed(value),
            _ if i == f.sound => Box::new(move |s| s.notification_sound = on),
            _ if i == f.bold => Box::new(move |s| s.bold_text = on),
            _ if i == f.reminder => Box::new(move |s| s.default_reminder = value.parse().ok()),
            _ if i == f.text_scale => Box::new(move |s| s.text_scale = value.parse().unwrap_or(0)),
            _ if i == f.font => Box::new(move |s| s.font_family = value),
            _ => return self.arrange(),
        };
        let look = [f.bold, f.text_scale, f.font].contains(&i);
        self.commit(
            move |s| {
                change(&mut s.settings);
                Ok(())
            },
            move |app, _| {
                if look {
                    // Back again when it was not saved.
                    app.restyle();
                }
            },
        );
        if look {
            self.restyle();
        }
    }

    /// Text looks different now, and takes another size.
    fn restyle(&mut self) {
        crate::text::configure(&self.view.state.settings);
        let (w, h) = self.canvas.size();
        self.view.resize(w, h, self.s);
        self.refresh();
    }

    fn save_speech(&mut self) {
        let Some(d) = self.dialogs.last() else { return };
        let Some(f) = d.settings_form() else { return };
        let (on, field) = (d.checked(f.summary), f.minutes);
        let text = d.value(field);
        let minutes: i32 = text.trim().parse().unwrap_or(0);
        let wrong = match minutes {
            _ if text.trim().is_empty() => "이 입력란을 작성하세요.",
            ..1 => "1 이상의 값을 입력하세요.",
            1441.. => "1440 이하의 값을 입력하세요.",
            _ => "",
        };
        if !wrong.is_empty() {
            return self.point_at(Action::Control(field), wrong);
        }
        let result = pets::configure_speech(on, minutes);
        if let Some(f) = self.dialogs.last_mut().and_then(Dialog::settings_form_mut).filter(|_| result.is_ok()) {
            f.speech_dirty = false;
        }
        self.pets(result);
    }

    fn save_title(&mut self) {
        let Some(field) = self.dialogs.last().and_then(Dialog::settings_form).map(|f| f.title) else { return };
        let title = self.setting(|f| f.title).trim().to_owned();
        if title.is_empty() {
            return self.point_at(Action::Control(field), "호칭을 적어 주세요.");
        }
        let result = pets::set_title(&title);
        if result.is_ok() {
            self.say("호칭을 바꿨어요", &format!("‘가족’이 된 펫이 이제 ‘{title}’(이)라고 불러요."));
        }
        self.pets(result);
    }

    fn save_hotkey(&mut self) {
        let Some(new) = self.dialogs.last().and_then(Dialog::hotkey) else { return };
        let old = self.view.state.settings.hotkey.clone();
        if let Err(e) = shell::set_hotkey(&new) {
            if let Some(d) = self.dialogs.last_mut() {
                d.hotkey_status(&e.message, true);
            }
            return self.arrange();
        }
        let (label, chosen) = (rules::hotkey_label(&new), new.clone());
        let change = move |s: &mut State| {
            s.settings.hotkey = chosen;
            Ok(())
        };
        self.commit(change, move |app, saved| {
            if !saved {
                let _ = shell::set_hotkey(&old);
            } else if new.enabled {
                app.say("창 단축키를 설정했어요", &label);
            } else {
                app.say("창 단축키를 껐어요", "다른 프로그램에서 이 키를 다시 사용할 수 있습니다.");
            }
            app.outside_changed();
        });
    }

    // ---- Updates ----
    fn check_updates(&mut self, asked: bool) {
        if std::mem::replace(&mut self.updating.checking, true) {
            return;
        }
        self.outside_changed();
        std::thread::spawn(move || {
            let latest = update::latest();
            host::send_across(move |app| app.update_checked(asked, latest));
        });
    }

    fn update_checked(&mut self, asked: bool, latest: Option<Version>) {
        self.updating.checking = false;
        self.outside_changed();
        let current = Version::current();
        if !asked {
            if let Some(new) = latest.filter(|v| *v > current) {
                if self.on_screen() {
                    self.offer_update(new)
                } else {
                    self.updating.notice = Some(new)
                }
            }
            return;
        }
        self.later(move || {
            let ask = |text: &str, icon| panel::message_box(text, "업데이트 확인", MB_YESNO | icon) == IDYES;
            match latest {
                Some(v) if v <= current => {
                    panel::message_box(&format!("최신 버전 v{current}을 사용 중이에요."), "업데이트 확인", MB_OK);
                }
                Some(v) if update::can_install(&shell::dir()) => {
                    if ask(&format!("v{v}로 지금 업데이트할까요? 설치 후 펫 캘린더가 다시 열려요."), MB_ICONINFORMATION)
                    {
                        host::with(|app| app.install_update(v));
                    }
                }
                Some(v) => {
                    if ask(&format!("v{v} 업데이트가 있어요. 다운로드 페이지를 열까요?"), MB_ICONINFORMATION) {
                        open_releases();
                    }
                }
                None => {
                    let text = "앱에서 업데이트를 확인하지 못했어요. 브라우저에서 최신 릴리스를 확인할까요?";
                    if ask(text, MB_ICONWARNING) {
                        open_releases();
                    }
                }
            }
        });
    }

    fn offer_update(&mut self, version: Version) {
        let link = if update::can_install(&shell::dir()) { Link::Update } else { Link::Download };
        self.link_toast(&format!("새 버전 v{version}이 있어요"), link, 5000);
        self.offered = Some(version);
    }

    pub(super) fn follow(&mut self, link: Link) {
        match (link, self.offered) {
            (Link::Update, Some(version)) => {
                self.open_settings(false);
                self.install_update(version);
            }
            _ => {
                if open_releases() {
                    self.say("다운로드 페이지를 열었어요", "");
                }
            }
        }
    }

    fn install_update(&mut self, version: Version) {
        if self.updating.progress.is_some() {
            return;
        }
        self.updating.progress = Some(Progress::Downloading(None));
        self.outside_changed();
        std::thread::spawn(move || {
            let result = update::install(version, |progress| {
                host::send_across(move |app| {
                    app.updating.progress = Some(progress);
                    app.outside_changed();
                });
            });
            host::send_across(move |app| {
                app.updating.progress = None;
                app.outside_changed();
                match result {
                    Ok(()) => app.say("업데이트를 시작했어요", ""),
                    Err(e) => {
                        shell::log(&format!("update: {e}"));
                        app.later(|| {
                            let text = "앱에서 업데이트하지 못했어요. 브라우저에서 설치 파일을 받을까요?";
                            if panel::message_box(text, "업데이트", MB_YESNO | MB_ICONWARNING) == IDYES {
                                open_releases();
                            }
                        });
                    }
                }
            });
        });
    }
}

fn open_releases() -> bool {
    let opened = files::browse(update::PAGE);
    if !opened {
        host::run_soon(|| {
            let text = format!("브라우저를 열지 못했어요. 다운로드 주소는 아래와 같아요.\n{}", update::PAGE);
            panel::message_box(&text, "업데이트 확인", MB_OK | MB_ICONWARNING);
        });
    }
    opened
}

/// Adds a pet from the button in the header.
fn pet_menu() -> Menu {
    let mut menu = Menu::new().label("펫 추가하기");
    for (id, name) in petcalendar_core::pets::SPECIES.into_iter().chain([("random", "랜덤")]) {
        menu = menu.item(name, move || {
            let added = pets::enable(true).and_then(|()| pets::spawn(id));
            host::with(|app| match added {
                Ok(()) => {
                    let title = match id {
                        "random" => "새 친구를 데려왔어요".to_owned(),
                        _ => format!("{name}{} 데려왔어요", object(name)),
                    };
                    app.say(&title, "바탕화면을 확인해 보세요. 펫을 우클릭하면 이름을 지어 줄 수 있어요.");
                }
                Err(e) => app.complain("펫을 추가하지 못했어요", &e.message),
            });
        });
    }
    menu
}

/// 을 or 를, by the last letter.
fn object(word: &str) -> &'static str {
    let last = word.chars().next_back().map_or(0, |c| c as u32);
    if (0xac00..=0xd7a3).contains(&last) && (last - 0xac00) % 28 != 0 {
        "을"
    } else {
        "를"
    }
}

#[test]
fn particles_follow_the_last_letter() {
    assert_eq!([object("고양이"), object("포메라니안")], ["를", "을"]);
}
