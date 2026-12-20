// Bedrock script gate: a script's work, staged and saved by `cubit stage
// script` in a Bedrock world and judged by the Bedrock Dedicated Server.
//
// 1. The server lays a glass floor at y 150 (x 0 to 31, z 0 to 15) and
//    summons an armor stand "Old" on it.
// 2. A script sets upside-down stairs, a named chest with 7 diamonds in slot
//    4 and its copy in the next chunk, a sign, gold beside the stairs where a
//    mask finds them, a biome, an armor stand of its own, and removes "Old".
// 3. The server's Script API finds each; its saved records keep the chest's
//    name; every record reads and writes back byte for byte.
//
// With --negative the script is staged and discarded: the checks fail.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-world-script.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { biomesIn, blockInfo, gameEntities, loaded, prepare, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { cubit } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const { dir, world } = prepare(path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates'))), 'bedrock-world-script', version);
const env = { CUBIT_BACKUPS: path.join(dir, 'cubit', 'backups'), CUBIT_STAGES: path.join(dir, 'cubit', 'stages') };
const results = [];
const check = (name, ok, detail = '') => {
  results.push(ok);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const SCRIPT = `
const Y = 151;
world.set(2, Y, 2, 'oak_stairs[facing=east]');
world.setProperty(2, Y, 2, 'half', 'top');
world.set(4, Y, 2, 'chest');
world.setItem(4, Y, 2, 4, 'diamond', 7);
world.setName(4, Y, 2, 'Loot');
world.copy(4, Y, 2, 20, Y, 2);
world.set(6, Y, 2, 'oak_sign');
world.setSign(6, Y, 2, ['One', '', 'Three']);
for (const { x, y, z } of selection) if (world.is(x, y, z, 'air') && world.is(x - 1, y, z, 'oak_stairs')) world.set(x, y, z, 'gold_block');
for (let x = 0; x < 16; x += 4) for (let y = 144; y < 160; y += 4) for (let z = 0; z < 16; z += 4) world.setBiome(x, y, z, 'mushroom_fields');
for (const e of world.entities()) if (e.name === 'Old') world.removeEntity(e);
world.summon(10.5, Y, 8.5, 'armor_stand');
`;
scriptProbe(dir, world);
let s = server(dir);
await s.until(/Server started/);
await s.command('tickingarea add 0 0 0 31 0 15 gate true');
let chunks = await loaded(s, [[0, 0, 31, 15]]);
for (const c of ['fill 0 150 0 31 150 15 glass', 'fill 0 151 0 31 159 15 air', 'summon armor_stand 8.5 151 8.5 0 0 minecraft:entity_spawned "Old"']) await s.command(c, 30000);
await touch(s, chunks);
await s.stop();

const file = path.join(dir, 'script.js');
writeFileSync(file, SCRIPT);
for (const args of [['script', file, '0', '150', '0', '31', '158', '15'], [negative ? 'discard' : 'save']]) {
  const r = cubit(['stage', world, ...args], env);
  console.log(`      ${r.out.trim()}`);
  if (!r.ok) throw new Error('cubit failed');
}

s = server(dir);
await s.until(/Server started/);
chunks = await loaded(s, [[0, 0, 31, 15]]);
const at = async (...p) => blockInfo(s, p);
const [stairs, chest, copy, sign, gold] = [await at(2, 151, 2), await at(4, 151, 2), await at(20, 151, 2), await at(6, 151, 2), await at(3, 151, 2)];
const text = (v) => JSON.stringify(v);
check('Stairs, upside down', /oak_stairs/.test(text(stairs)) && /"upside_down_bit":true/.test(text(stairs)), text(stairs)?.slice(0, 200));
const diamonds = text({ 4: 'minecraft:diamond*7' });
check('The chest and its copy hold 7 diamonds in slot 4', text(chest?.at) === diamonds && text(copy?.at) === diamonds, `${text(chest?.at)} ${text(copy?.at)}`);
check('The sign reads One, an empty line, Three', sign?.sign?.front === 'One\n\nThree', text(sign?.sign));
check('Gold stands beside the stairs', /gold_block/.test(text(gold)), text(gold)?.slice(0, 120));
const told = await biomesIn(s, [4, 150, 4], [7, 151, 7]);
const biomes = text(told instanceof Map ? [...told] : told);
check('The biome is mushroom fields', /mushroom/.test(biomes), biomes.slice(0, 200));
const stands = (await gameEntities(s)).filter((e) => e.type === 'minecraft:armor_stand');
check('"Old" is gone, the script\'s stand there', stands.length === 1 && stands[0].name !== 'Old' && Math.abs(stands[0].at[0] - 10.5) < 0.1, text(stands.map((e) => [e.name, e.at])));
check('The game opens the world without repairing its database', !/repair|corrupt/i.test(s.log));
await touch(s, chunks);
await s.stop();
const records = cubit(['block-entities', world]).out.split(/\r?\n/).filter((l) => l.includes('CustomName: "Loot"')).length;
check('Saved by the game: both chests named "Loot"', records === 2, String(records));
const verified = cubit(['verify', world]).out.split(/\r?\n/).at(-1) ?? '';
check('Every record reads and writes back byte for byte', /byte for byte/i.test(verified), verified);

const failed = results.filter((ok) => !ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
process.exit((negative ? failed > 0 : failed === 0) ? 0 : 1);
