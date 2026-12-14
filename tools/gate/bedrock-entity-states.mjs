// Entities' states copied between a Java and a Bedrock world, converted by
// Cubit (crates/cubit-bedrock/src/states.rs) and judged by both games:
// tamed animals given to a player of the world pasted into, saddles,
// chests and what is in them, a villager's profession, biome, level,
// experience, trades and pockets, a wandering trader's trades, slimes'
// sizes, a goat's horns.
//
// Java to Bedrock. The Java 26.3 server makes, each named and in a stone
// cell of its own: a wolf (owned, collar light blue, sitting), a cat and a
// parrot (owned), a horse its owner tamed with a saddle and iron armour, a
// tamed donkey (owned) with a saddle and a chest (apples in its first slot, diamonds in
// its last), a tamed llama (owned) of strength 3 with a red carpet and a chest
// (an apple in its first slot), a saddled pig, a chest minecart (apples in
// slot 3, a diamond in slot 26), a taiga librarian of level 2 with 12
// experience, three trades and wheat in its pockets, a wandering trader
// with a trade, slimes of sizes 1 and 2, a magma cube of size 4 and a goat
// without its left horn. Through the app's native module
// (convert-paste.mjs) the cells are pasted into the world the Bedrock game
// itself made (it has a host player, `~local_player`), the animals given
// to the host. The Bedrock Dedicated Server opens it and tells, through
// its Script API: each animal tamed, the wolf's collar; the saddles
// (`hasitem` in the saddle slot, the pig saddled), the chests and each
// item in its slot, the llama's strength, the horse's armour; the
// librarian's profession and biome and its wheat; each slime's size and
// health. When it has saved them Cubit reads what the game wrote back:
// every tamed animal's owner the host's id, the librarian's tier,
// experience and its three trades among the game's own of the tiers above,
// the trader's trade, the goat's one horn.
//
// Bedrock to Java. The Bedrock server makes a wolf it tames, a tamed horse
// it saddles, a tamed donkey with a chest and items, a saddled pig, a small
// slime and a goat; Cubit pastes them into a Java world, the animals given
// to a player's UUID, and the Java server tells (`data get entity`) each as
// it was: the owner, the saddles and chests with their items in their
// slots, the slime's size, the goat's horns. The librarian, trader and wolf
// of the first part, as Bedrock saved them, go back into the Java world
// too: the librarian of its biome, level and experience with the three
// trades it had unlocked (of the five tiers Bedrock keeps) and its wheat,
// the trader's trade, the wolf the Java player's. (A librarian the
// Bedrock server makes has no experience, and a Java villager without
// experience or a workstation gives up its profession and trades.)
//
// With --negative Cubit pastes the blocks without the entities: the checks
// of the entities fail.
//
//   cargo build --release -p cubit-cli; (cd app; npm run native)
//   node tools/gate/bedrock-entity-states.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the Bedrock server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { gameEntities, loaded, prepare as prepareBedrock, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { corpus, nativeModule, prepare as prepareJava, repo, runServer } from './lib.mjs';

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
const paste = (from, to, box, at, owner) => {
  const r = spawnSync(process.execPath, [pasteScript, nativeModule, from, to, ...box.map(String), ...at.map(String), ...(owner ? [owner] : [])], { encoding: 'utf8' });
  console.log(r.stdout.split(/\r?\n/).filter((l) => l && !l.startsWith('FIT')).join('\n'));
  if (r.status !== 0) throw new Error(`the paste failed: ${r.stderr}`);
  return JSON.parse(/^FIT (.*)$/m.exec(r.stdout)?.[1] ?? 'null');
};
const lostText = (fit) => (fit?.dataLost ?? []).map((l) => `${l.what} x${l.count}`).join('; ');
/** Every entity record of a Bedrock world, by its name: `cubit entities ... records`. */
const records = (world) => {
  const lines = spawnSync(cubitExe, ['entities', world, 'all', 'records'], { encoding: 'utf8', maxBuffer: 1 << 28 }).stdout.split(/\r?\n/);
  const byName = new Map();
  for (let n = 1; n < lines.length; n++) if (lines[n].startsWith('record\t')) byName.set(lines[n - 1].split('\t').at(-1), lines[n].slice(7));
  return byName;
};
// Each one is named Cubit and a word: a Java selector by name also finds an unnamed one whose type has the name.
const N = (name) => `Cubit${name}`;

// ----- The entities Java makes.
const P = 'PersistenceRequired:1b';
const OWNER = 'Owner:[I;1,2,3,4]';
const saddle = '{id:"minecraft:saddle",count:1}';
const trade = (buy, n, sell, m, extra = '') => `{buy:{id:"minecraft:${buy}",count:${n}},${extra}sell:{id:"minecraft:${sell}",count:${m}},maxUses:12,uses:0,xp:2,rewardExp:1b,priceMultiplier:0.05f,demand:0,specialPrice:0}`;
const made = [
  ['Wolf', `wolf {${P},${OWNER},CollarColor:3b,Sitting:1b}`],
  ['Cat', `cat {${P},${OWNER}}`],
  ['Parrot', `parrot {${P},${OWNER}}`],
  ['Horse', `horse {${P},Tame:1b,${OWNER},equipment:{saddle:${saddle},body:{id:"minecraft:iron_horse_armor",count:1}}}`],
  ['Donkey', `donkey {${P},Tame:1b,${OWNER},ChestedHorse:1b,equipment:{saddle:${saddle}},Items:[{Slot:0b,id:"minecraft:apple",count:3},{Slot:14b,id:"minecraft:diamond",count:2}]}`],
  ['Llama', `llama {${P},Tame:1b,${OWNER},ChestedHorse:1b,Strength:3,equipment:{body:{id:"minecraft:red_carpet",count:1}},Items:[{Slot:0b,id:"minecraft:apple",count:1}]}`],
  ['Pig', `pig {${P},equipment:{saddle:${saddle}}}`],
  ['Cart', `chest_minecart {Items:[{Slot:3b,id:"minecraft:apple",count:5},{Slot:26b,id:"minecraft:diamond",count:1}]}`],
  ['Librarian', `villager {${P},VillagerData:{profession:"minecraft:librarian",level:2,type:"minecraft:taiga"},Xp:12,Inventory:[{id:"minecraft:wheat",count:5}],Offers:{Recipes:[${trade('paper', 24, 'emerald', 1)},${trade('emerald', 9, 'bookshelf', 1, 'buyB:{id:"minecraft:book",count:1},')},${trade('book', 4, 'emerald', 1)}]}}`],
  ['Trader', `wandering_trader {${P},DespawnDelay:0,Offers:{Recipes:[${trade('emerald', 5, 'blue_ice', 1)}]}}`],
  ['Tiny', `slime {${P},Size:0}`],
  ['Medium', `slime {${P},Size:1}`],
  ['Magma', `magma_cube {${P},Size:3}`],
  ['Goat', `goat {${P},HasLeftHorn:0b,HasRightHorn:1b}`],
];
const cell = (n) => [100 + 5 * (n % 5), 100 + 5 * Math.floor(n / 5)];
const ROWS = Math.ceil(made.length / 5);
const box = [100, 199, 100, 124, 203, 100 + 5 * ROWS - 1];
const J = prepareJava(out, 'entity-states-java', '26.3', 25651);
const summons = made.map(([name, s], n) => {
  const [x, z] = cell(n);
  const [type, nbt] = [s.slice(0, s.indexOf(' ')), s.slice(s.indexOf(' ') + 1)];
  return `summon ${type} ${x + 2.5} 200 ${z + 2.5} {CustomName:"${N(name)}",${nbt.slice(1)}`;
});
const jlog = await runServer(J.dir, J.java, [
  'forceload add 96 96 128 128',
  'say LOADED',
  '',
  '',
  `fill ${box[0]} ${box[1]} ${box[2]} ${box[3]} ${box[4]} ${box[5]} stone`,
  ...made.map((_, n) => {
    const [x, z] = cell(n);
    return `fill ${x + 1} 200 ${z + 1} ${x + 3} 202 ${z + 3} air`;
  }),
  ...summons,
]);
const summoned = (jlog.match(/Summoned new/g) ?? []).length;
if (summoned !== summons.length) throw new Error(`the Java server summoned ${summoned} of ${summons.length}:\n${jlog.slice(-3000)}`);

// ----- Into the world the Bedrock game made, its host the owner.
const B = prepareBedrock(out, 'entity-states-bedrock', version);
rmSync(B.world, { recursive: true, force: true });
cpSync(path.join(corpus, 'bedrock', 'worlds', `game-${version.split('.').slice(0, 3).join('.')}`), B.world, { recursive: true });
scriptProbe(B.dir, B.world);
const host = /unique_id\t(-?\d+)/.exec(spawnSync(cubitExe, ['player', B.world, '~local_player'], { encoding: 'utf8' }).stdout)?.[1];
if (!host) throw new Error('the game-made world has no host with a unique id');
// In chunks the game generated near the world's spawn (x -464 to -433, z -144 to -97: its 28 chunks are scattered), high up.
const at = [-460, 150, -140];
const area = [-464, -144, -433, -97];
const fitJB = negative ? paste(J.world, B.world, [100, 199, 100, 100, 199, 100], at, '~local_player') : paste(J.world, B.world, box, at, '~local_player');
check('The paste gives the tamed animals to the host and leaves nothing of their states out', fitJB?.tamed === 6 && !/owner|saddle| chest|Items|Offers|VillagerData x|Inventory|Size|Horn/.test(lostText(fitJB)), `${fitJB?.tamed} tamed; ${lostText(fitJB)}`);

let s = server(B.dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false']) await s.command(`gamerule ${r}`);
await s.command(`tickingarea add ${area[0]} 0 ${area[1]} ${area[2]} 0 ${area[3]} work true`);
const chunks = await loaded(s, [area]);
const seen = await gameEntities(s);
const named = (name) => seen.find((e) => e.name === N(name));
const look = (name) => named(name)?.look ?? {};
const has = async (who, item, slot) => !/no targets|not found|0 /i.test(await s.command(`testfor @e[name=${N(who)},hasitem={item=${item},location=${slot}}]`, 15000, /found|no targets|testfor/i));
for (const n of ['Wolf', 'Cat', 'Parrot', 'Horse', 'Donkey', 'Llama']) check(`In Bedrock: the ${n.toLowerCase()} is tamed`, look(n).tamed === true, JSON.stringify(look(n)));
check('In Bedrock: the wolf wears its light blue collar', look('Wolf').color === 3, JSON.stringify(look('Wolf')));
const saddles = { horse: await has('Horse', 'saddle', 'slot.saddle'), donkey: await has('Donkey', 'saddle', 'slot.saddle') };
check('In Bedrock: the horse and the donkey have their saddles in the saddle slot, and are saddled', saddles.horse && saddles.donkey && look('Horse').saddled === true && look('Donkey').saddled === true, JSON.stringify(saddles));
const armour = { body: await has('Horse', 'iron_horse_armor', 'slot.armor.body'), chest: await has('Horse', 'iron_horse_armor', 'slot.armor.chest') };
check('In Bedrock: the horse wears its iron armour', armour.body || armour.chest, JSON.stringify(armour));
check('In Bedrock: the pig is saddled', look('Pig').saddled === true, JSON.stringify(look('Pig')));
const slots = (n) => JSON.stringify(named(n)?.slots ?? null);
check('In Bedrock: the donkey has its chest, the apples in its first chest slot, the diamonds in its last', look('Donkey').chested === true && slots('Donkey') === JSON.stringify({ 0: 'minecraft:saddle*1', 1: 'minecraft:apple*3', 15: 'minecraft:diamond*2' }), `${slots('Donkey')} ${JSON.stringify(look('Donkey'))}`);
check('In Bedrock: the llama of strength 3 has its carpet and chest, the apple in its first chest slot', look('Llama').strength === 3 && look('Llama').chested === true && slots('Llama') === JSON.stringify({ 0: 'minecraft:red_carpet*1', 1: 'minecraft:apple*1' }), `${slots('Llama')} ${JSON.stringify(look('Llama'))}`);
check('In Bedrock: the chest minecart holds the apples in slot 3 and the diamond in slot 26', slots('Cart') === JSON.stringify({ 3: 'minecraft:apple*5', 26: 'minecraft:diamond*1' }), slots('Cart'));
check('In Bedrock: the librarian of the taiga, with its wheat', look('Librarian').variant === 5 && look('Librarian').mark_variant === 6 && slots('Librarian') === JSON.stringify({ 0: 'minecraft:wheat*5' }), `${JSON.stringify(look('Librarian'))} ${slots('Librarian')}`);
check(
  'In Bedrock: the slimes and the magma cube of their sizes, with their sizes\' health',
  look('Tiny').variant === 1 && look('Tiny').maxHealth === 1 && look('Medium').variant === 2 && look('Medium').maxHealth === 4 && look('Magma').variant === 4 && look('Magma').maxHealth === 16,
  JSON.stringify([look('Tiny'), look('Medium'), look('Magma')]),
);
await touch(s, chunks);
await s.stop();
// What the game wrote back.
const back = records(B.world);
const rec = (n) => back.get(N(n)) ?? '';
const owners = ['Wolf', 'Cat', 'Parrot', 'Horse', 'Donkey', 'Llama'].map((n) => /OwnerNew: (-?\d+)L/.exec(rec(n))?.[1]);
check(`Saved by the game: every tamed animal's owner is the host (${host})`, owners.every((o) => o === host), owners.join(' '));
const lib = rec('Librarian');
check(
  'Saved by the game: the librarian at tier 1 with 12 experience, its three trades, the tiers above the game\'s own',
  /TradeTier: 1,/.test(lib) && /TradeExperience: 12,/.test(lib) && /Name: "minecraft:paper"/.test(lib) && /Name: "minecraft:bookshelf"/.test(lib) && /tier: 4/.test(lib),
  lib.slice(lib.indexOf('Offers'), lib.indexOf('Offers') + 200),
);
check('Saved by the game: the trader\'s trade', /Name: "minecraft:blue_ice"/.test(rec('Trader')), rec('Trader').slice(rec('Trader').indexOf('Offers'), rec('Trader').indexOf('Offers') + 160));
check('Saved by the game: the goat has one horn', /GoatHornCount: 1[,}]/.test(rec('Goat')), /GoatHornCount: \d+/.exec(rec('Goat'))?.[0] ?? 'no count');

// ----- Bedrock to Java.
const B2 = prepareBedrock(out, 'entity-states-bedrock-made', version);
scriptProbe(B2.dir, B2.world);
s = server(B2.dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false']) await s.command(`gamerule ${r}`);
await s.command('tickingarea add 0 0 0 47 0 15 work true');
const chunks2 = await loaded(s, [[0, 0, 47, 15]]);
await s.command('fill 0 199 0 39 203 4 stone', 15000);
const run = async (c) => {
  const a = await s.command(c, 15000);
  if (/error|unknown|syntax|cannot|invalid|unable|no targets/i.test(a)) throw new Error(`the Bedrock server refused ${c}: ${a}`);
};
const bedrockMade = [
  ['Wolf', 'wolf', 'minecraft:spawn_wild_adult', ['event entity @N minecraft:on_tame']],
  ['Horse', 'horse', 'minecraft:spawn_adult', ['event entity @N minecraft:on_tame', 'replaceitem entity @N slot.saddle 0 saddle']],
  ['Donkey', 'donkey', 'minecraft:spawn_adult', ['event entity @N minecraft:on_tame', 'event entity @N minecraft:on_chest', 'replaceitem entity @N slot.inventory 1 apple 3', 'replaceitem entity @N slot.inventory 15 diamond 2']],
  ['Pig', 'pig', 'minecraft:spawn_adult', ['event entity @N minecraft:on_saddled']],
  ['Librarian', 'villager', 'minecraft:become_librarian', []],
  ['Tiny', 'slime', 'spawn_small', []],
  ['Goat', 'goat', 'minecraft:entity_spawned', []],
];
for (const [n, [name, type, event, after]] of bedrockMade.entries()) {
  const x = 5 * n;
  await run(`fill ${x + 1} 200 1 ${x + 3} 202 3 air`);
  await run(`summon ${type} ${x + 2.5} 200 2.5 0 0 ${event} ${N(name)}`);
  for (const c of after) await run(c.replaceAll('@N', `@e[name=${N(name)}]`));
}
await new Promise((r) => setTimeout(r, 2000));
const bedrockSeen = await gameEntities(s);
await touch(s, chunks2);
await s.stop();
const J2 = prepareJava(out, 'entity-states-java-target', '26.3', 25652);
// A Java player's UUID: 00000001-0002-0003-0004-000000000005, the ints 1, 131075, 262144, 5.
const javaOwner = '00000001-0002-0003-0004-000000000005';
const fitBJ = negative ? paste(B2.world, J2.world, [0, 199, 0, 0, 199, 0], [100, 199, 100], javaOwner) : paste(B2.world, J2.world, [0, 199, 0, 39, 203, 4], [100, 199, 100], javaOwner);
console.log(`      to Java: ${fitBJ?.converted} converted, ${fitBJ?.tamed} tamed; left out: ${lostText(fitBJ)}`);
// The Java world's librarian and trader, once Bedrock saved them, back into Java beside them: a librarian
// Bedrock made has no experience, and a Java villager without experience or a workstation gives up its trade.
const fitBack = negative ? paste(B.world, J2.world, [at[0], 199, at[2], at[0], 199, at[2]], [100, 199, 140]) : paste(B.world, J2.world, [at[0], at[1], at[2], at[0] + box[3] - box[0], at[1] + 4, at[2] + box[5] - box[2]], [100, 199, 140], javaOwner);
console.log(`      back to Java: ${fitBack?.converted} converted; left out: ${lostText(fitBack)}`);
const backArea = 'x=100,y=195,z=140,dx=30,dy=12,dz=40';
const jl = await runServer(J2.dir, J2.java, [
  'forceload add 96 96 144 192',
  'say LOADED',
  '',
  '',
  ...bedrockMade.map(([n]) => `data get entity @e[name=${N(n)},limit=1,z=100,dz=10,x=96,dx=60,y=190,dy=20]`),
  `data get entity @e[name=${N('Librarian')},limit=1,${backArea}]`,
  `data get entity @e[name=${N('Trader')},limit=1,${backArea}]`,
  `data get entity @e[name=${N('Wolf')},limit=1,${backArea}]`,
]);
const data = (name, nth = 0) => [...jl.matchAll(new RegExp(`: ${N(name)} has the following entity data: (.*)`, 'g'))][nth]?.[1] ?? '';
const ownerInts = 'Owner: [I; 1, 131075, 262144, 5]';
check('In Java: the wolf Bedrock tamed is the chosen player\'s', data('Wolf').includes(ownerInts), data('Wolf').slice(0, 200) || 'not there');
check('In Java: the horse tamed, the player\'s, with its saddle', data('Horse').includes(ownerInts) && /Tame: 1b/.test(data('Horse')) && /saddle: \{.*?id: "minecraft:saddle"/.test(data('Horse')), data('Horse').slice(0, 300));
check(
  'In Java: the donkey with its chest, the apples in its first chest slot, the diamonds in its last',
  /ChestedHorse: 1b/.test(data('Donkey')) && /\{count: 3, Slot: 0b, id: "minecraft:apple"\}/.test(data('Donkey')) && /\{count: 2, Slot: 14b, id: "minecraft:diamond"\}/.test(data('Donkey')),
  /Items: \[[^\]]*\]/.exec(data('Donkey'))?.[0] ?? data('Donkey').slice(0, 200),
);
check('In Java: the pig saddled', /saddle: \{.*?id: "minecraft:saddle"/.test(data('Pig')), data('Pig').slice(0, 200));
const lib2 = data('Librarian', 1);
const javaTrades = (lib2.match(/sell: \{/g) ?? []).length;
check(
  'Back in Java after Bedrock saved it: the librarian of the taiga, level 2 with 12 experience, the three trades it had unlocked',
  /profession: "minecraft:librarian"/.test(lib2) && /level: 2/.test(lib2) && /type: "minecraft:taiga"/.test(lib2) && /Xp: 12[,}]/.test(lib2) && javaTrades === 3 && /id: "minecraft:bookshelf"/.test(lib2) && /Inventory: \[\{.*?id: "minecraft:wheat"/.test(lib2),
  `${javaTrades} trades; ${/VillagerData: \{[^}]*\}/.exec(lib2)?.[0] ?? 'not there'}`,
);
check('Back in Java: the trader\'s trade', /id: "minecraft:blue_ice"/.test(data('Trader')), /Offers: .{0,160}/.exec(data('Trader'))?.[0] ?? 'not there');
check('Back in Java: the wolf the host had is the chosen Java player\'s', data('Wolf', 1).includes(ownerInts), /Owner: [^\]]*\]/.exec(data('Wolf', 1))?.[0] ?? 'no owner');
check('In Java: the small slime of size 1 (Java\'s 0)', /Size: 0[,}]/.test(data('Tiny')), /Size: \d+/.exec(data('Tiny'))?.[0] ?? 'not there');
check('In Java: the goat with both horns', /HasLeftHorn: 1b/.test(data('Goat')) && /HasRightHorn: 1b/.test(data('Goat')), data('Goat').slice(0, 160));
check('Bedrock made every one', bedrockSeen.filter((e) => e.name?.startsWith('Cubit')).length === bedrockMade.length, `${bedrockSeen.length} entities`);

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
