//! The settings dialog: its fields, and showing what is set now.
use crate::canvas::Color;
use crate::dialog::{auto, Column, Control, Dialog, Item, Kind};
use crate::fields::Parts;
use crate::pages::Page;
use crate::pets::{self, Status};
use crate::theme::*;
use crate::ui::Do;
use crate::update::Progress;
use petcalendar_core::date::Moment;
use petcalendar_core::model::{Hotkey, Settings};
use petcalendar_core::prefs::Prefs;
use petcalendar_core::rules;
use petcalendar_core::zone::Zone;
use windows::Win32::Foundation::HWND;

const SOFT: Color = Color(0x79694f);
const BAD: Color = Color(0xb64238);
/// Keys a shortcut can use: Tab, Space, `, letters, digits and F1 to F11.
const KEYS: [(i32, i32); 5] = [(9, 9), (32, 32), (192, 192), (65, 90), (48, 57)];

/// Which controls and blocks of the dialog are what.
pub struct SettingsForm {
    update_status: usize,
    update_bar: usize,
    check_updates: usize,
    pub notify_group: usize,
    pub pets_on: usize,
    pub species: usize,
    add_pet: usize,
    pub summary: usize,
    pub chatter: usize,
    pub minutes: usize,
    preview_speech: usize,
    pub bed: usize,
    pub toy: usize,
    pub diary_time: usize,
    affinity: usize,
    snacks: usize,
    pub title: usize,
    pets_status: usize,
    pub hotkey_on: usize,
    pub ctrl: usize,
    pub alt: usize,
    pub shift: usize,
    pub key: usize,
    keys: usize,
    hotkey_status: usize,
    toggle_widget: usize,
    pub topmost: usize,
    pub locked: usize,
    popups: usize,
    popup_status: usize,
    pub sound: usize,
    pub reminder: usize,
    pub interval: usize,
    backup_status: usize,
    pub text_scale: usize,
    pub font: usize,
    pub bold: usize,
    /// The interval or its switch was changed and not saved yet.
    pub speech_dirty: bool,
    title_shown: bool,
}

fn row(cells: Vec<(Item, Column)>, gap: f32) -> Item {
    Item::Row { cells, gap, bottom: true }
}
fn inline(controls: Vec<usize>, gap: f32) -> Item {
    Item::Inline { controls, gap, right: false, split: false }
}
fn field(label: &'static str, control: usize) -> (Item, Column) {
    (Item::Field { label, small: "", control }, Column::Share)
}

impl Dialog {
    fn say_soft(&mut self, text: &str) -> usize {
        let edge = crate::text::css(12.0);
        self.words(text, 12.0, 400, Color(0x8c795a), 1.8, edge, edge)
    }
    fn group(&mut self, label: &'static str, open: bool) -> usize {
        self.into = None;
        let head = self.block(Item::Group { label, open }, 0.0, 14.0);
        self.into = Some(head);
        head
    }

    pub fn settings(parent: HWND) -> Dialog {
        let medium = ButtonKind::Medium;
        let mut d = Dialog::new(Kind::Ask { answers: Vec::new(), done: None }, "설정 및 백업", "나에게 맞게", 550.0);
        d.fixed_height = Some(700.0);
        let check_updates = d.link_button(medium, "업데이트 확인", "", Do::CheckUpdates);
        let update_status = d.words_beside(check_updates, 11.0, SOFT, 8.0);
        let bar = d.control(Control::Progress(None));
        let update_bar = d.block(Item::Control(bar), 0.0, 14.0);

        d.group("데스크톱 펫", true);
        d.heading("데스크톱 펫", 0.0, 10.0);
        d.say_soft("작은 친구가 바탕화면과 창 위를 산책해요.");
        let pets_on = d.check_box("데스크톱 펫 사용", 12.0);
        d.block(Item::Control(pets_on), 0.0, 0.0);
        let mut kinds = petcalendar_core::pets::SPECIES.to_vec();
        kinds.push(("random", "랜덤"));
        let species = d.select(&kinds);
        let add_pet = d.link_button(ButtonKind::MediumPrimary, "한 마리 추가", "", Do::AddPet);
        d.block(row(vec![field("추가할 펫", species), auto(add_pet)], 8.0), 14.0, 0.0);
        d.block(Item::Rule, 20.0, 18.0);
        d.heading("펫 말풍선", 0.0, 10.0);
        let summary = d.check_box("오늘 일정 정기 안내", 12.0);
        let chatter = d.check_box("일상 대화 사용", 12.0);
        d.block(inline(vec![summary, chatter], 14.0), 0.0, 0.0);
        let minutes = d.edit_box(parent, 4, 13.0, "");
        if let Some(e) = d.edit(minutes) {
            e.digits();
        }
        let save_speech = d.link_button(medium, "주기 적용", "", Do::SaveSpeech);
        let preview_speech = d.link_button(medium, "지금 안내 듣기", "", Do::PreviewSpeech);
        d.block(row(vec![field("안내 주기 (분)", minutes), auto(save_speech), auto(preview_speech)], 8.0), 14.0, 0.0);
        d.hint("1~1,440분 사이로 설정하세요. 시간 알림은 확인할 때까지 말풍선에 남고, 펫을 끄면 알림창으로 알려드립니다.");
        d.block(Item::Rule, 20.0, 18.0);
        d.heading("침대 · 장난감 · 일기", 0.0, 10.0);
        let bed = d.check_box("펫 침대 놓기", 12.0);
        let toy = d.check_box("마우스 장난감 놀이", 12.0);
        d.block(inline(vec![bed, toy], 14.0), 0.0, 0.0);
        d.hint("밤 11시~아침 6시 또는 10분 자리 비움 후 펫이 침대에서 자요.");
        let diary_time = d.control(Control::Parts(Parts::new(true)));
        let diary = d.link_button(medium, "펫 일기 보기", "", Do::OpenDiary);
        d.block(row(vec![field("일기 쓰는 시간", diary_time), auto(diary)], 8.0), 14.0, 0.0);
        d.hint("이 시간이 지나면 펫이 그날 하루를 일기로 남겨요. 퇴근 전에 맞춰 두면 좋아요.");
        d.block(Item::Rule, 20.0, 18.0);
        d.heading("호감도 · 간식", 0.0, 10.0);
        d.say_soft("할 일·일정을 끝내고, 쓰다듬고, 함께 놀수록 펫과 가까워져요. 단계가 오르면 말투와 대사가 바뀌어요.");
        let affinity = d.words("", 12.0, 400, Color(0x6e5d45), 1.9, 10.0, 4.0);
        let snacks = d.hint("");
        let title = d.edit_box(parent, 8, 13.0, "예: 집사, 언니, 주인님");
        let save_title = d.link_button(medium, "호칭 적용", "", Do::SaveTitle);
        d.block(row(vec![field("나를 부르는 호칭", title), auto(save_title)], 8.0), 14.0, 0.0);
        d.hint("‘가족’ 단계가 되면 펫이 이 호칭으로 불러요.");
        let pets_status = d.hint("데스크톱 펫이 꺼져 있습니다.");

        d.group("단축키 · 바탕화면 위젯", false);
        d.heading("창 보이기 · 숨기기 단축키", 0.0, 10.0);
        d.say_soft("어디서든 단축키로 창을 숨기거나 다시 열 수 있어요. 숨겨도 위젯과 알림은 계속 작동합니다.");
        let hotkey_on = d.check_box("단축키 사용", 12.0);
        d.block(Item::Control(hotkey_on), 0.0, 18.0);
        d.words("조합키", 11.0, 700, INK, 0.0, 0.0, 11.0);
        let [ctrl, alt, shift] = ["Ctrl", "Alt", "Shift"].map(|l| d.check_box(l, 12.0));
        d.block(inline(vec![ctrl, alt, shift], 12.0), 0.0, 14.0);
        let name = |k: i32| match k {
            9 => "Tab".to_owned(),
            32 => "Space".to_owned(),
            192 => "` (백틱 · ~)".to_owned(),
            112.. => format!("F{}", k - 111),
            _ => char::from(k as u8).to_string(),
        };
        let keys = KEYS.iter().chain(&[(112, 122)]).flat_map(|(a, b)| *a..=*b).map(|k| (k.to_string(), name(k))).collect();
        let key = d.control(Control::Select(keys, 0));
        d.block(Item::Field { label: "기본키", small: "", control: key }, 0.0, 14.0);
        let keys = d.control(Control::Keys("Alt + `".into()));
        let reset = d.link_button(medium, "기본값", "", Do::ResetHotkey);
        let save = d.link_button(ButtonKind::MediumPrimary, "단축키 적용", "", Do::SaveHotkey);
        d.block(Item::Inline { controls: vec![keys, reset, save], gap: 7.0, right: true, split: true }, 0.0, 0.0);
        let hotkey_status = d.words("", 11.0, 400, SOFT, 1.8, 14.0, 14.0);
        d.block(Item::Rule, 16.0, 18.0);
        d.heading("바탕화면 위젯", 0.0, 10.0);
        d.say_soft("작은 달력과 일정을 바탕화면에 띄워두세요.");
        let toggle_widget = d.link_button(medium, "위젯 열기", "", Do::ToggleWidget);
        d.block(inline(vec![toggle_widget], 8.0), 0.0, 0.0);
        let topmost = d.check_box("항상 위에 표시", 12.0);
        let locked = d.check_box("위젯 위치·크기 고정", 12.0);
        d.block(inline(vec![topmost, locked], 12.0), 12.0, 0.0);

        let notify_group = d.group("일정 알림", false);
        d.heading("일정 알림", 0.0, 10.0);
        d.say_soft("창을 숨겨도 알려드립니다. 데스크톱 펫을 켜면 펫의 말풍선으로, 끄면 알림창으로 표시합니다. 알림은 확인할 때까지 유지됩니다. PC 절전 중에는 지연될 수 있으며, 종일 일정은 오전 9시 기준입니다.");
        let popups = d.link_button(medium, "데스크톱 알림 켜기", "", Do::TogglePopups);
        let test = d.link_button(medium, "알림 테스트", "", Do::TestAlarm);
        d.block(inline(vec![popups, test], 8.0), 0.0, 0.0);
        let popup_status = d.hint("");
        let sound = d.check_box("알림 소리", 12.0);
        d.block(Item::Control(sound), 0.0, 0.0);
        let reminder = d.select(&[("null", "알림 없음"), ("0", "정시"), ("10", "10분 전"), ("30", "30분 전"), ("60", "1시간 전")]);
        d.block(Item::Field { label: "새 일정의 기본 알림", small: "", control: reminder }, 17.0, 0.0);

        d.group("데이터 · 백업", false);
        d.heading("소중한 기록, 안전하게", 0.0, 10.0);
        d.say_soft("일정, 할 일, 캘린더 설정, 펫·위젯 설정, 스티커 메모, 펫 일기를 함께 백업합니다.");
        let export = d.link_button(medium, "백업 내보내기", "download", Do::ExportBackup);
        let import = d.link_button(medium, "백업 복원", "upload", Do::ImportBackup);
        d.block(inline(vec![export, import], 8.0), 0.0, 0.0);
        d.hint("복원하면 현재 기록을 교체합니다. 교체 전 일정과 할 일은 자동 백업에 남습니다.");
        d.heading("정기 백업", 14.0, 10.0);
        d.say_soft("고른 폴더(예: 클라우드 드라이브 폴더)에 위 통합 백업 파일을 자동으로 만들어요. 최근 10개만 남겨요.");
        let interval = d.select(&[("off", "끄기"), ("daily", "매일"), ("weekly", "매주")]);
        let folder = d.link_button(medium, "폴더 고르기", "", Do::BackupFolder);
        let now = d.link_button(medium, "지금 백업", "", Do::BackupNow);
        d.block(row(vec![field("백업 주기", interval), auto(folder), auto(now)], 8.0), 6.0, 0.0);
        let backup_status = d.hint("");
        d.heading("다른 캘린더와 주고받기", 14.0, 10.0);
        d.say_soft("구글 캘린더, 아웃룩, 애플 캘린더의 .ics 파일을 가져와 지금 일정에 더하거나, 내 일정을 .ics로 내보냅니다.");
        let ics_in = d.link_button(medium, "일정 파일 가져오기 (.ics)", "upload", Do::ImportIcs);
        let ics_out = d.link_button(medium, "일정 파일로 내보내기", "download", Do::ExportIcs);
        d.block(inline(vec![ics_in, ics_out], 8.0), 0.0, 0.0);
        d.hint("구글 캘린더: 설정 → 가져오기 및 내보내기 → 내보내기 (zip을 풀면 .ics). 이미 있는 같은 일정은 건너뜁니다.");

        d.group("화면", false);
        d.heading("글씨", 0.0, 10.0);
        let text_scale = d.select(&[("0", "작게"), ("1", "보통"), ("2", "크게")]);
        d.block(Item::Field { label: "글씨 크기", small: "", control: text_scale }, 0.0, 17.0);
        let font = d.select(&crate::text::FONTS.map(|f| (f.0, f.1)));
        let small = "캘린더 창, 위젯, 펫 말풍선, 스티커 메모에 쓰는 글꼴이에요.";
        d.block(Item::Field { label: "글꼴", small, control: font }, 0.0, 16.0);
        let bold = d.check_box("글씨 굵게", 12.0);
        d.block(Item::Control(bold), 0.0, 0.0);
        d.hint("모든 글씨를 굵게 표시해요. 작은 글씨가 잘 안 보일 때 켜 보세요.");
        d.into = None;
        let profile = d.link_button(ButtonKind::Plain, "github.com/luke1546", "", Do::Profile);
        d.block(inline(vec![profile], 0.0), 0.0, 0.0);

        d.enter = vec![(minutes, Do::SaveSpeech), (title, Do::SaveTitle)];
        d.first = check_updates;
        d.kind = Kind::Page(Page::Settings(Box::new(SettingsForm {
            update_status,
            update_bar,

            check_updates,
            notify_group,
            pets_on,
            species,
            add_pet,
            summary,
            chatter,
            minutes,
            preview_speech,
            bed,
            toy,
            diary_time,
            affinity,
            snacks,
            title,
            pets_status,
            hotkey_on,
            ctrl,
            alt,
            shift,
            key,
            keys,
            hotkey_status,
            toggle_widget,
            topmost,
            locked,
            popups,
            popup_status,
            sound,
            reminder,
            interval,
            backup_status,
            text_scale,
            font,
            bold,
            speech_dirty: false,
            title_shown: false,
        })));
        d
    }

    pub fn settings_form(&self) -> Option<&SettingsForm> {
        if let Kind::Page(Page::Settings(form)) = &self.kind {
            Some(form)
        } else {
            None
        }
    }
    pub fn settings_form_mut(&mut self) -> Option<&mut SettingsForm> {
        if let Kind::Page(Page::Settings(form)) = &mut self.kind {
            Some(form)
        } else {
            None
        }
    }

    /// Shows the calendar's settings.
    pub fn sync_settings(&mut self, settings: &Settings, prefs: &Prefs) {
        let Some(f) = self.settings_form() else { return };
        let (popups, status, backup) = (f.popups, f.popup_status, f.backup_status);
        let checks = [(f.sound, settings.notification_sound), (f.bold, settings.bold_text)];
        let values = [
            (f.reminder, settings.default_reminder.map_or("null".into(), |m| m.to_string())),
            (f.text_scale, settings.text_scale.to_string()),
            (f.font, settings.font_family.clone()),
            (f.interval, prefs.backup_interval.clone()),
        ];
        for (i, on) in checks {
            self.check(i, on);
        }
        for (i, value) in values {
            self.set(i, &value);
        }
        let on = settings.desktop_popups;
        self.set_label(popups, if on { "데스크톱 알림 끄기" } else { "데스크톱 알림 켜기" });
        self.set_words(
            status,
            if on {
                "확인할 때까지 알림 유지 · 알림을 누르면 해당 일정을 엽니다."
            } else {
                "화면 안 알림만 사용합니다. 데스크톱 알림은 언제든 켤 수 있어요."
            },
        );
        let last = parse_iso(&prefs.last_auto_backup).map(|m| {
            let local = Zone::local().from_utc(m);
            format!("{}월 {}일 {}", local.date().month(), local.date().day(), local.hhmm())
        });
        let text = if prefs.backup_folder.is_empty() {
            "백업 폴더를 고르지 않았어요.".into()
        } else {
            let off = if prefs.backup_interval == "off" { " · 정기 백업 꺼짐" } else { "" };
            format!("폴더: {}\n마지막 백업: {}{off}", prefs.backup_folder, last.as_deref().unwrap_or("아직 없음"))
        };
        self.set_words(backup, &text);
    }

    pub fn sync_pets(&mut self, p: &Status) {
        let Some(f) = self.settings_form_mut() else { return };
        let (dirty, first) = (f.speech_dirty, !std::mem::replace(&mut f.title_shown, true));
        let Some(f) = self.settings_form() else { return };
        let (minutes, title, affinity, snacks, status) = (f.minutes, f.title, f.affinity, f.snacks, f.pets_status);
        let summary = if dirty { self.checked(f.summary) } else { p.summary };
        let checks = [(f.pets_on, p.enabled), (f.chatter, p.chatter), (f.bed, p.bed), (f.toy, p.toy), (f.summary, summary)];
        let usable = [(f.species, p.enabled), (f.add_pet, p.enabled), (f.minutes, summary), (f.preview_speech, p.enabled && p.count > 0)];
        let diary_time = f.diary_time;
        for (i, on) in checks {
            self.check(i, on);
        }
        for (i, on) in usable {
            self.enable(i, on);
        }
        self.set(diary_time, &p.diary_time);
        if !dirty {
            self.set(minutes, &p.interval.to_string());
        }
        if first {
            self.set(title, &p.title);
        }
        let lines: Vec<String> = p.pets.iter().map(pets::affinity_line).collect();
        self.set_words(affinity, &if lines.is_empty() { "함께하는 펫이 없어요.".into() } else { lines.join("\n") });
        let earn = "할 일이나 일정을 끝내면 하나씩 생겨요. 펫을 우클릭해서 줄 수 있고, 한 번 먹으면 10분 뒤에 또 먹어요.";
        self.set_words(snacks, &format!("간식 {}개 · {earn}", p.snacks));
        let text = match (p.enabled, p.count) {
            (false, _) => "데스크톱 펫이 꺼져 있습니다.".into(),
            (true, 0) => "데스크톱 펫이 켜져 있어요. 원하는 펫을 추가해 보세요.".into(),
            (true, n) => format!("펫 {n}마리와 함께하고 있어요."),
        };
        self.set_words(status, &text);
    }

    pub fn sync_widget(&mut self, w: &crate::widget::Settings) {
        let Some(f) = self.settings_form() else { return };
        let (toggle, topmost, locked) = (f.toggle_widget, f.topmost, f.locked);
        self.set_label(toggle, if w.enabled { "위젯 닫기" } else { "위젯 열기" });
        self.check(topmost, w.topmost);
        self.check(locked, w.locked);
    }

    /// The shortcut as chosen in the fields.
    pub fn hotkey(&self) -> Option<Hotkey> {
        let f = self.settings_form()?;
        let bit = |i, bit| if self.checked(i) { bit } else { 0 };
        let modifiers = bit(f.alt, 1) | bit(f.ctrl, 2) | bit(f.shift, 4);
        Some(Hotkey { enabled: self.checked(f.hotkey_on), modifiers, key: self.value(f.key).parse().ok()? })
    }
    pub fn set_hotkey(&mut self, h: &Hotkey) {
        let Some(f) = self.settings_form() else { return };
        let (key, checks) = (f.key, [(f.hotkey_on, 0), (f.alt, 1), (f.ctrl, 2), (f.shift, 4)]);
        for (i, bit) in checks {
            self.check(i, if bit == 0 { h.enabled } else { h.modifiers & bit != 0 });
        }
        self.set(key, &h.key.to_string());
        self.preview_hotkey();
    }
    pub fn preview_hotkey(&mut self) {
        let (Some(h), Some(f)) = (self.hotkey(), self.settings_form()) else { return };
        let (keys, fields) = (f.keys, [f.ctrl, f.alt, f.shift, f.key]);
        self.set_label(keys, &if h.enabled { rules::hotkey_label(&h) } else { "사용 안 함".into() });
        for i in fields {
            self.enable(i, h.enabled);
        }
    }
    pub fn hotkey_status(&mut self, text: &str, bad: bool) {
        let Some(f) = self.settings_form() else { return };
        let block = f.hotkey_status;
        self.set_words(block, text);
        self.color_words(block, if bad { BAD } else { SOFT });
    }

    pub fn sync_update(&mut self, checking: bool, progress: Option<&Progress>) {
        let Some(f) = self.settings_form() else { return };
        let (status, bar, button) = (f.update_status, f.update_bar, f.check_updates);

        let text = match progress {
            None => format!("현재 버전 v{}", env!("CARGO_PKG_VERSION")),
            Some(Progress::Downloading(Some(n))) => format!("다운로드 중 · {n}%"),
            Some(Progress::Downloading(None)) => "다운로드 중".into(),
            Some(Progress::Verifying) => "파일 확인 중".into(),
            Some(Progress::Installing) => "설치 중 · 완료 후 다시 열려요".into(),
        };
        self.set_words(status, &text);
        self.show(bar, progress.is_some());
        self.enable(button, !checking && progress.is_none());
        let percent = if let Some(Progress::Downloading(n)) = progress { *n } else { None };
        for control in &mut self.controls {
            if let Control::Progress(shown) = control {
                *shown = percent;
            }
        }
    }
}

/// `2026-12-30T01:02:03.456Z`, with however many digits after the seconds.
pub fn parse_iso(text: &str) -> Option<Moment> {
    let (day, time) = text.split_once('T')?;
    let day = petcalendar_core::date::Day::parse(day)?;
    let minutes = petcalendar_core::date::parse_time(time.get(..5)?)?;
    let seconds: i64 = time.get(6..8)?.parse().ok()?;
    Some(Moment(day.at(0, minutes).0 + seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_times_written_by_both_versions() {
        let at = parse_iso("2026-12-30T01:02:03.4567890Z").unwrap();
        assert_eq!((at.date().key(), at.hhmm(), at.seconds() % 60), ("2026-12-30".into(), "01:02".into(), 3));
        assert_eq!(parse_iso("2026-12-30T01:02:03.456Z"), Some(at));
        assert_eq!(parse_iso(""), None);
    }
}
