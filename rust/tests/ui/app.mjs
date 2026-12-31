// Starts the Rust app with a data folder of its own and drives it through `--automation`.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
export const EXE = process.env.PETCALENDAR_EXE ?? path.join(here, '../../target/quick/PetCalendar.exe');
export const KEYS = { tab: 9, enter: 13, esc: 27, space: 32, pageUp: 33, pageDown: 34, left: 37, up: 38, right: 39, down: 40, slash: 191 };
export const wait = ms => new Promise(done => setTimeout(done, ms));

export const day = add => {
  const d = new Date();
  d.setDate(d.getDate() + add);
  return [d.getFullYear(), d.getMonth() + 1, d.getDate()].map(n => String(n).padStart(2, '0')).join('-');
};
export const event = (id, start, more = {}) => ({
  id, title: `일정 ${id}`, startDate: start, endDate: start, startTime: '', endTime: '', category: 'work', note: '', repeat: 'none',
  repeatUntil: '', reminder: null, pinned: false, pinnedDate: '', completedDates: [], excludedDates: [], ...more,
});

// A test that fails half way must not leave its app open.
const running = new Set();
process.on('exit', () => running.forEach(child => child.kill()));

export class App {
  /** `files` maps names in the data folder to their contents. */
  static async start({ files = {}, state, args = [], dir, scale = 1, tour = false } = {}) {
    const app = new App();
    app.dir = dir ?? fs.mkdtempSync(path.join(os.tmpdir(), 'petcalendar-ui-'));
    app.own = !dir;
    if (!tour && !dir) files = { 'ui-state.json': { quickTourDone: true, hotkeyMoved: true, ...files['ui-state.json'] }, ...Object.fromEntries(Object.entries(files).filter(([k]) => k !== 'ui-state.json')) };
    for (const [name, value] of Object.entries(files)) fs.writeFileSync(path.join(app.dir, name), typeof value === 'string' ? value : JSON.stringify(value));
    app.child = spawn(EXE, ['--automation', '--data-dir', app.dir, '--scale', String(scale), ...args], { stdio: ['pipe', 'pipe', 'inherit'] });
    running.add(app.child);
    app.child.once('exit', () => running.delete(app.child));
    app.waiting = new Map();
    app.next = 0;
    app.exited = new Promise(done => app.child.once('exit', done));
    const ready = new Promise((done, fail) => {
      readline.createInterface({ input: app.child.stdout }).on('line', line => {
        const m = JSON.parse(line);
        if (m.kind === 'ready') return done(m);
        if (m.kind === 'fatal') return fail(new Error(m.error));
        app.waiting.get(m.id)?.(m);
        app.waiting.delete(m.id);
      });
      app.child.once('exit', code => fail(new Error(`the app ended (${code})`)));
    });
    app.ready = await ready;
    if (state) {
      const now = await app.get('/api/state');
      await app.put({ ...now, ...state, settings: { ...now.settings, ...state.settings } });
    }
    return app;
  }

  send(action, body = {}) {
    const id = ++this.next;
    return new Promise((done, fail) => {
      const timer = setTimeout(() => fail(new Error(`${action} got no answer`)), 15000);
      this.waiting.set(id, m => { clearTimeout(timer); m.ok ? done(m) : fail(new Error(m.error)); });
      this.child.stdin.write(JSON.stringify({ id, action, ...body }) + '\n');
    });
  }
  async api(method, url, body) {
    return this.send('api', { method, path: url, body, marker: '1' });
  }
  async get(url) { return (await this.api('GET', url)).body; }
  async post(url, body) {
    const r = await this.api('POST', url, body);
    if (r.status !== 200) throw new Error(r.body?.error ?? r.status);
    return r.body;
  }
  async put(state) {
    const r = await this.api('PUT', '/api/state', state);
    if (r.status !== 200) throw new Error(r.body.error);
    return r.body;
  }
  state() { return this.get('/api/state'); }
  async view() { return (await this.send('calendar-state')).calendar; }

  /** The middle of the first target whose name matches. */
  async find(name, at = 0) {
    const file = path.join(this.dir, 'shot.png');
    await this.send('capture', { path: file }); // paints, so the targets are current
    const { targets } = await this.view();
    const found = targets.filter(t => (name instanceof RegExp ? name.test(t.action) : t.action === name));
    const t = found.at(at);
    if (!t) throw new Error(`no ${name} among ${targets.length} targets`);
    return { ...t, cx: Math.round(t.x + t.width / 2), cy: Math.round(t.y + t.height / 2) };
  }
  async has(name) { return this.find(name).then(() => true, () => false); }
  pointer(what, x, y, more) { return this.send('pointer', { do: what, x, y, ...more }); }
  async clickAt(x, y) { await this.pointer('move', x, y); await this.pointer('down', x, y); await this.pointer('up', x, y); }
  async click(name, at) { const t = await this.find(name, at); await this.clickAt(t.cx, t.cy); }
  async drag(from, to) {
    await this.pointer('down', from.cx, from.cy);
    for (let i = 1; i <= 4; i++) await this.pointer('move', Math.round(from.cx + (to.cx - from.cx) * i / 4), Math.round(from.cy + (to.cy - from.cy) * i / 4));
    if (to.shot) await this.shot(to.shot);
    await this.pointer('up', to.cx, to.cy);
  }
  key(key, mods = {}) { return this.send('key', { key: typeof key === 'string' ? key.toUpperCase().charCodeAt(0) : key, ...mods }); }
  type(text) { return this.send('type', { text }); }
  async shot(name) {
    if (process.env.SHOTS) await this.send('capture', { path: path.join(process.env.SHOTS, `${name}.png`) });
  }
  /** Waits until `test` of the saved state is true. */
  async until(test, what = 'the change') {
    for (let i = 0; i < 100; i++) {
      const state = await this.state();
      if (test(state)) return state;
      await wait(30);
    }
    throw new Error(`${what} did not happen`);
  }
  async stop() {
    if (this.child.exitCode === null) {
      this.child.stdin.end();
      await Promise.race([this.exited, wait(5000).then(() => this.child.kill())]);
      await this.exited;
    }
    if (this.own) fs.rmSync(this.dir, { recursive: true, force: true });
  }
}

/** Runs `work` with an app that is always closed again. */
export const withApp = (options, work) => async () => {
  const app = await App.start(options);
  try { await work(app); } finally { await app.stop(); }
};
