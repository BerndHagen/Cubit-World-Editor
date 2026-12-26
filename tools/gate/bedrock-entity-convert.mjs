// Entities copied between a Java and a Bedrock world, converted by Cubit
// and judged by both games: the gate for crates/cubit-bedrock/src/convert.rs
// and Clipboard::for_world.
//
// Java to Bedrock. The Java 26.3 server makes, each in a stone cell of its
// own: a zombie named "Bob" (name always shown, tags "cubit" and "red",
// health 7.5, staying, an iron helmet and an iron sword), an armor stand
// named "Stand" turned 45 degrees with a diamond helmet and a diamond sword
// named "Edge" with Sharpness 3, a diamond sword on the ground (named,
// lore, Sharpness 4, wear 9), a skeleton horse ridden by a skeleton named "Rider", a
// villager named "Trader", a sheep, boats of five woods (oak, cherry,
// poplar, a bamboo raft, a pale oak boat with a chest) and a marker.
// Through the app's native module (convert-paste.mjs) the box is copied
// and pasted into a Bedrock world the Bedrock Dedicated Server made, and
// saved. The paste names what did not convert: the marker, which Bedrock
// has not. The Bedrock server opens the world and tells, through its
// Script API:
//
// - each entity of its type, where it was put (a mob in its cell), the
//   armor stand turned as it was, the names and tags, the zombie's health;
// - the zombie's and the armor stand's helmet and sword (`hasitem`);
// - the sword on the ground with its name, lore, enchantment and wear;
// - the skeleton riding the skeleton horse (a pair both editions seat:
//   Bedrock seats no grown zombie on a pig, a spider or a horse);
// - the sheep red, as it was (looks: bedrock-entity-looks.mjs);
// - no marker;
// - each boat of its wood: broken by the game, it drops a boat of it.
//
// Bedrock to Java. The Bedrock server makes the same kinds (a zombie named
// "Bob" with tags, gear and less health, an armor stand, a sword on the
// ground, a skeleton riding a skeleton horse, a villager, an oak boat), Cubit pastes
// them into the Java world, and the Java server tells each (`data get
// entity`): its type, name, tags, health, gear, the sword's name, lore,
// enchantment and wear, the skeleton in the skeleton horse's Passengers.
//
// With --negative Cubit pastes the blocks without the entities (the copy
// is taken empty of them): the checks of the entities fail.
//
//   cargo build --release -p cubit-cli; (cd app; npm run native)
//   node tools/gate/bedrock-entity-convert.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the Bedrock server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { gameEntities, loaded, prepare as prepareBedrock, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { nativeModule, prepare as prepareJava, runServer } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
if (!existsSync(nativeModule)) throw new Error(`${nativeModule} is missing; run npm run native in app/`);
const pasteScript = path.join(path.dirname(fileURLToPath(import.meta.url)), 'convert-paste.mjs');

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

// ----- Java to Bedrock.
const J = prepareJava(out, 'entity-convert-java', '26.4.1', 25611);
// Cells along x from 100, at z 100 and 104: a floor at y 199, walls and a roof of stone, open to the south.
const cells = [];
for (let i = 0; i < 6; i++) {
  for (const z of [100, 104]) {
    const x = 100 + i * 4;
    cells.push(`fill ${x} 199 ${z} ${x + 2} 205 ${z + 2} stone`, `fill ${x + 1} 200 ${z + 1} ${x + 1} 203 ${z + 1} air`);
  }
}
// The skeleton horse is 1.4 blocks wide: its cell is open, 5 wide, floored and roofed.
cells.push('fill 111 199 100 115 199 102 stone', 'fill 111 204 100 115 205 102 stone', 'fill 111 200 100 115 203 102 air');
const summons = [
  'summon zombie 101.5 200 101.5 {CustomName:"Bob",CustomNameVisible:1b,Tags:["cubit","red"],Health:7.5f,PersistenceRequired:1b,Rotation:[90f,0f],equipment:{head:{id:"minecraft:iron_helmet",count:1},mainhand:{id:"minecraft:iron_sword",count:1}}}',
  'summon armor_stand 105.5 200 101.5 {CustomName:"Stand",Rotation:[45f,0f],equipment:{head:{id:"minecraft:diamond_helmet",count:1},mainhand:{id:"minecraft:diamond_sword",count:1,components:{"minecraft:custom_name":"Edge","minecraft:enchantments":{"minecraft:sharpness":3}}}}}',
  'summon item 109.5 200 101.5 {PickupDelay:32767s,Item:{id:"minecraft:diamond_sword",count:1,components:{"minecraft:custom_name":"Dropped","minecraft:lore":["Lore one"],"minecraft:enchantments":{"minecraft:sharpness":4},"minecraft:damage":9}}}',
  'summon skeleton_horse 113.5 200 101.5 {PersistenceRequired:1b,Passengers:[{id:"minecraft:skeleton",CustomName:"Rider",PersistenceRequired:1b}]}',
  'summon villager 117.5 200 101.5 {CustomName:"Trader",PersistenceRequired:1b}',
  'summon sheep 121.5 200 101.5 {PersistenceRequired:1b,Color:14b}',
  'summon oak_boat 101.5 200 105.5',
  'summon cherry_boat 105.5 200 105.5',
  'summon poplar_boat 109.5 200 105.5',
  'summon bamboo_raft 113.5 200 105.5',
  'summon pale_oak_chest_boat 117.5 200 105.5',
  'summon marker 121.5 200 105.5 {Tags:["gone"]}',
];
const jlog = await runServer(J.dir, J.java, ['forceload add 96 96 128 112', 'say LOADED', '', '', ...cells, ...summons]);
const summoned = (jlog.match(/Summoned new/g) ?? []).length;
if (summoned !== summons.length) throw new Error(`the Java server summoned ${summoned} of ${summons.length}:\n${jlog.slice(-3000)}`);

const B = prepareBedrock(out, 'entity-convert-bedrock', version);
scriptProbe(B.dir, B.world);
let s = server(B.dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false', 'doentitydrops true', 'naturalregeneration false']) await s.command(`gamerule ${r}`);
await s.command('tickingarea add 0 0 0 31 0 15 work true');
const chunks = await loaded(s, [[0, 0, 31, 15]]);
await touch(s, chunks);
await s.stop();
// The Java box x 100 to 122, y 199 to 203, z 100 to 106, pasted with its lowest corner at 0 199 0.
const box = [100, 199, 100, 122, 205, 106];
const fitJB = negative ? paste(J.world, B.world, [100, 199, 100, 100, 199, 100], [0, 199, 0]) : paste(J.world, B.world, box, [0, 199, 0]);
check(
  'The paste says what did not convert: the marker, which Bedrock has not; not the sheep\'s colour, which converts',
  /entity minecraft:marker, which Bedrock has not/.test(lostText(fitJB)) && !/minecraft:sheep/.test(lostText(fitJB)) && fitJB?.converted === 12,
  `${fitJB?.converted} converted; ${lostText(fitJB)}`,
);

s = server(B.dir);
await s.until(/Server started/);
await loaded(s, [[0, 0, 31, 15]]);
const seen = await gameEntities(s);
const one = (type, name) => seen.find((e) => e.type === type && (name === undefined || e.name === name));
const near = (e, x, z, d = 0.8) => e && Math.abs(e.at[0] - x) <= d && Math.abs(e.at[2] - z) <= d;
const bob = one('minecraft:zombie', 'Bob');
check('The zombie "Bob" in its cell, its tags and its health', near(bob, 1.5, 1.5) && bob.tags.includes('cubit') && bob.tags.includes('red') && bob.health === 7.5, JSON.stringify(bob ?? null));
const stand = one('minecraft:armor_stand', 'Stand');
check('The armor stand "Stand" where it was, turned 45 degrees', near(stand, 5.5, 1.5, 0.01) && Math.abs(stand.rotation[0] - 45) < 0.01, JSON.stringify(stand ?? null));
const has = async (who, item, slot) => !/no targets|not found|0 /i.test(await s.command(`testfor @e[${who},hasitem={item=${item},location=${slot}}]`, 15000, /found|no targets|testfor/i));
const gear = {
  bobHelmet: await has('type=zombie,name=Bob', 'iron_helmet', 'slot.armor.head'),
  bobSword: await has('type=zombie,name=Bob', 'iron_sword', 'slot.weapon.mainhand'),
  standHelmet: await has('type=armor_stand', 'diamond_helmet', 'slot.armor.head'),
  standSword: await has('type=armor_stand', 'diamond_sword', 'slot.weapon.mainhand'),
};
check('The zombie and the armor stand wear and hold what they did', Object.values(gear).every(Boolean), JSON.stringify(gear));
const sword = seen.find((e) => e.type === 'minecraft:item' && e.stack?.type === 'minecraft:diamond_sword');
check(
  'The sword on the ground, named, with its lore, Sharpness 4 and wear 9',
  sword?.stack.name === 'Dropped' && JSON.stringify(sword.stack.lore) === '["Lore one"]' && (sword.stack.enchantments ?? []).includes('sharpness:4') && sword.stack.damage === 9 && near(sword, 9.5, 1.5),
  JSON.stringify(sword?.stack ?? null),
);
const pig = one('minecraft:skeleton_horse');
const rider = one('minecraft:skeleton', 'Rider');
check('The skeleton "Rider" rides the skeleton horse', pig && rider && rider.rides === pig.id, `skeleton horse ${pig?.id}, the skeleton rides ${rider?.rides}`);
check('The villager "Trader" and the red sheep, each of its Bedrock type', near(one('minecraft:villager_v2', 'Trader'), 17.5, 1.5) && near(one('minecraft:sheep'), 21.5, 1.5) && one('minecraft:sheep')?.look?.color === 14, seen.map((e) => e.type).join(' '));
check('No marker: Bedrock has none', !seen.some((e) => /marker/.test(e.type)));
// The boats broken by the game: each drops a boat of its wood.
const before = new Set(seen.map((e) => e.id));
for (const t of ['boat', 'chest_boat']) await s.command(`damage @e[type=${t}] 100`, 15000).catch(() => {});
await new Promise((r) => setTimeout(r, 3000));
const dropped = (await gameEntities(s)).filter((e) => !before.has(e.id) && e.type === 'minecraft:item').map((e) => e.stack?.type).sort();
const woods = ['minecraft:bamboo_raft', 'minecraft:cherry_boat', 'minecraft:oak_boat', 'minecraft:pale_oak_chest_boat', 'minecraft:poplar_boat'];
check('Each boat, broken by the game, drops a boat of its wood', woods.every((w) => dropped.includes(w)), dropped.join(' '));
await s.stop();

// ----- Bedrock to Java.
const B2 = prepareBedrock(out, 'entity-convert-bedrock-made', version);
scriptProbe(B2.dir, B2.world);
s = server(B2.dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false', 'naturalregeneration false']) await s.command(`gamerule ${r}`);
await s.command('tickingarea add 0 0 0 31 0 15 work true');
const chunks2 = await loaded(s, [[0, 0, 31, 15]]);
for (let i = 0; i < 6; i++) {
  const x = i * 4;
  await s.command(`fill ${x} 199 0 ${x + 2} 205 2 stone`, 15000);
  await s.command(`fill ${x + 1} 200 1 ${x + 1} 203 1 air`, 15000);
}
// The skeleton horse's cell open, as on the Java side.
await s.command('fill 11 200 0 15 203 2 air', 15000);
const run = async (c) => {
  const a = await s.command(c, 15000);
  if (/error|unknown|syntax|cannot|invalid|unable|no targets/i.test(a)) throw new Error(`the Bedrock server refused ${c}: ${a}`);
};
await run('summon zombie Bob 1 200 1');
await run('tag @e[type=zombie,name=Bob] add cubit');
await run('replaceitem entity @e[type=zombie,name=Bob] slot.armor.head 0 iron_helmet');
await run('replaceitem entity @e[type=zombie,name=Bob] slot.weapon.mainhand 0 iron_sword');
await run('damage @e[type=zombie,name=Bob] 5');
await run('summon armor_stand Stand 5 200 1');
await run('replaceitem entity @e[type=armor_stand] slot.armor.head 0 diamond_helmet');
await s.command('scriptevent cubit:spawn minecraft:item 9.5 200 1.5', 15000, /CUBIT spawn/);
// Grown: one in ten the game summons is young, and nobody rides those.
await run('summon skeleton_horse 13 200 1 0 0 minecraft:ageable_grow_up');
await run('summon skeleton Rider 13 200 1');
await run('ride @e[type=skeleton,name=Rider] start_riding @e[type=skeleton_horse,c=1] teleport_rider');
await run('summon villager Trader 17 200 1');
await run('summon boat 21 200 1');
await new Promise((r) => setTimeout(r, 2000));
const made = await gameEntities(s);
await touch(s, chunks2);
await s.stop();
const madeBob = made.find((e) => e.type === 'minecraft:zombie' && e.name === 'Bob');
const J2 = prepareJava(out, 'entity-convert-java-target', '26.4.1', 25612);
const fitBJ = negative ? paste(B2.world, J2.world, [0, 199, 0, 0, 199, 0], [100, 199, 100]) : paste(B2.world, J2.world, [0, 199, 0, 22, 205, 2], [100, 199, 100]);
console.log(`      converted ${fitBJ?.converted}; left out: ${lostText(fitBJ)}`);
// Only the entities in the pasted box: the world has others of the same types (a kelp item in its sea).
const area = 'x=100,y=199,z=100,dx=23,dy=7,dz=3';
const jl = await runServer(J2.dir, J2.java, [
  'forceload add 96 96 128 112',
  'say LOADED',
  '',
  '',
  `data get entity @e[type=zombie,${area},limit=1]`,
  `data get entity @e[type=armor_stand,${area},limit=1]`,
  `data get entity @e[type=item,${area},limit=1]`,
  `data get entity @e[type=skeleton_horse,${area},limit=1]`,
  `data get entity @e[type=villager,${area},limit=1]`,
  `data get entity @e[type=oak_boat,${area},limit=1]`,
]);
// The server names each answer by the entity's name, else its type's.
const data = (name) => new RegExp(`: ${name} has the following entity data: (.*)`).exec(jl)?.[1] ?? '';
const zombie = data('Bob');
const f32 = (v) => Math.fround(v);
const javaHealth = Number(/Health: ([0-9.]+)f/.exec(zombie)?.[1]);
check(
  'In Java: the zombie "Bob" with its tag, its health and its helmet and sword',
  /CustomName: "Bob"/.test(zombie) && /Tags: \["cubit"\]/.test(zombie) && f32(javaHealth) === f32(madeBob?.health) && /head: \{.*?id: "minecraft:iron_helmet"/.test(zombie) && /mainhand: \{.*?id: "minecraft:iron_sword"/.test(zombie),
  `${zombie.slice(0, 300)} (Bedrock's health ${madeBob?.health})`,
);
check('In Java: the armor stand "Stand" with its helmet', /CustomName: "Stand"/.test(data('Stand')) && /id: "minecraft:diamond_helmet"/.test(data('Stand')), data('Stand').slice(0, 200));
const item = data('Dropped') || data('Diamond Sword') || data('Item');
check(
  'In Java: the sword on the ground, named, with its lore, Sharpness 4 and wear 9',
  /"minecraft:custom_name": "Dropped"/.test(item) && /"minecraft:lore": \["Lore one"\]/.test(item) && /"minecraft:sharpness": 4/.test(item) && /"minecraft:damage": 9/.test(item),
  item.slice(0, 300),
);
const passengers = /Passengers: \[(.*)/.exec(data('Skeleton Horse'))?.[1] ?? '';
check('In Java: the skeleton "Rider" rides the skeleton horse', /id: "minecraft:skeleton"/.test(passengers) && /CustomName: "Rider"/.test(passengers), passengers.slice(0, 200) || 'no Passengers');

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
