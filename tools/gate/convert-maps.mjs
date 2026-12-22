// Maps between the editions, judged by both games' own servers.
//
//   node tools/gate/convert-maps.mjs [java version]... [--negative] [--out <folder>]
//
// The 26.4.1 server makes the source: Cubit draws a map from an empty one,
// which then hangs in a frame, turned, and lies in a chest. The map's file is painted
// with every colour. Converted to Bedrock,
//   - its record must have the form of those the Bedrock server makes: the
//     server fills a chest with buried treasure maps in the same world, and
//     the keys and their types are compared;
//   - the server must mark the frame on the map in it and keep what it shows;
//   - a comparator the server puts behind the frame must read how far its
//     item is turned;
//   - the items must name it, and still do once the server saved the world.
// The world the Bedrock server saved is then converted to each Java version,
// whose server must
//   - send the client the pixels of the frame's map as the source had them;
//   - hold in the treasure maps' chest items whose files show what the
//     Bedrock server drew, colour by colour.
//
// What the maps look like to a Bedrock player nobody sees here: that takes
// the game's client.
//
// With --negative the map records are taken from the Bedrock world before
// Java gets it: no map may be found.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { gunzipSync, gzipSync } from 'node:zlib';

import { prepare as prepareBedrock, server, serverVersion } from './bedrock.mjs';
import { cubit, parseArgs, repo, verify } from './lib.mjs';
import { prepareOpen, session, sleep } from './player-session.mjs';

const given = process.argv.slice(2);
const { versions, negative, out } = parseArgs(given.some((a) => /^\d/.test(a)) ? undefined : [...given, '26.4.1']);
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25683);
const FROM = '26.4.1';
const SIZE = 16384;
const failed = [];
let where = 'source';
const say = (name, good, detail) => {
  if (!good) failed.push(`${where}: ${name}`);
  console.log(`  ${good ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const always = (name, ok, detail = '') => say(name, ok, detail);
/** With --negative every check of a map in Java must fail. */
const check = (name, ok, detail = '') => say(`${name}${negative ? ' (not there)' : ''}`, negative ? !ok : ok, detail);
const parts = (v) => v.split('.').map(Number);
const before = (a, b) => {
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) < (y[i] ?? 0);
  return false;
};
const example = (name, ...args) => execFileSync(path.join(repo, 'target', 'release', 'examples', `${name}.exe`), args, { maxBuffer: 1 << 28 });
const mapKeys = (world) =>
  example('keys', path.join(world, 'db'), 'names').toString('latin1').split(/\r?\n/).flatMap((l) => l.match(/\bmap_-?\d+/) ?? []);
const record = (world, key) => example('get', path.join(world, 'db'), key);
const pixelsAt = (nbt) => {
  const at = nbt.indexOf(Buffer.from('\x07\x00\x06colors\x00\x00\x40\x00', 'latin1'));
  if (at < 0) throw new Error('the map file holds no 16,384 colours');
  return at + 13;
};
const whole = Buffer.from([128, 128, 0, 0, 0x80, 0x80, 0x01]);

/** The 16,384 colours of a Bedrock record, four bytes each. */
const colorsAt = (bytes) => bytes.indexOf(Buffer.from('\x07\x06\x00colors\x00\x00\x01\x00', 'latin1')) + 13;
const rgba = (bytes) => bytes.subarray(colorsAt(bytes), colorsAt(bytes) + SIZE * 4);

console.log(`== the source, made by the ${FROM} server`);
const source = prepareOpen(out, 'convert-maps-source', FROM, PORT);
const made = await session({ dir: source.dir, java: source.java, version: FROM, port: PORT }, async (tell, [bot]) => {
  tell('gamemode survival Cubit');
  tell('item replace entity Cubit hotbar.0 with map');
  for (let i = 0; i < 12; i++) {
    await sleep(1000);
    bot.use();
  }
  tell('gamemode creative Cubit');
  tell('item replace entity Cubit hotbar.5 from entity Cubit hotbar.0');
  tell('item replace entity Cubit hotbar.0 with air');
  tell('execute at Cubit run setblock ~3 ~1 ~ stone');
  tell('execute at Cubit run summon item_frame ~2 ~1 ~ {Facing:4b,Invulnerable:1b}');
  tell('execute at Cubit run setblock ~ ~3 ~3 chest');
  await sleep(500);
  tell('item replace entity @e[type=item_frame,limit=1,sort=nearest,x=0,y=0,z=0] contents from entity Cubit hotbar.5');
  tell('data modify entity @e[type=item_frame,limit=1,sort=nearest,x=0,y=0,z=0] ItemRotation set value 3b');
  tell('execute at Cubit run item replace block ~ ~3 ~3 container.4 from entity Cubit hotbar.5');
  // Explorer maps, which say what they mark: one all versions know, one since 26.3; and a banner on the map.
  for (const [slot, item, sign, off] of [[5, 'buried_treasure_map', 'red_x', 4], [6, 'buried_mineshaft_map', 'mineshaft', -8]])
    tell(`execute at Cubit run item replace block ~ ~3 ~3 container.${slot} with ${item}[map_id=0,map_decorations={"+":{type:"minecraft:${sign}",x:${off}.0d,z:7.0d,rotation:180.0f}}]`);
  tell('execute at Cubit run data get block ~ ~3 ~3');
  await sleep(1500);
});
const chest = made.match(/(-?\d+), (-?\d+), (-?\d+) has the following block data: (.*)/);
always('a map hangs in a frame and lies in a chest', /map_id/.test(chest?.[4] ?? ''), chest?.[4]?.slice(0, 160) ?? made.slice(-300));
if (failed.length) process.exit(1);
const at = chest.slice(1, 4).map(Number);
always('and explorer maps lie beside it', /buried_treasure_map/.test(chest[4]) && /buried_mineshaft_map/.test(chest[4]));
const stone = [at[0] + 3, at[1] - 2, at[2] - 3];
const mapFile = path.join(source.world, 'data', 'minecraft', 'maps', '0.dat');
const nbt = gunzipSync(readFileSync(mapFile));
const p0 = pixelsAt(nbt);
for (let i = 0; i < SIZE; i++) nbt[p0 + i] = i % 248;
const pixels = Buffer.from(nbt.subarray(p0, p0 + SIZE));
writeFileSync(mapFile, gzipSync(nbt));
const region = at.map((n) => Math.floor(n / 512));
for (const d of ['overworld', 'the_nether', 'the_end'])
  for (const kind of ['region', 'entities', 'poi']) {
    const dir = path.join(source.world, 'dimensions', 'minecraft', d, kind);
    for (const f of existsSync(dir) ? readdirSync(dir) : []) if (d !== 'overworld' || f !== `r.${region[0]}.${region[2]}.mca`) rmSync(path.join(dir, f));
  }

where = 'Bedrock';
console.log('== Bedrock');
const B = prepareBedrock(out, 'convert-maps-bedrock', serverVersion());
rmSync(B.world, { recursive: true, force: true });
mkdirSync(path.dirname(B.world), { recursive: true });
const toBedrock = cubit(['convert', source.world, B.world, 'bedrock']);
for (const l of toBedrock.out.split(/\r?\n/).filter((l) => /\bmaps?\b/i.test(l))) console.log(`    ${l}`);
always('converted', toBedrock.ok, toBedrock.ok ? '' : toBedrock.out.slice(-300));
always('nothing of map items is named as lost', !/map_id|what a map shows|map_decorations|_map, which/.test(toBedrock.out));
const ours = mapKeys(B.world);
always('the map and the larger ones around it are there', ours.length >= 1 && ours.includes('map_1'), ours.join(' '));
const first = record(B.world, 'map_1');
const items = () => cubit(['block-entities', B.world]).out.split(/\r?\n/).filter((l) => /map_uuid/.test(l));
always('the frame and the chest name it', items().join().split('map_uuid: 1L').length === 5, items().join(' | ').slice(0, 300));
always('the explorer maps are of their kinds', /Damage: 5s, Name: "minecraft:filled_map"/.test(items().join()) && /Damage: 24s, Name: "minecraft:filled_map"/.test(items().join()));
/** Where a record marks something of a type: the block's x. */
const markedAt = (bytes, type) => {
  const out = [];
  for (let i = bytes.indexOf('\x03\x06\x00blockX', 0, 'latin1'); i > 0; i = bytes.indexOf('\x03\x06\x00blockX', i + 1, 'latin1')) {
    const data = bytes.subarray(bytes.lastIndexOf('\x03\x03\x00rot', i, 'latin1'), i);
    const at = data.indexOf('\x03\x04\x00type', 0, 'latin1');
    if (at >= 0 && data.readInt32LE(at + 7) === type) out.push(bytes.readInt32LE(i + 9));
  }
  return out;
};
always('the map marks what they mark', markedAt(first, 4).join() === '4' && markedAt(first, 27).join() === '-8', `${markedAt(first, 4)} ${markedAt(first, 27)}`);
const s = server(B.dir);
await s.until(/Server started/, 600000);
const T = [at[0], at[1] + 3, at[2]];
await s.command(`tickingarea add circle ${at.join(' ')} 2 maps true`);
await sleep(6000);
await s.command(`setblock ${T.join(' ')} chest`);
for (let n = 0; n < 3; n++) console.log(`    ${await s.command(`loot insert ${T.join(' ')} loot "chests/shipwreck"`)}`);
// A comparator behind the block a frame hangs on gives how far its item is turned, and one.
await s.command(`setblock ${stone[0] + 1} ${stone[1] - 1} ${stone[2]} stone`);
await s.command(`setblock ${stone[0] + 1} ${stone[1]} ${stone[2]} unpowered_comparator ["minecraft:cardinal_direction"="west"]`);
await sleep(1000);
const complaints = s.log.split(/\r?\n/).filter((l) => /\b(WARN|ERROR)\]/.test(l) && !/allow ?list|Xbox|authentication|telemetry|content log|=====|WARN\]\s*$/i.test(l));
always('the server has nothing to complain of', complaints.length === 0, complaints.slice(0, 3).join(' | '));
await s.stop();
const saved = record(B.world, 'map_1');
always('the map shows what it showed once the server saved', rgba(saved).equals(rgba(first)) && rgba(saved).length === SIZE * 4);
// The server marks a frame on the map in it: it reads the frame, the item and the map.
const framed = markedAt(saved, 1);
always('and the server marked the frame on it', framed.includes(stone[0] - 1), `x ${framed.join(' ')}`);
always('and kept the other marks', markedAt(saved, 4).join() === '4' && markedAt(saved, 27).join() === '-8');
always('and the frame and the chest still name it', items().join().split('map_uuid: 1L').length === 5, items().join(' | ').slice(0, 300));
const signal = cubit(['block-entities', B.world]).out.split(/\r?\n/).find((l) => l.includes(`\t${stone[0] + 1} ${stone[1]} ${stone[2]}\t`)) ?? '';
always('a comparator behind the frame reads the turn of its item', /OutputSignal: 4\b/.test(signal), signal);
const theirs = mapKeys(B.world).filter((k) => !ours.includes(k));
always('the server made maps of its own', theirs.length > 0, theirs.join(' '));
if (!theirs.length) process.exit(1);
const types = (bytes) => {
  const names = [];
  for (const m of bytes.toString('latin1').matchAll(/([\x01-\x0c])([\x01-\x20])\x00([A-Za-z]+)/g)) if (m[3].length >= m[2].charCodeAt(0)) names.push(`${m[1].charCodeAt(0)} ${m[3].slice(0, m[2].charCodeAt(0))}`);
  return new Set(names);
};
// A treasure's map marks it: the keys of its one decoration ours do not have.
const mark = /^\d+ (data|key|rot|type|x|y|blockX|blockY|blockZ)$/;
const form = [...types(record(B.world, theirs[0]))].filter((k) => !mark.test(k)).sort();
always("ours has the form of the server's", form.join() === [...types(first)].filter((k) => !mark.test(k)).sort().join() && form.length === 13, form.join(', '));

// Which colour of Java's each of Bedrock's is, by the map painted with all.
const known = new Map();
for (let i = 0; i < 248; i++) known.set(rgba(first).readUInt32BE(i * 4), pixels[i]);
const drawn = theirs.map((k) => rgba(record(B.world, k))).filter((c) => c.some((b) => b));
always('and drew something on them', drawn.length > 0, `${drawn.length}`);

for (const version of versions) {
  where = version;
  console.log(`== ${version}`);
  const P = prepareOpen(out, 'convert-maps', version, PORT);
  rmSync(P.world, { recursive: true, force: true });
  const r = cubit(['convert', B.world, P.world, version]);
  for (const l of r.out.split(/\r?\n/).filter((l) => /\bmaps?\b/i.test(l))) console.log(`    ${l}`);
  always('converted', r.ok, r.ok ? '' : r.out.slice(-300));
  always('every record reads back', /back byte for byte/.test(verify(P.world)), verify(P.world));
  const split = !before(version, '26.1');
  const file = (n) => path.join(P.world, 'data', split ? `minecraft/maps/${n}.dat` : `map_${n}.dat`);
  if (negative) for (let n = 0; n < 50; n++) rmSync(file(n), { force: true });
  let shown = null;
  const seen = (data) => {
    const i = data.length > SIZE ? data.indexOf(whole) : -1;
    if (i < 0 || data.length < i + whole.length + SIZE) return;
    const got = Buffer.from(data.subarray(i + whole.length, i + whole.length + SIZE));
    if (!shown || got.filter((p, j) => p === pixels[j]).length > shown.filter((p, j) => p === pixels[j]).length) shown = got;
  };
  const log = await session({ dir: P.dir, java: P.java, version, port: PORT, seen }, async (tell) => {
    tell('gamemode creative Cubit');
    tell(`tp Cubit ${at[0]} ${at[1] + 1} ${at[2] - 2}`);
    await sleep(4000);
    tell(`execute if entity @e[type=item_frame,nbt={ItemRotation:3b,Facing:4b},x=${stone[0] - 1},y=${stone[1]},z=${stone[2]},distance=..2] run say FRAMED`);
    tell(`data get block ${T.join(' ')} Items`);
    tell(`data get block ${at.join(' ')} Items`);
    await sleep(3000);
  });
  const colors = before(version, '1.16') ? 208 : before(version, '1.17') ? 236 : 248;
  const same = shown ? [...pixels].filter((p, i) => (p < 4 ? shown[i] < 4 : p < colors ? shown[i] === p : shown[i] >= 4 && shown[i] < colors)).length : 0;
  check('the frame shows what it showed in the source', same === SIZE, `${same} of ${SIZE} pixels`);
  always('the frame hangs where it did, its item turned as it was', /\] FRAMED/.test(log));
  const [treasure = '', own = ''] = log.match(/has the following block data: .*/g) ?? [];
  const ids = (t) => [...t.matchAll(/(?:map_id"?|\bmap): (-?\d+)(L?)/g)].map((m) => `${m[1]}${m[2]}`);
  always("the chest's map is the source's by its number", ids(own).join() === '0,0,0', own.slice(0, 200));
  // 26.3 made each explorer map an item; before 1.20.5 a sign is a number, 26 the red X.
  const kinds = !before(version, '26.3') ? /buried_treasure_map/.test(own) && /buried_mineshaft_map/.test(own) : (own.match(/minecraft:filled_map/g) ?? []).length === 3 && /Buried Mineshaft Map/.test(own);
  always('the explorer maps are what the version calls them', kinds, own.slice(0, 500));
  const crosses = (t) => (before(version, '1.20.5') ? t.match(/\btype: 26b/g) : t.match(/"minecraft:red_x"/g)) ?? [];
  always('each says what it marks', crosses(own).length >= 1 && /\bx: 4\.0d/.test(own) && /"minecraft:mineshaft"/.test(own) === !before(version, '26.3'), `${crosses(own).length}`);
  always("so do the Bedrock server's treasure maps", crosses(treasure).length === ids(treasure).length, `${crosses(treasure).length}`);
  always('the treasure maps have numbers of their own', ids(treasure).length > 0 && new Set(ids(treasure)).size === ids(treasure).length && ids(treasure).every((n) => /^[1-9]\d*$/.test(n)), ids(treasure).join(' ') || treasure.slice(0, 200));
  for (const n of ids(treasure)) {
    const there = existsSync(file(n)) ? gunzipSync(readFileSync(file(n))) : null;
    const got = there?.subarray(pixelsAt(there), pixelsAt(there) + SIZE);
    // The closest colour is as right as the same one, but only where Java lacks it.
    const best = Math.max(0, ...drawn.map((c) => (got ? [...got].filter((p, i) => (known.has(c.readUInt32BE(i * 4)) && known.get(c.readUInt32BE(i * 4)) < colors ? p === known.get(c.readUInt32BE(i * 4)) || (p < 4 && c[i * 4 + 3] === 0) : p >= 4)).length : 0)));
    const exact = drawn.length ? Math.max(...drawn.map((c) => { let k = 0; for (let i = 0; i < SIZE; i++) if (known.has(c.readUInt32BE(i * 4))) k++; return k; })) : 0;
    check(`treasure map ${n} shows what the Bedrock server drew`, best === SIZE, `${best} of ${SIZE} pixels, ${exact} of a colour Java has`);
  }
  const wrong = log.split(/\r?\n/).filter((l) => /\/(WARN|ERROR)\]/.test(l) && /\bmap|item|Cubit/i.test(l) && !/offline|online-mode|moved (too quickly|wrongly)|Can't keep up/i.test(l));
  always('the server finds nothing wrong', wrong.length === 0, wrong.slice(0, 3).join(' | ').slice(0, 300));
}
console.log(failed.length ? `\ngate: FAIL\n  ${failed.join('\n  ')}` : `\n${negative ? 'negative control' : 'gate'}: PASS`);
if (!failed.length) for (const v of [...versions.map((v) => `convert-maps-${v}`), `convert-maps-source-${FROM}`]) rmSync(path.join(out, v), { recursive: true, force: true });
process.exit(failed.length ? 1 : 0);
