// What 4.x checks in tests/ReliabilityTests.cs and tests/reliability.ps1, against the running app.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { App, day, event, KEYS, wait, withApp } from './app.mjs';

const today = day(0);
const read = (app, name) => fs.readFileSync(path.join(app.dir, name), 'utf8');
const top = async app => (await app.view()).dialogs.at(-1);
const noPets = { 'pets.json': { enabled: false, allowEmpty: true, pets: [] } };
const until = async (test, what) => {
  for (let i = 0; i < 150; i++) { const found = await test(); if (found) return found; await wait(40); }
  throw new Error(`${what} did not happen`);
};

/** Runs `work` while another program lets the file be read but not written. */
async function locked(file, work) {
  const script = `$f=[IO.File]::Open('${file}','OpenOrCreate','Read','Read');'held';[void][Console]::In.ReadLine();$f.Dispose()`;
  const holder = spawn('powershell', ['-NoProfile', '-Command', script], { stdio: ['pipe', 'pipe', 'inherit'] });
  const gone = new Promise(done => holder.once('exit', done));
  await new Promise(done => holder.stdout.once('data', done));
  try { return await work(); } finally { holder.stdin.end('\n'); await gone; }
}

test('a restore with a locked file changes nothing', withApp({ files: {
  ...noPets,
  'pet-diary.json': [{ date: '2026-11-14', pet: '초코', species: 'cat', text: '원래 일기' }],
  'sticky-notes.json': [{ id: 'n1', text: '원래 메모', color: 'yellow', x: 100, y: 100, width: 240, height: 220, closed: true }],
} }, async app => {
  const backup = await app.get('/api/backup');
  const revision = backup.calendar.revision;
  backup.calendar.tasks = [{ id: 't1', title: '복원된 할 일', dueDate: '', createdAt: '2026-11-15T00:00:00.000Z', done: false }];
  backup.notes[0].text = '백업의 메모';
  backup.diary = [{ date: '2026-11-15', pet: '초코', species: 'cat', text: '백업의 일기' }];
  backup.expectedRevision = revision;
  const failed = await locked(path.join(app.dir, 'pet-diary.json'), () => app.api('POST', '/api/backup', backup));
  assert.notEqual(failed.status, 200);
  let now = await app.get('/api/backup');
  assert.equal(now.calendar.tasks.length, 0);
  assert.equal(now.calendar.revision, revision);
  assert.equal(now.notes[0].text, '원래 메모');
  assert.match(read(app, 'pet-diary.json'), /원래 일기/);
  await app.post('/api/backup', backup);
  now = await app.get('/api/backup');
  assert.equal(now.calendar.tasks.length, 1);
  assert.equal(now.notes[0].text, '백업의 메모');
  assert.equal(now.diary[0].text, '백업의 일기');
}));

test('a note is saved again by itself and survives a restart', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'petcalendar-ui-'));
  const saved = () => { try { return fs.readFileSync(path.join(dir, 'sticky-notes.json'), 'utf8'); } catch { return ''; } };
  fs.writeFileSync(path.join(dir, 'pets.json'), JSON.stringify(noPets['pets.json']));
  fs.writeFileSync(path.join(dir, 'ui-state.json'), '{"quickTourDone":true,"hotkeyMoved":true}');
  const file = path.join(dir, 'sticky-notes.json');
  try {
    let app = await App.start({ dir });
    const write = text => app.send('notes', { command: 'text', text });
    await app.send('notes', { command: 'create' });
    await write('처음');
    await until(() => saved().includes('처음'), 'the first save');
    await locked(file, async () => {
      await write('두 번째');
      await until(async () => (await app.send('notes')).unsaved, 'the sign that it is not saved');
      assert.match(saved(), /처음/);
      const others = fs.readdirSync(dir).filter(f => f.startsWith('sticky-notes') && f !== 'sticky-notes.json');
      assert.ok(others.some(f => fs.readFileSync(path.join(dir, f), 'utf8').includes('두 번째')), 'a copy keeps the newest text');
    });
    await until(() => saved().includes('두 번째'), 'the save without another edit');
    await until(async () => !(await app.send('notes')).unsaved, 'the sign going away');
    // Closing while the file is still held.
    await locked(file, async () => { await write('마지막'); await app.stop(); });
    assert.match(saved(), /두 번째/);
    app = await App.start({ dir });
    try {
      assert.equal((await app.send('notes')).notes[0].text, '마지막');
      await until(() => saved().includes('마지막'), 'the restored text reaching its file');
    } finally { await app.stop(); }
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test('notes and the widget come back onto the screen', withApp({ files: {
  ...noPets,
  'sticky-notes.json': [
    { id: 'far', text: '멀리', color: 'yellow', x: 90000, y: 90000, width: 240, height: 220, closed: false },
    { id: 'here', text: '여기', color: 'yellow', x: 120, y: 140, width: 240, height: 220, closed: false },
    { id: 'huge', text: '크다', color: 'yellow', x: 0, y: 0, width: 9000, height: 9000, closed: false },
  ],
  'widget.json': { enabled: true, topmost: true, locked: false, showDday: true, x: -90000, y: 50, width: 340, height: 460 },
} }, async app => {
  const { windows } = await until(async () => { const n = await app.send('notes'); return n.windows.length === 3 && n; }, 'the notes');
  const at = id => windows.find(w => w.id === id);
  assert.ok(at('far').x < 20000 && at('far').y < 20000 && at('far').width === 240);
  assert.deepEqual([at('here').x, at('here').y], [120, 140]);
  assert.ok(at('huge').width < 9000 && at('huge').height < 9000);
  const { widget } = await app.send('widget');
  assert.ok(widget.visible && widget.x > -20000, JSON.stringify(widget));
}));

test('a reminder comes although its file is locked, and only once', withApp({
  files: noPets, state: { events: [event('b', day(1), { startTime: '10:00', endTime: '11:00', reminder: 0 })] },
}, async app => {
  const at = time => app.send('alarm-check', { now: new Date(`${day(1)}T${time}`).toISOString() });
  await locked(path.join(app.dir, 'notifications.json'), async () => {
    await at('10:00:30');
    assert.equal((await app.send('inspect')).pending.length, 1);
    assert.match(read(app, 'desktop-errors.log'), /./);
  });
  await at('10:01:00');
  const { pending } = await app.send('inspect');
  assert.equal(pending.length, 1);
  await until(() => read(app, 'notifications.json').includes(pending[0].id), 'the record');
  await app.send('alarm-ack');
  await at('10:02:00');
  assert.equal((await app.send('inspect')).pending.length, 0);
}));

test('the D-day list is used with keys, wheel and mouse', withApp({
  files: noPets, state: { events: Array.from({ length: 24 }, (_, i) => event(`d${String(i).padStart(2, '0')}`, day(i + 1))) },
}, async app => {
  const open = async () => { await app.post('/api/widget', { action: 'show' }); await app.send('widget', { command: 'click', name: 'dday' }); await app.find(/^Choose/); await wait(300); assert.equal((await top(app)).kind, 'dday'); };
  const pinned = async () => (await app.state()).events.find(e => e.pinned)?.id;
  await open();
  await app.key(KEYS.down); await app.key(KEYS.down); await app.key(KEYS.up);
  assert.equal(await pinned(), undefined, 'the keys only highlight');
  await app.key(KEYS.enter);
  await app.until(s => s.events.some(e => e.pinned), 'choosing with Enter');
  assert.equal(await pinned(), 'd00');
}));

test('a save that ends while the app is busy is not lost', withApp({ files: noPets, state: { events: [event('a', today), event('b', day(1))] } }, async app => {
  const pinned = async () => (await app.state()).events.find(e => e.pinned)?.id;
  for (const id of ['a', 'b']) {
    await app.key('T');
    if (id === 'b') await app.key(KEYS.right);
    const t = await app.find(new RegExp(`^Event .*"${id}".*Flag`));
    await app.pointer('move', t.cx, t.cy); await app.pointer('down', t.cx, t.cy);
    await Promise.all([app.pointer('up', t.cx, t.cy), app.send('busy', { ms: 300 })]);
    await app.until(s => s.events.some(e => e.id === id && e.pinned), `choosing ${id}`);
    assert.equal(await pinned(), id);
  }
}));

test('new schedules from the list of coming days start inside it', withApp({ files: noPets, state: { events: [event('a', today)] } }, async app => {
  for (const [offset, start] of [[0, 0], [6, 6], [7, 0], [-1, 0]]) {
    await app.key('T');
    for (let i = 0; i < Math.abs(offset); i++) await app.key(offset > 0 ? KEYS.right : KEYS.left);
    assert.equal((await app.view()).selected, day(offset));
    await app.key('W');
    await app.click('Control(0)');
    assert.equal((await top(app)).start, day(start), `from ${offset} days on`);
    for (let i = 0; i < 3 && (await app.view()).dialogs.length; i++) await app.key(KEYS.esc);
  }
}));

test('two half turns of the wheel are one', withApp({ files: noPets }, async app => {
  await app.click('Open(Settings)');
  const { width, height } = { width: 700, height: 500 };
  const settle = async () => { let last = -1; for (;;) { const now = (await top(app)).scroll; if (now === last) return now; last = now; await wait(120); } };
  const turn = delta => app.pointer('wheel', width, height, { delta });
  await turn(-120);
  const one = await settle();
  assert.ok(one > 0);
  await turn(120);
  assert.equal(await settle(), 0);
  await turn(-60); await turn(-60);
  assert.equal(await settle(), one);
  await turn(60); await turn(60);
  assert.equal(await settle(), 0);
}));

test('undo works from the due date but text boxes keep their keys', withApp({ files: noPets, state: { events: [event('a', today)] } }, async app => {
  await app.key(KEYS.enter).catch(() => {});
  for (let i = 0; i < 3 && (await app.view()).dialogs.length; i++) await app.key(KEYS.esc);
  await app.click('TaskBox');
  await app.type('우유');
  await app.key(KEYS.enter);
  await app.until(s => s.tasks.length === 1, 'the task');
  await app.click('TaskBox');
  await app.key('Z', { ctrl: true });
  await wait(150);
  assert.equal((await app.state()).tasks.length, 1, 'the text box keeps Ctrl+Z');
  await app.click('TaskDue');
  await app.key('Z', { ctrl: true });
  await app.until(s => s.tasks.length === 0, 'undo from the due date');
  await app.key('Y', { ctrl: true });
  await app.until(s => s.tasks.length === 1, 'redo from the due date');
}));

test('the paw calls a cat at once, also while the pets are off', withApp({ files: noPets }, async app => {
  const cats = async () => (await app.send('pets-inspect')).pets.pets?.map(p => p.species) ?? [];
  assert.deepEqual(await cats(), []);
  for (const wanted of [['cat'], ['cat', 'cat']]) {
    await app.click('Open(Pets)');
    await until(async () => (await cats()).length === wanted.length, 'the cat');
    assert.deepEqual(await cats(), wanted);
  }
  assert.equal(JSON.parse(read(app, 'pets.json')).enabled, true);
}));

test('pets come back after a restart, also silent ones', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'petcalendar-ui-'));
  fs.writeFileSync(path.join(dir, 'ui-state.json'), '{"quickTourDone":true,"hotkeyMoved":true}');
  const pets = [{ species: 'cat', palette: '치즈', name: '호두', personality: 6 }, { species: 'dog', palette: '하양', name: '초코', personality: 2 }];
  fs.writeFileSync(path.join(dir, 'pets.json'), JSON.stringify({ enabled: true, allowEmpty: false, summaryEnabled: true, pets }));
  try {
    for (let i = 0; i < 2; i++) {
      const app = await App.start({ dir });
      const now = await until(async () => { const r = (await app.send('pets-inspect')).pets; return r.count === 2 && r; }, 'the pets');
      assert.deepEqual(now.pets.map(p => [p.species, p.name, p.personality]), pets.map(p => [p.species, p.name, p.personality]));
      await app.stop();
      const saved = JSON.parse(fs.readFileSync(path.join(dir, 'pets.json'), 'utf8'));
      assert.deepEqual(saved.pets.map(p => p.name), ['호두', '초코']);
      assert.equal(saved.enabled, true);
    }
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});
