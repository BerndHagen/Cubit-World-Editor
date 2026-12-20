// Item stacks as older Bedrock versions stored them, brought into today's
// form (crates/cubit-bedrock/src/old_items.rs), judged by the Bedrock
// server: barrels with every item of before 1.16 in every kind its `Damage`
// told, or worn by 7, by name (from 1.6 on) and by number (before), which the server
// loads and saves. Each stack must be the item, kind and wear Cubit has for
// it. Then block entities of older forms (signs, heads, pots, spawners, a
// jukebox, a bed, a banner, a chest; --show prints what the game makes of
// them): all Cubit has for one the game must have. With --negative each is
// compared with the next one, which must fail.
//
//   cargo build --release -p cubit-bedrock --examples
//   node tools/gate/bedrock-old-items.mjs [--negative] [--keep] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';

import { loaded, prepare, server, serverVersion } from './bedrock.mjs';
import { repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const { dir, world } = prepare(path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates'))), 'bedrock-old-items', serverVersion(opt('--server')));
const example = (name, ...args) => {
  const r = spawnSync(path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? `${name}.exe` : name), args, { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(r.stderr);
  return r.stdout.trim().split(/\r?\n/);
};

const stacks = (...args) => example('old_stacks', ...args);

let s = server(dir);
await s.until(/Server started/);
await s.stop();
const sets = [['names', 100], ['numbers', 104]];
for (const [set, cx] of sets) console.log(`${set}: ${stacks('write', world, set, String(cx), '0').at(-1)}`);
example('old_block_entities', 'write', world, '108', '0');
s = server(dir);
await s.until(/Server started/);
for (const [set, cx] of [...sets, ['entities', 108]]) s.send(`tickingarea add ${cx * 16} 0 0 ${cx * 16 + 15} 0 15 ${set}`);
await loaded(s, [...sets, ['entities', 108]].map(([, cx]) => [cx * 16, 0, cx * 16 + 15, 15]));
for (const cx of [100, 104, 108]) for (const block of ['stone', 'air']) await s.command(`setblock ${cx * 16} 200 0 ${block}`);
await s.stop();
let failed = false;
for (const [set, cx] of sets) {
  // 1.26.71 makes glowstone dust of the number of a mob's head (397) and an oak boat of every boat's (333). Cubit has
  // what they were.
  const lost = (l) => !negative && /\{id: (397|333)s/.test(l) && /is minecraft:(glowstone_dust|oak_boat) /.test(l);
  const lines = stacks('read', world, set, String(cx), '0', ...(negative ? ['shifted'] : [])).filter((l) => !lost(l));
  const [same, all] = /^(\d+) of (\d+)/.exec(lines.at(-1)).slice(1).map(Number);
  const ok = negative ? same < all / 2 : lines.length === 1;
  failed ||= !ok;
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${set}: ${lines.at(-1)}`);
  if (!negative) for (const l of lines.slice(0, -1)) console.log(`        ${l}`);
}
const entities = example('old_block_entities', argv.includes('--show') ? 'read' : negative ? 'negative' : 'compare', world, '108', '0');
const fine = negative ? !/ 0 differences/.test(entities.at(-1)) : / 0 differences/.test(entities.at(-1));
failed ||= !fine;
console.log(`${fine ? 'PASS' : 'FAIL'}  block entities: ${entities.at(-1)}`);
for (const l of negative ? [] : entities.slice(0, -1)) console.log(`        ${l}`);
process.exitCode = failed ? 1 : 0;
