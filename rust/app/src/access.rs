//! What screen readers hear. Everything in the main window is drawn, so each part is described to
//! Windows through IAccessible: its name, state and place, and what it does.
use crate::app::App;
use crate::canvas::Rect;
use crate::dialog::Control;
use crate::host::{self, with};
use crate::ui::{Action, Part, Place, WindowButton};
use petcalendar_core::date::Day;
use petcalendar_core::rules;
use windows::core::{implement, Interface, Result, BSTR, GUID, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::{STATE_SYSTEM_FOCUSABLE, STATE_SYSTEM_OFFSCREEN, STATE_SYSTEM_UNAVAILABLE};
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Kind {
    /// A text box: a window of its own that describes itself.
    Edit(HWND),
    /// Something to use, and the words for using it.
    Use(Action, &'static str),
}

/// A part of the window.
pub struct Node {
    pub kind: Kind,
    pub role: u32,
    pub name: String,
    pub value: Option<String>,
    pub state: u32,
    pub rect: Rect,
}

/// What was last told, so only changes are.
#[derive(Default, PartialEq)]
pub struct Told {
    page: Option<(bool, Day, usize)>,
    selected: Option<Day>,
    focus: Option<Action>,
}

const FOCUSABLE: u32 = STATE_SYSTEM_FOCUSABLE.0;
const DAYS: [&str; 7] = ["일요일", "월요일", "화요일", "수요일", "목요일", "금요일", "토요일"];

fn long_date(day: Day) -> String {
    let (y, m, d) = day.ymd();
    format!("{y}년 {m}월 {d}일")
}

impl App {
    pub fn nodes(&self) -> Vec<Node> {
        let mut nodes = if self.dialogs.is_empty() { self.calendar_nodes() } else { self.dialog_nodes() };
        let toast = |t: &crate::toast::Toast| Node {
            kind: Kind::Use(Action::ToastClose(t.id), "닫기"),
            role: ROLE_SYSTEM_ALERT,
            name: format!("{} {}", t.title, t.detail),
            value: None,
            state: 0,
            rect: t.rect,
        };
        nodes.extend(self.toasts.iter().map(toast));
        for node in &mut nodes {
            if let Kind::Use(action, _) = &node.kind {
                if self.pointer.focus.as_ref() == Some(action) {
                    node.state |= STATE_SYSTEM_FOCUSED;
                }
            }
        }
        nodes
    }

    /// The text boxes, the dates, the tasks, and then the rest.
    fn calendar_nodes(&self) -> Vec<Node> {
        let view = &self.view;
        let mut nodes = Vec::new();
        for edit in [&view.search, &view.task_title] {
            nodes.push(Node::edit(edit.hwnd, "", self.client_rect(edit.hwnd)));
        }
        let due = Node::new(Action::TaskDue, ROLE_SYSTEM_TEXT, "할 일 마감일", "입력", view.due_field());
        nodes.push(Node { value: Some(view.due.value()), ..due });
        for (day, rect) in view.cells() {
            let mut name = format!("{} {}", long_date(day), DAYS[day.weekday() as usize]);
            if let Some(holiday) = view.holiday_hint(day) {
                name = format!("{name}, {holiday}");
            }
            let count = view.rows_for(day).len();
            if count > 0 {
                name = format!("{name}, 일정 {count}개");
            }
            if day == view.today {
                name.push_str(", 오늘");
            }
            if !view.week && day.first_of_month() != view.month {
                name.push_str(", 다른 달");
            }
            let action = if view.week { Action::WeekHead(day) } else { Action::Cell(day) };
            let mut node = Node::new(action, ROLE_SYSTEM_CELL, name, "선택", rect);
            node.state |= STATE_SYSTEM_SELECTABLE | if day == view.selected { STATE_SYSTEM_SELECTED } else { 0 };
            nodes.push(node);
        }
        let is_task = |a: &Action| matches!(a, Action::Task { part: Part::Check, .. });
        let (tasks, rest): (Vec<_>, Vec<_>) = self.hits.iter().partition(|h| is_task(&h.action));
        let shown = rest.into_iter().filter(|h| h.action.focusable());
        let known = |a: &Action| matches!(a, Action::Cell(_) | Action::WeekHead(_) | Action::TaskDue);
        for hit in tasks.into_iter().chain(shown.filter(|h| !known(&h.action))) {
            nodes.extend(self.node_of(&hit.action, hit.rect));
        }
        nodes
    }

    fn dialog_nodes(&self) -> Vec<Node> {
        let Some(d) = self.dialogs.last() else { return Vec::new() };
        let mut nodes = Vec::new();
        for text in d.texts() {
            let mut node = Node::new(Action::Reload, ROLE_SYSTEM_STATICTEXT, text, "", d.rect());
            node.state = STATE_SYSTEM_READONLY;
            nodes.push(node);
        }
        for action in d.order() {
            let hit = self.hits.iter().find(|h| h.action == action).map(|h| h.rect);
            let rect = match (hit, &action) {
                (Some(r), _) => r,
                (None, Action::Control(i)) => d.control_rect(*i),
                _ => d.rect(),
            };
            if let Some(mut node) = self.node_of(&action, rect) {
                if hit.is_none() {
                    node.state |= STATE_SYSTEM_OFFSCREEN.0;
                }
                nodes.push(node);
            }
        }
        nodes
    }

    fn control_node(&self, i: usize, rect: Rect) -> Option<Node> {
        let d = self.dialogs.last()?;
        let action = Action::Control(i);
        let label = d.label_of(i).to_owned();
        let Some(control) = d.controls.get(i) else {
            return Some(Node::new(action, ROLE_SYSTEM_PUSHBUTTON, "닫기", "누르기", rect));
        };
        let mark = |on: bool| if on { STATE_SYSTEM_CHECKED } else { 0 };
        let mut node = match control {
            Control::Edit(e) => return Some(Node::edit(e.edit.hwnd, &label, rect)),
            Control::Parts(_) => Node { value: Some(d.value(i)), ..Node::new(action, ROLE_SYSTEM_TEXT, label, "입력", rect) },
            Control::Select(options, at) => {
                Node { value: Some(options[*at].1.clone()), ..Node::new(action, ROLE_SYSTEM_COMBOBOX, label, "열기", rect) }
            }
            Control::Check { label, on, .. } => {
                let mut node = Node::new(action, ROLE_SYSTEM_CHECKBUTTON, *label, if *on { "선택 취소" } else { "선택" }, rect);
                node.state |= mark(*on);
                node
            }
            Control::Chip { label, on, .. } => {
                let mut node = Node::new(action, ROLE_SYSTEM_RADIOBUTTON, label.as_str(), "선택", rect);
                node.state |= mark(*on);
                node
            }
            Control::Button { label, .. } => Node::new(action, ROLE_SYSTEM_PUSHBUTTON, label.as_str(), "누르기", rect),
            Control::Keys(keys) => Node::new(action, ROLE_SYSTEM_STATICTEXT, keys.as_str(), "", rect),
            Control::Progress(n) => {
                let value = n.map(|n| format!("{n}%"));
                Node { value, ..Node::new(action, ROLE_SYSTEM_PROGRESSBAR, "업데이트 진행률", "", rect) }
            }
        };
        if !d.enabled(i) {
            node.state |= STATE_SYSTEM_UNAVAILABLE.0;
        }
        Some(node)
    }

    fn node_of(&self, action: &Action, rect: Rect) -> Option<Node> {
        let button = |name: String| Node::new(action.clone(), ROLE_SYSTEM_PUSHBUTTON, name, "누르기", rect);
        Some(match action {
            Action::Control(i) => return self.control_node(*i, rect),
            Action::Task { id, part } => {
                let t = self.view.state.tasks.iter().find(|t| t.id == *id)?;
                if *part != Part::Check {
                    return Some(button(format!("할 일 삭제, {}", t.title)));
                }
                let due = if t.due_date.is_empty() { String::new() } else { format!(", 마감 {}", long_date(rules::date(&t.due_date))) };
                let name = format!("{}{due}, {}", t.title, if t.done { "완료됨" } else { "미완료" });
                let does = if t.done { "완료 취소" } else { "완료 표시" };
                let mut node = Node::new(action.clone(), ROLE_SYSTEM_CHECKBUTTON, name, does, rect);
                node.state |= if t.done { STATE_SYSTEM_CHECKED } else { 0 };
                node
            }
            Action::Event { id, start, part, place } => {
                let e = self.view.state.events.iter().find(|e| e.id == *id)?;
                let done = e.completed_dates.contains(start);
                match part {
                    Part::Check => {
                        let does = if done { "완료 취소" } else { "완료 표시" };
                        let mut node = Node::new(action.clone(), ROLE_SYSTEM_CHECKBUTTON, format!("{}, 완료", e.title), does, rect);
                        node.state |= if done { STATE_SYSTEM_CHECKED } else { 0 };
                        node
                    }
                    Part::Body => {
                        let mut name = e.title.clone();
                        if !e.start_time.is_empty() {
                            name = format!("{name}, {}", e.start_time);
                        }
                        if !matches!(place, Place::Cell(_)) {
                            name = format!("{name}, {}", long_date(rules::date(start)));
                        }
                        Node::new(action.clone(), ROLE_SYSTEM_LISTITEM, name, "열기", rect)
                    }
                    _ => button(format!("{}, {}", self.hint_for(action)?, e.title)),
                }
            }
            Action::Choose { id, start } => {
                let e = self.view.state.events.iter().find(|e| e.id == *id)?;
                let name = format!("{}, {}", e.title, long_date(rules::date(start)));
                Node::new(action.clone(), ROLE_SYSTEM_LISTITEM, name, "선택", rect)
            }
            Action::Filter(id) => {
                let settings = &self.view.state.settings;
                let name = if id == "all" { "전체" } else { petcalendar_core::calendar::category_name(settings, id) };
                let mut node = Node::new(action.clone(), ROLE_SYSTEM_RADIOBUTTON, format!("분류 {name}"), "선택", rect);
                node.state |= if self.view.filter.category == *id { STATE_SYSTEM_CHECKED } else { 0 };
                node
            }
            Action::Do(what) => {
                let d = self.dialogs.last()?;
                match d.group_label(*what) {
                    Some((label, open)) => {
                        let mut node = button(label.into());
                        node.state |= if open { STATE_SYSTEM_EXPANDED } else { STATE_SYSTEM_COLLAPSED };
                        node
                    }
                    None => return None,
                }
            }
            Action::HideCompleted => {
                let on = self.view.state.settings.hide_completed;
                let mut node = Node::new(action.clone(), ROLE_SYSTEM_CHECKBUTTON, "완료 숨기기", "선택", rect);
                node.state |= if on { STATE_SYSTEM_CHECKED } else { 0 };
                node
            }
            Action::Today => button("오늘".into()),
            Action::EmptyAdd => button("일정 추가하기".into()),
            Action::Reload => button("다시 시도".into()),
            Action::BannerClose => button("닫기".into()),
            Action::More(_) => button("더 보기".into()),
            Action::Open(screen) => {
                use crate::ui::Screen::*;
                button(match screen {
                    Notifications => "알림 설정".into(),
                    Upcoming => "다가오는 일정".into(),
                    Help => "사용법 · 단축키".into(),
                    Diary => "펫 일기".into(),
                    _ => self.hint_for(action)?,
                })
            }
            Action::Window(WindowButton::Close | WindowButton::Maximize | WindowButton::Minimize) => button(self.hint_for(action)?),
            _ => button(self.hint_for(action)?),
        })
    }

    fn client_rect(&self, hwnd: HWND) -> Rect {
        let r = crate::panel::window_rect(hwnd);
        let mut at = POINT::default();
        let _ = unsafe { ClientToScreen(self.hwnd, &mut at) };
        r.moved(-at.x, -at.y)
    }

    /// Tells about another page, date or place of the keyboard, once it is on screen.
    pub fn announce(&mut self) {
        let view = &self.view;
        let page = (view.week, if view.week { view.from } else { view.month }, self.dialogs.len());
        let now = Told { page: Some(page), selected: Some(view.selected), focus: self.pointer.focus.clone() };
        if now == self.told {
            return;
        }
        let before = std::mem::replace(&mut self.told, now);
        let now = &self.told;
        let is = |n: &Node, a: &Action| matches!(&n.kind, Kind::Use(b, _) if a == b);
        let mut events = Vec::new();
        if before.page != now.page {
            events.push((EVENT_OBJECT_REORDER, 0));
        } else if before.selected != now.selected {
            let selected = |n: &Node| n.role == ROLE_SYSTEM_CELL && n.state & STATE_SYSTEM_SELECTED != 0;
            events.extend(self.nodes().iter().position(selected).map(|i| (EVENT_OBJECT_SELECTION, i + 1)));
        }
        if before.focus != now.focus {
            if let Some(focus) = &now.focus {
                events.extend(self.nodes().iter().position(|n| is(n, focus)).map(|i| (EVENT_OBJECT_FOCUS, i + 1)));
            }
        }
        let hwnd = self.hwnd;
        for (event, child) in events {
            unsafe { NotifyWinEvent(event, hwnd, OBJID_CLIENT.0, child as i32) };
        }
    }
}

impl Node {
    fn new(action: Action, role: u32, name: impl Into<String>, does: &'static str, rect: Rect) -> Node {
        Node { kind: Kind::Use(action, does), role, name: name.into(), value: None, state: FOCUSABLE, rect }
    }
    fn edit(hwnd: HWND, name: &str, rect: Rect) -> Node {
        Node { kind: Kind::Edit(hwnd), role: ROLE_SYSTEM_TEXT, name: name.into(), value: None, state: FOCUSABLE, rect }
    }
}

/// Gives a text box a name of its own; Windows only knows its contents.
pub fn name_edit(hwnd: HWND, name: &str) {
    let name = crate::text::wide(name);
    unsafe {
        let service: Result<IAccPropServices> = CoCreateInstance(&CLSID_AccPropServices, None, CLSCTX_INPROC_SERVER);
        if let Ok(service) = service {
            let _ = service.SetHwndPropStr(hwnd, OBJID_CLIENT.0 as u32, 0, PROPID_ACC_NAME, PCWSTR(name.as_ptr()));
        }
    }
}

/// Answers WM_GETOBJECT of the main window.
pub fn object(hwnd: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if l.0 as i32 != OBJID_CLIENT.0 {
        return None;
    }
    let object: IAccessible = Window { hwnd }.into();
    Some(unsafe { LresultFromObject(&IAccessible::IID, w, &object) })
}

// Not agile: Windows would call it on other threads, where there is no app.
#[implement(IAccessible, IDispatch, Agile = false)]
struct Window {
    hwnd: HWND,
}

fn no<T>() -> Result<T> {
    Err(E_NOTIMPL.into())
}
fn nothing<T>() -> Result<T> {
    Err(S_FALSE.into())
}
/// Reads something of the window or, with a number from 1, of one of its parts.
fn read<T>(child: &VARIANT, own: impl FnOnce(&App) -> T, part: impl FnOnce(Node) -> T) -> Result<T> {
    let i = i32::try_from(child).map_err(|_| E_INVALIDARG)?;
    let found = with(|app| {
        if i == 0 {
            return Some(own(app));
        }
        let nodes = app.nodes();
        nodes.into_iter().nth(usize::try_from(i - 1).ok()?).map(part)
    });
    found.flatten().ok_or_else(|| E_INVALIDARG.into())
}
fn of_window(hwnd: HWND, object: OBJECT_IDENTIFIER) -> Result<IDispatch> {
    let mut found = std::ptr::null_mut();
    unsafe {
        AccessibleObjectFromWindow(hwnd, object.0 as u32, &IDispatch::IID, &mut found)?;
        Ok(IDispatch::from_raw(found))
    }
}

impl IDispatch_Impl for Window_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        no()
    }
    fn GetIDsOfNames(&self, _: *const GUID, _: *const PCWSTR, _: u32, _: u32, _: *mut i32) -> Result<()> {
        no()
    }
    fn Invoke(
        &self,
        _: i32,
        _: *const GUID,
        _: u32,
        _: DISPATCH_FLAGS,
        _: *const DISPPARAMS,
        _: *mut VARIANT,
        _: *mut EXCEPINFO,
        _: *mut u32,
    ) -> Result<()> {
        no()
    }
}

#[allow(non_snake_case)]
impl IAccessible_Impl for Window_Impl {
    fn accParent(&self) -> Result<IDispatch> {
        of_window(self.hwnd, OBJID_WINDOW)
    }
    fn accChildCount(&self) -> Result<i32> {
        Ok(with(|app| app.nodes().len()).unwrap_or(0) as i32)
    }
    fn get_accChild(&self, child: &VARIANT) -> Result<IDispatch> {
        // Only text boxes are objects of their own.
        match read(child, |_| None, |n| if let Kind::Edit(hwnd) = n.kind { Some(hwnd) } else { None })? {
            Some(hwnd) => of_window(hwnd, OBJID_CLIENT),
            None => nothing(),
        }
    }
    fn get_accName(&self, child: &VARIANT) -> Result<BSTR> {
        let own = |app: &App| app.dialogs.last().map_or("펫 캘린더".to_owned(), |d| d.heading.clone());
        read(child, own, |n| n.name).map(BSTR::from)
    }
    fn get_accValue(&self, child: &VARIANT) -> Result<BSTR> {
        match read(child, |_| None, |n| n.value)? {
            Some(value) => Ok(value.into()),
            None => nothing(),
        }
    }
    fn get_accDescription(&self, _: &VARIANT) -> Result<BSTR> {
        nothing()
    }
    fn get_accRole(&self, child: &VARIANT) -> Result<VARIANT> {
        let own = |app: &App| if app.dialogs.is_empty() { ROLE_SYSTEM_CLIENT } else { ROLE_SYSTEM_DIALOG };
        read(child, own, |n| n.role).map(|role| (role as i32).into())
    }
    fn get_accState(&self, child: &VARIANT) -> Result<VARIANT> {
        read(child, |_| FOCUSABLE, |n| n.state).map(|state| (state as i32).into())
    }
    fn get_accHelp(&self, _: &VARIANT) -> Result<BSTR> {
        nothing()
    }
    fn get_accHelpTopic(&self, _: *mut BSTR, _: &VARIANT) -> Result<i32> {
        no()
    }
    fn get_accKeyboardShortcut(&self, _: &VARIANT) -> Result<BSTR> {
        nothing()
    }
    fn accFocus(&self) -> Result<VARIANT> {
        let edit = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() };
        if edit == self.hwnd {
            let at = with(|app| app.nodes().iter().position(|n| n.state & STATE_SYSTEM_FOCUSED != 0));
            return Ok((at.flatten().map_or(0, |i| i as i32 + 1)).into());
        }
        if !edit.is_invalid() && unsafe { IsChild(self.hwnd, edit) }.as_bool() {
            return of_window(edit, OBJID_CLIENT).map(VARIANT::from);
        }
        Ok(VARIANT::default())
    }
    fn accSelection(&self) -> Result<VARIANT> {
        let at = with(|app| app.nodes().iter().position(|n| n.state & STATE_SYSTEM_SELECTED != 0));
        Ok(at.flatten().map_or_else(VARIANT::default, |i| (i as i32 + 1).into()))
    }
    fn get_accDefaultAction(&self, child: &VARIANT) -> Result<BSTR> {
        match read(child, |_| "", |n| if let Kind::Use(_, does) = n.kind { does } else { "" })? {
            "" => nothing(),
            does => Ok(does.into()),
        }
    }
    fn accSelect(&self, flags: i32, child: &VARIANT) -> Result<()> {
        if flags & (SELFLAG_TAKEFOCUS | SELFLAG_TAKESELECTION) as i32 == 0 {
            return Err(E_INVALIDARG.into());
        }
        let kind = read(child, |_| None, |n| Some(n.kind))?;
        match kind {
            Some(Kind::Use(action, _)) => host::send(move |app| app.focus_part(action)),
            Some(Kind::Edit(hwnd)) => {
                let _ = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(hwnd)) };
            }
            None => {}
        }
        Ok(())
    }
    fn accLocation(&self, x: *mut i32, y: *mut i32, w: *mut i32, h: *mut i32, child: &VARIANT) -> Result<()> {
        let own = |app: &App| {
            let (w, h) = app.canvas.size();
            Rect::new(0, 0, w, h)
        };
        let r = read(child, own, |n| n.rect)?;
        let mut at = POINT { x: r.x, y: r.y };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut at);
            for (to, value) in [(x, at.x), (y, at.y), (w, r.w), (h, r.h)] {
                if to.is_null() {
                    return Err(E_POINTER.into());
                }
                *to = value;
            }
        }
        Ok(())
    }
    fn accNavigate(&self, direction: i32, from: &VARIANT) -> Result<VARIANT> {
        let (i, count) = (i32::try_from(from).map_err(|_| E_INVALIDARG)?, self.accChildCount()?);
        let to = match direction as u32 {
            NAVDIR_NEXT if i > 0 => i + 1,
            NAVDIR_PREVIOUS if i > 0 => i - 1,
            NAVDIR_FIRSTCHILD if i == 0 => 1,
            NAVDIR_LASTCHILD if i == 0 => count,
            _ => 0,
        };
        if (1..=count).contains(&to) {
            Ok(to.into())
        } else {
            nothing()
        }
    }
    fn accHitTest(&self, x: i32, y: i32) -> Result<VARIANT> {
        let mut at = POINT { x, y };
        let _ = unsafe { ScreenToClient(self.hwnd, &mut at) };
        let found = with(|app| {
            let (w, h) = app.canvas.size();
            if !Rect::new(0, 0, w, h).has(at.x, at.y) {
                return None;
            }
            // What is smallest there: a schedule is inside a date.
            let nodes = app.nodes();
            let there = nodes.iter().enumerate().filter(|(_, n)| n.rect.has(at.x, at.y) && n.role != ROLE_SYSTEM_STATICTEXT);
            Some(there.min_by_key(|(_, n)| i64::from(n.rect.w) * i64::from(n.rect.h)).map_or(0, |(i, _)| i as i32 + 1))
        });
        found.flatten().map_or_else(nothing, |i| Ok(i.into()))
    }
    fn accDoDefaultAction(&self, child: &VARIANT) -> Result<()> {
        match read(child, |_| None, |n| Some(n.kind))? {
            // It may ask something, so the screen reader does not wait for it.
            Some(Kind::Use(action, does)) if !does.is_empty() => {
                host::send(move |app| app.use_part(action));
                Ok(())
            }
            _ => no(),
        }
    }
    fn put_accName(&self, _: &VARIANT, _: &BSTR) -> Result<()> {
        no()
    }
    fn put_accValue(&self, _: &VARIANT, _: &BSTR) -> Result<()> {
        no()
    }
}
