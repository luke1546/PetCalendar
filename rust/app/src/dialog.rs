//! Dialogs drawn inside the calendar window: a fixed header and footer with a scrolling body of
//! controls between them.
use crate::app::App;
use crate::canvas::{Align, Area, Color, Rect};
use crate::edit::Edit;
use crate::fields::{field_box, select_box, select_height, FieldLook, Parts};
use crate::pages::Page;
use crate::text::{self, css, Font};
use crate::theme::*;
use crate::ui::{Action, Do, Painter};
use petcalendar_core::calendar;
use petcalendar_core::model::{Event, State};
use petcalendar_core::rules;
use serde_json::{json, Value};
use std::rc::Rc;
use std::sync::Arc;
use windows::Win32::Foundation::HWND;

/// The round close button, which every dialog with a close button has besides its own controls.
pub const CLOSE: usize = usize::MAX;

pub struct EditBox {
    pub edit: Rc<Edit>,
    css: f32,
    pad: (f32, f32),
}

pub enum Control {
    Edit(EditBox),
    Parts(Parts),
    /// Keys with their labels, and the chosen one.
    Select(Vec<(String, String)>, usize),
    Check {
        label: &'static str,
        on: bool,
        css: f32,
    },
    Chip {
        key: String,
        label: String,
        on: bool,
    },
    Button {
        kind: ButtonKind,
        label: String,
        enabled: bool,
        icon: &'static str,
        act: Option<Do>,
    },
    /// Shows a key combination.
    Keys(String),
    /// How far something is, in percent; none while that is not known.
    Progress(Option<u32>),
}

/// A part of a dialog that draws itself.
pub trait Content {
    /// Its height, and what can be clicked in it.
    fn measure(&self, w: i32, s: f32, spots: &mut Vec<(Action, Rect)>) -> i32;
    fn paint(&self, p: &mut Painter, at: Rect);
}

pub struct Words {
    text: String,
    css: f32,
    weight: i32,
    color: Color,
    /// Line height as a multiple of the text size; 0 for the font's own.
    line: f32,
}

/// Where a control stands on a picture.
#[derive(Clone, Copy)]
pub enum Spot {
    Left,
    Right,
    /// In the middle together with something this wide before it.
    After(f32),
}

#[derive(Clone, Copy)]
pub enum Column {
    Share,
    Fixed(f32),
    Auto,
}

pub enum Item {
    Text(Words),
    Custom(Rc<dyn Content>),
    /// A picture with controls standing on it.
    Stage {
        under: Rc<dyn Content>,
        controls: Vec<(usize, Spot)>,
    },
    Rule,
    /// The head of a group that can be closed. The blocks after it that name it are its contents.
    Group {
        label: &'static str,
        open: bool,
    },
    Notice(Words),
    Control(usize),
    Field {
        label: &'static str,
        small: &'static str,
        control: usize,
    },
    /// Side by side; `bottom` lines up the lower edges.
    Row {
        cells: Vec<(Item, Column)>,
        gap: f32,
        bottom: bool,
    },
    /// Controls after each other, wrapping like text.
    /// `split` puts the first one at the left whatever the others do.
    Inline {
        controls: Vec<usize>,
        gap: f32,
        right: bool,
        split: bool,
    },
}

struct Block {
    item: Item,
    top: f32,
    bottom: f32,
    visible: bool,
    group: Option<usize>,
}

struct PlacedText {
    text: String,
    font: Font,
    color: Color,
    line: f32,
    rect: Rect,
}

#[derive(Default)]
struct Layout {
    rect: Rect,
    header: i32,
    footer: i32,
    body: Rect,
    /// Body controls in body coordinates, footer controls in window coordinates.
    controls: Vec<Rect>,
    texts: Vec<PlacedText>,
    notices: Vec<Rect>,
    rules: Vec<Rect>,
    customs: Vec<(Rc<dyn Content>, Rect)>,
    /// The group's block, its box and the height of its head.
    groups: Vec<(usize, Rect, i32)>,
    /// What can be clicked besides the controls.
    spots: Vec<(Action, Rect)>,
}

pub type Answer = Box<dyn FnOnce(&mut App, Option<&'static str>)>;

pub enum Kind {
    Event(Box<EventForm>),
    /// A question; each button gives an answer, closing gives none.
    Ask {
        answers: Vec<(usize, Option<&'static str>)>,
        done: Option<Answer>,
    },
    Page(Page),
}

pub struct Dialog {
    pub kind: Kind,
    pub heading: String,
    eyebrow: &'static str,
    width: f32,
    /// A height it keeps whatever it shows.
    pub fixed_height: Option<f32>,
    header_gap: f32,
    /// Has the round close button.
    pub closable: bool,
    /// A button in its place.
    pub header: Option<usize>,
    pub controls: Vec<Control>,
    blocks: Vec<Block>,
    /// The group that new blocks go into.
    pub into: Option<usize>,
    /// The block with the list, or another one that changes often.
    pub main: usize,
    pub left: Vec<usize>,
    pub right: Vec<usize>,
    hidden: Vec<usize>,
    /// Controls that cannot be used now.
    off: Vec<usize>,
    /// What Enter does in a text box.
    pub enter: Vec<(usize, Do)>,
    pub scroll: Scroll,
    /// The control that gets the keyboard first.
    pub first: usize,
    /// What had the keyboard when another dialog opened above this one.
    pub back: Option<Action>,
    l: Layout,
    s: f32,
}

pub fn auto(control: usize) -> (Item, Column) {
    (Item::Control(control), Column::Auto)
}
fn words(text: impl Into<String>, css: f32, weight: i32, color: Color, line: f32) -> Words {
    Words { text: text.into(), css, weight, color, line }
}

impl Dialog {
    pub fn new(kind: Kind, heading: &str, eyebrow: &'static str, width: f32) -> Dialog {
        Dialog {
            kind,
            heading: heading.into(),
            eyebrow,
            width,
            fixed_height: None,
            header_gap: if eyebrow.is_empty() { 0.0 } else { 20.0 },
            closable: !eyebrow.is_empty(),
            header: None,
            controls: Vec::new(),
            blocks: Vec::new(),
            into: None,
            main: 0,
            off: Vec::new(),
            enter: Vec::new(),
            left: Vec::new(),
            right: Vec::new(),
            hidden: Vec::new(),
            scroll: Scroll::default(),
            first: 0,
            back: None,
            l: Layout::default(),
            s: 1.0,
        }
    }

    pub fn control(&mut self, control: Control) -> usize {
        self.controls.push(control);
        self.controls.len() - 1
    }
    fn button(&mut self, kind: ButtonKind, label: &str) -> usize {
        self.control(Control::Button { kind, label: label.into(), enabled: true, icon: "", act: None })
    }
    /// A button that does the same whichever dialog it is in.
    pub fn link_button(&mut self, kind: ButtonKind, label: &str, icon: &'static str, act: Do) -> usize {
        self.control(Control::Button { kind, label: label.into(), enabled: true, icon, act: Some(act) })
    }
    pub fn edit_box(&mut self, parent: HWND, limit: usize, css: f32, hint: &'static str) -> usize {
        let edit = Rc::new(Edit::new(parent, false, limit, FIELD, hint));
        self.control(Control::Edit(EditBox { edit, css, pad: (11.0, 10.0) }))
    }
    pub fn check_box(&mut self, label: &'static str, css: f32) -> usize {
        self.control(Control::Check { label, on: false, css })
    }

    // ---- Text and changes to blocks ----
    #[allow(clippy::too_many_arguments)]
    pub fn words(&mut self, text: &str, css: f32, weight: i32, color: Color, line: f32, top: f32, bottom: f32) -> usize {
        self.block(Item::Text(words(text, css, weight, color, line)), top, bottom)
    }
    pub fn heading(&mut self, text: &str, top: f32, bottom: f32) -> usize {
        self.words(text, 14.0, 700, INK, 0.0, top, bottom)
    }
    pub fn hint(&mut self, text: &str) -> usize {
        self.words(text, 11.0, 400, HINT, 1.7, css(11.0), css(11.0))
    }
    pub fn set_item(&mut self, block: usize, item: Item) {
        self.blocks[block].item = item;
    }
    pub fn set_words(&mut self, block: usize, text: &str) {
        let item = match &mut self.blocks[block].item {
            Item::Row { cells, .. } => &mut cells[0].0,
            item => item,
        };
        if let Item::Text(words) = item {
            words.text = text.into();
        }
    }
    /// Words that fill the room left of a button.
    pub fn words_beside(&mut self, control: usize, css: f32, color: Color, bottom: f32) -> usize {
        let cells = vec![(Item::Text(words("", css, 400, color, 0.0)), Column::Share), auto(control)];
        self.block(Item::Row { cells, gap: 12.0, bottom: true }, 0.0, bottom)
    }
    pub fn color_words(&mut self, block: usize, color: Color) {
        if let Item::Text(words) = &mut self.blocks[block].item {
            words.color = color;
        }
    }
    pub fn set_label(&mut self, i: usize, text: &str) {
        match &mut self.controls[i] {
            Control::Button { label, .. } | Control::Keys(label) => *label = text.into(),
            _ => {}
        }
    }
    /// Opens or closes a group; None turns it.
    pub fn open_group(&mut self, block: usize, on: Option<bool>) {
        if let Item::Group { open, .. } = &mut self.blocks[block].item {
            *open = on.unwrap_or(!*open);
        }
    }
    /// Scrolls so that a group is at the top.
    pub fn reveal_group(&mut self, block: usize) {
        if let Some((_, r, _)) = self.l.groups.iter().find(|g| g.0 == block) {
            self.scroll.jump(r.y);
        }
    }

    pub fn select(&mut self, options: &[(&str, &str)]) -> usize {
        self.control(Control::Select(options.iter().map(|(k, l)| (k.to_string(), l.to_string())).collect(), 0))
    }
    pub fn block(&mut self, item: Item, top: f32, bottom: f32) -> usize {
        self.name_edits(&item);
        self.blocks.push(Block { item, top, bottom, visible: true, group: self.into });
        self.blocks.len() - 1
    }

    fn name_edits(&self, item: &Item) {
        match item {
            Item::Field { label, control, .. } => {
                if let Some(edit) = self.edit(*control) {
                    edit.name(label);
                }
            }
            Item::Row { cells, .. } => cells.iter().for_each(|c| self.name_edits(&c.0)),
            _ => {}
        }
    }
    /// The words above a control.
    pub fn label_of(&self, i: usize) -> &str {
        fn find(item: &Item, i: usize) -> Option<&'static str> {
            match item {
                Item::Field { label, control, .. } if *control == i => Some(label),
                Item::Row { cells, .. } => cells.iter().find_map(|c| find(&c.0, i)),
                _ => None,
            }
        }
        self.blocks.iter().find_map(|b| find(&b.item, i)).unwrap_or("")
    }
    /// The head of a group, and whether it is open.
    pub fn group_label(&self, act: Do) -> Option<(&str, bool)> {
        match act {
            Do::Group(i) => match self.blocks.get(i)?.item {
                Item::Group { label, open } => Some((label, open)),
                _ => None,
            },
            _ => None,
        }
    }

    /// A question with buttons, the last of which is the suggested one.
    pub fn ask(heading: &str, text: &str, buttons: &[(&str, Option<&'static str>)], done: Answer) -> Dialog {
        let mut d = Dialog::new(Kind::Ask { answers: Vec::new(), done: Some(done) }, heading, "", 420.0);
        let edge = css(13.0);
        d.block(Item::Text(words(text, 13.0, 400, Color(0x867354), 1.9)), edge.max(14.0), edge);
        let mut answers = Vec::new();
        for (i, (label, answer)) in buttons.iter().enumerate() {
            let kind = if i + 1 == buttons.len() { ButtonKind::Primary } else { ButtonKind::Normal };
            answers.push((d.button(kind, label), *answer));
        }
        d.first = answers.last().map_or(0, |a| a.0);
        let controls = answers.iter().map(|a| a.0).collect();
        d.block(Item::Inline { controls, gap: 8.0, right: true, split: false }, 22.0, 0.0);
        d.kind = match d.kind {
            Kind::Ask { done, .. } => Kind::Ask { answers, done },
            kind => kind,
        };
        d
    }

    // ---- Values ----
    pub fn edit(&self, i: usize) -> Option<&Rc<Edit>> {
        match self.controls.get(i) {
            Some(Control::Edit(e)) => Some(&e.edit),
            _ => None,
        }
    }
    pub fn edits(&self) -> impl Iterator<Item = &Rc<Edit>> {
        self.controls.iter().filter_map(|c| if let Control::Edit(e) = c { Some(&e.edit) } else { None })
    }
    /// The control's value as it is saved: text, date, time or option key.
    pub fn value(&self, i: usize) -> String {
        match &self.controls[i] {
            Control::Edit(e) => e.edit.text(),
            Control::Parts(p) => p.value(),
            Control::Select(options, at) => options[*at].0.clone(),
            _ => String::new(),
        }
    }
    pub fn set(&mut self, i: usize, value: &str) {
        match &mut self.controls[i] {
            Control::Edit(e) => e.edit.set_text(value),
            Control::Parts(p) => p.set(value),
            Control::Select(options, at) => *at = options.iter().position(|o| o.0 == value).unwrap_or(*at),
            _ => {}
        }
    }
    pub fn checked(&self, i: usize) -> bool {
        matches!(self.controls[i], Control::Check { on: true, .. } | Control::Chip { on: true, .. })
    }
    pub fn check(&mut self, i: usize, value: bool) {
        if let Control::Check { on, .. } | Control::Chip { on, .. } = &mut self.controls[i] {
            *on = value;
        }
    }
    pub fn enable(&mut self, i: usize, value: bool) {
        if let Control::Button { enabled, .. } = &mut self.controls[i] {
            *enabled = value;
        }
        self.off.retain(|o| *o != i);
        if !value {
            self.off.push(i);
        }
    }
    pub fn enabled(&self, i: usize) -> bool {
        !self.off.contains(&i)
    }
    pub fn show(&mut self, block: usize, visible: bool) {
        self.blocks[block].visible = visible;
    }

    // ---- Layout ----
    fn control_size(&self, i: usize, w: i32) -> (i32, i32) {
        let s = self.s;
        match &self.controls[i] {
            Control::Edit(e) => {
                let f = font(s, e.css, 700, "");
                let mut h = (f.line.ceil() + 2.0 * e.pad.1 * s + 2.0 * s).round() as i32;
                if e.edit.multiline {
                    // Grows with its text, with one line to spare, up to a limit.
                    let lines = text::wrap(&e.edit.text(), f, w - px(2.0 * e.pad.0 + 4.0, s)).len() as i32;
                    let content = (lines + 1) * f.height + px(2.0 * e.pad.1 + 2.0, s);
                    h = content.max(h + f.line.ceil() as i32).max(px(65.0, s)).min(px(200.0, s));
                }
                (w, h)
            }
            Control::Parts(_) => (w, Parts::height(s, false)),
            Control::Select(..) => (w, select_height(s)),
            Control::Check { label, css, .. } => {
                let f = font(s, *css, 400, label);
                (px(30.0, s) + text::width(label, f), px(16.0, s).max(f.line.round() as i32))
            }
            Control::Chip { label, .. } => {
                let f = font(s, 11.0, 700, label);
                (text::width(label, f) + px(40.0, s), (f.line + 18.0 * s).round() as i32)
            }
            Control::Button { kind, label, icon, .. } => icon_button_size(*kind, label, icon, s),
            Control::Keys(label) => {
                let f = text::font(s, 13.0, 700, text::Face::Consolas, false, label);
                (text::width(label, f) + px(28.0, s), px(36.0, s).max((f.line + 18.0 * s) as i32))
            }
            Control::Progress(_) => (w, px(8.0, s)),
        }
    }

    fn place_words(&self, w: &Words, x: i32, y: i32, width: i32, out: &mut Layout) -> i32 {
        if w.text.is_empty() {
            return 0;
        }
        let f = font(self.s, w.css, w.weight, &w.text);
        let line = if w.line > 0.0 { css(w.css) * w.line * self.s } else { f.line };
        let h = (text::wrap(&w.text, f, width).len() as f32 * line).round() as i32;
        out.texts.push(PlacedText { text: w.text.clone(), font: f, color: w.color, line, rect: Rect::new(x, y, width, h) });
        h
    }

    /// Places an item with its top left at `x`, `y`; returns its height.
    fn place(&self, item: &Item, x: i32, y: i32, w: i32, out: &mut Layout) -> i32 {
        let s = self.s;
        match item {
            Item::Text(t) => self.place_words(t, x, y, w, out),
            Item::Custom(content) => {
                let mut spots = Vec::new();
                let h = content.measure(w, s, &mut spots);
                out.spots.extend(spots.into_iter().map(|(a, r)| (a, r.moved(x, y))));
                out.customs.push((content.clone(), Rect::new(x, y, w, h)));
                h
            }
            Item::Stage { under, controls } => {
                let picture = under.measure(w, s, &mut Vec::new());
                let sizes: Vec<(i32, i32)> = controls.iter().map(|c| self.control_size(c.0, w)).collect();
                let h = sizes.iter().map(|z| z.1).max().unwrap_or(0).max(picture);
                out.customs.push((under.clone(), Rect::new(x, y + (h - picture) / 2, w, picture)));
                for ((i, spot), (cw, ch)) in controls.iter().zip(sizes) {
                    let wide = cw.max(px(78.0, s));
                    let (left, cw) = match spot {
                        Spot::Left => (0, wide),
                        Spot::Right => (w - wide, wide),
                        Spot::After(before) => ((w - px(*before, s) - cw) / 2 + px(*before, s), cw),
                    };
                    out.controls[*i] = Rect::new(x + left, y + (h - ch) / 2, cw, ch);
                }
                h
            }
            Item::Rule => {
                let h = px(1.0, s).max(1);
                out.rules.push(Rect::new(x, y, w, h));
                h
            }
            // Placed with its contents by `flow`.
            Item::Group { .. } => 0,
            Item::Notice(t) => {
                let (dx, dy) = (px(12.0, s), px(10.0, s));
                let h = self.place_words(t, x + dx, y + dy, w - 2 * dx, out) + 2 * dy;
                out.notices.push(Rect::new(x, y, w, h));
                h
            }
            Item::Control(i) => {
                let (cw, h) = self.control_size(*i, w);
                out.controls[*i] = Rect::new(x, y, cw.min(w), h);
                h
            }
            Item::Field { label, small, control } => {
                let gap = px(7.0, s);
                let mut h = self.place_words(&words(*label, 11.0, 700, INK, 0.0), x, y, w, out) + gap;
                if !small.is_empty() {
                    h += self.place_words(&words(*small, 11.0, 400, HINT, 1.7), x, y + h, w, out) + gap;
                }
                h + self.place(&Item::Control(*control), x, y + h, w, out)
            }
            Item::Row { cells, gap, bottom } => {
                let gap = px(*gap, s);
                let own = |(item, column): &(Item, Column)| match (column, item) {
                    (Column::Fixed(w), _) => px(*w, s),
                    (Column::Auto, Item::Control(i)) => self.control_size(*i, w).0,
                    _ => 0,
                };
                let shares = cells.iter().filter(|c| matches!(c.1, Column::Share)).count().max(1) as i32;
                let free = w - gap * (cells.len() as i32 - 1) - cells.iter().map(own).sum::<i32>();
                let widths: Vec<i32> = cells.iter().map(|c| if matches!(c.1, Column::Share) { free / shares } else { own(c) }).collect();
                let mut scratch = Layout { controls: vec![Rect::default(); self.controls.len()], ..Layout::default() };
                let heights: Vec<i32> = cells.iter().zip(&widths).map(|(c, w)| self.place(&c.0, 0, 0, *w, &mut scratch)).collect();
                let tallest = heights.iter().copied().max().unwrap_or(0);
                let mut x = x;
                for ((cell, w), h) in cells.iter().zip(&widths).zip(&heights) {
                    self.place(&cell.0, x, if *bottom { y + tallest - h } else { y }, *w, out);
                    x += w + gap;
                }
                tallest
            }
            Item::Inline { controls, gap, right, split } => {
                let gap = px(*gap, s);
                let sizes: Vec<(i32, i32)> = controls.iter().map(|i| self.control_size(*i, w)).collect();
                let (mut from, mut top) = (0, 0);
                while from < controls.len() {
                    let (mut to, mut used) = (from + 1, sizes[from].0);
                    while to < controls.len() && used + gap + sizes[to].0 <= w {
                        used += gap + sizes[to].0;
                        to += 1;
                    }
                    let h = sizes[from..to].iter().map(|z| z.1).max().unwrap_or(0);
                    let mut left = if *right { x + w - used } else { x };
                    top += if from > 0 { gap } else { 0 };
                    for i in from..to {
                        let (cw, ch) = sizes[i];
                        let at = if *split && i == 0 { x } else { left };
                        out.controls[controls[i]] = Rect::new(at, y + top + (h - ch) / 2, cw, ch);
                        left += cw + gap;
                    }
                    top += h;
                    from = to;
                }
                top
            }
        }
    }

    /// Stacks the body; margins between blocks overlap instead of adding up.
    fn stack(&self, width: i32, out: &mut Layout) -> i32 {
        let s = self.s;
        *out = Layout { header: out.header, footer: out.footer, controls: vec![Rect::default(); self.controls.len()], ..Layout::default() };
        let x = px(24.0, s);
        let h = self.flow(None, x, px(self.header_gap, s), width - 2 * x, out);
        px(self.header_gap, s) + h + px(if self.has_footer() { 20.0 } else { 25.0 }, s)
    }

    /// Stacks the blocks of a group, or those outside all groups; returns the height with margins.
    fn flow(&self, group: Option<usize>, x: i32, from: i32, w: i32, out: &mut Layout) -> i32 {
        let s = self.s;
        let (mut y, mut before): (i32, Option<f32>) = (from, None);
        for (i, b) in self.blocks.iter().enumerate().filter(|(_, b)| b.visible && b.group == group) {
            let gap = match before {
                None => b.top,
                Some(p) => p.max(b.top).max(0.0) + p.min(b.top).min(0.0),
            };
            let top = y + px(gap, s);
            let h = if let Item::Group { open, .. } = b.item {
                let (head, pad) = ((font(s, 13.0, 700, "").line + 28.0 * s).round() as i32, px(14.0, s));
                let at = out.groups.len();
                out.groups.push((i, Rect::default(), head));
                out.spots.push((Action::Do(Do::Group(i)), Rect::new(x, top, w, head)));
                let inside = if open { px(22.0, s) + self.flow(Some(i), x + pad, top + head + px(6.0, s), w - 2 * pad, out) } else { 0 };
                out.groups[at].1 = Rect::new(x, top, w, head + inside);
                head + inside
            } else {
                self.place(&b.item, x, top, w, out)
            };
            if h > 0 {
                y = top + h;
                before = Some(b.bottom);
            }
        }
        y - from + px(before.unwrap_or(0.0), s)
    }

    fn has_footer(&self) -> bool {
        !self.right.is_empty()
    }

    fn header_height(&self) -> i32 {
        let s = self.s;
        let mut h = font(s, 23.0, 700, "").line.round();
        if !self.eyebrow.is_empty() {
            h += (font(s, 8.0, 700, "").line + 5.0 * s).round();
        }
        px(74.0, s).max((h + 33.0 * s) as i32)
    }

    pub fn layout(&mut self, area: Rect, s: f32) {
        self.s = s;
        let mut l = Layout::default();
        let width = px(self.width, s).min(area.w - px(32.0, s));
        l.header = self.header_height();
        let shown = |list: &[usize]| list.iter().copied().filter(|i| !self.hidden.contains(i)).collect::<Vec<_>>();
        let (left, right) = (shown(&self.left), shown(&self.right));
        if self.has_footer() {
            let tallest = left.iter().chain(&right).map(|i| self.control_size(*i, 0).1).max().unwrap_or(0);
            l.footer = tallest + px(29.0, s);
        }
        let edge = px(1.0, s);
        let most = area.h - px(50.0, s);
        let fit = |h: i32| self.fixed_height.map_or(h, |f| px(f, s)).min(most);
        let bottom = if l.footer > 0 { l.footer } else { edge };
        let mut content = self.stack(width - 2 * edge, &mut l);
        let mut h = fit(l.header + content + bottom);
        if h < l.header + content + bottom {
            // The scrollbar takes its room from the contents.
            content = self.stack(width - 2 * edge - px(12.0, s), &mut l);
            h = fit(l.header + content + bottom);
        }
        l.rect = Rect::new(area.x + (area.w - width) / 2, area.y + (area.h - h) / 2, width, h);
        l.body = Rect::ltrb(l.rect.x + edge, l.rect.y + l.header, l.rect.right() - edge, l.rect.bottom() - bottom);
        let (y, gap, side) = (l.rect.bottom() - l.footer + px(15.0, s), px(6.0, s), px(25.0, s));
        let mut x = l.rect.x + side;
        for i in left {
            let (w, h) = self.control_size(i, 0);
            l.controls[i] = Rect::new(x, y, w, h);
            x += w + gap;
        }
        x = l.rect.right() - side;
        for i in right.into_iter().rev() {
            let (w, h) = self.control_size(i, 0);
            x -= w;
            l.controls[i] = Rect::new(x, y, w, h);
            x -= gap;
        }
        if let Some(i) = self.header {
            let (w, h) = self.control_size(i, 0);
            l.controls[i] = Rect::new(l.rect.right() - side - w, l.rect.y + (l.header - h) / 2, w, h);
        }
        self.scroll.place(l.body, content);
        self.l = l;
    }

    fn fixed(&self, i: usize) -> bool {
        self.left.contains(&i) || self.right.contains(&i) || self.header == Some(i)
    }

    /// Where a control is in the window; it may be scrolled out of sight.
    pub fn control_rect(&self, i: usize) -> Rect {
        let r = self.l.controls.get(i).copied().unwrap_or_default();
        if r.empty() || self.fixed(i) {
            r
        } else {
            r.moved(self.l.body.x, self.l.body.y - self.scroll.offset)
        }
    }

    /// Everything that can be used, in Tab order.
    pub fn order(&self) -> Vec<Action> {
        let usable = |i: &usize| self.enabled(*i) && !matches!(self.controls[*i], Control::Keys(_) | Control::Progress(_));
        let controls = (0..self.controls.len()).filter(|i| !self.fixed(*i) && !self.l.controls[*i].empty()).filter(usable);
        let mut body: Vec<(Action, Rect)> = controls.map(|i| (Action::Control(i), self.l.controls[i])).collect();
        body.extend(self.l.spots.iter().cloned());
        body.sort_by_key(|(_, r)| (r.center_y() / px(24.0, self.s).max(1), r.x));
        let foot = self.left.iter().chain(&self.right).chain(&self.header).filter(|i| !self.hidden.contains(i));
        let foot = foot.copied().filter(usable).map(Action::Control);
        let close = self.closable.then_some(Action::Control(CLOSE));
        body.into_iter().map(|b| b.0).chain(foot).chain(close).collect()
    }

    /// Scrolls something in the body into view.
    pub fn reveal(&mut self, action: &Action) {
        let r = match action {
            Action::Control(i) if *i == CLOSE || self.fixed(*i) => return,
            Action::Control(i) => self.l.controls.get(*i).copied().unwrap_or_default(),
            _ => match self.l.spots.iter().find(|x| x.0 == *action) {
                Some(spot) => spot.1,
                None => return,
            },
        };
        let pad = px(8.0, self.s);
        if r.y < self.scroll.offset {
            self.scroll.jump(r.y - pad);
        } else if r.bottom() > self.scroll.offset + self.l.body.h {
            self.scroll.jump(r.bottom() - self.l.body.h + pad);
        }
    }

    pub fn rect(&self) -> Rect {
        self.l.rect
    }

    // ---- Painting ----
    pub fn paint(&self, p: &mut Painter) {
        let (s, l, r) = (self.s, &self.l, self.l.rect);
        p.g.fill(r.f().moved(3.0 * s, 3.0 * s), 18.0 * s, Color(0xb9a98e));
        p.g.boxed(r.f(), 18.0 * s, CARD, FRAME, s);
        let (edge, x) = (px(1.0, s), r.x + px(25.0, s));
        p.g.rect(Rect::new(r.x + edge, r.y + l.header - edge, r.w - 2 * edge, edge), LINE);
        let (small, big) = (font(s, 8.0, 700, self.eyebrow), font(s, 23.0, 700, &self.heading));
        let (mut small_h, big_h) = (0, big.line.round() as i32);
        if !self.eyebrow.is_empty() {
            small_h = small.line.round() as i32 + px(5.0, s);
        }
        let y = r.y + (l.header - big_h - small_h) / 2;
        p.g.spaced(self.eyebrow, small, x as f32, Rect::new(x, y, r.w, small_h - px(5.0, s)), Color(0x786b59), 1.6 * s);
        p.g.spaced(&self.heading, big, x as f32, Rect::new(x, y + small_h, r.w, big_h), INK, -0.7 * s);
        if let Some(i) = self.header {
            self.paint_control(p, i, l.controls[i]);
        } else if self.closable {
            let (w, h) = button_size(ButtonKind::Close, "", s);
            let b = Rect::new(r.right() - px(25.0, s) - w, r.y + (l.header - h) / 2, w, h);
            let action = Action::Control(CLOSE);
            button(p.g, ButtonKind::Close, "", b, look(p, &action, false), s);
            p.hit(action, b);
        }

        p.push(l.body, -self.scroll.offset);
        let (dx, dy) = (l.body.x, l.body.y);
        for (i, r, head) in &l.groups {
            self.paint_group(p, *i, r.moved(dx, dy), *head);
        }
        for r in &l.rules {
            p.g.rect(r.moved(dx, dy), LINE);
        }
        for (action, r) in &l.spots {
            p.hit(action.clone(), r.moved(dx, dy));
        }
        for (content, r) in &l.customs {
            content.paint(p, r.moved(dx, dy));
        }
        for n in &l.notices {
            p.fill(n.moved(dx, dy), 7.0, Color(0xffedc4));
        }
        for t in &l.texts {
            p.g.paragraph(&t.text, t.font, t.rect.moved(dx, dy), t.line, t.color, Align::Left);
        }
        for (i, r) in l.controls.iter().enumerate() {
            if !r.empty() && !self.fixed(i) {
                self.paint_control(p, i, r.moved(dx, dy));
            }
        }
        p.pop();
        self.scroll.paint(p.g, s);
        if self.has_footer() {
            p.g.rect(Rect::new(r.x + edge, r.bottom() - l.footer, r.w - 2 * edge, edge), LINE);
            for i in self.left.iter().chain(&self.right) {
                if !l.controls[*i].empty() {
                    self.paint_control(p, *i, l.controls[*i]);
                }
            }
        }
    }

    fn paint_group(&self, p: &mut Painter, i: usize, r: Rect, head: i32) {
        let Item::Group { label, open } = self.blocks[i].item else { return };
        let (s, action) = (self.s, Action::Do(Do::Group(i)));
        p.boxed(r, 12.0, if p.hover(&action) && !open { HOVER } else { FIELD }, LINE);
        let x = r.x + px(14.0, s);
        let mark = Area::new(x as f32, r.y as f32 + head as f32 / 2.0 - 4.5 * s, 9.0 * s, 9.0 * s);
        p.g.shape(if open { "M0 2h9l-4.5 6Z" } else { "M2 0l6 4.5-6 4.5Z" }, mark, 9.0, 0.0, Color(0xb18e67));
        let at = Rect::new(x + px(17.0, s), r.y, r.w, head);
        p.g.text(label, font(s, 13.0, 700, label), at, Color(0x665540), Align::Left);
        p.ring(&action, Rect::new(r.x, r.y, r.w, head).f().grown(-3.0 * s), 12.0 * s);
    }

    /// The texts of the body, for tests.
    pub fn texts(&self) -> Vec<&str> {
        self.l.texts.iter().map(|t| t.text.as_str()).collect()
    }

    /// The controls with their values, for tests.
    pub fn describe_controls(&self) -> Value {
        let describe = |(i, c): (usize, &Control)| {
            let (kind, label, value) = match c {
                Control::Button { label, .. } => ("button", label.clone(), json!(null)),
                Control::Check { label, on, .. } => ("check", label.to_string(), json!(on)),
                Control::Select(options, at) => ("select", options[*at].1.clone(), json!(options[*at].0)),
                Control::Keys(label) => ("keys", label.clone(), json!(null)),
                Control::Progress(n) => ("progress", String::new(), json!(n)),
                Control::Chip { label, on, .. } => ("chip", label.clone(), json!(on)),
                Control::Edit(_) | Control::Parts(_) => ("text", String::new(), json!(self.value(i))),
            };
            json!({"at": i, "kind": kind, "label": label, "value": value, "enabled": self.enabled(i)})
        };
        self.controls.iter().enumerate().map(describe).collect()
    }

    fn paint_control(&self, p: &mut Painter, i: usize, r: Rect) {
        let faded = !self.enabled(i) && !matches!(self.controls[i], Control::Button { .. });
        if faded {
            // Drawn as a picture: nothing to click, and no real text box on top.
            let (live, hits) = (std::mem::replace(&mut p.live, false), p.hits.len());
            self.paint_live(p, i, r);
            p.live = live;
            p.hits.truncate(hits);
            p.g.tint(r, CARD, 0.45);
        } else {
            self.paint_live(p, i, r);
        }
    }

    fn paint_live(&self, p: &mut Painter, i: usize, r: Rect) {
        let (s, action) = (self.s, Action::Control(i));
        p.hit(action.clone(), r);
        let focused = p.focused(&action);
        match &self.controls[i] {
            Control::Edit(e) => {
                field_box(p.g, r, e.edit.focused(), s);
                let f = font(s, e.css, 700, "");
                let (dx, dy) = (px(e.pad.0 + 1.0, s), px(e.pad.1 + 1.0, s));
                let inner = if e.edit.multiline {
                    Rect::new(r.x + dx, r.y + dy, r.w - 2 * dx, r.h - 2 * dy)
                } else {
                    Rect::new(r.x + dx, r.y + (r.h - f.height) / 2, r.w - 2 * dx, f.height)
                };
                p.edit(&e.edit, inner, f);
            }
            Control::Parts(parts) => {
                let icon = Action::ControlIcon(i);
                parts.paint(p.g, r, FieldLook { compact: false, focused, icon_hover: p.hover(&icon) }, s);
                p.hit_in(icon, parts.icon(r, s, false).grown(px(4.0, s)), r);
            }
            Control::Select(options, at) => select_box(p.g, r, &options[*at].1, focused, s),
            Control::Check { label, on, css } => {
                let size = 15.0 * s;
                let tick = Area::new(r.x as f32, (r.y as f32 + (r.h as f32 - size) / 2.0).floor(), size, size);
                check_box(p.g, tick, 5.0 * s, *on, p.hover(&action), s);
                let room = Rect::new(r.x + px(20.0, s), r.y, r.w, r.h);
                p.g.text(label, font(s, *css, 400, label), room, INK, Align::Left);
                p.ring(&action, tick, 5.0 * s);
            }
            Control::Chip { key, label, on } => {
                let color = p.category(key);
                let (fill, border, width) = match (on, p.hover(&action)) {
                    (true, _) => (category_light(key, color), INK, 1.5),
                    (false, true) => (FIELD, Color(0xddceb4), 1.0),
                    (false, false) => (CARD, Color(0xddceb4), 1.0),
                };
                p.g.boxed(r.f(), 7.0 * s, fill, border, width * s);
                let x = r.x + px(13.0, s);
                p.g.ellipse(Area::new(x as f32, r.y as f32 + (r.h as f32 - 8.0 * s) / 2.0, 8.0 * s, 8.0 * s), color);
                let f = font(s, 11.0, if *on { 700 } else { 400 }, label);
                p.g.text(label, f, Rect::new(x + px(14.0, s), r.y, r.w, r.h), INK, Align::Left);
                if focused && p.pointer.cues {
                    p.g.outline(r.f().grown(-s), 7.0 * s, ORANGE, 2.0 * s);
                }
            }
            Control::Button { kind, label, enabled, icon, .. } => {
                icon_button(p.g, *kind, label, icon, r, look(p, &action, !enabled), s);
            }
            Control::Keys(label) => {
                p.boxed(r, 7.0, Color(0xfff0cf), Color(0xceba96));
                p.g.text(label, text::font(s, 13.0, 700, text::Face::Consolas, false, label), r, INK, Align::Center);
            }
            Control::Progress(percent) => {
                p.fill(r, 4.0, LINE);
                let w = percent.map_or(r.w, |n| r.w * n.min(100) as i32 / 100);
                let color = if percent.is_some() { ORANGE } else { ORANGE.mix(CARD, 0.5) };
                p.fill(Rect::new(r.x, r.y, w, r.h), 4.0, color);
            }
        }
    }
}

fn look(p: &Painter, action: &Action, disabled: bool) -> Look {
    Look { hover: p.hover(action), pressed: p.pressed(action), focused: p.pointer.cues && p.focused(action), disabled }
}

// ---- Schedule editor ----

/// Which controls and blocks of the dialog are what.
pub struct EventForm {
    pub editing: Option<String>,
    /// The date that was opened; for a repeating schedule, the occurrence.
    pub occurrence: String,
    pub title: usize,
    pub start: usize,
    pub end: usize,
    pub all_day: usize,
    pub start_time: usize,
    pub end_time: usize,
    pub repeat: usize,
    pub reminder: usize,
    pub week: usize,
    pub weekday: usize,
    pub until: usize,
    pub note: usize,
    pub pinned: usize,
    pub chips: Vec<usize>,
    pub recent: Vec<(usize, Arc<Event>)>,
    pub new_category: usize,
    pub category_name: usize,
    pub category_color: usize,
    pub add_category: usize,
    pub cancel_category: usize,
    pub delete: usize,
    pub copy: usize,
    pub cancel: usize,
    pub save: usize,
    pub draft_key: Option<String>,
    baseline: String,
    naming: bool,
    error: usize,
    time_row: usize,
    chip_row: usize,
    category_row: usize,
    weekday_row: usize,
    until_row: usize,
}

const COLORS: [(&str, &str); 8] = [
    ("#c9a7f0", "보라"),
    ("#ffd86b", "노랑"),
    ("#8fd8c8", "민트"),
    ("#9fb4ff", "파랑"),
    ("#ff9fb2", "장미"),
    ("#a8c66c", "올리브"),
    ("#d4b896", "모래"),
    ("#bdbdbd", "회색"),
];

fn reminder_key(reminder: Option<i32>) -> String {
    reminder.map_or("null".into(), |m| m.to_string())
}

impl Dialog {
    /// The schedule editor for `event`, which is new, a copy, or saved already (`editing`).
    pub fn event(parent: HWND, state: &State, event: &Event, occurrence: &str, mode: EventMode) -> Dialog {
        let heading = match mode {
            EventMode::New => "새 일정",
            EventMode::Copy => "일정 복제",
            EventMode::Edit => "일정 수정",
        };
        let ask = Kind::Ask { answers: Vec::new(), done: None };
        let mut d = Dialog::new(ask, heading, "나의 새로운 계획", 550.0);
        let field = |label, control| (Item::Field { label, small: "", control }, Column::Share);
        let pair = |a, b| Item::Row { cells: vec![a, b], gap: 15.0, bottom: false };
        let edit = |multiline, limit, size, pad, hint| {
            Control::Edit(EditBox { edit: Rc::new(Edit::new(parent, multiline, limit, FIELD, hint)), css: size, pad })
        };

        let warn = "반복 일정입니다. 저장하거나 삭제할 때 적용 범위를 선택할 수 있습니다.";
        let notice = d.block(Item::Notice(words(warn, 11.0, 400, Color(0x95702f), 1.8)), -8.0, 18.0);
        d.show(notice, mode == EventMode::Edit && event.repeat != "none");
        let title = d.control(edit(false, 200, 16.0, (12.0, 13.0), "예: 주간 회의, 보고서 제출"));
        d.block(Item::Field { label: "어떤 일정인가요?", small: "", control: title }, 0.0, 17.0);

        let mut recent = Vec::new();
        if mode == EventMode::New {
            for e in calendar::frequent(state, 5) {
                let mut label = e.title.clone();
                if rules::units(&label) > 14 {
                    label = format!("{}…", rules::cut(&label, 13));
                }
                if !e.start_time.is_empty() {
                    label = format!("{label} {}", e.start_time);
                }
                recent.push((d.button(ButtonKind::Small, &label), e));
            }
            if !recent.is_empty() {
                d.block(Item::Text(words("자주 쓰는 일정", 10.0, 700, Color(0x9c8c72), 0.0)), -6.0, 6.0);
                let controls = recent.iter().map(|r| r.0).collect();
                d.block(Item::Inline { controls, gap: 6.0, right: false, split: false }, 0.0, 16.0);
            }
        }

        let [start, end, until] = [false; 3].map(|time| d.control(Control::Parts(Parts::new(time))));
        d.block(pair(field("시작일", start), field("종료일", end)), 0.0, 17.0);
        let all_day = d.control(Control::Check { label: "종일 일정", on: event.start_time.is_empty(), css: 11.0 });
        d.block(Item::Control(all_day), -2.0, 16.0);
        let [start_time, end_time] = [true; 2].map(|time| d.control(Control::Parts(Parts::new(time))));
        let optional = (Item::Field { label: "종료 시간", small: "선택", control: end_time }, Column::Share);
        let time_row = d.block(pair(field("시작 시간", start_time), optional), 0.0, 17.0);

        d.block(Item::Text(words("분류", 11.0, 700, INK, 0.0)), 0.0, 8.0);
        let new_category = d.button(ButtonKind::Small, "+ 분류");
        let chip_row = d.block(Item::Inline { controls: Vec::new(), gap: 8.0, right: false, split: false }, 0.0, 18.0);
        let category_name = d.control(edit(false, 12, 13.0, (11.0, 10.0), "예: 운동, 공부"));
        let category_color = d.select(&COLORS);
        let add_category = d.button(ButtonKind::Primary, "추가");
        let cancel_category = d.button(ButtonKind::Normal, "취소");
        let cells = vec![
            field("새 분류 이름", category_name),
            (Item::Field { label: "색", small: "", control: category_color }, Column::Fixed(92.0)),
            (Item::Control(add_category), Column::Auto),
            (Item::Control(cancel_category), Column::Auto),
        ];
        let category_row = d.block(Item::Row { cells, gap: 8.0, bottom: true }, -6.0, 18.0);

        let repeat = d.select(&[
            ("none", "반복 안 함"),
            ("daily", "매일"),
            ("weekdays", "평일 (월~금)"),
            ("weekly", "매주"),
            ("biweekly", "격주 (2주마다)"),
            ("monthly", "매월 같은 날짜"),
            ("monthly-weekday", "매월 순번·요일"),
            ("yearly", "매년 (생일·기념일)"),
        ]);
        let reminder = d.select(&[("null", "알림 없음"), ("0", "정시"), ("10", "10분 전"), ("30", "30분 전"), ("60", "1시간 전")]);
        d.block(pair(field("반복", repeat), field("알림", reminder)), 0.0, 17.0);
        let week = d.select(&[("1", "첫째"), ("2", "둘째"), ("3", "셋째"), ("4", "넷째"), ("-1", "마지막")]);
        let weekday = d.select(&[
            ("0", "일요일"),
            ("1", "월요일"),
            ("2", "화요일"),
            ("3", "수요일"),
            ("4", "목요일"),
            ("5", "금요일"),
            ("6", "토요일"),
        ]);
        let weekday_row = d.block(pair(field("순번", week), field("요일", weekday)), 0.0, 17.0);
        let small = "비워두면 계속 반복 · 시작일 이후부터 선택한 규칙 적용";
        let until_row = d.block(Item::Field { label: "반복 종료일", small, control: until }, 0.0, 17.0);
        let note = d.control(edit(true, 5000, 13.0, (11.0, 10.0), "장소나 준비할 내용을 적어두세요"));
        d.block(Item::Field { label: "메모", small: "선택", control: note }, 0.0, 17.0);
        let pinned = d.control(Control::Check { label: "이 일정을 D-day로 표시", on: false, css: 12.0 });
        d.block(Item::Control(pinned), 0.0, 14.0);
        let hint = "종일 일정 알림은 오전 9시 기준입니다. 캘린더를 열어둔 동안 알려드려요.";
        d.block(Item::Text(words(hint, 11.0, 400, HINT, 1.7)), css(11.0), 0.0);
        let error = d.block(Item::Text(words("", 11.0, 400, Color(0xbf4c3b), 1.8)), 8.0, 8.0);

        let delete = d.button(ButtonKind::Danger, "삭제");
        let copy = d.button(ButtonKind::Normal, "복제");
        let cancel = d.button(ButtonKind::Normal, "취소");
        let save = d.button(ButtonKind::Primary, "일정 저장");
        (d.left, d.right) = (vec![delete, copy], vec![cancel, save]);
        if mode != EventMode::Edit {
            d.hidden = vec![delete, copy];
        }
        d.first = title;
        let draft_key = match mode {
            EventMode::New => format!("new:{occurrence}"),
            EventMode::Copy => format!("duplicate:{}", event.id),
            EventMode::Edit => format!("edit:{}", event.id),
        };
        d.kind = Kind::Event(Box::new(EventForm {
            editing: (mode == EventMode::Edit).then(|| event.id.clone()),
            occurrence: occurrence.into(),
            title,
            start,
            end,
            all_day,
            start_time,
            end_time,
            repeat,
            reminder,
            week,
            weekday,
            until,
            note,
            pinned,
            chips: Vec::new(),
            recent,
            new_category,
            category_name,
            category_color,
            add_category,
            cancel_category,
            delete,
            copy,
            cancel,
            save,
            draft_key: Some(draft_key),
            baseline: String::new(),
            naming: false,
            error,
            time_row,
            chip_row,
            category_row,
            weekday_row,
            until_row,
        }));
        d.sync_chips(state, &event.category);

        let shift = if mode == EventMode::Edit && event.repeat != "none" {
            rules::date(occurrence).0 - rules::date(&event.start_date).0
        } else {
            0
        };
        d.set(title, &if mode == EventMode::Copy { format!("{} (복사)", event.title) } else { event.title.clone() });
        d.set(start, &rules::add_days(&event.start_date, shift));
        d.set(end, &rules::add_days(&event.end_date, shift));
        d.set(start_time, &event.start_time);
        d.set(end_time, &event.end_time);
        d.set(until, &event.repeat_until);
        let first = rules::date(&event.start_date);
        let nth = rules::nth_weekday(&event.repeat);
        d.set(repeat, if nth.is_some() { "monthly-weekday" } else { &event.repeat });
        let (w, day) = nth.unwrap_or((first.day().div_ceil(7).min(4) as i32, first.weekday()));
        d.set(week, &w.to_string());
        d.set(weekday, &day.to_string());
        d.set(reminder, &reminder_key(event.reminder));
        d.set(note, &event.note);
        d.check(pinned, event.pinned && mode != EventMode::Copy);
        d.sync_event();
        let baseline = d.snapshot();
        if let Kind::Event(form) = &mut d.kind {
            form.baseline = baseline;
        }
        d
    }

    pub fn form(&self) -> Option<&EventForm> {
        if let Kind::Event(form) = &self.kind {
            Some(form)
        } else {
            None
        }
    }
    pub fn form_mut(&mut self) -> Option<&mut EventForm> {
        if let Kind::Event(form) = &mut self.kind {
            Some(form)
        } else {
            None
        }
    }

    /// Makes a chip for every category, with `chosen` picked.
    pub fn sync_chips(&mut self, state: &State, chosen: &str) {
        let (row, new_category) = match self.form() {
            Some(f) => (f.chip_row, f.new_category),
            None => return,
        };
        let keys = calendar::categories(&state.settings);
        let mut chips = Vec::new();
        for key in &keys {
            let label = calendar::category_name(&state.settings, key).to_owned();
            let known = self.controls.iter().position(|c| matches!(c, Control::Chip { key: k, .. } if k == key));
            let i = known.unwrap_or_else(|| self.control(Control::Chip { key: key.clone(), label, on: false }));
            chips.push(i);
        }
        let chosen = keys.iter().position(|k| k == chosen).unwrap_or(0);
        for (at, i) in chips.iter().enumerate() {
            self.check(*i, at == chosen);
        }
        let controls = chips.iter().copied().chain([new_category]).collect();
        self.blocks[row].item = Item::Inline { controls, gap: 8.0, right: false, split: false };
        if let Some(form) = self.form_mut() {
            form.chips = chips;
        }
    }

    pub fn category(&self) -> String {
        let chips = self.form().map_or(&[][..], |f| &f.chips);
        let chosen = chips.iter().find_map(|i| match &self.controls[*i] {
            Control::Chip { key, on: true, .. } => Some(key.clone()),
            _ => None,
        });
        chosen.unwrap_or_else(|| "work".into())
    }

    pub fn pick_chip(&mut self, i: usize) {
        for chip in self.form().map(|f| f.chips.clone()).unwrap_or_default() {
            self.check(chip, chip == i);
        }
    }

    /// Shows or hides the row for naming a new category.
    pub fn name_category(&mut self, on: bool) {
        let Some(form) = self.form_mut() else { return };
        form.naming = on;
        let name = form.category_name;
        if !on {
            self.set(name, "");
        }
        self.sync_event();
    }

    /// Shows the rows that apply to the chosen repeat and times.
    pub fn sync_event(&mut self) {
        let Some(f) = self.form() else { return };
        let (all_day, repeat) = (self.checked(f.all_day), self.value(f.repeat));
        let rows = [
            (f.time_row, !all_day),
            (f.category_row, f.naming),
            (f.until_row, repeat != "none"),
            (f.weekday_row, repeat == "monthly-weekday"),
        ];
        for (block, on) in rows {
            self.show(block, on);
        }
    }

    pub fn show_error(&mut self, message: &str) {
        let Some(f) = self.form() else { return };
        let block = f.error;
        self.blocks[block].item = Item::Text(words(message, 11.0, 400, Color(0xbf4c3b), 1.8));
    }

    /// The fields as text, in the format 4.x keeps drafts in.
    pub fn snapshot(&self) -> String {
        let Some(f) = self.form() else { return String::new() };
        let v = |i| self.value(i);
        json!({
            "title": v(f.title), "startDate": v(f.start), "endDate": v(f.end), "allDay": self.checked(f.all_day),
            "startTime": v(f.start_time), "endTime": v(f.end_time), "category": self.category(),
            "repeat": v(f.repeat), "week": v(f.week), "weekday": v(f.weekday), "repeatUntil": v(f.until),
            "reminder": v(f.reminder), "note": v(f.note), "pinned": self.checked(f.pinned),
        })
        .to_string()
    }

    /// What to keep as a draft: nothing while the fields are as they were opened.
    pub fn draft(&self) -> Option<String> {
        let now = self.snapshot();
        self.form().filter(|f| f.baseline != now).map(|_| now)
    }

    /// Fills the fields from a draft; false when it cannot be read.
    pub fn restore(&mut self, state: &State, draft: &str) -> bool {
        let Ok(Value::Object(d)) = serde_json::from_str(draft) else { return false };
        let Some(f) = self.form() else { return false };
        let fields = [
            (f.title, "title"),
            (f.start, "startDate"),
            (f.end, "endDate"),
            (f.start_time, "startTime"),
            (f.end_time, "endTime"),
            (f.repeat, "repeat"),
            (f.week, "week"),
            (f.weekday, "weekday"),
            (f.until, "repeatUntil"),
            (f.reminder, "reminder"),
            (f.note, "note"),
        ];
        let checks = [(f.all_day, "allDay"), (f.pinned, "pinned")];
        let text = |key: &str| d.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        for (i, key) in fields {
            self.set(i, &text(key));
        }
        for (i, key) in checks {
            self.check(i, d.get(key).and_then(Value::as_bool).unwrap_or(false));
        }
        self.sync_chips(state, &text("category"));
        self.sync_event();
        true
    }

    /// Takes title, category, times and reminder from an earlier schedule.
    pub fn fill_from(&mut self, state: &State, e: &Event) {
        let Some(f) = self.form() else { return };
        let (all_day, reminder) = (f.all_day, f.reminder);
        for (i, value) in [(f.title, &e.title), (f.start_time, &e.start_time), (f.end_time, &e.end_time)] {
            self.set(i, value);
        }
        self.set(reminder, &reminder_key(e.reminder));
        self.check(all_day, e.start_time.is_empty());
        self.sync_chips(state, &e.category);
        self.sync_event();
    }

    /// The first field that still has to be filled in.
    pub fn missing(&self) -> Option<usize> {
        let f = self.form()?;
        let timed = !self.checked(f.all_day);
        let needed = [(f.title, true), (f.start, true), (f.end, true), (f.start_time, timed)];
        needed.into_iter().find(|(i, on)| *on && self.value(*i).trim().is_empty()).map(|(i, _)| i)
    }

    /// The schedule as entered. `saved` is the one being edited.
    pub fn read_event(&self, saved: Option<&Event>) -> Option<Event> {
        let f = self.form()?;
        let (v, timed) = (|i| self.value(i), !self.checked(f.all_day));
        let time = |i| if timed { self.value(i) } else { String::new() };
        let repeat = match v(f.repeat).as_str() {
            "monthly-weekday" => format!("monthly:{}:{}", v(f.week), v(f.weekday)),
            other => other.to_owned(),
        };
        let pinned_date = saved.map(|e| e.pinned_date.clone()).filter(|d| !d.is_empty());
        Some(Event {
            id: f.editing.clone().unwrap_or_else(petcalendar_core::store::new_id),
            title: v(f.title).trim().to_owned(),
            start_date: v(f.start),
            end_date: v(f.end),
            start_time: time(f.start_time),
            end_time: time(f.end_time),
            category: self.category(),
            note: v(f.note),
            repeat_until: if repeat == "none" { String::new() } else { v(f.until) },
            repeat,
            reminder: v(f.reminder).parse().ok(),
            pinned: self.checked(f.pinned),
            pinned_date: pinned_date.unwrap_or_else(|| f.occurrence.clone()),
            completed_dates: saved.map(|e| e.completed_dates.clone()).unwrap_or_default(),
            excluded_dates: saved.map(|e| e.excluded_dates.clone()).unwrap_or_default(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventMode {
    New,
    Copy,
    Edit,
}
