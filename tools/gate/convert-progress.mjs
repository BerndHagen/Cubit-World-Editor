// What players did and what maps show, converted to older versions and
// judged by each version's own server.
//
//   node tools/gate/convert-progress.mjs <java version>... [--negative] [--out <folder>]
//
// The 26.4.1 server makes the source: Cubit draws a map from an
// empty one, a frame shows the same map, advancements are granted, single
// steps of others too, and recipes learned. The map's file is then painted
// with every colour, and statistics are written in the form the server left
// them in, some of things older versions do not have.
//
// Cubit joins the converted world on each version's server, which must
//   - send the client the map's pixels as they were, a colour it lacks as
//     one it has (the packet is found by its 16,384 bytes);
//   - tell the advancements done, the single steps and the recipes known;
//   - keep the statistics under its own names when it saves them;
//   - name nothing in them as unknown in its log.
// With --negative the maps, statistics, advancements and recipes are taken
// out of the converted world again: none may be found.
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { gunzipSync, gzipSync } from 'node:zlib';

import { offlineUuid } from './bot.mjs';
import { cubit, parseArgs, verify } from './lib.mjs';
import { prepareOpen, session, sleep } from './player-session.mjs';

const { versions, negative, out } = parseArgs();
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25671);
const FROM = '26.4.1';
const uuid = offlineUuid('Cubit');
const failed = [];
let where = '';
const say = (name, good, detail) => {
  if (!good) failed.push(`${where}: ${name}`);
  console.log(`  ${good ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
/** With --negative every check of something converted must fail. */
const check = (name, ok, detail = '') => say(`${name}${negative ? ' (not there)' : ''}`, negative ? !ok : ok, detail);
const always = (name, ok, detail = '') => say(name, ok, detail);
const parts = (v) => v.split('.').map(Number);
const before = (a, b) => {
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) < (y[i] ?? 0);
  return false;
};

/** Where the pixels of a map file's bytes begin. */
const pixelsAt = (nbt) => {
  const at = nbt.indexOf(Buffer.from('\x07\x00\x06colors\x00\x00\x40\x00', 'latin1'));
  if (at < 0) throw new Error('the map file holds no 16,384 colours');
  return at + 13;
};
const SIZE = 16384;
/** The pixels a packet brings of a whole map: 128 columns and rows from 0, 0, then that many bytes. */
const whole = Buffer.from([128, 128, 0, 0, 0x80, 0x80, 0x01]);

// ----- The source
where = 'source';
console.log(`== the source, made by the ${FROM} server`);
const source = prepareOpen(out, 'convert-progress-source', FROM, PORT);
const RECIPES = ['stick', 'cherry_planks', 'torch', 'copper_torch'];
const made = await session({ dir: source.dir, java: source.java, version: FROM, port: PORT }, async (tell, [bot]) => {
  tell('gamemode survival Cubit');
  tell('item replace entity Cubit hotbar.0 with map');
  // The server takes no clicks in a player's first seconds; the map once drawn takes none of these.
  for (let i = 0; i < 12; i++) {
    await sleep(1000);
    bot.use();
  }
  for (const c of [
    'gamemode creative Cubit',
    'advancement revoke Cubit everything',
    'advancement grant Cubit only minecraft:story/mine_stone',
    'advancement grant Cubit only minecraft:adventure/use_lodestone',
    'advancement grant Cubit only minecraft:adventure/heart_transplanter',
    'advancement grant Cubit only minecraft:adventure/adventuring_time minecraft:snowy_plains',
    'advancement grant Cubit only minecraft:adventure/adventuring_time minecraft:desert',
    'advancement grant Cubit only minecraft:adventure/kill_all_mobs minecraft:zombified_piglin',
    ...RECIPES.map((r) => `recipe give Cubit minecraft:${r}`),
  ]) tell(c);
  await sleep(4000);
  tell('data get entity Cubit Inventory');
  // Off the hand: a map held draws what is around.
  tell('item replace entity Cubit hotbar.5 from entity Cubit hotbar.0');
  tell('item replace entity Cubit hotbar.0 with air');
  tell('execute at Cubit run setblock ~3 ~1 ~ stone');
  tell('execute at Cubit run summon item_frame ~2 ~1 ~ {Facing:4b,Fixed:1b,Invulnerable:1b}');
  await sleep(500);
  tell('item replace entity @e[type=item_frame,limit=1,sort=nearest,x=0,y=0,z=0] contents from entity Cubit hotbar.5');
  await sleep(1500);
});
const mapFile = path.join(source.world, 'data', 'minecraft', 'maps', '0.dat');
always('the server drew a map', existsSync(mapFile), made.match(/entity data: .*/)?.[0]?.slice(0, 200) ?? '');
const statsFile = path.join(source.world, 'players', 'stats', `${uuid}.json`);
always('and counted', existsSync(statsFile));
if (failed.length) process.exit(1);
const nbt = gunzipSync(readFileSync(mapFile));
const at = pixelsAt(nbt);
always('with a mark for the frame', nbt.includes('entity_id'));
for (let i = 0; i < SIZE; i++) nbt[at + i] = i % 248;
const pixels = Buffer.from(nbt.subarray(at, at + SIZE));
writeFileSync(mapFile, gzipSync(nbt));
const stats = JSON.parse(readFileSync(statsFile, 'utf8'));
always('in the form known', stats.stats['minecraft:custom']?.['minecraft:play_time'] > 0 && stats.DataVersion === 5141, Object.keys(stats.stats).join(' '));
Object.assign(stats.stats['minecraft:custom'], { 'minecraft:jump': 1234, 'minecraft:happy_ghast_one_cm': 777 });
stats.stats['minecraft:mined'] = { 'minecraft:short_grass': 31, 'minecraft:stone': 41, 'minecraft:pale_oak_log': 59 };
stats.stats['minecraft:crafted'] = { 'minecraft:iron_chain': 26, 'minecraft:turtle_scute': 53 };
stats.stats['minecraft:killed'] = { 'minecraft:zombified_piglin': 58, 'minecraft:creaking': 97 };
writeFileSync(statsFile, JSON.stringify(stats));

// The land around the player is enough, and converts in a second.
const [x, z] = made.match(/Cubit\[[^\]]*\] logged in with entity id \d+ at \((?:\[[^\]]*\])?(-?[\d.]+), -?[\d.]+, (-?[\d.]+)\)/)?.slice(1).map((n) => Math.floor(Number(n) / 512)) ?? [0, 0];
for (const d of ['overworld', 'the_nether', 'the_end'])
  for (const kind of ['region', 'entities', 'poi']) {
    const dir = path.join(source.world, 'dimensions', 'minecraft', d, kind);
    for (const f of existsSync(dir) ? readdirSync(dir) : []) if (d !== 'overworld' || f !== `r.${x}.${z}.mca`) rmSync(path.join(dir, f));
  }

// ----- Each version
for (const version of versions) {
  where = version;
  console.log(`== ${version}`);
  const P = prepareOpen(out, 'convert-progress', version, PORT);
  rmSync(P.world, { recursive: true, force: true });
  const r = cubit(['convert', source.world, P.world, version]);
  for (const l of r.out.split(/\r?\n/).filter((l) => /\bmaps?\b|statistic|advancement|recipe|Scoreboard/i.test(l))) console.log(`    ${l}`);
  always('converted', r.ok, r.ok ? '' : r.out.slice(-300));
  always('every record reads back', /back byte for byte/.test(verify(P.world)), verify(P.world));
  const split = !before(version, '26.1');
  const statsAt = path.join(P.world, split ? 'players/stats' : 'stats');
  if (negative) {
    for (const d of [statsAt, path.join(P.world, split ? 'players/advancements' : 'advancements'), path.join(P.world, 'data', 'minecraft', 'maps')]) rmSync(d, { recursive: true, force: true });
    for (const d of ['data/map_0.dat', 'data/idcounts.dat', `${split ? 'players/data' : 'playerdata'}/${uuid}.dat`]) rmSync(path.join(P.world, d), { force: true });
  }
  let shown = null;
  const seen = (data) => {
    const i = data.length > SIZE ? data.indexOf(whole) : -1;
    if (i >= 0 && data.length >= i + whole.length + SIZE) shown ??= Buffer.from(data.subarray(i + whole.length, i + whole.length + SIZE));
  };
  const lodestone = before(version, '1.21.5') ? 'nether' : 'adventure';
  const has = (word, what) => [word, `advancements={minecraft:${what}}`];
  const asked = [
    has('MINE', 'story/mine_stone=true'),
  ];
  if (!before(version, '1.16')) asked.push(has('LODESTONE', `${lodestone}/use_lodestone=true`));
  if (!before(version, '1.21.11')) asked.push(has('HEART', 'adventure/heart_transplanter=true'));
  const log = await session({ dir: P.dir, java: P.java, version, port: PORT, seen }, async (tell) => {
    for (const [word, what] of asked) tell(`execute if entity @a[name=Cubit,${what}] run say ${word}`);
    tell('execute if entity @a[name=Cubit,advancements={minecraft:story/iron_tools=true}] run say WRONG');
    tell('data get entity Cubit recipeBook.recipes');
    await sleep(3000);
  });
  const said = new Set([...log.matchAll(/\[(?:Server|@)\] ([A-Z]+)/g)].map((m) => m[1]));
  for (const [word] of asked) check(`the server tells ${word}`, said.has(word));
  always('and none that was not', !said.has('WRONG'));
  const known = log.match(/entity data: \[.*/g)?.at(-1) ?? '';
  const want = ['stick', 'torch', ...(before(version, '1.19.4') ? [] : ['cherry_planks']), ...(before(version, '1.21.9') ? [] : ['copper_torch'])];
  // The game teaches a newcomer the crafting table only.
  check(`the recipes ${want.join(', ')} are known`, want.every((n) => known.includes(`"minecraft:${n}"`)), known.slice(0, 200));
  const colors = before(version, '1.16') ? 208 : before(version, '1.17') ? 236 : 248;
  const same = shown ? [...pixels].filter((p, i) => (p < colors ? shown[i] === p : shown[i] >= 4 && shown[i] < colors)).length : 0;
  check('the map shows what it showed', same === SIZE, `${same} of ${SIZE} pixels`);
  // Single steps: selectors cannot name those with a colon, so they are read from what the server saved.
  const stepsAt = path.join(P.world, split ? 'players/advancements' : 'advancements', `${uuid}.json`);
  const steps = existsSync(stepsAt) ? JSON.parse(readFileSync(stepsAt, 'utf8')) : {};
  for (const [of, step] of [
    ['adventuring_time', 'desert'],
    ['adventuring_time', before(version, '1.18') ? 'snowy_tundra' : 'snowy_plains'],
    ['kill_all_mobs', before(version, '1.16') ? 'zombie_pigman' : 'zombified_piglin'],
  ]) check(`the server keeps the step ${step}`, `minecraft:${step}` in (steps[`minecraft:adventure/${of}`]?.criteria ?? {}));
  const file = path.join(statsAt, `${uuid}.json`);
  const kept = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')).stats : {};
  const older = (then, name, now) => (before(version, then) ? name : now);
  for (const [kind, name, n] of [
    ['custom', 'jump', 1234],
    ['mined', 'stone', 41],
    ['mined', older('1.20.3', 'grass', 'short_grass'), 31],
    ['crafted', older('1.20.5', 'scute', 'turtle_scute'), 53],
    ...(before(version, '1.16') ? [] : [['crafted', older('1.21.9', 'chain', 'iron_chain'), 26]]),
    ['killed', older('1.16', 'zombie_pigman', 'zombified_piglin'), 58],
  ]) {
    const got = kept[`minecraft:${kind}`]?.[`minecraft:${name}`];
    check(`the server keeps ${kind} ${name}`, got === n, `${got}`);
  }
  const time = kept['minecraft:custom']?.[`minecraft:${older('1.17', 'play_one_minute', 'play_time')}`];
  check('and the time played, counting on', time > stats.stats['minecraft:custom']['minecraft:play_time'], `${time}`);
  const complaints = log.split(/\r?\n/).filter((l) => /\/(WARN|ERROR)\]/.test(l) && /stat|advancement|recipe|map|Cubit/i.test(l) && !/offline|online-mode|moved (too quickly|wrongly)|Can't keep up/i.test(l));
  for (const l of complaints.slice(0, 5)) console.log(`    ${l.slice(0, 220)}`);
  always('the server finds nothing unknown', complaints.length === 0, `${complaints.length}`);
}
console.log(failed.length ? `\ngate: FAIL\n  ${failed.join('\n  ')}` : `\n${negative ? 'negative control' : 'gate'}: PASS`);
if (!failed.length) for (const v of [...versions.map((v) => `convert-progress-${v}`), `convert-progress-source-${FROM}`]) rmSync(path.join(out, v), { recursive: true, force: true });
process.exit(failed.length ? 1 : 0);
