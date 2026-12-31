//! The week view: seven columns over a 24-hour scale. All-day and longer schedules sit in a strip on
//! top; timed ones are blocks at their hours, side by side where they overlap.
use super::*;
use petcalendar_core::date::parse_time;

/// The grid's place in `View::scrolls`.
pub const WEEK: usize = 3;
const DAY_MINUTES: i32 = 24 * 60;

pub fn week_start(day: Day) -> Day {
    day.add(-(day.weekday() as i32))
}

fn timed(o: &Occurrence) -> bool {
    !o.event.start_time.is_empty() && o.start_date == o.end_date
}

fn minutes(time: &str) -> i32 {
    parse_time(time).unwrap_or(0) as i32
}

/// First and last minute of a block; short schedules still get a readable height.
fn block_span(e: &Event) -> (i32, i32) {
    let from = minutes(&e.start_time);
    let to = if e.end_time.is_empty() { from + 60 } else { minutes(&e.end_time) };
    (from, to.max(from + 20))
}

pub fn clock(minutes: i32) -> String {
    let m = minutes.clamp(0, DAY_MINUTES - 1);
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// The half hour a time falls in.
pub fn snap(minutes: i32) -> i32 {
    minutes / 30 * 30
}

/// For each block, sorted by start: its lane and how many lanes its group of overlapping blocks has.
fn lanes(spans: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut out = vec![(0, 1); spans.len()];
    let (mut ends, mut first, mut group_end): (Vec<i32>, usize, i32) = (Vec::new(), 0, -1);
    for (i, (from, to)) in spans.iter().enumerate() {
        if *from >= group_end {
            out[first..i].iter_mut().for_each(|o| o.1 = ends.len() as i32);
            ends.clear();
            first = i;
        }
        let lane = ends.iter().position(|end| end <= from).unwrap_or_else(|| {
            ends.push(0);
            ends.len() - 1
        });
        ends[lane] = *to;
        out[i].0 = lane as i32;
        group_end = group_end.max(*to);
    }
    out[first..].iter_mut().for_each(|o| o.1 = ends.len().max(1) as i32);
    out
}

/// `2026년 11월 9일 – 15일`, naming the other month or year when the week crosses into it.
pub fn week_label(day: Day) -> String {
    let (a, b) = (week_start(day), week_start(day).add(6));
    let ((ay, am, ad), (by, bm, bd)) = (a.ymd(), b.ymd());
    let end = match (ay == by, am == bm) {
        (false, _) => format!("{by}년 {bm}월 {bd}일"),
        (_, false) => format!("{bm}월 {bd}일"),
        _ => format!("{bd}일"),
    };
    format!("{ay}년 {am}월 {ad}일 – {end}")
}

/// `2026 11/9–15`, for narrow toolbars.
pub fn week_label_short(day: Day) -> String {
    let (a, b) = (week_start(day), week_start(day).add(6));
    let ((ay, am, ad), (by, bm, bd)) = (a.ymd(), b.ymd());
    let end = match (ay == by, am == bm) {
        (false, _) => format!("{by} {bm}/{bd}"),
        (_, false) => format!("{bm}/{bd}"),
        _ => bd.to_string(),
    };
    format!("{ay} {am}/{ad}–{end}")
}

impl View {
    pub(super) fn week_count(&self) -> String {
        let ids: std::collections::HashSet<&str> = self.rows.iter().flatten().map(|o| o.event.id.as_str()).collect();
        let ((ay, am, ad), (by, bm, bd)) = (self.from.ymd(), self.from.add(6).ymd());
        let end = if ay == by { format!("{bm}/{bd}") } else { format!("{by} {bm}/{bd}") };
        format!("{ay} {am}/{ad} – {end} · {}개 일정", ids.len())
    }

    fn hour(&self) -> i32 {
        self.p(if self.m.short { 38.0 } else { 44.0 })
    }
    fn gutter(&self) -> i32 {
        self.p(52.0)
    }
    fn column(&self, area: Rect, i: i32) -> Rect {
        let (x, w) = (area.x + self.gutter(), area.w - self.gutter());
        Rect::ltrb(x + w * i / 7, area.y, x + w * (i + 1) / 7, area.bottom())
    }
    /// The dates of the week and their columns, header included.
    pub(super) fn week_heads(&self) -> Vec<(Day, Rect)> {
        let r = self.l.weekdays.union(self.l.grid);
        (0..7).map(|d| (self.from.add(d), self.column(r, d))).collect()
    }
    /// Rows of the all-day strip.
    fn strip_rows(&self) -> i32 {
        self.rows.iter().map(|l| l.iter().filter(|o| !timed(o)).count()).max().unwrap_or(0).min(3) as i32
    }

    /// The all-day strip and the hours below it.
    fn week_parts(&self) -> (Rect, Rect) {
        let (grid, rows) = (self.l.grid, self.strip_rows());
        let h = if rows == 0 { self.p(4.0) } else { self.p(6.0) + rows * (self.chip_height() + self.p(3.0)) };
        let strip = Rect::new(grid.x, grid.y, grid.w, h.min(grid.h));
        (strip, Rect::ltrb(grid.x, strip.bottom() + self.p(1.0), grid.right(), grid.bottom().max(strip.bottom() + self.p(1.0))))
    }

    pub(super) fn place_week(&mut self) {
        if !self.week {
            return self.scrolls[WEEK].place(Rect::default(), 0);
        }
        let (_, hours) = self.week_parts();
        let hour = self.hour();
        self.scrolls[WEEK].place(hours, 24 * hour + self.p(14.0));
        if std::mem::take(&mut self.week_fresh) && hours.h > 0 {
            // Starts at 8, or earlier when this week has something earlier.
            let first = self.rows.iter().flatten().filter(|o| timed(o)).map(|o| minutes(&o.event.start_time)).min();
            let from = first.map_or(8 * 60, |m| (m - 30).min(8 * 60)).max(0);
            self.scrolls[WEEK].jump(from * hour / 60);
        }
    }

    /// The minute of the day at a point of the hours.
    pub fn minutes_at(&self, y: i32) -> i32 {
        let scroll = &self.scrolls[WEEK];
        ((y - scroll.area.y - self.p(7.0) + scroll.offset) * 60 / self.hour().max(1)).clamp(0, DAY_MINUTES - 1)
    }

    pub(super) fn paint_week_header(&self, p: &mut Painter) {
        let r = self.l.weekdays;
        let (wf, nf) = (self.f(11.0, 700, ""), text::font(self.s, 11.0, 700, Face::Mono, false, ""));
        for d in 0..7 {
            let (day, col) = (self.from.add(d), self.column(r, d));
            let action = Action::WeekHead(day);
            let inner = Rect::new(col.x, col.y + self.p(1.0), col.w, col.h - self.p(2.0));
            if day == self.selected {
                p.g.rect(inner, Color(0xfff1d1));
            } else if p.hover(&action) {
                p.g.rect(inner, Color(0xfff8e9));
            }
            let ink = if holidays().contains_key(&day) { SUNDAY } else { weekday_color(d as u32) };
            let (name, number) = (WEEKDAYS[d as usize], day.day().to_string());
            let (w, nw) = (text::width(name, wf), text::width(&number, nf));
            let x = col.x + self.p(12.0);
            p.g.text(name, wf, Rect::new(x, inner.y, w, inner.h), ink, Align::Left);
            let pill = Rect::new(x + w + self.p(2.0), r.y + (r.h - self.p(20.0)) / 2, nw + self.p(8.0), self.p(20.0));
            if day == self.today {
                p.fill(pill, 10.0, ORANGE);
            }
            p.g.text(&number, nf, pill, if day == self.today { WHITE } else { ink }, Align::Center);
            p.hit(action, col);
        }
    }

    pub(super) fn paint_week(&self, p: &mut Painter) {
        let (s, grid) = (self.s, self.l.grid);
        let one = self.p(1.0);
        p.g.rect(grid, CARD);
        for d in 0..7 {
            let (day, col) = (self.from.add(d), self.column(grid, d));
            let back = match () {
                _ if self.drop == Some(Target::Day(day)) => Some(0xfff1d1),
                _ if day == self.selected => Some(0xfffaf0),
                _ if day == self.today => Some(0xfffbf3),
                _ => None,
            };
            if let Some(back) = back {
                p.g.rect(col, Color(back));
            }
            p.g.rect(Rect::new(col.x, grid.y, one, grid.h), LINE);
        }
        let (strip, hours) = self.week_parts();
        for d in 0..7 {
            p.hit(Action::WeekStrip(self.from.add(d)), self.column(strip, d));
        }
        p.g.rect(Rect::new(grid.x, strip.bottom(), grid.w, one), Color(0xd5c9b1));
        self.paint_strip(p, strip);

        let scroll = self.scrolls[WEEK];
        p.push(hours, -scroll.offset);
        let (hour, top, left) = (self.hour(), hours.y + self.p(7.0), grid.x + self.gutter());
        let f = self.mono(9.0);
        for h in 0..=24 {
            let y = top + h * hour;
            p.g.rect(Rect::new(left, y, grid.right() - left, one), Color(0xefe6d4));
            if h < 24 {
                p.g.dashes(Rect::new(left, y + hour / 2, grid.right() - left, one), Color(0xf6f0e3));
            }
            if (1..24).contains(&h) {
                let line = f.line.ceil() as i32;
                let r = Rect::new(grid.x, y - line / 2, self.gutter() - self.p(8.0), line);
                p.g.text(&format!("{h:02}:00"), f, r, Color(0xa8987c), Align::Right);
            }
        }
        for d in 0..7 {
            let (day, col) = (self.from.add(d), self.column(grid, d));
            p.hit_in(Action::WeekSlot(day), Rect::new(col.x, top, col.w, 24 * hour), Rect::default());
            let mut blocks: Vec<&Occurrence> = self.rows[d as usize].iter().filter(|o| timed(o)).collect();
            blocks.sort_by(|a, b| {
                let (x, y) = (&a.event, &b.event);
                x.start_time.cmp(&y.start_time).then_with(|| calendar::compare_titles(&x.title, &y.title))
            });
            let spans: Vec<(i32, i32)> = blocks.iter().map(|o| block_span(&o.event)).collect();
            for ((o, (from, to)), (lane, count)) in blocks.iter().zip(&spans).zip(lanes(&spans)) {
                let w = (col.w - self.p(5.0)) / count;
                let r = Rect::new(
                    col.x + self.p(3.0) + lane * w,
                    top + from * hour / 60 + one,
                    self.p(8.0).max(w - self.p(2.0)),
                    self.p(20.0).max((to - from) * hour / 60 - self.p(2.0)),
                );
                self.paint_block(p, o, day, r);
            }
            if day == self.today {
                let y = (top + minutes(&self.clock) * hour / 60) as f32;
                let color = Color(0xe0573a);
                p.g.fill(Area::new(col.x as f32, y - s, col.w as f32, 2.0 * s), 0.0, color);
                p.g.ellipse(Area::new(col.x as f32 - 4.0 * s, y - 4.0 * s, 8.0 * s, 8.0 * s), color);
            }
            if let Some((_, from, to)) = self.slot.filter(|slot| slot.0 == day) {
                let r = Rect::ltrb(col.x + self.p(2.0), top + from * hour / 60, col.right() - self.p(1.0), top + to * hour / 60);
                p.g.tint(r, ORANGE, 70.0 / 255.0);
                p.g.outline(r.f(), 0.0, ORANGE, 1.5 * s);
                let (f, label) = (self.f(9.0, 400, ""), format!("{} – {}", clock(from), clock(to)));
                let words = Rect::new(r.x + self.p(5.0), r.y + self.p(2.0), r.w - self.p(6.0), f.line.ceil() as i32 + self.p(2.0));
                p.g.label(&label, f, words, Color(0x8e442c), Align::Left);
            }
        }
        p.pop();
        scroll.paint(p.g, s);
    }

    fn paint_strip(&self, p: &mut Painter, strip: Rect) {
        let rows = self.strip_rows() as usize;
        if rows == 0 {
            return;
        }
        let chip = self.chip_height();
        let label = Rect::new(strip.x, strip.y, self.gutter() - self.p(8.0), strip.h.min(chip + self.p(6.0)));
        p.g.text("종일", self.f(9.0, 700, "종일"), label, Color(0x99886c), Align::Right);
        for d in 0..7 {
            let (day, col) = (self.from.add(d), self.column(strip, d));
            let items: Vec<&Occurrence> = self.rows[d as usize].iter().filter(|o| !timed(o)).collect();
            for (k, o) in items.iter().take(rows).enumerate() {
                let y = strip.y + self.p(3.0) + k as i32 * (chip + self.p(3.0));
                let r = Rect::new(col.x + self.p(3.0), y, col.w - self.p(5.0), chip);
                if k + 1 < rows || items.len() == rows {
                    self.paint_chip(p, o, day, r);
                    continue;
                }
                let (action, label) = (Action::CellMore(day), format!("+{}개", items.len() - k));
                let ink = if p.hover(&action) { HOT } else { Color(0x8c7450) };
                p.g.text(&label, self.f(10.0, 600, &label), Rect::new(r.x + self.p(4.0), r.y, r.w, r.h), ink, Align::Left);
                p.ring(&action, r.f().grown(-2.0 * self.s), 3.0 * self.s);
                p.hit(action, r);
            }
        }
    }

    fn paint_block(&self, p: &mut Painter, o: &Occurrence, day: Day, r: Rect) {
        let (s, e, finished) = (self.s, &*o.event, done(&o.event, &o.start_date));
        let action = Action::Event { place: Place::Cell(day), id: e.id.clone(), start: o.start_date.clone(), part: Part::Body };
        if p.g.shows(r) {
            let (hover, color) = (p.hover(&action), self.category(&e.category));
            let light = category_light(&e.category, color);
            let back = match (finished, hover) {
                (true, true) => DONE_HOVER,
                (true, false) => DONE_BACK,
                (false, true) => light.mix(BLACK, 0.05),
                (false, false) => light,
            };
            p.fill(r, 4.0, color);
            let inner = Area::new(r.x as f32 + 3.0 * s, r.y as f32, r.w as f32 - 3.0 * s, r.h as f32);
            p.g.corners(inner, [0.0, 4.0 * s, 4.0 * s, 0.0], back);
            let (ink, small) = (if finished { DONE } else { INK }, self.f(9.0, 400, ""));
            let f = text::font(s, 10.0, 600, Face::Ui, finished, &e.title);
            let (x, w) = (r.x + self.p(7.0), r.w - self.p(10.0));
            let (sh, th) = (small.line.ceil() as i32, f.line.ceil() as i32);
            if r.h >= sh + th + self.p(6.0) {
                p.g.label(&block_time(e), small, Rect::new(x, r.y + self.p(3.0), w, sh), Color(0x766951), Align::Left);
                let y = r.y + self.p(3.0) + sh;
                let room = ((r.bottom() - self.p(3.0) - y) / th).max(1) as usize;
                let lines = text::wrap(&e.title, f, w);
                for (i, line) in lines.iter().take(room).enumerate() {
                    let at = Rect::new(x, y + i as i32 * th, w, th);
                    if i + 1 == room && lines.len() > room {
                        p.g.label(&lines[i..].join(" "), f, at, ink, Align::Left);
                    } else {
                        p.g.text(line, f, at, ink, Align::Left);
                    }
                }
            } else {
                p.g.label(&format!("{} {}", e.start_time, e.title), f, Rect::new(x, r.y, w, r.h), ink, Align::Left);
            }
            self.fade(p, &e.id, &o.start_date, r);
            p.ring(&action, r.f().grown(-3.0 * s), 4.0 * s);
        }
        p.hit(action, r);
    }
}

pub fn block_time(e: &Event) -> String {
    if e.end_time.is_empty() {
        e.start_time.clone()
    } else {
        format!("{}–{}", e.start_time, e.end_time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_blocks_share_the_width() {
        assert_eq!(lanes(&[(0, 60), (60, 120)]), [(0, 1), (0, 1)]);
        assert_eq!(lanes(&[(0, 60), (30, 90), (60, 120), (200, 230)]), [(0, 2), (1, 2), (0, 2), (0, 1)]);
        assert_eq!(lanes(&[(0, 100), (10, 20), (15, 50)]), [(0, 3), (1, 3), (2, 3)]);
        assert!(lanes(&[]).is_empty());
    }

    #[test]
    fn week_titles_name_what_changes() {
        let day = |k| Day::parse(k).unwrap();
        assert_eq!(week_label(day("2026-11-10")), "2026년 11월 8일 – 14일");
        assert_eq!(week_label(day("2026-10-28")), "2026년 10월 25일 – 31일");
        assert_eq!(week_label(day("2026-12-30")), "2026년 12월 27일 – 2027년 1월 2일");
        assert_eq!(week_label_short(day("2026-09-30")), "2026 9/27–10/3");
        assert_eq!((clock(1440), snap(95)), ("23:59".into(), 90));
    }
}
