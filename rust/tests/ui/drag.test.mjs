// Week view, dragging, copying and undoing, through the real window.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { day, event, KEYS, withApp } from './app.mjs';

const today = day(0);
const dayOf = key => { const d = new Date(`${key}T00:00:00Z`); return Math.round(d / 864e5); };
const cell = key => `Cell(Day(${dayOf(key)}))`;
const chip = id => new RegExp(`^Event .*Cell.*id: "${id}".*Body`);
const week = add => { const now = new Date(); return day(add - now.getDay()); };

test('events move between dates and into tasks, and back', { concurrency: false }, withApp({
  state: { settings: { hideCompleted: false }, events: [event('a', today), event('r', week(0), { repeat: 'daily' })], tasks: [{ id: 't', title: '할 일', dueDate: '', done: true, createdAt: 'x' }] },
}, async app => {
  const other = today === week(6) ? week(5) : week(6);
  await app.drag(await app.find(chip('a')), { ...await app.find(cell(other)), shot: 'drag-month' });
  await app.until(s => s.events.find(e => e.id === 'a').startDate === other, 'the move');
  assert.equal((await app.view()).selected, other);
  await app.key('Z', { ctrl: true });
  await app.until(s => s.events.find(e => e.id === 'a').startDate === today, 'undo');

  // One date of a series.
  await app.drag(await app.find(chip('r')), await app.find(cell(other)));
  assert.equal((await app.view()).dialogs.at(-1).kind, 'ask');
  await app.click('Control(2)');
  await app.until(s => s.events.length === 3 && s.events[1].excludedDates.length === 1, 'the single move');

  // Into the task list, and a task onto the calendar.
  const box = await app.find('TaskBox');
  await app.drag(await app.find(chip('a')), { ...box, shot: 'drag-tasks' });
  await app.until(s => s.tasks.length === 2 && !s.events.some(e => e.id === 'a'), 'the new task');
}));

test('a finished task becomes a finished schedule', withApp({
  state: { settings: { hideCompleted: false }, tasks: [{ id: 't', title: '할 일', dueDate: '', done: true, createdAt: 'x' }] },
}, async app => {
  await app.drag(await app.find(/^Task .*"t".*Body/), await app.find(cell(week(3))));
  await app.until(s => s.events.find(e => e.title === '할 일')?.completedDates[0] === week(3), 'the new schedule');
}));

test('dragging over dates opens a schedule for all of them', withApp({}, async app => {
  await app.drag(await app.find(cell(week(4))), { ...await app.find(cell(week(1))), shot: 'drag-range' });
  const [d] = (await app.view()).dialogs;
  assert.deepEqual([d.kind, d.start, d.end], ['event', week(1), week(4)]);
}));

test('the week view adds, moves and remembers', withApp({
  state: { events: [event('a', today, { startTime: '09:30', endTime: '11:00' }), event('b', today, { startTime: '10:00' }), event('c', today)] },
}, async app => {
  await app.click('Week(true)');
  assert.equal((await app.view()).weekView, true);
  await app.shot('week');
  await app.drag(await app.find(chip('a')), await app.find(`WeekHead(Day(${dayOf(week(2) === today ? week(3) : week(2))}))`));
  const target = week(2) === today ? week(3) : week(2);
  const moved = await app.until(s => s.events[0].startDate === target, 'the move');
  assert.equal(moved.events[0].startTime, '09:30');

  // Empty hours: drag for a span; the first click selects, the second adds an hour.
  const slot = await app.find(`WeekSlot(Day(${dayOf(week(5))}))`);
  const from = { ...slot, cy: slot.y + 200 };
  await app.drag(from, { ...slot, cy: from.cy + 88, shot: 'drag-hours' });
  let d = (await app.view()).dialogs[0];
  const minutes = t => Number(t.slice(0, 2)) * 60 + Number(t.slice(3));
  assert.equal(minutes(d.endTime) - minutes(d.startTime), 150);
  assert.equal(d.start, week(5));
  await app.key(KEYS.esc);
  await app.clickAt(from.cx, from.cy);
  d = (await app.view()).dialogs[0];
  assert.equal(minutes(d.endTime) - minutes(d.startTime), 60);
  await app.key(KEYS.esc);

  await app.key(KEYS.pageDown);
  assert.equal((await app.view()).selected, day((dayOf(week(5)) - dayOf(today)) + 7));
  await app.key('T');
  assert.equal((await app.view()).selected, today);
}));

test('copy and paste adds a schedule once', withApp({ state: { events: [event('a', today, { repeat: 'weekly' })] } }, async app => {
  await app.key('V', { ctrl: true });
  assert.ok((await app.view()).toasts.includes('붙여넣을 일정이 없어요'));
  await app.key('C', { ctrl: true });
  await app.key(KEYS.right);
  await app.key('V', { ctrl: true });
  const s = await app.until(x => x.events.length === 2, 'the copy');
  assert.deepEqual([s.events[1].startDate, s.events[1].repeat], [day(1), 'none']);
}));
