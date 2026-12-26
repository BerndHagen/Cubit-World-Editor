// Block entities copied between a Java and a Bedrock world, converted by
// Cubit (crates/cubit-bedrock/src/block_entities.rs) and judged by both
// games.
//
// Java to Bedrock. The Java 26.3 server places, in a row: a chest named
// "Loot" holding diamonds, a book and quill with two pages and a red
// shulker box with apples in it; a trapped chest, a barrel, a hopper, a
// dispenser, a dropper and a blue shulker box, each with items; a furnace
// (a stick to smelt, coal); a brewing stand (a potion, a stick as its
// ingredient, blaze powder); a sign (blue glowing lines in front, a line
// at the back, waxed); a red banner with two patterns; a lectern with the
// book open at its second page; a jukebox playing "cat"; an unlit
// campfire with beef in its third place; a decorated pot of two patterns with
// diamonds; a spawner of zombified piglins; a beacon of haste and
// regeneration; a crafter with three slots locked; a beehive with a bee and
// a command block whose command Bedrock says the same way. Cubit pastes the row into a Bedrock world the Bedrock
// Dedicated Server made (through the app's native module, convert-paste.mjs);
// the paste loses nothing of it. The server tells through its
// Script API each container's items slot by slot (the brewing stand's in
// Bedrock's own places), the sign's text, colour and wax and the jukebox's
// record; when it has saved, Cubit reads what it wrote: the chest's name
// and the shulker box's apples in it, the banner's patterns, the lectern's
// book and page, the campfire's beef, the pot's sherds and diamonds, the
// spawner's mob, the beacon's effects, the crafter's locked slots.
//
// Bedrock to Java. The Bedrock server fills a chest, a barrel, a furnace and
// a brewing stand, writes a sign and plays a record in a jukebox; Cubit
// pastes them into a Java world, with the row of the first part as the
// Bedrock server saved it, and the Java server tells (`data get block`)
// each as it was.
//
// With --negative Cubit pastes the blocks' box without anything in it: the
// checks of what they hold fail.
//
//   cargo build --release -p cubit-cli; (cd app; npm run native)
//   node tools/gate/bedrock-block-entities.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the Bedrock server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { blockInfo, loaded, prepare as prepareBedrock, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { nativeModule, prepare as prepareJava, repo, runServer } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
if (!existsSync(nativeModule)) throw new Error(`${nativeModule} is missing; run npm run native in app/`);
const pasteScript = path.join(path.dirname(fileURLToPath(import.meta.url)), 'convert-paste.mjs');
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const paste = (from, to, box, at) => {
  const r = spawnSync(process.execPath, [pasteScript, nativeModule, from, to, ...box.map(String), ...at.map(String)], { encoding: 'utf8' });
  console.log(r.stdout.split(/\r?\n/).filter((l) => l && !l.startsWith('FIT')).join('\n'));
  if (r.status !== 0) throw new Error(`the paste failed: ${r.stderr}`);
  return JSON.parse(/^FIT (.*)$/m.exec(r.stdout)?.[1] ?? 'null');
};
const lostText = (fit) => (fit?.dataLost ?? []).map((l) => `${l.what} x${l.count}`).join('; ');
/** Every block entity record of a Bedrock world, by its position `x y z`. */
const records = (world) =>
  new Map(
    spawnSync(cubitExe, ['block-entities', world], { encoding: 'utf8', maxBuffer: 1 << 28 })
      .stdout.split(/\r?\n/)
      .filter(Boolean)
      .map((l) => l.split('\t'))
      .map(([, at, record]) => [at, record]),
  );

// ----- The row Java places, two apart along x from 100, at y 200, z 100.
const item = (id, n, extra = '') => `{id:"minecraft:${id}",count:${n}${extra}}`;
const book = `components:{"minecraft:writable_book_content":{pages:["First","Second"]}}`;
const made = [
  ['chest', `chest{CustomName:"Loot",Items:[{Slot:0b,id:"minecraft:diamond",count:5},{Slot:13b,id:"minecraft:writable_book",count:1,${book}},{Slot:26b,id:"minecraft:red_shulker_box",count:1,components:{"minecraft:container":[{slot:3,item:${item('apple', 2)}}]}}]}`],
  ['trapped', `trapped_chest{Items:[{Slot:4b,id:"minecraft:gold_ingot",count:7}]}`],
  ['barrel', `barrel{Items:[{Slot:9b,id:"minecraft:emerald",count:3}]}`],
  ['hopper', `hopper{Items:[{Slot:2b,id:"minecraft:redstone",count:8}]}`],
  ['dispenser', `dispenser{Items:[{Slot:8b,id:"minecraft:arrow",count:16}]}`],
  ['dropper', `dropper{Items:[{Slot:1b,id:"minecraft:bone",count:2}]}`],
  ['shulker', `blue_shulker_box{Items:[{Slot:20b,id:"minecraft:iron_ingot",count:11}]}`],
  ['furnace', `furnace{Items:[{Slot:0b,id:"minecraft:stick",count:1},{Slot:1b,id:"minecraft:coal",count:4}]}`],
  ['brewing', `brewing_stand{Fuel:20,Items:[{Slot:0b,id:"minecraft:potion",count:1},{Slot:3b,id:"minecraft:stick",count:1},{Slot:4b,id:"minecraft:blaze_powder",count:2}]}`],
  ['sign', `oak_sign{is_waxed:1b,front_text:{has_glowing_text:1b,color:"blue",messages:["One","Two","",""]},back_text:{messages:["","","","Four"]}}`],
  ['banner', `red_banner{patterns:[{color:"white",pattern:"minecraft:stripe_top"},{color:"black",pattern:"minecraft:creeper"}]}`],
  ['lectern', `lectern[has_book=true]{Page:1,Book:{id:"minecraft:writable_book",count:1,${book}}}`],
  ['jukebox', `jukebox{RecordItem:${item('music_disc_cat', 1)}}`],
  ['campfire', `campfire[lit=false]{Items:[{Slot:2b,id:"minecraft:beef",count:1}]}`],
  ['pot', `decorated_pot{sherds:{back:"minecraft:angler_pottery_sherd",front:"minecraft:skull_pottery_sherd"},item:${item('diamond', 3)}}`],
  ['spawner', `spawner{SpawnData:{entity:{id:"minecraft:zombified_piglin"}},Delay:5s}`],
  ['beacon', `beacon{primary_effect:"minecraft:haste",secondary_effect:"minecraft:regeneration"}`],
  ['crafter', `crafter{disabled_slots:[I;0,4,8]}`],
  ['beehive', `beehive{bees:[{entity_data:{id:"minecraft:bee"},min_ticks_in_hive:600,ticks_in_hive:0}]}`],
  ['command', `command_block{Command:"say hi"}`],
];
const javaAt = (n) => [100 + 2 * n, 200, 100];
const index = (name) => made.findIndex(([n]) => n === name);
const LAST = javaAt(made.length - 1)[0];

const J = prepareJava(out, 'block-entities-java', '26.4.1', 25681);
const jlog = await runServer(J.dir, J.java, [
  'forceload add 96 96 160 112',
  'say LOADED',
  '',
  '',
  `fill 99 199 99 ${LAST + 1} 199 101 stone`,
  ...made.map(([, s], n) => `setblock ${javaAt(n).join(' ')} ${s}`),
]);
const placed = (jlog.match(/Changed the block/g) ?? []).length;
if (placed !== made.length) throw new Error(`the Java server placed ${placed} of ${made.length}:\n${jlog.slice(-3000)}`);
// Java takes data it cannot read with a warning, and drops it: the row must be what it says.
if (/Serialization errors/.test(jlog)) throw new Error(`the Java server could not read part of the row:\n${jlog.slice(jlog.indexOf('Serialization errors') - 200, jlog.indexOf('Serialization errors') + 800)}`);

const B = prepareBedrock(out, 'block-entities-bedrock', version);
scriptProbe(B.dir, B.world);
let s = server(B.dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'randomtickspeed 0']) await s.command(`gamerule ${r}`);
await s.command('tickingarea add 0 0 0 63 0 15 work true');
let chunks = await loaded(s, [[0, 0, 63, 15]]);
await touch(s, chunks);
await s.stop();
// The row's box, x 99 to LAST + 1, y 199 to 200, z 99 to 101, pasted with its lowest corner at 0 199 0: each block at 1 + 2n, 200, 1.
const box = [99, 199, 99, LAST + 1, 200, 101];
const fit = negative ? paste(J.world, B.world, [99, 199, 99, LAST + 1, 199, 101], [0, 199, 0]) : paste(J.world, B.world, box, [0, 199, 0]);
const bAt = (name) => [1 + 2 * index(name), 200, 1];
check(
  'The paste converts the row\'s block entities, the command too, and names nothing as lost',
  fit?.convertedBlocks === made.length && lostText(fit) === '',
  `${fit?.convertedBlocks} converted; ${lostText(fit)}`,
);

s = server(B.dir);
await s.until(/Server started/);
chunks = await loaded(s, [[0, 0, 63, 15]]);
const info = {};
for (const [name] of made) info[name] = await blockInfo(s, bAt(name));
const at = (name) => JSON.stringify(info[name]?.at ?? null);
const holds = (name, want) => check(`In Bedrock: the ${name} holds what it did, slot by slot`, at(name) === JSON.stringify(want), at(name));
holds('chest', { 0: 'minecraft:diamond*5', 13: 'minecraft:writable_book*1', 26: 'minecraft:red_shulker_box*1' });
holds('trapped', { 4: 'minecraft:gold_ingot*7' });
holds('barrel', { 9: 'minecraft:emerald*3' });
holds('hopper', { 2: 'minecraft:redstone*8' });
holds('dispenser', { 8: 'minecraft:arrow*16' });
holds('dropper', { 1: 'minecraft:bone*2' });
holds('shulker', { 20: 'minecraft:iron_ingot*11' });
holds('furnace', { 0: 'minecraft:stick*1', 1: 'minecraft:coal*4' });
check('In Bedrock: the brewing stand has its ingredient, potion and blaze powder in Bedrock\'s own places, its fuel kept (none burnt)', at('brewing') === JSON.stringify({ 0: 'minecraft:stick*1', 1: 'minecraft:potion*1', 4: 'minecraft:blaze_powder*2' }), at('brewing'));
const sign = info.sign?.sign;
check('In Bedrock: the sign\'s blue lines in front, its line at the back, and it is waxed', sign?.front === 'One\nTwo' && sign?.frontDye === 'Blue' && sign?.back === '\n\n\nFour' && sign?.waxed === true, JSON.stringify(sign ?? info.sign));
check('In Bedrock: the jukebox plays "cat"', info.jukebox?.record === 'minecraft:music_disc_cat', JSON.stringify(info.jukebox));
await touch(s, chunks);
await s.stop();
const saved = records(B.world);
const rec = (name) => saved.get(bAt(name).join(' ')) ?? '';
check('Saved by Bedrock: the chest named "Loot", the shulker box in it with its apples', /CustomName: "Loot"/.test(rec('chest')) && /Name: "minecraft:red_shulker_box", Slot: 26b, WasPickedUp: 0b, tag: \{Items: \[\{Count: 2b, Damage: 0s, Name: "minecraft:apple", Slot: 3b/.test(rec('chest')), rec('chest').slice(0, 300));
check('Saved by Bedrock: the banner\'s two patterns', /Patterns: \[\{Color: 15, Pattern: "ts"\}, \{Color: 0, Pattern: "cre"\}\]/.test(rec('banner')), rec('banner'));
check('Saved by Bedrock: the lectern\'s book, open at its second page', /hasBook: 1b/.test(rec('lectern')) && /page: 1[,}]/.test(rec('lectern')) && /text: "Second"/.test(rec('lectern')), rec('lectern').slice(0, 300));
check('Saved by Bedrock: the pot\'s two patterns', /sherds: \["minecraft:angler_pottery_sherd", "minecraft:brick", "minecraft:brick", "minecraft:skull_pottery_sherd"\]/.test(rec('pot')), rec('pot'));
check('Saved by Bedrock: the bee in its hive', /ActorIdentifier: "minecraft:bee<>"/.test(rec('beehive')), rec('beehive').slice(0, 300));
check('Saved by Bedrock: the campfire\'s beef in its third place', /Item3: \{Count: 1b, Damage: 0s, Name: "minecraft:beef"/.test(rec('campfire')), rec('campfire'));
check('Saved by Bedrock: the pot\'s diamonds', /item: \{Count: 3b, Damage: 0s, Name: "minecraft:diamond"/.test(rec('pot')), rec('pot'));
check('Saved by Bedrock: the spawner of zombified piglins (Bedrock\'s zombie_pigman)', /EntityIdentifier: "minecraft:zombie_pigman"/.test(rec('spawner')), rec('spawner').slice(0, 200));
check('Saved by Bedrock: the beacon of haste and regeneration', /primary: 3[,}]/.test(rec('beacon')) && /secondary: 10[,}]/.test(rec('beacon')), rec('beacon'));
check('Saved by Bedrock: the crafter\'s three locked slots', /disabled_slots: 273s/.test(rec('crafter')), rec('crafter'));

// ----- Bedrock to Java: the Bedrock server fills its own, beside the row (z 8).
const B2 = prepareBedrock(out, 'block-entities-bedrock-made', version);
scriptProbe(B2.dir, B2.world);
s = server(B2.dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'randomtickspeed 0']) await s.command(`gamerule ${r}`);
await s.command('tickingarea add 0 0 0 31 0 15 work true');
chunks = await loaded(s, [[0, 0, 31, 15]]);
await s.command('fill 0 199 0 20 199 4 stone', 15000);
const own = [['chest', 'chest'], ['barrel', 'barrel'], ['furnace', 'furnace'], ['brewing', 'brewing_stand'], ['sign', 'standing_sign'], ['jukebox', 'jukebox']];
const ownAt = (name) => [1 + 2 * own.findIndex(([n]) => n === name), 200, 1];
for (const [name, block] of own) await s.command(`setblock ${ownAt(name).join(' ')} ${block}`, 15000);
const fill = async (name, slot, id, n) => s.command(`scriptevent cubit:fill ${ownAt(name).join(' ')} ${slot} ${id} ${n}`, 15000, /CUBIT filled/);
await fill('chest', 0, 'minecraft:diamond', 5);
await fill('chest', 26, 'minecraft:emerald', 2);
await fill('barrel', 9, 'minecraft:emerald', 3);
await fill('furnace', 0, 'minecraft:stick', 1);
await fill('furnace', 1, 'minecraft:coal', 4);
await fill('brewing', 0, 'minecraft:stick', 1);
await fill('brewing', 1, 'minecraft:potion', 1);
await fill('brewing', 4, 'minecraft:blaze_powder', 2);
await s.command(`scriptevent cubit:sign ${ownAt('sign').join(' ')} front Red - Hello|World`, 15000, /CUBIT signed/);
await s.command(`scriptevent cubit:sign ${ownAt('sign').join(' ')} back - waxed Back_side`, 15000, /CUBIT signed/);
await s.command(`scriptevent cubit:record ${ownAt('jukebox').join(' ')} minecraft:music_disc_cat`, 15000, /CUBIT recorded/);
await touch(s, chunks);
await s.stop();

const J2 = prepareJava(out, 'block-entities-java-target', '26.4.1', 25682);
const fit2 = negative ? paste(B2.world, J2.world, [0, 199, 0, 12, 199, 2], [100, 199, 100]) : paste(B2.world, J2.world, [0, 199, 0, 12, 200, 2], [100, 199, 100]);
console.log(`      to Java: ${fit2?.convertedBlocks} block entities; left out: ${lostText(fit2)}`);
// The row of the first part, as the Bedrock server saved it, at z 110.
const fit3 = negative ? paste(B.world, J2.world, [0, 199, 0, box[3] - box[0], 199, 2], [100, 199, 110]) : paste(B.world, J2.world, [0, 199, 0, box[3] - box[0], 200, 2], [100, 199, 110]);
console.log(`      the row back to Java: ${fit3?.convertedBlocks} block entities; left out: ${lostText(fit3)}`);
const jAt = (name) => [100 + ownAt(name)[0], 200, 101];
const rowAt = (name) => [100 + bAt(name)[0], 200, 111];
const queries = [...own.map(([n]) => ['own', n, jAt(n)]), ...made.map(([n]) => ['row', n, rowAt(n)])];
const jl = await runServer(J2.dir, J2.java, ['forceload add 96 96 160 128', 'say LOADED', '', '', ...queries.map(([, , p]) => `data get block ${p.join(' ')}`)]);
const unread = jl.split(/\r?\n/).filter((l, i, all) => /Serialization errors/.test(all[i - 1] ?? '')).slice(0, 3);
check('Java reads every block entity Cubit wrote, without an error', !/Serialization errors|Failed to (load|read)/i.test(jl), unread.join(' | '));
const answers = new Map([...jl.matchAll(/System chat: (-?\d+), (-?\d+), (-?\d+) has the following block data: (.*)/g)].map((m) => [`${m[1]} ${m[2]} ${m[3]}`, m[4]]));
const data = (kind, name) => answers.get((kind === 'own' ? jAt(name) : rowAt(name)).join(' ')) ?? '';
const has = (d, re) => re.test(d);
check('In Java: Bedrock\'s chest with its diamonds and emeralds in their slots', has(data('own', 'chest'), /\{count: 5, Slot: 0b, id: "minecraft:diamond"\}/) && has(data('own', 'chest'), /\{count: 2, Slot: 26b, id: "minecraft:emerald"\}/), data('own', 'chest').slice(0, 200));
check('In Java: Bedrock\'s barrel', has(data('own', 'barrel'), /\{count: 3, Slot: 9b, id: "minecraft:emerald"\}/), data('own', 'barrel').slice(0, 200));
check('In Java: Bedrock\'s furnace, the stick to smelt and the coal to burn', has(data('own', 'furnace'), /\{count: 1, Slot: 0b, id: "minecraft:stick"\}/) && has(data('own', 'furnace'), /Slot: 1b, id: "minecraft:coal"/), data('own', 'furnace').slice(0, 300));
check('In Java: Bedrock\'s brewing stand, each in Java\'s places', has(data('own', 'brewing'), /\{count: 1, Slot: 3b, id: "minecraft:stick"\}/) && has(data('own', 'brewing'), /\{components: \{"minecraft:potion_contents": \{potion: "minecraft:water"\}\}, count: 1, Slot: 0b, id: "minecraft:potion"\}/) && has(data('own', 'brewing'), /Slot: 4b, id: "minecraft:blaze_powder"/), data('own', 'brewing').slice(0, 300));
check('In Java: Bedrock\'s sign, red lines in front, a line at the back, waxed', has(data('own', 'sign'), /front_text: \{has_glowing_text: 0b, color: "red", messages: \["Hello", "World", "", ""\]\}/) && has(data('own', 'sign'), /messages: \["Back side", "", "", ""\]/) && has(data('own', 'sign'), /is_waxed: 1b/), data('own', 'sign').slice(0, 300));
check('In Java: Bedrock\'s jukebox with "cat"', has(data('own', 'jukebox'), /RecordItem: \{count: 1, id: "minecraft:music_disc_cat"\}/), data('own', 'jukebox').slice(0, 200));
check('Back in Java: the chest named "Loot" with the shulker box\'s apples and the book\'s pages', has(data('row', 'chest'), /CustomName: "Loot"/) && has(data('row', 'chest'), /"minecraft:container": \[\{(slot: 3, item: \{count: 2, id: "minecraft:apple"\}|item: \{count: 2, id: "minecraft:apple"\}, slot: 3)\}\]/) && has(data('row', 'chest'), /pages: \[\{raw: "First"\}, \{raw: "Second"\}\]|pages: \["First", "Second"\]/), data('row', 'chest').slice(0, 400));
check('Back in Java: the banner\'s patterns', has(data('row', 'banner'), /patterns: \[\{color: "white", pattern: "minecraft:stripe_top"\}, \{color: "black", pattern: "minecraft:creeper"\}\]/), data('row', 'banner'));
check('Back in Java: the lectern at its second page', has(data('row', 'lectern'), /Page: 1[,}]/) && has(data('row', 'lectern'), /Second/), data('row', 'lectern').slice(0, 300));
check('Back in Java: the campfire\'s beef', has(data('row', 'campfire'), /\{count: 1, Slot: 2b, id: "minecraft:beef"\}/), data('row', 'campfire').slice(0, 200));
check('Back in Java: the pot\'s diamonds', has(data('row', 'pot'), /item: \{count: 3, id: "minecraft:diamond"\}/), data('row', 'pot'));
check('Back in Java: the spawner of zombified piglins', has(data('row', 'spawner'), /SpawnData: \{entity: \{id: "minecraft:zombified_piglin"\}/), data('row', 'spawner').slice(0, 200));
check('Back in Java: the crafter\'s locked slots', has(data('row', 'crafter'), /disabled_slots: \[I; 0, 4, 8\]/), data('row', 'crafter'));
check('Back in Java: the brewing stand in Java\'s places again', has(data('row', 'brewing'), /\{count: 1, Slot: 3b, id: "minecraft:stick"\}/) && has(data('row', 'brewing'), /\{components: \{"minecraft:potion_contents": \{potion: "minecraft:water"\}\}, count: 1, Slot: 0b, id: "minecraft:potion"\}/), data('row', 'brewing').slice(0, 300));

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
