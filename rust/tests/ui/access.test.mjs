// What a screen reader finds in the window.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { day, event, withApp } from './app.mjs';

const script = fileURLToPath(new URL('./access.ps1', import.meta.url));
const today = day(0);
const read = async (app, ...more) => {
  const args = ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, '-Window', app.ready.window ?? (await app.send('inspect')).window, ...more];
  const { stdout } = await promisify(execFile)('powershell', args.map(String), { encoding: 'utf8' });
  return JSON.parse(stdout);
};
const [CELL, CHECK, SELECTED, CHECKED, OFF] = [29, 44, 2, 16, 1];

test('dates, tasks and dialogs are read and used', withApp({
  state: { events: [event('a', today)], tasks: [{ id: 't', title: '우유', dueDate: today, done: false, createdAt: 'x' }] },
}, async app => {
  const cell = await app.find(new RegExp('^Cell\\(Day'), 10);
  let parts = await read(app, '-HitX', cell.cx, '-HitY', cell.cy);
  assert.equal(parts[0].name, '펫 캘린더');
  assert.deepEqual(parts.slice(1, 4).map(p => p.name), ['일정 제목과 메모 검색', '새 할 일', '할 일 마감일']);
  const cells = parts.filter(p => p.role === CELL);
  assert.equal(cells.length % 7, 0);
  const [y, m, d] = today.split('-').map(Number);
  const now = cells.find(c => c.name.startsWith(`${y}년 ${m}월 ${d}일 `));
  assert.match(now.name, /요일, .*일정 1개, 오늘$|요일, 일정 1개, 오늘$/);
  assert.ok(now.state & SELECTED);
  assert.equal(parts.at(-1).role, cells[10].name, 'the date at that point');
  const task = parts.find(p => p.role === CHECK && p.name.startsWith('우유'));
  assert.match(task.name, /, 마감 .*, 미완료$/);
  assert.equal(task.does, '완료 표시');
  assert.ok(parts.every(p => p.name !== ''), 'every part has a name');

  await read(app, '-Do', task.name);
  await app.until(s => s.tasks[0].done, 'the check');
  const other = cells.find(c => !(c.state & SELECTED));
  await read(app, '-Do', other.name);
  assert.equal((await app.view()).dialogs.length, 0, 'choosing a date only selects it');
  assert.notEqual((await app.view()).selected, today);

  await app.click('AddEvent');
  parts = await read(app);
  assert.equal(parts[0].role, 18);
  assert.ok(parts.some(p => p.name === '어떤 일정인가요?'), parts.map(p => p.name).join());
  const nameless = parts.slice(1).filter(p => !p.name);
  assert.deepEqual(nameless, []);
  assert.ok(parts.some(p => p.role === CHECK && (p.state & (CHECKED | OFF)) !== undefined));
}));
