// Chunks of a Bedrock world deleted by Cubit and made anew by the game: the
// gate for crates/cubit-bedrock/src/delete.rs and Delete chunks in the stage.
//
// The Bedrock Dedicated Server makes a world (seed 12345) and marks one
// chunk of the Overworld (x 16 to 31, z 0 to 15) with a gold block, a chest
// holding diamonds and an armor stand named "gone", one chunk of the Nether
// the same way, and the Overworld chunk east of the marked one with an
// emerald block and an armor stand named "stays". When it has saved and
// stopped, Cubit deletes the two marked chunks through a stage (`cubit
// stage <world> delete-chunks ...` and `save`):
//
// - Cubit finds no chunk at either place any more, and no entity named
//   "gone"; "stays" and the emerald block are there; `cubit verify` writes
//   every record back byte for byte and finds every chunk's list of
//   entities naming records that exist.
//
// The server opens the world again and comes near the chunks:
//
// - the game generates both anew: no gold block, no chest, no "gone" armor
//   stand, in either dimension; the emerald block and "stays" are where
//   they were;
// - the land of the new Overworld chunk is the land of the same chunk in a
//   world the server makes fresh with the same seed, every block (Cubit
//   reads both) but glow lichen, which the game does not place the same way
//   twice from one seed: two worlds it made fresh differ in it too.
//
// With --negative Cubit deletes nothing: the checks of the deletion fail.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-delete.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { mkdirSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { at3, gameEntities, loaded, prepare, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const scratch = path.join(out, 'bedrock-delete-scratch');
rmSync(scratch, { recursive: true, force: true });
mkdirSync(scratch, { recursive: true });
const env = { ...process.env, CUBIT_BACKUPS: path.join(scratch, 'backups'), CUBIT_STAGES: path.join(scratch, 'stages') };
const cubit = (args, input) => spawnSync(cubitExe, args, { encoding: 'utf8', env, input, maxBuffer: 1 << 28 });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** Has a fresh server world load and save the Overworld chunks 0 to 3 x 0 to 1 and the Nether chunks 0 to 1 x 0. */
async function generate(s) {
  for (const rule of ['domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'dofiretick false', 'randomtickspeed 0']) await s.command(`gamerule ${rule}`);
  await s.command('tickingarea add 0 0 0 63 0 31 work true');
  const chunks = await loaded(s, [[0, 0, 63, 31]]);
  await touch(s, chunks);
  await s.command('execute in nether run tickingarea add 0 0 0 31 0 15 nether true');
  for (let tries = 0; tries < 60; tries++) {
    if (!/outside/i.test(await s.command('execute in nether run testforblock 24 100 8 air', 15000, /24,100,8|outside/i))) break;
    await new Promise((r) => setTimeout(r, 2000));
  }
  for (const c of ['8 100 8', '24 100 8']) {
    await s.command(`execute in nether run setblock ${c} stone`);
    await s.command(`execute in nether run setblock ${c} air`);
  }
}

// ----- The world, marked.
const { dir, world } = prepare(out, 'bedrock-delete', version);
scriptProbe(dir, world);
let s = server(dir);
await s.until(/Server started/);
await generate(s);
const place = async (c) => {
  const a = await s.command(c, 15000);
  if (/error|unknown|syntax|cannot|invalid|unable|outside/i.test(a)) throw new Error(`the server refused ${c}: ${a}`);
};
for (const [prefix, d] of [['', 'overworld'], ['execute in nether run ', 'nether']]) {
  await place(`${prefix}setblock 20 100 8 gold_block`);
  await place(`${prefix}setblock 21 100 8 chest`);
  await place(`${prefix}replaceitem block 21 100 8 slot.container 0 diamond 5`);
  await place(`${prefix}setblock 22 99 8 glass`);
  await place(`${prefix}summon armor_stand gone 22.5 100 8.5`);
  if (d === 'overworld') {
    await place('setblock 36 100 8 emerald_block');
    await place('setblock 37 99 8 glass');
    await place('summon armor_stand stays 37.5 100 8.5');
  }
}
await new Promise((r) => setTimeout(r, 3000));
const before = await gameEntities(s);
await s.stop();
const named = (list, name, dimension) => list.filter((e) => e.type === 'minecraft:armor_stand' && e.name === name && (!dimension || e.dimension === dimension));
if (named(before, 'gone').length !== 2 || named(before, 'stays').length !== 1) throw new Error(`the game made ${named(before, 'gone').length} "gone" and ${named(before, 'stays').length} "stays" armor stands`);

// ----- Cubit deletes the marked chunks.
if (!negative) {
  for (const args of [['delete-chunks', '16', '0', '31', '15'], ['delete-chunks', '16', '0', '31', '15', 'nether'], ['save']]) {
    const r = cubit(['stage', world, ...args]);
    if (r.status !== 0) throw new Error(`cubit stage ${args.join(' ')} failed: ${r.stdout}${r.stderr}`);
    console.log(`      ${r.stdout.trim().split(/\r?\n/).pop()}`);
  }
}
const read = (list) => cubit(['block-at', world, '-'], list.join('\n')).stdout.split(/\r?\n/).filter(Boolean).map((l) => l.split('\t'));
const marks = read(['20 100 8', '20 100 8 nether', '36 100 8']);
check('Cubit finds neither marked chunk any more, and the emerald block beside them', marks[0]?.[1] === 'none' && marks[1]?.[1] === 'none' && marks[2]?.[1] === 'minecraft:emerald_block', marks.map((m) => `${m[0]} ${m[1]}`).join('; '));
const listed = cubit(['entities', world, 'all']).stdout;
check('Cubit finds no armor stand "gone", and "stays"', !/\bgone\b/.test(listed) && /\bstays\b/.test(listed), `${(listed.match(/armor_stand/g) ?? []).length} armor stands`);
const v = cubit(['verify', world]);
check('cubit verify: every record writes back byte for byte, every list names records that exist', v.status === 0, v.stdout.trim().split(/\r?\n/).pop());

// ----- The game makes them anew.
s = server(dir);
await s.until(/Server started/);
await loaded(s, [[0, 0, 63, 31]]);
for (let tries = 0; tries < 60; tries++) {
  if (!/outside/i.test(await s.command('execute in nether run testforblock 24 100 8 air', 15000, /24,100,8|outside/i))) break;
  await new Promise((r) => setTimeout(r, 2000));
}
const found = async (prefix, at, block) => /^Successfully found/i.test(await s.command(`${prefix}testforblock ${at} ${block}`, 15000, new RegExp(`${at3(...at.split(' ')).source}|outside`, 'i')));
const after = {
  gold: await found('', '20 100 8', 'gold_block'),
  chest: await found('', '21 100 8', 'chest'),
  netherGold: await found('execute in nether run ', '20 100 8', 'gold_block'),
  netherChest: await found('execute in nether run ', '21 100 8', 'chest'),
  emerald: await found('', '36 100 8', 'emerald_block'),
};
await new Promise((r) => setTimeout(r, 3000));
const entitiesAfter = await gameEntities(s);
await touch(s, new Set(['1 0']));
await s.stop();
check(
  'The game made both chunks anew: no gold block, no chest, in either dimension',
  !after.gold && !after.chest && !after.netherGold && !after.netherChest,
  JSON.stringify(after),
);
check('The emerald block beside them is where it was', after.emerald);
check(
  'No armor stand "gone" in either dimension; "stays" where it was',
  named(entitiesAfter, 'gone').length === 0 && named(entitiesAfter, 'stays').length === 1 && named(entitiesAfter, 'stays')[0].at.every((v, i) => v === [37.5, 100, 8.5][i]),
  `gone ${named(entitiesAfter, 'gone').length}, stays ${JSON.stringify(named(entitiesAfter, 'stays').map((e) => e.at))}`,
);

// ----- Its land is the land of a fresh world of the same seed.
const fresh = prepare(out, 'bedrock-delete-fresh', version);
const f = server(fresh.dir);
await f.until(/Server started/);
await generate(f);
await f.stop();
const positions = [];
for (let x = 16; x < 32; x++) for (let z = 0; z < 16; z++) for (let y = -64; y < 320; y++) positions.push(`${x} ${y} ${z}`);
const block = (w) => new Map(cubit(['block-at', w, '-'], positions.join('\n')).stdout.split(/\r?\n/).filter(Boolean).map((l) => l.split('\t')).map((p) => [p[0], p[1]]));
const anew = block(world);
const control = block(fresh.world);
// Glow lichen is not placed the same way twice from one seed (two fresh worlds differ in it too): left out, counted.
const lichen = (p) => /glow_lichen/.test(anew.get(p) ?? '') || /glow_lichen/.test(control.get(p) ?? '');
const compared = positions.filter((p) => !lichen(p));
const differing = compared.filter((p) => anew.get(p) !== control.get(p));
check(
  "The new chunk's land is the fresh world's, every block but glow lichen, which the game does not place the same way twice",
  anew.size === positions.length && differing.length === 0,
  `${compared.length - differing.length} of ${compared.length} blocks the same, ${positions.length - compared.length} with glow lichen left out; first different: ${differing.slice(0, 3).map((p) => `${p} ${anew.get(p)} / ${control.get(p)}`).join(', ') || 'none'}`,
);

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
