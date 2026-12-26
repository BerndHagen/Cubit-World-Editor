// Convert gate for what Java 26.4 added: a room its server furnishes with
// every new block, standing and hanging icicles, an ice crystal in water, a
// frostbite, ice balls in a chest and the ice caves in a box off the 4 x 4 x 4
// grid biomes were kept in before.
//
// Converted to Bedrock, whose server must find each block, the frostbite, the
// ice balls and the biome in exactly that box; converted back, for the Java
// server to find the same; and converted to older versions, whose servers
// must find the likeness Cubit puts for each block and nothing to complain of.
//
// With --negative each place is looked at one block above.
//
//   node tools/gate/convert-ice.mjs [<older version>...] [--negative] [--keep] [--out <folder>]
import { mkdirSync, rmSync } from 'node:fs';
import path from 'node:path';

import { biomesIn, blockInfo, gameEntities, loaded, prepare as prepareBedrock, scriptProbe, server, serverVersion } from './bedrock.mjs';
import { blockIs, cubit, forceload, parseArgs, prepare, problemsIn, runServer, saidIn, verify } from './lib.mjs';

const NEWEST = '26.4.1';
const { versions, negative, out } = parseArgs(process.argv.slice(2).some((a) => /^\d/.test(a)) ? undefined : [...process.argv.slice(2), '1.21.11', '1.17.1']);
const port = Number(process.env.CUBIT_GATE_PORT ?? 25701);
const failed = [];
const check = (name, ok, detail = '') => {
  if (!ok) failed.push(name);
  console.log(`  ${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

// Each block with the likeness an older version is to hold.
const BLOCKS = {
  brittle_ice: 'packed_ice',
  packed_ice_bricks: 'packed_ice',
  chiseled_packed_ice: 'packed_ice',
  packed_ice_brick_slab: 'prismarine_brick_slab',
  packed_ice_brick_stairs: 'prismarine_brick_stairs',
  packed_ice_brick_wall: 'prismarine_wall',
  snow_bricks: 'snow_block',
  snow_brick_slab: 'quartz_slab',
  snow_brick_stairs: 'quartz_stairs',
  snow_brick_wall: 'diorite_wall',
  calcite_pillar: 'calcite',
  calcite_slab: 'diorite_slab',
  calcite_stairs: 'diorite_stairs',
  calcite_wall: 'diorite_wall',
  polished_calcite: 'polished_diorite',
  polished_calcite_slab: 'polished_diorite_slab',
  polished_calcite_stairs: 'polished_diorite_stairs',
  polished_calcite_wall: 'diorite_wall',
  polished_calcite_bricks: 'polished_diorite',
  polished_calcite_brick_slab: 'polished_diorite_slab',
  polished_calcite_brick_stairs: 'polished_diorite_stairs',
  polished_calcite_brick_wall: 'diorite_wall',
  chiseled_soulshale: 'chiseled_deepslate',
  ice_crystal: 'amethyst_cluster',
  icicle: 'air',
};
const X = 0;
const Y = 200;
const Z = 0;
const up = negative ? 1 : 0;
const names = Object.keys(BLOCKS);
const placeOf = (i) => [X + 2 + 2 * (i % 13), Y + 1, Z + 2 + 3 * Math.floor(i / 13)];
const looked = ([x, y, z]) => [x, y + up, z];
const at = { chest: [X + 4, Y + 1, Z + 12], frostbite: [X + 12, Y + 1, Z + 12], wet: [X + 18, Y + 1, Z + 12], hanging: [X + 24, Y + 3, Z + 12] };
// 5 x 3 x 6 blocks, no side of it on a multiple of four.
const FROM = [X + 5, Y + 21, Z + 5];
const TO = [X + 9, Y + 23, Z + 10];
const within = [FROM, TO].map((p) => p.join(' ')).join(' ');
const size = [0, 1, 2].reduce((n, i) => n * (TO[i] - FROM[i] + 1), 1);
const AROUND = [FROM.map((v) => v - 2), TO.map((v) => v + 2)];
const all = [0, 1, 2].reduce((n, i) => n * (AROUND[1][i] - AROUND[0][i] + 1), 1);
const area = (version) => forceload(version, [X, Z, X + 31, Z + 31]);
const p = (a) => a.join(' ');

console.log(`== The room, by Java ${NEWEST}`);
const J = prepare(out, 'convert-ice', NEWEST, port);
const made = await runServer(J.dir, J.java, [
  ...area(NEWEST),
  'gamerule spawn_mobs false',
  'say LOADED',
  `fill ${X} ${Y} ${Z} ${X + 31} ${Y} ${Z + 15} packed_ice`,
  `fill ${X} ${Y + 1} ${Z} ${X + 31} ${Y + 30} ${Z + 15} air`,
  ...names.map((b, i) => `setblock ${p(placeOf(i))} ${b}${b === 'icicle' || b === 'ice_crystal' ? `[${b === 'icicle' ? 'vertical_direction' : 'facing'}=up]` : ''}`),
  `setblock ${X + 24} ${Y + 4} ${Z + 12} packed_ice`,
  `setblock ${p(at.hanging)} icicle[vertical_direction=down]`,
  `setblock ${p(at.wet)} ice_crystal[facing=up,waterlogged=true]`,
  `setblock ${p(at.chest)} chest{Items:[{Slot:4b,id:"minecraft:ice_ball",count:9}]}`,
  // Under a roof: it burns in the sun.
  `fill ${at.frostbite[0] - 2} ${Y + 4} ${at.frostbite[2] - 2} ${at.frostbite[0] + 2} ${Y + 4} ${at.frostbite[2] + 2} packed_ice`,
  `summon frostbite ${at.frostbite[0] + 0.5} ${at.frostbite[1]} ${at.frostbite[2] + 0.5} {NoAI:1b,PersistenceRequired:1b,CustomName:"Rime"}`,
  `fillbiome ${p(AROUND[0])} ${p(AROUND[1])} plains`,
  `fillbiome ${within} ice_caves`,
  ...names.map((b, i) => blockIs(`made_${b}`, placeOf(i), b)).map(([, c]) => c),
]);
const placed = names.filter((b) => saidIn(made).has(`made_${b}`));
check(`The server placed all ${names.length} blocks`, placed.length === names.length, names.filter((b) => !placed.includes(b)).join(' ') || problemsIn(made).slice(0, 2).join(' | '));

console.log('== In Bedrock');
const B = prepareBedrock(out, 'convert-ice-bedrock', serverVersion());
rmSync(B.world, { recursive: true, force: true });
mkdirSync(path.dirname(B.world), { recursive: true });
const there = cubit(['convert', J.world, B.world, 'bedrock'], J.env);
if (!there.ok) throw new Error(there.out.slice(-800));
check('Cubit reads every record of it back', /back byte for byte/.test(verify(B.world)), verify(B.world));
scriptProbe(B.dir, B.world);
const s = server(B.dir);
await s.until(/Server started/, 600000);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'randomtickspeed 0']) await s.command(`gamerule ${r}`);
await s.command(`tickingarea add ${X} 0 ${Z} ${X + 31} 0 ${Z + 31} work true`);
await loaded(s, [[X, Z, X + 31, Z + 31]]);
const wrong = [];
for (const [i, b] of names.entries()) {
  const is = await blockInfo(s, looked(placeOf(i)));
  if (is?.type !== `minecraft:${b}`) wrong.push(`${b}: ${is?.type}`);
}
check('The game finds every block', wrong.length === 0, `${wrong.length} wrong ${wrong.slice(0, 5).join('; ')}`);
check('The icicle that hangs', (await blockInfo(s, looked(at.hanging)))?.type === 'minecraft:icicle');
check('The crystal in water', (await blockInfo(s, looked(at.wet)))?.water === true);
const chest = await blockInfo(s, looked(at.chest));
check('Nine ice balls in their slot', chest?.at?.[4] === 'minecraft:ice_ball*9', JSON.stringify(chest?.at));
const mobs = await gameEntities(s);
check('The frostbite, by its name', mobs.some((e) => e.type === 'minecraft:frostbite' && e.name === 'Rime'), `${mobs.length} entities`);
const biome = async (from, to) => [...(await biomesIn(s, looked(from), looked(to)))].map(([k, n]) => `${k.replace('minecraft:', '')}=${n}`).sort().join(' ');
const inside = await biome(FROM, TO);
const around = await biome(...AROUND);
check('The ice caves in every block of their box', inside === `ice_caves=${size}`, inside);
check('And in none around it', around === `ice_caves=${size} plains=${all - size}`, around);
const complaints = s.log.split(/\r?\n/).filter((l) => /\b(WARN|ERROR)\]/.test(l) && !/allow ?list|Xbox|authentication|telemetry|content log|outside of the world|=====|WARN\]\s*$|CUBIT/i.test(l));
check('The server has nothing to complain of', complaints.length === 0, complaints.slice(0, 3).join(' | '));
await s.stop();

/** The world `from` as `version`, for its server to answer `asks`. */
async function judge(name, from, version, asks) {
  const K = prepare(out, name, version, port + 1);
  rmSync(K.world, { recursive: true, force: true });
  const r = cubit(['convert', from, K.world, version], J.env);
  if (!r.ok) throw new Error(r.out.slice(-800));
  const log = await runServer(K.dir, K.java, [...area(version), 'say LOADED', '', '', ...asks.map(([, c]) => c)]);
  const missing = asks.map(([w]) => w).filter((w) => !saidIn(log).has(w));
  check(`Java ${version} finds all ${asks.length}`, missing.length === 0, `${missing.length} missing ${missing.slice(0, 8).join(' ')}`);
  check('The server has nothing to complain of', problemsIn(log).length === 0, problemsIn(log).slice(0, 3).join(' | ').slice(0, 400));
}

console.log('== Back to Java');
const biomeIs = (word, place, b) => [word, `execute if biome ${p(looked(place))} minecraft:${b} run say ${word}`];
const corners = [0, 1, 2, 3, 4, 5, 6, 7].map((c) => [0, 1, 2].map((i) => (c & (1 << i) ? TO[i] : FROM[i])));
const beside = corners.map((c) => c.map((v, i) => (v === FROM[i] ? v - 1 : v + 1)));
await judge('convert-ice-back', B.world, NEWEST, [
  ...names.map((b, i) => blockIs(b, looked(placeOf(i)), b)),
  blockIs('hanging', looked(at.hanging), 'icicle[vertical_direction=down]'),
  blockIs('wet', looked(at.wet), 'ice_crystal[facing=up,waterlogged=true]'),
  ['balls', `execute if items block ${p(looked(at.chest))} container.4 ice_ball[count=9] run say balls`],
  ['frostbite', 'execute if entity @e[type=frostbite,name=Rime] run say frostbite'],
  ...corners.map((c, i) => biomeIs(`in${i}`, c, 'ice_caves')),
  ...beside.map((c, i) => biomeIs(`out${i}`, c, 'plains')),
]);

for (const version of versions) {
  console.log(`== As ${version}`);
  await judge(
    'convert-ice-older',
    J.world,
    version,
    names.map((b, i) => blockIs(b, looked(placeOf(i)), BLOCKS[b])),
  );
}

if (negative) {
  // Every block is looked for where air is: each of these must have been missed.
  const must = ['The game finds every block', `Java ${NEWEST} finds all ${names.length + 4 + 16}`, ...versions.map((v) => `Java ${v} finds all ${names.length}`)];
  const ok = must.every((m) => failed.includes(m));
  console.log(`negative control: ${ok ? 'PASS' : 'FAIL'}`);
  process.exit(ok ? 0 : 1);
}
console.log(`gate: ${failed.length === 0 ? 'PASS' : `FAIL (${failed.length})`}`);
process.exit(failed.length === 0 ? 0 : 1);
