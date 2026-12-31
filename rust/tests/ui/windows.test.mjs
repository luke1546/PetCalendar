// Settings, the tour, backups, other calendars, and the windows around the calendar.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { App, day, event, KEYS, wait, withApp } from './app.mjs';

const today = day(0);
const NEXT = 'Control(3)';
const top = async app => (await app.view()).dialogs.at(-1);
const shotPath = name => process.env.SHOTS && path.join(process.env.SHOTS, `${name}.png`);

test('settings open, save at once and show every group', withApp({ state: { events: [event('a', today)] } }, async app => {
  await app.click('Open(Settings)');
  assert.equal((await top(app)).kind, 'settings');
  await app.find(/^Do\(Group/);
  await app.shot('settings-top');
  const groups = (await app.view()).targets.filter(t => /^Do\(Group/.test(t.action)).map(t => t.action);
  assert.ok(groups.length >= 1, 'groups to open');
  for (const g of groups) { await app.click(g); await app.shot(`settings-${g.replace(/\W/g, '')}`); }
}));

test('the tour shows once', withApp({ tour: true }, async app => {
  assert.equal((await top(app)).kind, 'tour');
  await app.shot('tour-1');
  await app.click(NEXT); await app.shot('tour-2');
  await app.click(NEXT); await app.shot('tour-3');
  await app.click(NEXT);
  assert.equal((await app.view()).dialogs.length, 0);
  assert.equal(JSON.parse(fs.readFileSync(path.join(app.dir, 'ui-state.json'), 'utf8')).quickTourDone, true);
}));

test('a backup and an .ics file come in through a question', withApp({ state: { events: [event('a', today)] } }, async app => {
  const file = path.join(app.dir, 'in.ics');
  fs.writeFileSync(file, `BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:1\r\nSUMMARY:치과\r\nDTSTART;VALUE=DATE:${day(3).replaceAll('-', '')}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n`);
  await app.send('calendar-import-ics', { path: file });
  assert.equal((await top(app)).kind, 'ask');
  await app.shot('import');
  await app.key(13);
  await app.until(s => s.events.length === 2, 'the import');

  const backup = await app.get('/api/backup');
  assert.deepEqual(Object.keys(backup).sort(), ['calendar', 'diary', 'notes', 'pets', 'version', 'widget']);
  backup.calendar.events = [];
  const back = path.join(app.dir, 'back.json');
  fs.writeFileSync(back, JSON.stringify(backup));
  await app.send('calendar-import-backup', { path: back });
  await app.key(13);
  await app.until(s => s.events.length === 0, 'the restore');
  assert.ok(fs.readdirSync(path.join(app.dir, 'backups')).length > 0, 'the old state is kept');
}));

test('widget, notes, alarms and focus', withApp({ state: { events: [event('a', today), event('b', today, { startTime: '10:00', endTime: '11:00', reminder: 0 })], tasks: [{ id: 't', title: '할 일', dueDate: today, done: false, createdAt: 'x' }] } }, async app => {
  await app.post('/api/widget', { action: 'show' });
  let w = (await app.send('widget')).widget;
  assert.equal(w.visible, true);
  if (shotPath('widget')) await app.send('widget', { command: 'capture', path: shotPath('widget') });
  await app.post('/api/widget', { action: 'configure', topmost: true, locked: true });
  w = await app.get('/api/widget');
  assert.equal(w.topmost && w.locked, true);
  await app.send('widget', { command: 'close' });
  assert.equal((await app.get('/api/widget')).visible, false);

  // A pet tells reminders by itself; the window is for when there is none.
  await app.post('/api/pets', { action: 'disable' });
  await app.send('alarm-check', { now: new Date(`${today}T10:00:30`).toISOString() });
  let about = await app.send('inspect');
  assert.equal(about.pending.length, 1);
  assert.equal(about.popupVisible, true);
  if (shotPath('alarm')) await app.send('capture-popup', { path: shotPath('alarm') });
  await app.send('alarm-ack');
  about = await app.send('inspect');
  assert.equal(about.pending.length, 0);
  assert.equal(about.popupVisible, false);

  assert.equal((await app.send('focus', { minutes: 25 })).active, true);
  assert.equal((await app.send('focus', { minutes: 0 })).active, false);
  await app.send('notes', { command: 'create' });
  assert.equal((await app.get('/api/backup')).notes.length ?? 1, 1);

  await app.send('close-window');
  assert.equal((await app.send('inspect')).visible, false);
  await app.send('show');
  assert.equal((await app.send('inspect')).visible, true);
}));

test('missed schedules move to today', withApp({ state: { events: [event('a', day(-2)), event('b', day(-1))] } }, async app => {
  assert.equal((await app.send('calendar-overdue', { do: 'open' })).count, 2);
  await app.shot('overdue');
  await app.key(KEYS.esc);
  await app.send('calendar-overdue', { do: 'move' });
  await app.until(s => s.events.every(e => e.startDate === today), 'the move');
  await app.key('Z', { ctrl: true });
  await app.until(s => s.events[0].startDate === day(-2), 'undo');
}));

test('a second start shows the first', withApp({}, async app => {
  await app.send('hide');
  const { spawnSync } = await import('node:child_process');
  const { EXE } = await import('./app.mjs');
  assert.equal(spawnSync(EXE, ['--data-dir', app.dir], { timeout: 8000 }).status, 0);
  await wait(200);
  assert.equal((await app.send('inspect')).visible, true);
  assert.equal(spawnSync(EXE, ['--data-dir', app.dir, '--control', 'show'], { timeout: 8000 }).status, 0);
}));

test('data stays after a restart', async () => {
  const app = await App.start({ state: { events: [event('a', today)] } });
  app.own = false;
  await app.stop();
  const again = await App.start({ dir: app.dir });
  again.own = true;
  try { assert.equal((await again.state()).events.length, 1); } finally { await again.stop(); }
});
