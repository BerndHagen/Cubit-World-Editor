// A Bedrock server player, changed by Cubit and judged by the game: the gate
// for the player half of crates/cubit-world/src/bedrock_data.rs. It needs a
// person, twice: someone signed in to Bedrock joins the server (no program
// can, as the game signs players in through Xbox), stands still while it
// runs, and leaves when told.
//
// First visit: the Bedrock Dedicated Server, on the usual port 19132 for
// this run, its allow list off, makes a world with the behavior pack of the
// gates (scriptProbe in bedrock.mjs). The player is held still and kept
// from harm (`inputpermission`, Resistance; no regeneration, no mobs, no
// weather or day cycle) and given items of every kind (`scriptevent
// cubit:dress`: a named, enchanted, worn diamond sword, oak logs, bread, a
// bow, a book, a helmet, boots and a shield), emeralds in their ender chest,
// experience and a spawn point. They leave; the server saves and stops.
//
// Cubit then changes the player (`cubit player <world> <record> ...`):
// where they stand and face, game mode, health, food, saturation, level and
// its progress and the selected slot; a stack replaced (bread for
// cooked beef), a count changed (the logs), new stacks put in empty slots
// (a blue bed, a colour variant; a stick; iron leggings into the armour; a
// totem into the off hand, emptied first), a stack taken out (the bow, the
// boots); the sword renamed, given three lines of lore, Smite 5, Curse of
// Vanishing and Unbreaking 10 (above the game's 3) and worn by 7; the stick
// given Sharpness 2 (which the game does not put on a stick); the ender
// chest's emeralds counted 20 and diamonds put beside them; and a respawn
// point.
//
// Second visit: the player joins again, and the game tells, as they spawn
// (`playerSpawn`, before anything acts on them) and again once held:
//
// - where they stand, each coordinate the same float, and how they face;
// - the game mode, health, food, saturation, level, its progress and
//   selected slot as Cubit set them;
// - every item in every slot with its count, name, lore, enchantments and
//   wear as Cubit left it, the bed blue (the game's name key), the empty
//   slots empty;
// - the ender chest's slots (`testfor` with `hasitem`);
// - the respawn point.
//
// When they have left, `cubit verify` writes every record back byte for byte.
//
// With --negative Cubit changes nothing: the checks of the changes fail.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-player-edit.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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
const backups = path.join(out, 'bedrock-player-edit-backups');
rmSync(backups, { recursive: true, force: true });
mkdirSync(backups, { recursive: true });
const cubit = (args) => spawnSync(cubitExe, args, { encoding: 'utf8', env: { ...process.env, CUBIT_BACKUPS: backups } });
const { dir, world } = prepare(out, 'bedrock-player-edit', version);
const props = path.join(dir, 'server.properties');
// For this run only: a person joins on the usual port, so the allow list is off.
writeFileSync(props, readFileSync(props, 'utf8').replace(/allow-list=true/, 'allow-list=false').replace(/server-port=\d+/, 'server-port=19132').replace(/server-portv6=\d+/, 'server-portv6=19133').replace(/gamemode=\w+/, 'gamemode=survival'));

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const f = Math.fround;

/** Waits for the person to join; holds them still and keeps them from harm. Returns their name and what the game told as they spawned. */
async function join(s, from) {
  const spawned = await s.until(/CUBIT player-spawned (.*)/, 60 * 60000, from);
  const atSpawn = JSON.parse(/CUBIT player-spawned (.*)/.exec(spawned.slice(spawned.lastIndexOf('CUBIT player-spawned')))[1]);
  const name = atSpawn.name;
  console.log(`  ${name} joined`);
  const q = `"${name}"`;
  for (const c of [`inputpermission set ${q} movement disabled`, `inputpermission set ${q} camera disabled`, `effect ${q} resistance 100000 255 true`]) {
    const a = await s.command(c, 15000);
    if (/error|unknown|syntax|cannot|invalid|unable|no targets/i.test(a)) throw new Error(`the server refused ${c}: ${a}`);
  }
  return { name, q, atSpawn };
}

/** Tells the person to leave, and waits until they have and the server has stopped. */
async function leave(s, q) {
  const from = s.log.length;
  console.log('LEAVE NOW: leave the server; it saves and stops when you have left');
  // Sent, not awaited: from 1.26.71 the server prints nothing for tellraw, so there is no answer to wait for.
  s.send(`tellraw ${q} {"rawtext":[{"text":"§aCubit: done. Leave the server now."}]}`);
  await s.until(/Player disconnected/i, 30 * 60000, from);
  await s.stop();
}

// ----- First visit: the game dresses the player.
scriptProbe(dir, world);
let s = server(dir);
await s.until(/Server started/);
for (const rule of ['naturalregeneration false', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'dofiretick false']) await s.command(`gamerule ${rule}`);
await s.command('tickingarea add 0 0 0 31 0 31 work true');
await loaded(s, [[0, 0, 31, 31]]);
await s.command('fill 0 150 0 31 150 31 glass', 15000);
await s.command('fill 0 151 0 31 160 31 air', 15000);
console.log('READY: join the server at 127.0.0.1, port 19132, then stand still until told to leave (first of two visits)');
let from = s.log.length;
const first = await join(s, from);
const run = async (c) => {
  const a = await s.command(c, 15000);
  if (/error|unknown|syntax|cannot|invalid|unable|no targets/i.test(a)) throw new Error(`the server refused ${c}: ${a}`);
  return a;
};
await run(`gamemode survival ${first.q}`);
await run(`clear ${first.q}`);
await run(`tp ${first.q} 8.5 151 8.5 30 10`);
from = s.log.length;
s.send(`scriptevent cubit:dress ${first.name}`);
console.log(`  ${/CUBIT dressed .*/.exec(await s.until(/CUBIT dressed .*/, 30000, from))[0]}`);
await run(`replaceitem entity ${first.q} slot.enderchest 3 emerald 9`);
await run(`xp 7L ${first.q}`);
await run(`spawnpoint ${first.q} 10 151 10`);
await sleep(3000);
const dressed = (await gamePlayers(s)).find((p) => p.name === first.name);
await leave(s, first.q);

// ----- Cubit changes the player.
const list = cubit(['player', world]).stdout.split(/\r?\n/).filter(Boolean).map((l) => l.split('\t'));
const key = list[0]?.[0];
if (list.length !== 1 || !key) throw new Error(`expected one player record, found ${list.length}`);
const before = cubit(['player', world, key]).stdout;
const record = (text) => /^record\t(.*)$/m.exec(text)?.[1] ?? '';
const LORE = ['Erste Zeile', 'Second line ✓', 'A third, longer line of lore that runs past fifty characters to see the game keep it'];
const edits = [
  'set', 'pos_x', '20.5', 'set', 'pos_y', '151', 'set', 'pos_z', '21.25', 'set', 'yaw', '90', 'set', 'pitch', '-15',
  'set', 'game_mode', '2', 'set', 'health', '11.5', 'set', 'food', '13', 'set', 'saturation', '2.5',
  'set', 'xp_level', '12', 'set', 'xp_progress', '0.5', 'set', 'selected_slot', '3',
  'item', 'inventory', '9', 'cooked_beef', '33',
  'count', 'inventory', '5', '12',
  'item', 'inventory', '7', 'blue_bed', '1',
  'item', 'inventory', '8', 'stick', '4',
  'item', 'inventory', 'legs', 'iron_leggings', '1',
  'remove', 'inventory', 'offhand',
  'item', 'inventory', 'offhand', 'totem_of_undying', '1',
  'remove', 'inventory', '20',
  'remove', 'inventory', 'feet',
  'name', 'inventory', '0', 'Cubit Edit',
  'lore', 'inventory', '0', String(LORE.length), ...LORE,
  'enchantments', 'inventory', '0', 'smite=5,vanishing_curse=1,unbreaking=10',
  'damage', 'inventory', '0', '7',
  'enchantments', 'inventory', '8', 'sharpness=2',
  'count', 'ender_chest', '3', '20',
  'item', 'ender_chest', '4', 'diamond', '5',
  'respawn', '30', '151', '30', 'overworld', '0', '0', 'forced',
];
if (!negative) {
  const r = cubit(['player', world, key, ...edits]);
  if (r.status !== 0) throw new Error(`cubit player failed: ${r.stdout}${r.stderr}`);
  console.log(`      ${r.stdout.trim()}`);
}
const edited = cubit(['player', world, key]).stdout;

// ----- Second visit: the game tells.
s = server(dir);
await s.until(/Server started/);
console.log('READY: join the server again at 127.0.0.1, port 19132, and stand still until told to leave (second of two visits)');
from = s.log.length;
const second = await join(s, from);
await sleep(3000);
const held = (await gamePlayers(s)).find((p) => p.name === second.name);
const ender = async (slot, item, n) => !/no targets|0 found|not found/i.test(await s.command(`testfor @a[name=${second.q},hasitem={item=${item},location=slot.enderchest,slot=${slot},quantity=${n}}]`, 15000, /found|no targets|testfor/i));
const enderTold = { emeralds: await ender(3, 'emerald', 20), diamonds: await ender(4, 'diamond', 5) };
await leave(s, second.q);

const at = second.atSpawn;
const near = (a, b, eps) => Math.abs(a - b) <= eps;
check(
  'Standing where Cubit put them, each coordinate the same float, and facing as Cubit turned them',
  [20.5, 151, 21.25].every((v, i) => f(at.at?.[i]) === f(v)) && f(at.rotation?.[0]) === f(90) && f(at.rotation?.[1]) === f(-15),
  `the game: at ${at.at?.join(' ')} facing ${at.rotation?.join(' ')}`,
);
check('Game mode adventure, as Cubit set it', /adventure/i.test(String(at.gameMode)), `the game: ${at.gameMode}`);
check(
  'Health, food and saturation as Cubit set them',
  f(at.health) === f(11.5) && f(at['player.hunger']) === f(13) && f(at['player.saturation']) === f(2.5),
  `the game: health ${at.health}, food ${at['player.hunger']}, saturation ${at['player.saturation']}`,
);
check(
  'Level 12 and half way to the next, as Cubit set them',
  at.level === 12 && typeof at.xpNeeded === 'number' && near(at.xpAtLevel / at.xpNeeded, 0.5, 1 / at.xpNeeded),
  `the game: level ${at.level}, ${at.xpAtLevel} of ${at.xpNeeded} points`,
);
check('The fourth hotbar slot selected', at.selectedSlot === 3, `the game: ${at.selectedSlot}`);
check('The respawn point Cubit set', JSON.stringify(at.spawn?.slice(0, 3)) === '[30,151,30]' && /overworld/.test(String(at.spawn?.[3])), `the game: ${JSON.stringify(at.spawn)}`);

// Items: each slot as Cubit left it, as the game tells them as they spawn.
const inv = at.inventory ?? {};
const eq = at.equipment ?? {};
const ench = (st) => (st?.enchantments ?? []).map((e) => e.replace('minecraft:', '')).sort().join(',');
const sword = inv[0];
check(
  'The sword renamed, with its three lines of lore, Smite 5, Curse of Vanishing, Unbreaking 10 above the game\'s 3, and worn by 7',
  sword?.type === 'minecraft:diamond_sword' && sword.name === 'Cubit Edit' && JSON.stringify(sword.lore) === JSON.stringify(LORE) && ench(sword) === 'smite:5,unbreaking:10,vanishing:1' && sword.damage === 7,
  JSON.stringify(sword),
);
const stacks = [
  ['the logs counted 12', inv[5], 'minecraft:oak_log', 12],
  ['cooked beef replacing the bread', inv[9], 'minecraft:cooked_beef', 33],
  ['a blue bed', inv[7], 'minecraft:bed', 1],
  ['four sticks', inv[8], 'minecraft:stick', 4],
  ['the book kept', inv[35], 'minecraft:writable_book', 1],
  ['iron leggings', eq.Legs, 'minecraft:iron_leggings', 1],
  ['a totem in the off hand', eq.Offhand, 'minecraft:totem_of_undying', 1],
  ['the helmet kept', eq.Head, 'minecraft:diamond_helmet', 1],
];
const wrong = stacks.filter(([, st, type, n]) => st?.type !== type || st?.amount !== n).map(([what, st]) => `${what}: ${JSON.stringify(st ?? null)}`);
check('Every new, replaced, counted and kept stack in its slot', wrong.length === 0, wrong.join('; ') || `${stacks.length} stacks`);
check('The bed is blue, as the game names it', /blue/i.test(String(inv[7]?.key)), `the game: ${inv[7]?.key}`);
// A stick has no enchantable component, so the Script API tells none of its enchantments: judged by the record the game saved after the second visit.
const resaved = cubit(['player', world, key]).stdout;
check('The stick keeps Sharpness 2, which the game does not put on a stick, in the record the game saved after loading it', /^item\tinventory\t8\tminecraft:stick\t4\t[^\t]*\tsharpness:2\t/m.test(resaved), /^item\tinventory\t8\t.*$/m.exec(resaved)?.[0] ?? 'no stick');
check('The bow and the boots taken out', !inv[20] && !eq.Feet, `slot 20 ${JSON.stringify(inv[20] ?? null)}, feet ${JSON.stringify(eq.Feet ?? null)}`);
check('20 emeralds and 5 diamonds in the ender chest', enderTold.emeralds && enderTold.diamonds, JSON.stringify(enderTold));
check('Held still, the game tells the same a moment later', held && JSON.stringify(held.inventory) === JSON.stringify(at.inventory) && held.health === at.health, held ? '' : 'no answer');
check('What the game was given in the first visit is what Cubit read before changing', !!dressed && /diamond_sword/.test(before) && /writable_book/.test(before), '');
// The respawn point's block, as /spawnpoint keeps it in the first visit and as Cubit wrote it: none, the point itself, or another.
const spawnForm = (text) => {
  const n = (k) => Number(new RegExp(`${k}: (-?\\d+)`).exec(record(text))?.[1]);
  const block = n('SpawnBlockPositionX');
  return block === -2147483648 ? 'none' : block === n('SpawnX') ? 'the point' : `another (${block})`;
};
check('The respawn point kept as /spawnpoint keeps one', spawnForm(before) === spawnForm(edited), `the game: block ${spawnForm(before)}; Cubit: ${spawnForm(edited)}`);
const v = cubit(['verify', world]);
check('cubit verify: every record writes back byte for byte', v.status === 0, v.stdout.trim().split(/\r?\n/).pop());
console.log(`      record as Cubit wrote it: ${record(edited).slice(0, 300)}...`);

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
