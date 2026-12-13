// Entities of a Bedrock world copied, moved and cut through a stage, as the
// app edits them, saved, and judged by the game: the gate for
// crates/cubit-bedrock/src/entity_edit.rs and the stage's Bedrock entities.
//
// The Bedrock Dedicated Server makes a world with the behavior pack of the
// gates (gameEntities in bedrock.mjs lists every entity: kind, id, place,
// rotation, name tag, what it rides, what its inventory holds) and puts on a
// glass platform: A, an armor stand turned 30 degrees and a chest minecart
// on a rail with 5 diamonds; B, an armor stand and a boat; C, an armor
// stand; D, a pig in a glass cell with a zombie riding it; E, an armor
// stand in the Nether. Then, through the app's native module
// (bedrock-entity-edit-run.mjs): A copied and pasted a quarter turn
// clockwise, B moved 10 south, C cut, D copied 26 south, E moved 8 east, and
// Save. The game, loading the world:
//
// - opens it without repairing its database;
// - has A's entities where they were, with their ids, and their copies
//   where the quarter turn puts them, the stand turned 90 degrees more, the
//   minecart with its 5 diamonds;
// - has B's entities 10 south, with new ids, and not where they were;
//   C's stand no more; E's 8 east, in the Nether;
// - has the zombie's copy riding the pig's copy, and the zombie still
//   riding its own pig;
// - gives every entity an id of its own, the copies' with the high half
//   the world start count Cubit took (-2), and the stand it makes after
//   loading -3: no id Cubit gave can come again.
//
// When the server has saved and stopped, Cubit reads every entity as the
// game lists it, and `cubit verify` writes every record back byte for byte.
//
// With --negative the edits are discarded: the checks of what they did fail.
//
//   cargo build --release -p cubit-cli; (cd app; npm run native)
//   node tools/gate/bedrock-entity-edit.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { gameEntities, loaded, prepare, scriptProbe, server, serverVersion } from './bedrock.mjs';
import { nativeModule, repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const { dir, world } = prepare(out, 'bedrock-entity-edit', version);

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const f = Math.fround;
const named = (list, name) => list.filter((e) => e.name === name);
const highHalf = (id) => Number(BigInt.asIntN(64, BigInt(id)) >> 32n);
const yawSame = (a, b) => Math.abs((((a - b) % 360) + 540) % 360 - 180) < 1e-3;
const near = (e, at) => e.at.every((v, i) => Math.abs(v - at[i]) < 1e-3);

// ----- 1. The server makes the world and its entities.
scriptProbe(dir, world);
let s = server(dir);
await s.until(/Server started/);
for (const rule of ['randomtickspeed 0', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false', 'doinsomnia false', 'dofiretick false']) await s.command(`gamerule ${rule}`);
await s.command('time set 18000');
for (const d of ['overworld', 'nether']) {
  const run = (c) => (d === 'overworld' ? c : `execute in ${d} run ${c}`);
  await s.command(run(`tickingarea add 0 0 0 63 0 47 gate_${d} true`));
}
await loaded(s, [[0, 0, 63, 47]]);
const setup = [
  ...['overworld', 'nether'].flatMap((d) => {
    const run = (c) => (d === 'overworld' ? c : `execute in ${d} run ${c}`);
    // The Nether ends at y 127: its platform is at y 100.
    const y = d === 'overworld' ? 150 : 100;
    return [run(`fill 0 ${y} 0 63 ${y} 47 glass`), run(`fill 0 ${y + 1} 0 63 ${y + 10} 47 air`)];
  }),
  'summon armor_stand 4.5 151 4.5 30 0 minecraft:entity_spawned "Copy me"',
  'setblock 6 151 4 rail',
  'summon chest_minecart 6.5 151 4.5',
  'replaceitem entity @e[type=chest_minecart] slot.inventory 0 diamond 5',
  'summon armor_stand 20.5 151 4.5 60 0 minecraft:entity_spawned "Move me"',
  'summon boat 22.5 151 4.5 0 0',
  'summon armor_stand 36.5 151 4.5 0 0 minecraft:entity_spawned "Cut me"',
  'fill 51 151 3 53 153 5 glass',
  'fill 52 151 4 52 153 4 air',
  'summon pig 52.5 151 4.5 0 0 minecraft:entity_spawned "Pig"',
  'summon zombie 52.5 151 4.5 0 0 minecraft:as_baby "Rider"',
  'ride @e[type=zombie,name=Rider] start_riding @e[type=pig,name=Pig] teleport_rider',
  'execute in nether run summon armor_stand 4.5 101 4.5 0 0 minecraft:entity_spawned "Nether"',
];
for (const c of setup) {
  // The Nether's ticking area loads on its own time: a command there waits for it, at most a minute.
  let answer = await s.command(c, 30000);
  for (let tries = 0; /outside of the world/i.test(answer) && tries < 30; tries++) {
    await sleep(2000);
    answer = await s.command(c, 30000);
  }
  if (/error|unknown|syntax|cannot|invalid|unable/i.test(answer)) throw new Error(`the server refused ${c}: ${answer}`);
}
await s.command('effect @e slowness 100000 255 true');
await sleep(4000);
const before = await gameEntities(s);
await s.stop();
const one = (list, name) => {
  const found = named(list, name);
  if (found.length !== 1) throw new Error(`the game has ${found.length} entities named ${name}, not 1`);
  return found[0];
};
const [copyStand, moveStand, cutStand, pig, rider, netherStand] = ['Copy me', 'Move me', 'Cut me', 'Pig', 'Rider', 'Nether'].map((n) => one(before, n));
const cart = before.find((e) => e.type === 'minecraft:chest_minecart');
const boat = before.find((e) => e.type === 'minecraft:boat');
check('The server made the entities, the zombie riding the pig and the minecart holding 5 diamonds', rider.rides === pig.id && cart?.items.join() === 'minecraft:diamond*5' && !!boat, `${before.length} entities`);

// ----- 2. Cubit edits them, through the app's native module, in a process of its own.
const edit = spawnSync(process.execPath, [path.join(path.dirname(fileURLToPath(import.meta.url)), 'bedrock-entity-edit-run.mjs'), nativeModule, world, ...(negative ? ['--negative'] : [])], { encoding: 'utf8' });
process.stdout.write(edit.stdout);
if (edit.status !== 0) throw new Error(`the edit failed: ${edit.stderr}`);

// ----- 3. The game loads the world.
const dbFiles = () => spawnSync(process.platform === 'win32' ? 'cmd' : 'ls', process.platform === 'win32' ? ['/c', 'dir', '/b', path.join(world, 'db')] : [path.join(world, 'db')], { encoding: 'utf8' }).stdout;
s = server(dir);
await s.until(/Server started/);
await loaded(s, [[0, 0, 63, 47]]);
await sleep(3000);
const after = await gameEntities(s);
check('The game opens the world without repairing its database', !/repair|corrupt/i.test(s.log) && !/lost/i.test(dbFiles()), 'no repair in its log');

// A: the originals stay; their copies inside the turned box (the copied box x 2..7, z 3..6, turned a quarter, is x 2..5, z 20..25).
const copiesOf = (e) => after.filter((a) => a.type === e.type && a.name === e.name && a.id !== e.id);
const stayed = (e) => after.some((a) => a.id === e.id && near(a, e.at));
const standCopy = copiesOf(copyStand)[0];
const cartCopy = copiesOf(cart)[0];
check('A: the armor stand and the minecart stay where they were, with their ids', stayed(copyStand) && stayed(cart));
check(
  "A: the stand's copy stands where the quarter turn puts it, turned 90 degrees more",
  copiesOf(copyStand).length === 1 && !!standCopy && standCopy.at[2] >= 20 && standCopy.at[2] <= 26 && standCopy.at[0] >= 2 && standCopy.at[0] <= 6 && yawSame(standCopy.rotation[0], copyStand.rotation[0] + 90) && f(standCopy.at[1]) === f(copyStand.at[1]),
  standCopy ? `at ${standCopy.at.join(' ')}, yaw ${standCopy.rotation[0]} (was ${copyStand.rotation[0]} at ${copyStand.at.join(' ')})` : 'no copy',
);
check("A: the minecart's copy holds its 5 diamonds", copiesOf(cart).length === 1 && cartCopy?.items.join() === 'minecraft:diamond*5' && cart && after.find((a) => a.id === cart.id)?.items.join() === 'minecraft:diamond*5', cartCopy ? `${cartCopy.items.join(', ')} at ${cartCopy.at.join(' ')}` : 'no copy');

// B: moved 10 south, with new ids.
const movedTo = (e) => after.filter((a) => a.type === e.type && a.name === e.name && f(a.at[0]) === f(e.at[0]) && f(a.at[1]) === f(e.at[1]) && f(a.at[2]) === f(e.at[2] + 10));
check(
  'B: the stand and the boat are 10 south, each its float position, with new ids, and gone from where they were',
  movedTo(moveStand).length === 1 && movedTo(boat).length === 1 && !after.some((a) => a.id === moveStand.id || a.id === boat.id) && yawSame(movedTo(moveStand)[0].rotation[0], moveStand.rotation[0]),
  `${movedTo(moveStand).length} stand, ${movedTo(boat).length} boat`,
);
check('C: the cut stand is gone', !after.some((a) => a.name === 'Cut me'));
const netherMoved = after.filter((a) => a.name === 'Nether' && a.dimension === 'nether' && f(a.at[0]) === f(netherStand.at[0] + 8));
check('E: the Nether stand is 8 east, in the Nether', netherMoved.length === 1 && !after.some((a) => a.id === netherStand.id), netherMoved[0] ? netherMoved[0].at.join(' ') : 'not there');

// D: the riders.
const pigCopy = copiesOf(pig)[0];
const riderCopy = copiesOf(rider)[0];
check(
  "D: the zombie's copy rides the pig's copy, and the zombie still rides its pig",
  !!pigCopy && !!riderCopy && riderCopy.rides === pigCopy.id && after.find((a) => a.id === rider.id)?.rides === pig.id,
  pigCopy && riderCopy ? `copy rides ${riderCopy.rides}, pig copy ${pigCopy.id}` : 'no copies',
);

// Ids.
const ids = after.map((e) => e.id);
const newIds = ids.filter((id) => !before.some((b) => b.id === id));
// A's 2 copies, B's 2 moved, D's 2 copies, E's 1 moved.
check('Every entity has an id of its own; the 7 copies and moved ones have the high half -2, the world start count Cubit took', new Set(ids).size === ids.length && newIds.length === 7 && newIds.every((id) => highHalf(id) === -2), `${newIds.length} new: ${[...new Set(newIds.map(highHalf))].join(' ')}`);
const made = await s.command('summon armor_stand 60.5 151 40.5 0 0 minecraft:entity_spawned "After"', 15000);
await sleep(1000);
const last = (await gameEntities(s)).find((e) => e.name === 'After');
check("The stand the game makes after loading has the high half -3: the game's next start count", /successfully/i.test(made) && !!last && highHalf(last.id) === -3 && !ids.includes(last.id), last ? last.id : made);
const final = await gameEntities(s);
await s.stop();

// ----- 4. Cubit reads the world the game saved.
const r = spawnSync(cubitExe, ['entities', world, 'all'], { encoding: 'utf8', maxBuffer: 1 << 26 });
const read = r.stdout.split(/\r?\n/).filter(Boolean).map((l) => {
  const [dimension, type, at, id] = l.split('\t');
  return { dimension, type, at: at.split(' ').map(Number), id };
});
const dims = { overworld: 'Overworld', nether: 'Nether', the_end: 'End' };
const wrong = final.filter((g) => {
  const c = read.find((x) => x.id === g.id);
  const still = g.type !== 'minecraft:pig' && g.type !== 'minecraft:zombie';
  return !c || c.type !== g.type || c.dimension !== dims[g.dimension] || !c.at.every((v, i) => (still ? f(v) === f(g.at[i]) : Math.abs(v - g.at[i]) < 1));
});
check('Cubit reads every entity of the world the game saved, as the game lists it', wrong.length === 0 && read.length === final.length, wrong.length ? `${wrong.length} wrong, first ${wrong[0].type} ${wrong[0].id}` : `${read.length} entities`);
const v = spawnSync(cubitExe, ['verify', world], { encoding: 'utf8' });
check("cubit verify: every record writes back byte for byte, every chunk's list sound", v.status === 0 && !/Entities in no chunk's list/.test(v.stdout), v.stdout.trim().split(/\r?\n/).pop());

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
