//! Undo and redo. A saved change is remembered as before/after copies of the items it touched, and
//! undoing writes the "before" copies onto the latest state. Unrelated edits made since then (from the
//! widget, for example) stay.
use crate::model::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const LIMIT: usize = 100;

#[derive(Debug, Clone)]
struct Change<T> {
    id: String,
    before: Option<(usize, T)>,
    after: Option<(usize, T)>,
}

type Categories = (Vec<Category>, Vec<String>);

#[derive(Debug, Clone)]
pub struct Entry {
    /// Tells a toast whether its change is still the latest one.
    pub id: u64,
    /// What was changed, for messages.
    pub label: String,
    events: Vec<Change<Arc<Event>>>,
    tasks: Vec<Change<Task>>,
    categories: Option<(Categories, Categories)>,
}

fn diff<T: Clone + PartialEq>(before: &[T], after: &[T], id: impl Fn(&T) -> &str) -> Vec<Change<T>> {
    let places = |list: &[T]| list.iter().enumerate().map(|(i, x)| (id(x).to_owned(), i)).collect::<HashMap<_, _>>();
    let (old, new) = (places(before), places(after));
    let mut changes = Vec::new();
    for (i, item) in before.iter().enumerate() {
        let next = new.get(id(item)).map(|n| (*n, after[*n].clone()));
        if next.as_ref().is_none_or(|(_, n)| n != item) {
            changes.push(Change { id: id(item).to_owned(), before: Some((i, item.clone())), after: next });
        }
    }
    for (i, item) in after.iter().enumerate() {
        if !old.contains_key(id(item)) {
            changes.push(Change { id: id(item).to_owned(), before: None, after: Some((i, item.clone())) });
        }
    }
    changes
}

fn patch<T: Clone>(list: &mut Vec<T>, changes: &[Change<T>], undo: bool, id: impl Fn(&T) -> &str) {
    for change in changes {
        let target = if undo { &change.before } else { &change.after };
        let current = list.iter().position(|x| id(x) == change.id);
        match (target, current) {
            (None, Some(i)) => drop(list.remove(i)),
            (None, None) => {}
            (Some((_, item)), Some(i)) => list[i] = item.clone(),
            (Some((at, item)), None) => list.insert((*at).min(list.len()), item.clone()),
        }
    }
}

impl Entry {
    /// None when nothing that can be undone changed.
    fn new(id: u64, before: &State, after: &State) -> Option<Entry> {
        let events = diff(&before.events, &after.events, |e| &e.id);
        let tasks = diff(&before.tasks, &after.tasks, |t| &t.id);
        let part = |s: &State| (s.settings.categories.clone(), s.settings.hidden_categories.clone());
        let categories = Some((part(before), part(after))).filter(|(b, a)| b != a);
        let count = events.len() + tasks.len();
        let title = |c: &Change<Arc<Event>>| c.after.as_ref().or(c.before.as_ref()).map(|(_, e)| e.title.clone());
        let task = |c: &Change<Task>| c.after.as_ref().or(c.before.as_ref()).map(|(_, t)| t.title.clone());
        let first = events.first().and_then(title).or_else(|| tasks.first().and_then(task));
        let label = match first {
            Some(title) if count > 1 => format!("{title} 외 {}개", count - 1),
            Some(title) => title,
            None if categories.is_some() => "일정 분류".into(),
            None => return None,
        };
        Some(Entry { id, label, events, tasks, categories })
    }

    /// Whether everything this change touched is still as it left it.
    pub fn current(&self, state: &State) -> bool {
        let event = |c: &Change<Arc<Event>>| state.events.iter().find(|e| e.id == c.id) == c.after.as_ref().map(|a| &a.1);
        let task = |c: &Change<Task>| state.tasks.iter().find(|t| t.id == c.id) == c.after.as_ref().map(|a| &a.1);
        self.events.iter().all(event) && self.tasks.iter().all(task)
    }

    pub fn apply(&self, state: &mut State, undo: bool) {
        if let Some((before, after)) = &self.categories {
            let (list, hidden) = if undo { before } else { after };
            state.settings.categories.clone_from(list);
            state.settings.hidden_categories.clone_from(hidden);
        }
        patch(&mut state.events, &self.events, undo, |e| &e.id);
        patch(&mut state.tasks, &self.tasks, undo, |t| &t.id);
        // Only one schedule can be the D-day; the restored one stays.
        let restored: HashSet<&str> = self.events.iter().map(|c| c.id.as_str()).collect();
        let pinned: Vec<usize> = (0..state.events.len()).filter(|i| state.events[*i].pinned).collect();
        if pinned.len() > 1 {
            let keep = pinned.iter().find(|i| restored.contains(state.events[**i].id.as_str())).copied();
            for i in pinned.into_iter().filter(|i| Some(*i) != keep) {
                let event = Arc::make_mut(&mut state.events[i]);
                event.pinned = false;
                event.pinned_date.clear();
            }
        }
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    next: u64,
}

impl History {
    pub fn record(&mut self, before: &State, after: &State) {
        self.next += 1;
        if let Some(entry) = Entry::new(self.next, before, after) {
            self.undo.push(entry);
            if self.undo.len() > LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    pub fn last(&self) -> Option<&Entry> {
        self.undo.last()
    }

    /// A change that has not been taken back yet.
    pub fn find(&self, id: u64) -> Option<&Entry> {
        self.undo.iter().find(|e| e.id == id)
    }

    /// The change to take back (`undo`) or repeat. Give it to `finish` once that is saved.
    pub fn take(&mut self, undo: bool) -> Option<Entry> {
        if undo {
            self.undo.pop()
        } else {
            self.redo.pop()
        }
    }

    /// Files a taken entry: on the other list when it was saved, back where it was when not.
    pub fn finish(&mut self, entry: Entry, undo: bool, saved: bool) {
        if undo == saved {
            self.redo.push(entry)
        } else {
            self.undo.push(entry)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(items: &[(&str, bool)]) -> State {
        let event = |(id, pinned): &(&str, bool)| {
            Arc::new(Event { id: (*id).into(), title: format!("일정 {id}"), pinned: *pinned, ..Event::default() })
        };
        State { events: items.iter().map(event).collect(), ..State::default() }
    }
    fn ids(s: &State) -> String {
        s.events.iter().map(|e| e.id.as_str()).collect()
    }

    #[test]
    fn undo_keeps_later_unrelated_edits_and_places() {
        let mut history = History::default();
        let (before, after) = (state(&[("a", false), ("b", false), ("c", false)]), state(&[("a", false), ("c", false)]));
        history.record(&before, &after);
        let mut now = after.clone();
        now.tasks.push(Task { id: "t".into(), ..Task::default() });
        let entry = history.take(true).unwrap();
        assert_eq!(entry.label, "일정 b");
        assert!(entry.current(&now) && !entry.current(&before));
        entry.apply(&mut now, true);
        assert_eq!((ids(&now), now.tasks.len()), ("abc".into(), 1));
        history.finish(entry, true, true);
        let entry = history.take(false).unwrap();
        entry.apply(&mut now, false);
        assert_eq!(ids(&now), "ac");
        history.finish(entry, false, true);
        assert!(history.last().is_some() && history.take(false).is_none());
    }

    #[test]
    fn a_failed_save_leaves_the_history_as_it_was() {
        let mut history = History::default();
        history.record(&state(&[]), &state(&[("a", false)]));
        let entry = history.take(true).unwrap();
        history.finish(entry, true, false);
        assert!(history.last().is_some());
        history.record(&state(&[]), &state(&[]));
        assert_eq!(history.undo.len(), 1);
    }

    #[test]
    fn restoring_a_dday_unpins_the_newer_one() {
        let mut history = History::default();
        history.record(&state(&[("a", true), ("b", false)]), &state(&[("b", false)]));
        let mut now = state(&[("b", true)]);
        history.take(true).unwrap().apply(&mut now, true);
        assert_eq!(now.events.iter().filter(|e| e.pinned).map(|e| e.id.as_str()).collect::<String>(), "a");
    }
}
