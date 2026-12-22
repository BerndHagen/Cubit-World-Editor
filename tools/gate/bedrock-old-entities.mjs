// Mobs of a Bedrock world from before 1.8, which its records tell by number
// (crates/cubit-bedrock/src/old_entities.rs), named by the Bedrock server.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-old-entities.mjs <world> [--places <n>] [--negative] [--out <folder>] [--server <version>]
//
// The server loads a copy of the world, in ten places of 4 x 4 chunks
// chosen for the most kinds (`--places 40` takes four times as long), and saves what stands there in today's form,
// by name: each entity, found again by its unique id, must have the name
// Cubit read from its number. The world itself is only read. A kind the
// server did away with or did not save is listed, not judged.
//
// With --negative each is compared with the kind of another: none may match.
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { cpSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { loaded, prepare, server, serverVersion } from './bedrock.mjs';
import { cubit } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const world = argv.find((a, i) => !a.startsWith('--') && !['--out', '--server', '--places'].includes(argv[i - 1]));
if (!world) throw new Error('usage: bedrock-old-entities.mjs <world> [--places <n>] [--negative] [--out <folder>] [--server <version>]');
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const B = prepare(out, 'bedrock-old-entities', serverVersion(opt('--server')));
rmSync(B.world, { recursive: true, force: true });
cpSync(world, B.world, { recursive: true });

const AREA = 64;
const PLACES = Number(opt('--places', 10));
/** The Overworld's entities: kind, place, unique id, and whether by number. */
const entities = () =>
  cubit(['entities', B.world])
    .out.split(/\r?\n/)
    .map((l) => l.split('\t'))
    .filter((f) => f.length > 6)
    .map((f) => ({ kind: f[1], at: f[2].split(' ').map(Number), id: f[3], old: / old form$/.test(f[6]) }));

const before = entities().filter((e) => e.old && e.kind !== '(no identifier)');
if (!before.length) throw new Error('no entity of that world is told by number');
const places = new Map();
for (const e of before) {
  const corner = [e.at[0], e.at[2]].map((v) => Math.floor(v / AREA) * AREA);
  if (!places.has(`${corner}`)) places.set(`${corner}`, { corner, kinds: new Set() });
  places.get(`${corner}`).kinds.add(e.kind);
}
// The place with the most kinds not seen yet, again and again.
const seen = new Set();
const picked = [];
const left = [...places.values()];
while (left.length && picked.length < PLACES) {
  const worth = (p) => [...p.kinds].filter((k) => !seen.has(k)).length * 100 + p.kinds.size;
  left.sort((a, b) => worth(b) - worth(a));
  const best = left.shift();
  picked.push(best.corner);
  for (const k of best.kinds) seen.add(k);
}
console.log(`${before.length} entities by number, ${new Set(before.map((e) => e.kind)).size} kinds; ${picked.length} places`);

const s = server(B.dir);
await s.until(/Server started/, 300000);
await s.command('gamerule domobspawning false');
await s.command('difficulty easy');
for (let i = 0; i < picked.length; i += 10) {
  const areas = picked.slice(i, i + 10).map(([x, z]) => [x, z, x + AREA - 1, z + AREA - 1]);
  areas.forEach(([x1, z1, x2, z2], n) => s.send(`tickingarea add ${x1} 0 ${z1} ${x2} 0 ${z2} a${n}`));
  // It saves a chunk only once something in it changed.
  for (const c of await loaded(s, areas)) {
    const [x, z] = c.split(' ').map(Number);
    await s.command(`setblock ${x * 16 + 7} 254 ${z * 16 + 7} glass`);
  }
  await s.command('tickingarea remove_all');
}
await s.stop();

const after = new Map(entities().filter((e) => !e.old).map((e) => [e.id, e.kind]));
const told = before.filter((e) => after.has(e.id));
const read = (e, i) => (negative ? told.slice(i).concat(told).find((o) => o.kind !== e.kind)?.kind : e.kind);
const other = new Map();
const same = new Set();
told.forEach((e, i) => {
  const kind = read(e, i);
  if (kind === after.get(e.id)) same.add(kind);
  else other.set(`${kind} is ${after.get(e.id)}`, (other.get(`${kind} is ${after.get(e.id)}`) ?? 0) + 1);
});
const wrong = [...other.values()].reduce((a, n) => a + n, 0);
console.log(`${told.length} saved by name, ${told.length - wrong} of them as Cubit read them, ${same.size} kinds`);
for (const [what, n] of [...other].slice(0, 12)) console.log(`  ${n}  ${what}`);
const unseen = [...new Set(before.map((e) => e.kind))].filter((k) => !told.some((e) => e.kind === k));
if (unseen.length) console.log(`not saved by the server, so not judged: ${unseen.join(' ')}`);
const ok = told.length > 0 && (negative ? wrong === told.length : wrong === 0);
console.log(`${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'}`);
process.exitCode = ok ? 0 : 1;
