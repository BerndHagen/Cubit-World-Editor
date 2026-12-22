// Objects gate: block entities and entities edited in place through `cubit
// stage` (object, entity, remove-entities), saved, and judged by the game.
//
// 1. The server builds, on a stone floor Cubit lays at x -250 to -226, y
//    100, z -12 to 3: a chest at C holding stone in slot 0, a sign at S,
//    and mobs without AI that do not despawn, each tagged: a plain zombie
//    (cubit_plain), a named zombie (cubit_named), a wolf with an owner
//    (cubit_pet), a villager (cubit_villager), an armor stand (cubit_stand),
//    a zombie to move (cubit_move), and a tamed horse (cubit_horse) and
//    llama (cubit_llama).
// 2. Cubit names the chest "Armory", puts 12 diamonds in slot 4 and takes
//    the stone out; writes "Hello", "from", "Cubit" on the sign's front in
//    red (and from 1.20 "Back" on its back, and wax); moves cubit_move 20
//    blocks east into another chunk and names it "Moved", gives it a
//    diamond helmet, an iron sword in its main hand and 7.5 health; makes a
//    spawner at P spawn skeletons, next in 100 ticks, every 150 to 300,
//    2 at a time, with a player within 20 blocks; puts diamond horse
//    armour on the horse's body and a red carpet on the llama's; then
//    removes the
//    area's entities with the defaults, which take mobs but spare named
//    ones, pets, villagers and things.
// 3. The server finds each change (the equipment in `equipment` from
//    1.21.5, in `ArmorItems` and `HandItems` before; the body in
//    `equipment.body`, `body_armor_item` from 1.20.5, before that the
//    horse's `ArmorItem` with its chest's copy and the llama's `DecorItem`; the spawner's skeleton
//    as its one potential), cubit_plain gone and the others there, and
//    warns of nothing. Both runs keep it night, so no zombie burns.
//
// With --negative the changes are discarded: the edits' checks fail (what
// the game built is not judged then, as it holds either way).
//
//   node tools/gate/objects.mjs <version>... [--negative] [--out <folder>]
import { renameSync, rmSync } from 'node:fs';
import path from 'node:path';

import { blockIs, cubit, forceload, parseArgs, prepare, problemsIn, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

const atLeast = (version, than) => {
  const a = version.split('.').map(Number);
  const b = than.split('.').map(Number);
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  }
  return true;
};

const C = [-248, 101, -10];
const S = [-246, 101, -10];
const P = [-244, 101, -10];
const MOBS = { cubit_plain: -244.5, cubit_named: -242.5, cubit_pet: -240.5, cubit_villager: -238.5, cubit_stand: -236.5, cubit_move: -234.5, cubit_horse: -232.5, cubit_llama: -230.5 };
const AREA = ['-250', '100', '-12', '-226', '110', '3'];

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'objects', version, Number(process.env.CUBIT_GATE_PORT ?? 25621));
  const sides = atLeast(version, '1.20');
  const equipment = atLeast(version, '1.21.5');
  const bodyKey = atLeast(version, '1.20.5');
  const step = (args) => {
    const r = cubit(['stage', world, ...args], env);
    console.log(`  ${args[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    return r;
  };
  const area = forceload(version, [-250, -12, -210, 3]);
  if (!step(['fill', '-250', '100', '-12', '-210', '100', '3', 'stone']).ok || !step(['save']).ok) return false;

  // 1. The game builds. A name as JSON text in a string, which 1.16 to 26.x all read.
  const name = `CustomName:'${JSON.stringify({ text: 'Bob' })}'`;
  const items = '{Slot:0b,id:"minecraft:stone",Count:3b,count:3}';
  const mob = (id, tag, extra = '') => `summon minecraft:${id} ${MOBS[tag]} 101 -6.5 {NoAI:1b,PersistenceRequired:1b,Silent:1b,Tags:["${tag}"]${extra}}`;
  const built = await runServer(dir, java, [
    ...area,
    'say LOADED',
    'time set 18000',
    'gamerule doDaylightCycle false',
    `setblock ${C.join(' ')} minecraft:chest{Items:[${items}]}`,
    `setblock ${S.join(' ')} minecraft:oak_sign`,
    `setblock ${P.join(' ')} minecraft:spawner`,
    mob('zombie', 'cubit_plain'),
    mob('zombie', 'cubit_named', `,${name}`),
    mob('wolf', 'cubit_pet', ',Owner:[I;1,2,3,4]'),
    mob('villager', 'cubit_villager'),
    mob('armor_stand', 'cubit_stand'),
    mob('zombie', 'cubit_move'),
    mob('horse', 'cubit_horse', ',Tame:1b'),
    mob('llama', 'cubit_llama', ',Tame:1b'),
  ]);
  renameSync(path.join(dir, 'run.log'), path.join(dir, 'build.log'));
  const made = (built.match(/Summoned new/g) ?? []).length;
  console.log(`  built: ${made}/8 summoned; ${problemsIn(built).length} warnings or errors`);
  if (made !== 8 || problemsIn(built).length > 0) return false;
  rmSync(path.join(world, 'session.lock'), { force: true });

  // 2. Cubit edits.
  const listed = step(['objects', ...AREA]).out.split(/\r?\n/);
  const moving = listed.find((l) => l.startsWith('entity\t') && l.includes(`${MOBS.cubit_move.toFixed(2)} 101.00 -6.50`));
  const uuid = moving?.split('\t')[1];
  console.log(`  ${listed.filter((l) => /^(block|entity)\t/.test(l)).length} objects listed; the zombie to move: ${uuid ?? 'not found'}`);
  const uuidOf = (kind) => listed.find((l) => l.startsWith('entity\t') && l.split('\t')[3] === kind)?.split('\t')[1];
  const horse = uuidOf('minecraft:horse');
  const llama = uuidOf('minecraft:llama');
  if (!uuid || !horse || !llama) return false;
  const edits = [
    ['object', ...C.map(String), 'name', 'Armory'],
    ['object', ...C.map(String), 'item', '4', 'diamond', '12'],
    ['object', ...C.map(String), 'take', '0'],
    ['object', ...S.map(String), 'sign', 'front', 'Hello', 'from', 'Cubit', ''],
    ['object', ...S.map(String), 'color', 'front', 'red'],
    ...(sides ? [['object', ...S.map(String), 'sign', 'back', 'Back', '', '', ''], ['object', ...S.map(String), 'wax', 'on']] : []),
    ['entity', uuid, String(Math.floor(MOBS.cubit_move)), '101', '-7', 'move', String(MOBS.cubit_move + 20), '101', '-6.5'],
    ['entity', uuid, String(Math.floor(MOBS.cubit_move + 20)), '101', '-7', 'name', 'Moved'],
    ['entity', uuid, String(Math.floor(MOBS.cubit_move + 20)), '101', '-7', 'item', 'head', 'diamond_helmet', '1'],
    ['entity', uuid, String(Math.floor(MOBS.cubit_move + 20)), '101', '-7', 'item', 'mainhand', 'iron_sword', '1'],
    ['entity', uuid, String(Math.floor(MOBS.cubit_move + 20)), '101', '-7', 'health', '7.5'],
    ['object', ...P.map(String), 'mob', 'skeleton'],
    ['object', ...P.map(String), 'spawner', 'Delay', '100'],
    ['object', ...P.map(String), 'spawner', 'MinSpawnDelay', '150'],
    ['object', ...P.map(String), 'spawner', 'MaxSpawnDelay', '300'],
    ['object', ...P.map(String), 'spawner', 'SpawnCount', '2'],
    ['object', ...P.map(String), 'spawner', 'RequiredPlayerRange', '20'],
    ['entity', horse, String(Math.floor(MOBS.cubit_horse)), '101', '-7', 'item', 'body', 'diamond_horse_armor', '1'],
    ['entity', llama, String(Math.floor(MOBS.cubit_llama)), '101', '-7', 'item', 'body', 'red_carpet', '1'],
    ['remove-entities', ...AREA],
  ];
  for (const e of edits) if (!step(e).ok) return false;
  if (!step([negative ? 'discard' : 'save']).ok) return false;
  console.log(`  verify: ${verify(world)}`);

  // 3. The game judges.
  const at = (p) => p.join(' ');
  const said = (word, cmd) => [word, `${cmd} run say ${word}`];
  const moved = '@e[tag=cubit_move,limit=1]';
  const expected = [
    blockIs('CHEST', C, 'chest'),
    said('DIAMONDS-IN-4', `execute if data block ${at(C)} Items[{Slot:4b,id:"minecraft:diamond"}]`),
    said('STONE-TAKEN', `execute unless data block ${at(C)} Items[{Slot:0b}]`),
    said('MOVED', `execute if entity @e[tag=cubit_move,x=${MOBS.cubit_move + 20},y=101,z=-6.5,distance=..0.6,name=Moved]`),
    // Before 1.21.5 a list's item is matched by a filter, and its place by something being at its index.
    said('HELMET', equipment ? `execute if data entity ${moved} equipment.head{id:"minecraft:diamond_helmet"}` : `execute if data entity ${moved} ArmorItems[{id:"minecraft:diamond_helmet"}] if data entity ${moved} ArmorItems[3].id unless data entity ${moved} ArmorItems[0].id`),
    said('SWORD', equipment ? `execute if data entity ${moved} equipment.mainhand{id:"minecraft:iron_sword"}` : `execute if data entity ${moved} HandItems[{id:"minecraft:iron_sword"}] if data entity ${moved} HandItems[0].id unless data entity ${moved} HandItems[1].id`),
    said('HEALTH', 'execute if entity @e[tag=cubit_move,nbt={Health:7.5f}]'),
    said('HORSE-ARMOR', (() => {
      const h = '@e[tag=cubit_horse,limit=1]';
      const id = '{id:"minecraft:diamond_horse_armor"}';
      if (equipment) return `execute if data entity ${h} equipment.body${id}`;
      if (bodyKey) return `execute if data entity ${h} body_armor_item${id}`;
      return `execute if data entity ${h} ArmorItem${id} if data entity ${h} ArmorItems[${id}] if data entity ${h} ArmorItems[2].id`;
    })()),
    said('LLAMA-CARPET', `execute if data entity @e[tag=cubit_llama,limit=1] ${equipment ? 'equipment.body' : bodyKey ? 'body_armor_item' : 'DecorItem'}{id:"minecraft:red_carpet"}`),
    said('PLAIN-GONE', 'execute unless entity @e[tag=cubit_plain]'),
    said('NAMED-STAYS', 'execute if entity @e[tag=cubit_named]'),
    said('PET-STAYS', 'execute if entity @e[tag=cubit_pet]'),
    said('VILLAGER-STAYS', 'execute if entity @e[tag=cubit_villager]'),
    said('STAND-STAYS', 'execute if entity @e[tag=cubit_stand]'),
  ];
  // What the game built answers under --negative too: there only Cubit's edits are judged.
  const fromGame = new Set(['CHEST', 'NAMED-STAYS', 'PET-STAYS', 'VILLAGER-STAYS', 'STAND-STAYS']);
  const checked = negative ? expected.filter(([w]) => !fromGame.has(w)) : expected;
  const judged = await runServer(dir, java, [...area, 'say LOADED', 'time set 18000', 'gamerule doDaylightCycle false', '', ...checked.map((e) => e[1]), `data get block ${at(C)} CustomName`, `data get block ${at(P)}`, `data get block ${at(S)}`]);
  // The name and the sign's text, as the game prints them back.
  const chestLine = judged.split(/\r?\n/).find((l) => / has the following block data: /.test(l) && /Armory/.test(l)) ?? '';
  const signLine = judged.split(/\r?\n/).reverse().find((l) => /has the following block data/.test(l)) ?? '';
  const signOk = /Hello/.test(signLine) && /Cubit/.test(signLine) && /red/.test(signLine) && (!sides || (/Back/.test(signLine) && /is_waxed: 1b/.test(signLine)));
  // The spawner as the game read it: the skeleton its mob and its one potential, the numbers as written.
  const spawnerLine = judged.split(/\r?\n/).find((l) => l.includes(`${P.join(', ')} has the following block data`)) ?? '';
  // Every id but the block entity's own: the spawned mob's, in SpawnData and each potential.
  const mobs = [...spawnerLine.matchAll(/id: "(minecraft:[a-z_]+)"/g)].map((m) => m[1]).filter((m) => m !== 'minecraft:mob_spawner');
  const spawnerOk = mobs.length >= 2 && mobs.every((m) => m === 'minecraft:skeleton') && ['Delay: 100s', 'MinSpawnDelay: 150s', 'MaxSpawnDelay: 300s', 'SpawnCount: 2s', 'RequiredPlayerRange: 20s'].every((t) => spawnerLine.includes(t));
  console.log(`  chest name ${chestLine ? 'read back' : 'MISSING'}; sign ${signOk ? 'reads as written' : `MISSING: ${signLine.slice(0, 300)}`}; spawner ${spawnerOk ? 'spawns skeletons as written' : `MISSING: ${spawnerLine.slice(0, 400)}`}`);
  const ok = report({ expected: checked, log: judged, negative, extraOk: Boolean(chestLine) && signOk && spawnerOk });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
