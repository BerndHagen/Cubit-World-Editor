// Bedrock objects gate: block entities and entities of a Bedrock world
// edited in place through `cubit stage` (object, entity, remove-entities),
// saved, and judged by the Bedrock Dedicated Server.
//
// 1. The server builds, on a glass floor at y 150 (x 0 to 63, z 0 to 47):
//    a chest at C holding 3 stone in slot 0 (filled by the game), a sign at
//    S with "Old" on its front, a spawner at P, an armor stand "Move me", a
//    chest minecart on a rail, and in glass pens a cow, a cow named
//    "Bessie", a villager and a zombie named "Gear", slowed so they stay;
//    it is kept midnight, so the zombie does not burn.
// 2. Cubit names the chest "Armory", puts 12 ender pearls in slot 4 and a
//    diamond sword in slot 5 named "Blade" with the lore "Sharp",
//    Sharpness III and 10 damage, and takes the stone out; writes "Hello",
//    "from", "Cubit" on the sign's front in red, glowing, "Back" on its
//    back, and waxes it; moves the armor stand 20 blocks east into another
//    chunk, turns it to face west (90) and names it "Moved"; puts 5
//    diamonds in the minecart's slot 2; gives Gear a diamond helmet, an
//    iron sword in its main hand and 7 health; makes the spawner spawn
//    skeletons, next in 100 ticks, every 150 to 300, 2 at a time, with a
//    player within 20 blocks; then removes the area's entities
//    with the defaults, which take mobs but spare named ones, pets,
//    villagers and things.
// 3. The server, through its Script API, finds each change: the chest's
//    slots and the sword's name, lore, enchantment and wear, the sign's
//    sides, colour and wax, the stand's place, facing and name, the
//    minecart's diamonds, Gear's helmet, sword and health, the plain cow
//    gone and Bessie, the villager and Gear there. When it has saved, its
//    records keep the chest's name, the sign's glow and the spawner's
//    skeleton and numbers, its display fields (DisplayEntityHeight, Width,
//    Scale) as those of the spawner at Q the game made and Cubit left (the
//    game keeps the same three for every mob: 1.8, 0.8 and 1.0 in each
//    spawner it generates), and `cubit verify` writes every record back
//    byte for byte.
//
// With --negative the edits are discarded: the checks of what they did fail.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-objects.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { blockInfo, gameEntities, loaded, prepare, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const { dir, world } = prepare(out, 'bedrock-objects', version);
const scratch = path.join(dir, 'cubit');
mkdirSync(scratch, { recursive: true });
const env = { ...process.env, CUBIT_BACKUPS: path.join(scratch, 'backups'), CUBIT_STAGES: path.join(scratch, 'stages') };
const cubit = (args) => spawnSync(cubitExe, args, { encoding: 'utf8', env, maxBuffer: 1 << 28 });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const C = [2, 151, 2];
const S = [4, 151, 2];
const P = [6, 151, 2];
// A spawner the game makes and Cubit leaves: what the game keeps in its display fields.
const Q = [8, 151, 2];
const STAND = [8.5, 151, 4.5];
const MOVED = [28.5, 151, 4.5];
const CART = [12.5, 151, 4.5];
const AREA = ['0', '150', '0', '63', '160', '47'];

// ----- 1. The server builds.
scriptProbe(dir, world);
let s = server(dir);
await s.until(/Server started/);
for (const rule of ['randomtickspeed 0', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false', 'dofiretick false']) await s.command(`gamerule ${rule}`);
await s.command('time set 18000');
await s.command('tickingarea add 0 0 0 63 0 47 gate true');
let chunks = await loaded(s, [[0, 0, 63, 47]]);
const pen = (x) => [`fill ${x - 1} 151 3 ${x + 1} 153 5 glass`, `fill ${x} 151 4 ${x} 153 4 air`];
const setup = [
  'fill 0 150 0 63 150 47 glass',
  'fill 0 151 0 63 160 47 air',
  `setblock ${C.join(' ')} chest`,
  `setblock ${S.join(' ')} standing_sign`,
  `setblock ${P.join(' ')} mob_spawner`,
  `setblock ${Q.join(' ')} mob_spawner`,
  `summon armor_stand ${STAND.join(' ')} 0 0 minecraft:entity_spawned "Move me"`,
  `setblock ${Math.floor(CART[0])} 151 ${Math.floor(CART[2])} rail`,
  `summon chest_minecart ${CART.join(' ')}`,
  ...pen(40),
  ...pen(44),
  ...pen(48),
  ...pen(52),
  'summon cow 40.5 151 4.5',
  'summon cow 44.5 151 4.5 0 0 minecraft:entity_spawned "Bessie"',
  // The command's name; the game makes a villager_v2.
  'summon villager 48.5 151 4.5',
  'summon zombie 52.5 151 4.5 0 0 minecraft:entity_spawned "Gear"',
];
for (const c of setup) {
  const answer = await s.command(c, 30000);
  if (/error|unknown|syntax|cannot|invalid|unable/i.test(answer)) throw new Error(`the server refused ${c}: ${answer}`);
}
await s.command(`scriptevent cubit:fill ${C.join(' ')} 0 minecraft:stone 3`, 15000, /CUBIT filled/);
await s.command(`scriptevent cubit:sign ${S.join(' ')} front - - Old`, 15000, /CUBIT signed/);
await s.command('effect @e slowness 100000 255 true');
await sleep(3000);
const built = await gameEntities(s);
await touch(s, chunks);
await s.stop();
const kinds = built.map((e) => e.type).sort().join(',');
check('The server built the scene', kinds === 'minecraft:armor_stand,minecraft:chest_minecart,minecraft:cow,minecraft:cow,minecraft:villager_v2,minecraft:zombie', kinds);

// ----- 2. Cubit edits.
const step = (args) => {
  const r = cubit(['stage', world, ...args]);
  const said = `${r.stdout}${r.stderr}`.split(/\r?\n/).filter(Boolean).pop() ?? '';
  console.log(`      ${args.slice(0, 5).join(' ')}: ${said}`);
  if (r.status !== 0) throw new Error(`cubit stage ${args.join(' ')} failed: ${said}`);
  return r.stdout;
};
const listed = step(['objects', ...AREA]).split(/\r?\n/).map((l) => l.split('\t'));
const entity = (kind) => listed.find((r) => r[0] === 'entity' && r[3] === kind);
const kindsListed = listed.filter((r) => r[0] === 'block' || r[0] === 'entity').map((r) => r[0] === 'block' ? r[2] : r[3]).sort();
check('Cubit lists them by their kinds', ['minecraft:chest', 'minecraft:sign'].every((k) => kindsListed.includes(k)) && ['minecraft:armor_stand', 'minecraft:chest_minecart', 'minecraft:villager_v2'].every((k) => kindsListed.includes(k)), kindsListed.join(', '));
const stand = entity('minecraft:armor_stand');
const cart = entity('minecraft:chest_minecart');
const zombie = entity('minecraft:zombie');
if (!stand || !cart || !zombie) throw new Error('the armor stand, the minecart or the zombie is not listed');
const near = (p) => p.map((v) => String(Math.floor(v)));
const object = (at, ...change) => step(['object', ...at.map(String), ...change]);
object(C, 'name', 'Armory');
object(C, 'item', '4', 'ender_pearl', '12');
object(C, 'item', '5', 'diamond_sword', '1');
object(C, 'stackname', '5', 'Blade');
object(C, 'lore', '5', '1', 'Sharp');
object(C, 'enchantments', '5', 'sharpness=3');
object(C, 'damage', '5', '10');
object(C, 'take', '0');
object(S, 'sign', 'front', 'Hello', 'from', 'Cubit', '');
object(S, 'color', 'front', 'red');
object(S, 'glow', 'front', 'on');
object(S, 'sign', 'back', 'Back', '', '', '');
object(S, 'wax', 'on');
step(['entity', stand[1], ...near(STAND), 'move', ...MOVED.map(String)]);
step(['entity', stand[1], ...near(MOVED), 'face', '90', '0']);
step(['entity', stand[1], ...near(MOVED), 'name', 'Moved']);
step(['entity', cart[1], ...near(CART), 'item', '2', 'diamond', '5']);
const GEAR = ['52', '151', '4'];
step(['entity', zombie[1], ...GEAR, 'item', 'head', 'diamond_helmet', '1']);
step(['entity', zombie[1], ...GEAR, 'item', 'mainhand', 'iron_sword', '1']);
step(['entity', zombie[1], ...GEAR, 'health', '7']);
object(P, 'mob', 'skeleton');
object(P, 'spawner', 'Delay', '100');
object(P, 'spawner', 'MinSpawnDelay', '150');
object(P, 'spawner', 'MaxSpawnDelay', '300');
object(P, 'spawner', 'SpawnCount', '2');
object(P, 'spawner', 'RequiredPlayerRange', '20');
const removal = step(['remove-entities', ...AREA]);
step([negative ? 'discard' : 'save']);
const verified = cubit(['verify', world]).stdout.trim().split(/\r?\n/).at(-1) ?? '';
check('Saved: cubit verify reads every record back byte for byte', /back exactly|byte for byte/i.test(verified), verified);
console.log(`      removal: ${removal.trim().split(/\r?\n/).pop()}`);

// ----- 3. The game judges.
s = server(dir);
await s.until(/Server started/);
chunks = await loaded(s, [[0, 0, 63, 47]]);
await sleep(3000);
const chest = await blockInfo(s, C);
const sign = await blockInfo(s, S);
const after = await gameEntities(s);
const sword = chest?.details?.[5];
const ench = (st) => (st?.enchantments ?? []).map((e) => e.replace('minecraft:', '')).sort().join(',');
check('The chest holds 12 ender pearls in slot 4 and the sword in slot 5, the stone taken out', JSON.stringify(chest?.at) === JSON.stringify({ 4: 'minecraft:ender_pearl*12', 5: 'minecraft:diamond_sword*1' }), JSON.stringify(chest?.at));
check('The sword is named "Blade", with the lore "Sharp", Sharpness III and 10 damage', sword?.name === 'Blade' && JSON.stringify(sword?.lore) === '["Sharp"]' && ench(sword) === 'sharpness:3' && sword?.damage === 10, JSON.stringify(sword));
check('The sign reads "Hello from Cubit" in red in front, "Back" at the back, and is waxed', sign?.sign?.front === 'Hello\nfrom\nCubit' && sign?.sign?.frontDye === 'Red' && sign?.sign?.back === 'Back' && sign?.sign?.waxed === true, JSON.stringify(sign?.sign));
const movedStand = after.find((e) => e.type === 'minecraft:armor_stand');
const yaw = movedStand ? ((((movedStand.rotation[0] - 90) % 360) + 540) % 360) - 180 : NaN;
check('The armor stand stands 20 blocks east, in the next chunk, facing west, named "Moved"', !!movedStand && movedStand.name === 'Moved' && movedStand.at.every((v, i) => Math.abs(v - MOVED[i]) < 0.01) && Math.abs(yaw) < 0.01, JSON.stringify(movedStand && { at: movedStand.at, rotation: movedStand.rotation, name: movedStand.name }));
const cartAfter = after.find((e) => e.type === 'minecraft:chest_minecart');
check('The minecart holds 5 diamonds in slot 2', JSON.stringify(cartAfter?.slots) === JSON.stringify({ 2: 'minecraft:diamond*5' }), JSON.stringify(cartAfter?.slots));
const cows = after.filter((e) => e.type === 'minecraft:cow');
const gear = after.find((e) => e.type === 'minecraft:zombie');
// The Script API tells no mob's equipment: the game's own selector does, slot by slot.
const wears = async (item, location) => /^Found /.test(await s.command(`testfor @e[type=zombie,name=Gear,hasitem={item=${item},location=${location}}]`, 15000));
const helmet = await wears('diamond_helmet', 'slot.armor.head');
const held = await wears('iron_sword', 'slot.weapon.mainhand');
check('Gear wears the diamond helmet and holds the iron sword, with 7 health', helmet && held && gear?.health === 7, JSON.stringify({ helmet, held, health: gear?.health }));
check('Removing took the plain cow and spared Bessie, the villager, Gear, the stand and the minecart', cows.length === 1 && cows[0].name === 'Bessie' && after.some((e) => e.type === 'minecraft:villager_v2') && gear?.name === 'Gear' && !!movedStand && !!cartAfter, after.map((e) => `${e.type}${e.name ? ` "${e.name}"` : ''}`).join(', '));
check('The game opens the world without repairing its database', !/repair|corrupt/i.test(s.log));
await touch(s, chunks);
await s.stop();

const records = new Map(
  cubit(['block-entities', world]).stdout.split(/\r?\n/).filter(Boolean).map((l) => l.split('\t')).map(([, at, record]) => [at, record ?? '']),
);
const chestRecord = records.get(C.join(' ')) ?? '';
const signRecord = records.get(S.join(' ')) ?? '';
const spawnerRecord = records.get(P.join(' ')) ?? '';
const display = (r) => [...r.matchAll(/(DisplayEntity[A-Za-z]+): ([-0-9.e]+f)/g)].map((m) => `${m[1]} ${m[2]}`).join(', ');
const gameSpawner = records.get(Q.join(' ')) ?? '';
check('Saved by the game: the chest named "Armory"', /CustomName: "Armory"/.test(chestRecord), chestRecord.slice(0, 200));
check('Saved by the game: the spawner of skeletons, with its numbers', /EntityIdentifier: "minecraft:skeleton"/.test(spawnerRecord) && ['Delay: 100s', 'MinSpawnDelay: 150s', 'MaxSpawnDelay: 300s', 'SpawnCount: 2s', 'RequiredPlayerRange: 20s'].every((t) => spawnerRecord.includes(t)), spawnerRecord.slice(0, 300));
check('Saved by the game: the spawner\'s display fields are those of a spawner the game made', display(spawnerRecord).split(', ').length === 3 && display(spawnerRecord) === display(gameSpawner), `${display(spawnerRecord)} | game: ${display(gameSpawner)}`);
check('Saved by the game: the sign\'s front glows', /FrontText: \{[^}]*IgnoreLighting: 1b/.test(signRecord), signRecord.slice(0, 300));
const reverified = cubit(['verify', world]).stdout.trim().split(/\r?\n/).at(-1) ?? '';
check('After the game saved: cubit verify reads every record back byte for byte', /back exactly|byte for byte/i.test(reverified), reverified);

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
