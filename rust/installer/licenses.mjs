// Writes LIBRARY-LICENSES.md: the license texts of the crates inside the exe.
// Run it again after adding or updating a crate: node installer/licenses.mjs
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const cargo = (...args) => execFileSync('cargo', [...args, '--offline'], { cwd: path.dirname(here), encoding: 'utf8', maxBuffer: 1 << 27 });
const { packages } = JSON.parse(cargo('metadata', '--format-version', '1'));
// Only what is linked in, not what runs while compiling.
const linked = new Set(cargo('tree', '-p', 'petcalendar', '-e', 'no-proc-macro,normal', '--prefix', 'none')
  .split(/\r?\n/).map(l => l.split(' ').slice(0, 2).join(' ').trim()).filter(Boolean));

const texts = new Map();
for (const p of packages.filter(p => p.source && linked.has(`${p.name} v${p.version}`)).sort((a, b) => a.name.localeCompare(b.name))) {
  const dir = path.dirname(p.manifest_path);
  const files = fs.readdirSync(dir).filter(f => /^(licen[sc]e|copying)/i.test(f) && fs.statSync(path.join(dir, f)).isFile());
  // One license is enough where a crate offers a choice; MIT is the shortest.
  const file = files.find(f => /mit/i.test(f)) ?? files.find(f => !/apache/i.test(f)) ?? files[0];
  if (!file) throw new Error(`${p.name} has no license file (${p.license})`);
  const text = fs.readFileSync(path.join(dir, file), 'utf8').replace(/\r/g, '').trim();
  texts.set(text, [...(texts.get(text) ?? []), `${p.name} ${p.version}`]);
}
const parts = [...texts].map(([text, names]) => `## ${names.join(', ')}\n\n${text}\n`);
fs.writeFileSync(path.join(here, 'LIBRARY-LICENSES.md'), `# Rust libraries\n\n${parts.join('\n')}`);
console.log(`${linked.size} crates, ${texts.size} texts`);
