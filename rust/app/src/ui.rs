//! What painting needs besides the canvas: the pointer's targets, hover and focus, and the places
//! of the native text boxes.
use crate::canvas::{Area, Canvas, Color, Rect};
use crate::edit::Edit;
use crate::text::Font;
use crate::theme::focus_ring;
use petcalendar_core::calendar;
use petcalendar_core::date::Day;
use petcalendar_core::model::Settings;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowButton {
    Close,
    Maximize,
    Minimize,
}

/// Where a schedule is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Cell(Day),
    Panel,
    Search,
    /// A list in a dialog.
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Body,
    Check,
    Flag,
    Trash,
    /// Moves a missed schedule to today.
    Today,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Search,
    Day,
    Tasks,
}

/// Windows and dialogs the calendar opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Settings,
    Notifications,
    Tour,
    Pets,
    Focus,
    Notes,
    Overdue,
    Upcoming,
    Diary,
    Help,
    Day(Day),
}

/// What the buttons of the dialogs do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// Opens or closes a group of the settings; the number is its block.
    Group(usize),
    AddHere,
    MoveAll,
    DoneAll,
    MoreDday,
    ClearDday,
    OpenDday,
    TourEnd,
    TourBack,
    TourNext,
    TourPet,
    CheckUpdates,
    AddPet,
    SaveSpeech,
    PreviewSpeech,
    OpenDiary,
    SaveTitle,
    ResetHotkey,
    SaveHotkey,
    ToggleWidget,
    TogglePopups,
    TestAlarm,
    ExportBackup,
    ImportBackup,
    ImportIcs,
    ExportIcs,
    BackupFolder,
    BackupNow,
    Profile,
}

/// Something that can be pointed at, focused or clicked. Equal actions are the same target.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Window(WindowButton),
    Open(Screen),
    /// Week view on or off.
    Week(bool),
    WeekHead(Day),
    /// The all-day part of a day in the week view.
    WeekStrip(Day),
    WeekSlot(Day),
    Reload,
    BannerClose,
    AddEvent,
    DayAdd,
    EmptyAdd,
    Page(i32),
    Today,
    Filter(String),
    SearchBox,
    Cell(Day),
    CellTop(Day),
    CellAdd(Day),
    CellHoliday(Day),
    CellMore(Day),
    Event {
        place: Place,
        id: String,
        start: String,
        part: Part,
    },
    Task {
        id: String,
        part: Part,
    },
    TaskBox,
    TaskAdd,
    TaskDue,
    TaskDueIcon,
    HideCompleted,
    More(List),
    /// A control of the open dialog, and the picker button inside it.
    Control(usize),
    ControlIcon(usize),
    Do(Do),
    /// Picks a schedule as the D-day.
    Choose {
        id: String,
        start: String,
    },
    /// A part of one of the smaller windows, by name or place in its list.
    Item(&'static str),
    Row(usize),
    RowCheck(usize),
    ToastAction(u64),
    ToastClose(u64),
    ToastBody(u64),
}

impl Action {
    /// The date whose cell lights up while this is pointed at.
    pub fn cell(&self) -> Option<Day> {
        match self {
            Action::Cell(d) | Action::CellTop(d) | Action::CellAdd(d) | Action::CellHoliday(d) | Action::CellMore(d) => Some(*d),
            _ => None,
        }
    }
    /// The date something dropped here goes to.
    pub fn day(&self) -> Option<Day> {
        match self {
            Action::WeekHead(d) | Action::WeekStrip(d) | Action::WeekSlot(d) => Some(*d),
            Action::Event { place: Place::Cell(d), .. } => Some(*d),
            _ => self.cell(),
        }
    }
    /// Reached with Tab. Parts of a date cell are reached through the cell.
    pub fn focusable(&self) -> bool {
        !matches!(
            self,
            Action::CellTop(_)
                | Action::CellAdd(_)
                | Action::CellHoliday(_)
                | Action::WeekStrip(_)
                | Action::WeekSlot(_)
                | Action::SearchBox
                | Action::TaskBox
                | Action::TaskDueIcon
                | Action::ControlIcon(_)
                | Action::ToastAction(_)
                | Action::ToastClose(_)
                | Action::ToastBody(_)
                | Action::Task { part: Part::Body, .. }
        )
    }
}

pub struct Hit {
    pub action: Action,
    pub rect: Rect,
    /// What changes on screen when the pointer enters or leaves.
    pub repaint: Rect,
}

pub struct Placement {
    pub edit: Rc<Edit>,
    pub rect: Rect,
    pub clip: Rect,
    pub font: Font,
}

/// What the pointer and keyboard are on.
#[derive(Default, Clone)]
pub struct Pointer {
    pub hover: Option<Action>,
    pub press: Option<Action>,
    pub focus: Option<Action>,
    /// Focus is outlined only while the keyboard is in use.
    pub cues: bool,
}

pub struct Painter<'a> {
    pub g: &'a Canvas,
    pub s: f32,
    settings: &'a Settings,
    pub pointer: Pointer,
    pub hits: Vec<Hit>,
    pub edits: Vec<Placement>,
    /// Surfaces above the text boxes, which must not show through them.
    pub covers: Vec<Rect>,
    /// False for layers under a dialog: their text boxes are drawn instead of shown.
    pub live: bool,
    clip: Rect,
    shift: i32,
    stack: Vec<(Rect, i32)>,
}

impl<'a> Painter<'a> {
    pub fn new(g: &'a Canvas, s: f32, settings: &'a Settings, pointer: Pointer) -> Painter<'a> {
        let (w, h) = g.size();
        Painter {
            g,
            s,
            settings,
            pointer,
            hits: Vec::new(),
            edits: Vec::new(),
            covers: Vec::new(),
            live: true,
            clip: Rect::new(0, 0, w, h),
            shift: 0,
            stack: Vec::new(),
        }
    }
    pub fn push(&mut self, area: Rect, dy: i32) {
        self.stack.push((self.clip, self.shift));
        self.clip = area.moved(0, self.shift).cut(self.clip);
        self.shift += dy;
        self.g.push(area, dy);
    }
    pub fn pop(&mut self) {
        (self.clip, self.shift) = self.stack.pop().expect("push before pop");
        self.g.pop();
    }
    /// Targets are collected on every paint, whatever part of the window is being redrawn.
    pub fn hit(&mut self, action: Action, r: Rect) {
        self.hit_in(action, r, r);
    }
    pub fn hit_in(&mut self, action: Action, r: Rect, repaint: Rect) {
        let rect = r.moved(0, self.shift).cut(self.clip);
        if !rect.empty() {
            self.hits.push(Hit { action, rect, repaint: repaint.moved(0, self.shift) });
        }
    }
    pub fn hover(&self, action: &Action) -> bool {
        self.pointer.hover.as_ref() == Some(action)
    }
    pub fn pressed(&self, action: &Action) -> bool {
        self.hover(action) && self.pointer.press.as_ref() == Some(action)
    }
    pub fn focused(&self, action: &Action) -> bool {
        self.pointer.focus.as_ref() == Some(action)
    }
    pub fn ring(&self, action: &Action, a: Area, radius: f32) {
        if self.pointer.cues && self.focused(action) {
            focus_ring(self.g, a, radius, self.s);
        }
    }
    pub fn category(&self, id: &str) -> Color {
        Color::parse(calendar::category_color(self.settings, id))
    }
    /// A native text box. Its text is also drawn, for when the box itself is out of sight.
    pub fn edit(&mut self, edit: &Rc<Edit>, r: Rect, font: Font) {
        edit.paint(self.g, r, font);
        if self.live {
            self.edits.push(Placement { edit: edit.clone(), rect: r.moved(0, self.shift), clip: self.clip, font });
        }
    }
    pub fn fill(&self, r: Rect, radius: f32, color: Color) {
        self.g.fill(r.f(), radius * self.s, color);
    }
    pub fn boxed(&self, r: Rect, radius: f32, fill: Color, border: Color) {
        self.g.boxed(r.f(), radius * self.s, fill, border, self.s);
    }
}
