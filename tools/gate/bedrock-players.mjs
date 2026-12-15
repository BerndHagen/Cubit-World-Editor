// A Bedrock server player, read by Cubit and judged by the game: the gate for
// crates/cubit-bedrock/src/players.rs. It needs a person: someone signed in
// to Bedrock joins the server (no program can, as the game signs players
// in through Xbox), stands still while it runs, and leaves when told.
//
// The Bedrock Dedicated Server, on the usual port 19132 for this run, its
// allow list off, makes a world with the behavior pack of the gates
// (gamePlayers in bedrock.mjs: what the Script API tells of a player). When
// the player has spawned, it holds them still (`inputpermission`), and
// keeps them from harm (Resistance and Fire Resistance, no regeneration,
// no mobs), and gives them (`scriptevent cubit:dress`): a diamond sword named, with two
// lines of lore, Sharpness 4 and Unbreaking 2, worn by 100; oak logs, bread,
// a bow with Power 3 and Infinity, a named book in the last slot; a diamond
// helmet with Protection 2, worn by 30, iron boots and a shield in the off
// hand; the sixth hotbar slot selected; 9 emeralds in slot 3 of their ender
// chest; 7 levels and 20 points of experience; a spawn point; a few hearts
// of damage. The game tells all of it, then the player is taken to the
// Nether and it tells where they are again. When they have left and the
// server has saved and stopped, Cubit reads them (`cubit player`):
//
// - the player is in the Nether (`DimensionId` 1), standing where the game
//   said as they left (`playerLeave`), each coordinate the same float, their `Pos` stored the
//   height of their eyes higher, and turned as the game said;
// - health, hunger, saturation, level and its progress, the selected slot
//   and the spawn point as the game told them;
// - every item in its slot with its count, name, lore, enchantments (by the
//   numbers of tools/registry/bedrock-enchantments.mjs) and wear, the armour
//   and the off hand, and the emeralds in the ender chest;
// - the world names the player for the account they joined with;
// - `cubit verify` writes every record back byte for byte.
//
// With --negative the player is not dressed: the checks of what dressing
// gives fail.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-players.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { gamePlayers, loaded, prepare, scriptProbe, server, serverVersion } from './bedrock.mjs';
import { repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const { dir, world } = prepare(out, 'bedrock-players', version);
const props = path.join(dir, 'server.properties');
// For this run only: a person joins on the usual port, so the allow list is off; the server stops when they leave.
writeFileSync(props, readFileSync(props, 'utf8').replace(/allow-list=true/, 'allow-list=false').replace(/server-port=\d+/, 'server-port=19132').replace(/server-portv6=\d+/, 'server-portv6=19133').replace(/gamemode=\w+/, 'gamemode=survival'));

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const f = Math.fround;

scriptProbe(dir, world);
const s = server(dir);
await s.until(/Server started/);
// Nothing may change the player between the game's last answer and the save: no regeneration, no mobs.
for (const rule of ['naturalregeneration false', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'dofiretick false']) await s.command(`gamerule ${rule}`);
await s.command('tickingarea add 0 0 0 31 0 31 work true');
await loaded(s, [[0, 0, 31, 31]]);
await s.command('fill 0 150 0 31 150 31 glass', 15000);
await s.command('fill 0 151 0 31 160 31 air', 15000);
console.log('READY: join the server at 127.0.0.1, port 19132, then stand still until told to leave');
const joined = await s.until(/Player Spawned: ([^\r\n]+?) xuid/i, 60 * 60000);
const name = /Player Spawned: ([^\r\n]+?) xuid/i.exec(joined)[1].trim();
console.log(`  ${name} joined`);
await sleep(5000);
const q = `"${name}"`;
const run = async (c) => {
  const answer = await s.command(c, 15000);
  if (/error|unknown|syntax|cannot|invalid|unable|no targets/i.test(answer)) throw new Error(`the server refused ${c}: ${answer}`);
  return answer;
};
await run(`gamemode survival ${q}`);
await run(`clear ${q}`);
await run(`tp ${q} 8.5 151 8.5 30 10`);
await run(`inputpermission set ${q} movement disabled`);
await run(`inputpermission set ${q} camera disabled`);
// Nothing hurts them: a frozen player cannot defend themself.
await run(`effect ${q} resistance 100000 255 true`);
await run(`effect ${q} fire_resistance 100000 255 true`);
await sleep(2000);
if (!negative) {
  const from = s.log.length;
  s.send(`scriptevent cubit:dress ${name}`);
  const dressed = await s.until(/CUBIT dressed .*/, 30000, from);
  console.log(`  ${/CUBIT dressed .*/.exec(dressed)[0]}`);
  await run(`replaceitem entity ${q} slot.enderchest 3 emerald 9`);
  await run(`xp 7L ${q}`);
  await run(`xp 20 ${q}`);
  await run(`spawnpoint ${q} 10 80 10`);
  await run(`damage ${q} 5`);
}
await sleep(3000);
const here = (await gamePlayers(s)).find((p) => p.name === name);
const enderChest = await s.command(`testfor @a[name=${q},hasitem={item=emerald,location=slot.enderchest,slot=3,quantity=9}]`, 15000);
// To the Nether, on a platform of its own.
await run('execute in nether run tickingarea add 0 0 0 15 0 15 nether true');
for (let tries = 0; ; tries++) {
  const a = await s.command('execute in nether run fill 0 100 0 15 100 15 glass', 15000);
  if (!/outside of the world/i.test(a) || tries > 30) break;
  await sleep(2000);
}
await run('execute in nether run fill 0 101 0 15 104 15 air');
// The Nether's mobs near the platform are taken away, and its lava kept off by glass walls.
await s.command('execute in nether run kill @e[type=!player,x=-24,y=60,z=-24,dx=64,dy=80,dz=64]', 15000);
await run('execute in nether run fill 0 101 0 15 104 0 glass');
await run('execute in nether run fill 0 101 15 15 104 15 glass');
await run('execute in nether run fill 0 101 0 0 104 15 glass');
await run('execute in nether run fill 15 101 0 15 104 15 glass');
await run(`execute in nether run tp ${q} 6.5 101 6.5 -60 0`);
// Until they have settled: two answers 3 seconds apart with the same place.
let there = null;
for (let tries = 0; tries < 20; tries++) {
  await sleep(3000);
  const now = (await gamePlayers(s)).find((p) => p.name === name);
  if (there && now && now.at.every((v, i) => v === there.at[i]) && now.rotation.every((v, i) => v === there.rotation[i])) break;
  there = now;
}
console.log(`  settled at ${there?.at.join(' ')} in ${there?.dimension}`);
const from = s.log.length;
console.log('LEAVE NOW: leave the server; it saves and stops when you have left');
// Told in the game too, where the person is looking.
// Sent, not awaited: from 1.26.71 the server prints nothing for tellraw, so there is no answer to wait for.
s.send(`tellraw ${q} {"rawtext":[{"text":"§aCubit: done. Leave the server now."}]}`);
await s.until(/Player disconnected/i, 30 * 60000, from);
// What the game told as they left (the state it saves); else where they had settled.
let left = null;
try {
  const said = await s.until(/CUBIT player-leaving (.*)/, 15000, from);
  left = JSON.parse(/CUBIT player-leaving (.*)/.exec(said)[1]);
  console.log('  the game told where they were as they left');
} catch {
  console.log(`  the game told nothing as they left; the server said:\n${s.log.slice(from).slice(-3000)}`);
  left = there;
}
await s.stop();

// ----- Cubit reads the player.
const list = spawnSync(cubitExe, ['player', world], { encoding: 'utf8' }).stdout.split(/\r?\n/).filter(Boolean).map((l) => l.split('\t'));
check('Cubit finds one server player, named for the account that joined', list.length === 1 && list[0][1] === 'server player' && (list[0][4] ?? '').length > 0, list.map((l) => l.join(' ')).join('; '));
const key = list[0]?.[0];
const lines = spawnSync(cubitExe, ['player', world, key ?? ''], { encoding: 'utf8' }).stdout.split(/\r?\n/).filter(Boolean).map((l) => l.split('\t'));
const value = (k) => lines.find((l) => l[0] === k)?.[1];
const nums = (k) => (value(k) ?? '').split(' ').map(Number);
const feet = nums('feet');
const stored = nums('stored');
check(
  'In the Nether, standing where the game said as they left, each coordinate the same float; Pos stored at the eyes, 1.62001 higher',
  value('dimension') === '1' && left?.dimension === 'minecraft:nether' && feet.every((v, i) => f(v) === f(left.at[i])) && f(f(feet[1]) + f(1.62001)) === f(stored[1]),
  `read ${feet.join(' ')} stored y ${stored[1]}; the game: ${left?.at.join(' ')}`,
);
const [yaw, pitch] = nums('rotation');
check('Turned as the game said as they left', left && f(yaw) === f(left.rotation[0]) && f(pitch) === f(left.rotation[1]), `${yaw} ${pitch}; the game ${left?.rotation.join(' ')}`);
const same = (k, game) => Number(value(k)) === game || f(Number(value(k))) === f(game);
check(
  'Health, hunger, saturation, level and its progress as the game says',
  here && same('health', there.health) && same('hunger', there['player.hunger']) && same('saturation', there['player.saturation']) && same('level', there.level) && !negative,
  `health ${value('health')}/${there?.health}, hunger ${value('hunger')}/${there?.['player.hunger']}, saturation ${value('saturation')}/${there?.['player.saturation']}, level ${value('level')}/${there?.level} progress ${value('level_progress')} (${there?.xpAtLevel} of the level's points)`,
);
check('The sixth hotbar slot selected, and the spawn point the game set', value('selected_slot') === String(there?.selectedSlot) && value('selected_slot') === '5' && there?.spawn && value('spawn') === `${there.spawn[0]} ${there.spawn[1]} ${there.spawn[2]} dimension 0`, `slot ${value('selected_slot')}, spawn ${value('spawn')}; the game: slot ${there?.selectedSlot}, spawn ${there?.spawn?.join(' ')}`);

// Items: every one the game told, in its slot, as Cubit reads it.
const read = lines.filter((l) => l[0] === 'item').map(([, container, slot, id, count, wear, ench, nameTag, lore]) => ({ container, slot: Number(slot), id, count: Number(count), wear: wear.replace('wear ', ''), ench: ench ? ench.split(',').sort() : [], name: nameTag ?? '', lore: lore ? lore.split('|') : [] }));
const told = [
  ...Object.entries(there?.inventory ?? {}).map(([slot, st]) => ({ container: 'inventory', slot: Number(slot), st })),
  ...Object.entries(there?.equipment ?? {}).map(([slot, st]) => ({ container: slot === 'Offhand' ? 'offhand' : 'armor', slot: slot === 'Offhand' ? 0 : ['Head', 'Chest', 'Legs', 'Feet'].indexOf(slot), st })),
];
const wrong = [];
for (const t of told) {
  const c = read.find((r) => r.container === t.container && r.slot === t.slot);
  const ench = (t.st.enchantments ?? []).map((e) => e.replace('minecraft:', '')).sort();
  if (!c || c.id !== t.st.type || c.count !== t.st.amount || c.name !== (t.st.name ?? '') || c.lore.join('|') !== (t.st.lore ?? []).join('|') || c.ench.join() !== ench.join() || (t.st.damage ?? 0) !== Number(c.wear === '-' ? 0 : c.wear)) {
    wrong.push(`${t.container} ${t.slot}: the game ${JSON.stringify(t.st)}, read ${JSON.stringify(c ?? null)}`);
  }
}
const extra = read.filter((r) => r.container !== 'ender_chest' && !told.some((t) => t.container === r.container && t.slot === r.slot));
check('Every item in its slot with its count, name, lore, enchantments and wear, the armour and the off hand', wrong.length === 0 && extra.length === 0 && told.length === 8, wrong.length || extra.length ? `${wrong.length} wrong, ${extra.length} extra; first ${wrong[0] ?? JSON.stringify(extra[0])}` : `${told.length} items`);
const emeralds = read.find((r) => r.container === 'ender_chest' && r.slot === 3);
check('9 emeralds in slot 3 of the ender chest, as the game finds them', /found/i.test(enderChest) && !/no targets/i.test(enderChest) && emeralds?.id === 'minecraft:emerald' && emeralds.count === 9, `${enderChest}; read ${JSON.stringify(emeralds ?? null)}`);
const v = spawnSync(cubitExe, ['verify', world], { encoding: 'utf8' });
check('cubit verify: every record writes back byte for byte', v.status === 0, v.stdout.trim().split(/\r?\n/).pop());

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
