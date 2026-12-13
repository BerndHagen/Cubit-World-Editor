// Writes the number Bedrock stores each enchantment as:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.enchantment-numbers.txt
//     `<number> <enchantment> <highest level>` per line, such as
//     `9 minecraft:sharpness 5`: an item's `tag.ench` names its
//     enchantments by these numbers only.
//
// The server makes a world with the behavior pack of the gates
// (scriptProbe in tools/gate/bedrock.mjs) and puts chests on a platform;
// its script puts each enchantment the game has (EnchantmentTypes) at its
// highest level on the first item of a list that takes it, into the chests
// in turn. When the server has saved and stopped, Cubit reads the chests
// (`cubit block-at`): the number each slot's item stores is its
// enchantment's. Every enchantment must be placed, each number found once.
//
//   cargo build --release -p cubit-cli
//   node tools/registry/bedrock-enchantments.mjs [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { loaded, prepare, scriptProbe, server, serverVersion } from '../gate/bedrock.mjs';
import { repo } from '../gate/lib.mjs';

const BEDROCK = '1.26.70';
const argv = process.argv.slice(2);
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
if (!version.startsWith(BEDROCK)) throw new Error(`The table is for Bedrock ${BEDROCK}; the server is ${version}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const { dir, world } = prepare(out, 'bedrock-enchantments', version);
scriptProbe(dir, world);
const s = server(dir);
await s.until(/Server started/);
await s.command('tickingarea add 0 0 0 31 0 15 work true');
await loaded(s, [[0, 0, 31, 15]]);
const [x0, y, z] = [2, 151, 2];
await s.command(`fill 0 150 0 31 150 15 stone`, 15000);
for (let i = 0; i < 4; i++) await s.command(`setblock ${x0 + i * 2} ${y} ${z} chest`);
const from = s.log.length;
s.send(`scriptevent cubit:enchant-chests ${x0} ${y} ${z}`);
await s.until(/CUBIT enchants \d+/, 60000, from);
const told = s.log
  .slice(from)
  .split(/\r?\n/)
  .filter((l) => l.includes('CUBIT enchant {'))
  .map((l) => JSON.parse(l.slice(l.indexOf('{'))));
await s.stop();

const unplaced = told.filter((t) => t.n === null);
if (unplaced.length) throw new Error(`no item of the list takes ${unplaced.map((t) => t.id).join(', ')}`);
const byNumber = new Map();
for (let c = 0; c * 27 < told.length; c++) {
  const r = spawnSync(cubitExe, ['block-at', world, String(x0 + c * 2), String(y), String(z)], { encoding: 'utf8' });
  const data = /Its data\s+(.*)/.exec(r.stdout)?.[1] ?? '';
  // Each item: its slot and the number of its one enchantment.
  for (const m of data.matchAll(/Slot: (\d+)b[^{}]*tag: \{[^}]*?ench: \[\{id: (\d+)s, lvl: (\d+)s\}\]/g)) {
    const t = told.find((x) => x.n === c * 27 + Number(m[1]));
    if (!t) throw new Error(`chest ${c} slot ${m[1]} holds an item the script did not put there`);
    if (Number(m[3]) !== t.maxLevel) throw new Error(`${t.id}: stored at level ${m[3]}, put at ${t.maxLevel}`);
    if (byNumber.has(Number(m[2]))) throw new Error(`number ${m[2]} stored for ${byNumber.get(Number(m[2])).id} and ${t.id}`);
    byNumber.set(Number(m[2]), t);
  }
}
if (byNumber.size !== told.length) throw new Error(`${byNumber.size} numbers found for ${told.length} enchantments`);
const lines = [
  `# Bedrock ${version}: the number an item's tag.ench stores each enchantment as, and its highest level.`,
  '# Written by tools/registry/bedrock-enchantments.mjs from what the game stored.',
  ...[...byNumber].sort((a, b) => a[0] - b[0]).map(([n, t]) => `${n} ${t.id} ${t.maxLevel}`),
];
const file = path.join(repo, 'crates', 'cubit-registry', 'data', `bedrock-${BEDROCK}.enchantment-numbers.txt`);
writeFileSync(file, `${lines.join('\n')}\n`);
console.log(`${byNumber.size} enchantments; ${path.relative(repo, file)}`);
