// MCEdit schematics from before 1.13 (numeric block ids) read by Cubit
// (crates/cubit-datafix/src/legacy.rs, crates/cubit-world/src/structure.rs),
// judged against the game's own upgrade of the same data.
//
// The 1.12.2 server builds a scene in one chunk by its spawn, high in the
// air on a stone floor: blocks whose 1.13 form comes from their metadata
// (granite, red wool, a log along x, stairs, slabs), from their block
// entities (a blue bed, a red-flowered pot, a skull and a wall skull with
// their types, a note block's note, banners with their colours) and from
// the blocks above and below (grass, podzol and mycelium under snow, a
// door's halves, a sunflower's and a rose bush's tops, a pumpkin on
// grass), fences that join, a purple shulker box and a melon (renamed in
// 1.13), a small tree with leaves that decay and one that does not; a chest
// named "Loot" holding red wool, a diamond sword with sharpness and a
// name, a zombie spawn egg, a map and melon slices; a trapped chest, a
// sign, a spawner of skeletons; and a pig named Bob, an armor stand holding
// red wool, a wolf with an orange collar, an item frame holding a damaged
// sword and a kebab painting.
//
// The game's truth: the 1.13.2 server opens that world with --forceUpgrade
// and loads it. Cubit's: the chunk's own bytes cut into a schematic as
// WorldEdit 6 wrote them (examples/legacy_schematic.rs), read by Cubit and
// pasted beside the scene into the same upgraded world, which the server
// loads again; Minecraft 1.13 does not settle shapes of a finished chunk on
// load (a note block's instrument, fences that join), so the 1.14.4 server
// opens the world last and settles both boxes alike. Then every block and every
// block entity of the two boxes must be the same (examples/structure_check
// --same), and each entity the same as the game told it.
//
// With --negative the schematic holds only the floor: the checks fail.
//
//   cargo build --release -p cubit-cli
//   cargo build --release -p cubit-world --example legacy_schematic --example structure_check
//   node tools/gate/legacy.mjs [--negative] [--out <folder>]
import { spawnSync } from 'node:child_process';
import { cpSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import zlib from 'node:zlib';

import { cubit, prepare, repo, runServer } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const out = path.resolve(argv.includes('--out') ? argv[argv.indexOf('--out') + 1] : path.join(os.tmpdir(), 'cubit-gates'));
const example = (name) => path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? `${name}.exe` : name);

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** An int tag of level.dat by name, read from its bytes. */
function levelInt(world, name) {
  const raw = zlib.gunzipSync(readFileSync(path.join(world, 'level.dat')));
  const key = Buffer.concat([Buffer.from([3, 0, name.length]), Buffer.from(name)]);
  const at = raw.indexOf(key);
  if (at < 0) throw new Error(`no ${name} in level.dat`);
  return raw.readInt32BE(at + key.length);
}

// ----- The scene, in the 1.12.2 world.
const L = prepare(out, 'legacy-1.12', '1.12.2', Number(process.env.CUBIT_GATE_PORT ?? 25701));
const X0 = Math.floor(levelInt(L.world, 'SpawnX') / 16) * 16;
const Z0 = Math.floor(levelInt(L.world, 'SpawnZ') / 16) * 16;
const Y0 = 120;
const at = (x, y, z) => `${X0 + x} ${Y0 + y} ${Z0 + z}`;
const set = (x, y, z, block, meta = 0, nbt = '') => `setblock ${at(x, y, z)} minecraft:${block} ${meta} replace${nbt ? ` ${nbt}` : ''}`;
const loot = '{CustomName:"Loot",Items:[{Slot:0b,id:"minecraft:wool",Damage:14s,Count:3b},{Slot:1b,id:"minecraft:diamond_sword",Damage:5s,Count:1b,tag:{ench:[{id:16s,lvl:2s}],display:{Name:"Blade"}}},{Slot:2b,id:"minecraft:spawn_egg",Damage:0s,Count:1b,tag:{EntityTag:{id:"minecraft:zombie"}}},{Slot:3b,id:"minecraft:filled_map",Damage:7s,Count:1b},{Slot:4b,id:"minecraft:melon",Damage:0s,Count:2b}]}';
const scene = [
  `fill ${at(0, -1, 0)} ${at(15, -1, 15)} minecraft:stone`,
  `fill ${at(0, 0, 0)} ${at(15, 6, 15)} minecraft:air`,
  // Metadata decides.
  set(0, 0, 1, 'stone', 1),
  set(1, 0, 1, 'wool', 14),
  set(2, 0, 1, 'log', 4),
  set(3, 0, 1, 'oak_stairs', 1),
  set(4, 0, 1, 'stone_slab', 8),
  set(5, 0, 1, 'double_stone_slab', 0),
  // Block entities decide, or hold.
  set(6, 0, 1, 'chest', 3, loot),
  set(7, 0, 1, 'trapped_chest', 2),
  set(8, 0, 1, 'noteblock', 0, '{note:7b}'),
  set(9, 0, 1, 'flower_pot', 0, '{Item:"minecraft:red_flower",Data:2}'),
  set(10, 0, 1, 'skull', 1, '{SkullType:1b,Rot:5b}'),
  set(11, 0, 1, 'skull', 3, '{SkullType:4b}'),
  set(12, 0, 1, 'standing_banner', 4, '{Base:4,Patterns:[{Pattern:"cre",Color:15}]}'),
  // The wall sign and banner hang on stone behind them, or a later version's shape check takes them down.
  set(13, 0, 0, 'stone'), set(15, 0, 0, 'stone'),
  set(13, 0, 1, 'wall_sign', 3, '{Text1:"{\\"text\\":\\"Hello\\"}",Text2:"{\\"text\\":\\"\\"}",Text3:"{\\"text\\":\\"\\"}",Text4:"{\\"text\\":\\"\\"}"}'),
  set(14, 0, 1, 'mob_spawner', 0, '{SpawnData:{id:"minecraft:skeleton"}}'),
  set(15, 0, 1, 'wall_banner', 3, '{Base:1}'),
  // Neighbours decide.
  set(0, 0, 3, 'grass'), set(0, 1, 3, 'snow_layer'),
  set(1, 0, 3, 'dirt', 2), set(1, 1, 3, 'snow_layer'),
  set(2, 0, 3, 'mycelium'), set(2, 1, 3, 'snow_layer'),
  set(3, 0, 3, 'wooden_door', 1), set(3, 1, 3, 'wooden_door', 9),
  set(4, 0, 3, 'double_plant', 0), set(4, 1, 3, 'double_plant', 8),
  set(5, 0, 3, 'double_plant', 4), set(5, 1, 3, 'double_plant', 8),
  set(6, 0, 3, 'bed', 0, '{color:11}'), set(6, 0, 4, 'bed', 8, '{color:11}'),
  set(8, 0, 3, 'grass'), set(8, 1, 3, 'pumpkin', 0),
  // Fences joined to each other only.
  set(10, 0, 6, 'fence'), set(11, 0, 6, 'fence'),
  set(12, 0, 3, 'purple_shulker_box'),
  set(13, 0, 3, 'melon_block'),
  // A tree.
  ...[0, 1, 2, 3].map((y) => set(2, y, 8, 'log')),
  ...[1, 2, 3].flatMap((x) => [7, 8, 9].flatMap((z) => [2, 3, 4].filter((y) => !(x === 2 && z === 8 && y <= 3)).map((y) => set(x, y, z, 'leaves', x === 3 && z === 9 && y === 4 ? 4 : 0)))),
  // Entities, still.
  `summon pig ${X0 + 5.5} ${Y0} ${Z0 + 11.5} {CustomName:"Bob",NoAI:1b}`,
  `summon armor_stand ${X0 + 7.5} ${Y0} ${Z0 + 11.5} {NoGravity:1b,HandItems:[{id:"minecraft:wool",Damage:14s,Count:1b},{}]}`,
  `summon wolf ${X0 + 9.5} ${Y0} ${Z0 + 11.5} {CollarColor:1b,NoAI:1b}`,
  set(12, 1, 11, 'stone'),
  `summon item_frame ${X0 + 12.5} ${Y0 + 1} ${Z0 + 10.5} {Facing:2b,TileX:${X0 + 12},TileY:${Y0 + 1},TileZ:${Z0 + 10},Item:{id:"minecraft:diamond_sword",Damage:3s,Count:1b}}`,
  set(14, 1, 11, 'stone'),
  `summon painting ${X0 + 14.5} ${Y0 + 1} ${Z0 + 10.5} {Facing:2b,Motive:"Kebab",TileX:${X0 + 14},TileY:${Y0 + 1},TileZ:${Z0 + 10}}`,
];
const log12 = await runServer(L.dir, L.java, ['gamerule randomTickSpeed 0', 'gamerule doMobSpawning false', 'gamerule doDaylightCycle false', 'say BUILT', ...scene]);
const failedCommands = log12.split(/\r?\n/).filter((l) => /Unknown|cannot be placed|Invalid|Couldn't|Unable|not found|error/i.test(l) && !/offline|authenticate/i.test(l));
check('The 1.12.2 server builds the scene', failedCommands.length === 0, failedCommands.slice(0, 3).join(' | '));

// ----- The chunk's own bytes as a schematic.
const schematic = path.join(out, 'legacy.schematic');
const cut = spawnSync(example('legacy_schematic'), [L.world, String(X0), String(Y0 - 1), String(Z0), String(X0 + 15), String(negative ? Y0 - 1 : Y0 + 6), String(Z0 + 15), schematic], { encoding: 'utf8' });
if (cut.status !== 0) throw new Error(`legacy_schematic failed: ${cut.stderr}`);
console.log(`  ${cut.stdout.trim()}`);
const info = cubit(['structure', schematic]);
check('Cubit opens the schematic', info.ok, info.out.split(/\r?\n/).slice(2, 7).join(' | '));

// ----- The game's own upgrade, and Cubit's paste beside it, two chunks along z.
const U = prepare(out, 'legacy-upgrade', '1.13.2', Number(process.env.CUBIT_GATE_PORT ?? 25702));
rmSync(U.world, { recursive: true, force: true });
cpSync(L.world, U.world, { recursive: true });
rmSync(path.join(U.world, 'session.lock'), { force: true });
await runServer(U.dir, U.java, ['say UPGRADED'], ['--forceUpgrade']);
const D = 32;
const imported = cubit(['stage', U.world, 'import', schematic, String(X0), String(Y0 - 1), String(Z0 + D)], U.env);
check('Cubit pastes it into the upgraded world', imported.ok, imported.out.split(/\r?\n/).pop());
const saved = cubit(['stage', U.world, 'save'], U.env);
check('and saves it', saved.ok, saved.out.split(/\r?\n/).pop());

// The server loads both boxes (their shapes settle) and tells each entity.
const sel = (type, dz) => `@e[type=minecraft:${type},x=${X0},y=${Y0 - 1},z=${Z0 + dz},dx=16,dy=8,dz=16,limit=1]`;
const kinds = ['pig', 'armor_stand', 'wolf', 'item_frame', 'painting'];
const told = await runServer(U.dir, U.java, ['say LOADED', '', '', '', ...kinds.flatMap((k) => [`data get entity ${sel(k, 0)}`, `data get entity ${sel(k, D)}`])]);
const answers = [...told.matchAll(/\]: (.*) has the following entity data: (.*)/g)].map((m) => m[2]);
// What differs between two copies of one entity: its id, where it is, how it moves, what the world counts.
const settled = (s) =>
  s
    .replace(/UUID(Most|Least): -?\d+L, /g, '')
    .replace(/(Pos|Motion|Rotation): \[[^\]]*\], /g, '')
    .replace(/,? ?Tile[XYZ]: -?\d+(, )?/g, (m, a) => (m.endsWith(', ') && m.startsWith(',') ? ', ' : ''))
    .replace(/(FallDistance|Fire|Air|OnGround|PortalCooldown|Dimension|WorldUUIDMost|WorldUUIDLeast|HurtByTimestamp|Age|ForcedAge|InLove|Leashed|Invulnerable|AbsorptionAmount|HurtTime|DeathTime|Brain|FallFlying): [^,}]+, /g, '')
    .trim();
for (const [i, kind] of kinds.entries()) {
  const [game, ours] = [answers[2 * i] ?? '', answers[2 * i + 1] ?? ''];
  check(`The ${kind} as the game upgraded it`, !!game && settled(game) === settled(ours), game ? `${settled(game).slice(0, 160)}${settled(game) === settled(ours) ? '' : ` ≠ ${settled(ours).slice(0, 160)}`}` : 'the game told none');
}

// 1.14.4 settles the pasted box's shapes on load, as 1.13 does not; the game's box is settled already.
const S = prepare(out, 'legacy-settle', '1.14.4', Number(process.env.CUBIT_GATE_PORT ?? 25703));
rmSync(S.world, { recursive: true, force: true });
cpSync(U.world, S.world, { recursive: true });
rmSync(path.join(S.world, 'session.lock'), { force: true });
await runServer(S.dir, S.java, ['say SETTLED']);

// Every block and block entity of the two boxes.
const truth = path.join(out, 'legacy-truth.nbt');
const ours = path.join(out, 'legacy-cubit.nbt');
const box = (dz) => [String(X0), String(Y0 - 1), String(Z0 + dz), String(X0 + 15), String(Y0 + 6), String(Z0 + dz + 15)];
cubit(['stage', S.world, 'export', ...box(0), truth], S.env);
cubit(['stage', S.world, 'export', ...box(D), ours], S.env);
const same = spawnSync(example('structure_check'), ['--same', truth, ours], { encoding: 'utf8' });
check('Every block and block entity the same as the game made them', same.status === 0, `${same.stdout}${same.stderr}`.trim().split(/\r?\n/).slice(0, 8).join(' | '));

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
