// Entities' looks and ages copied between a Java and a Bedrock world,
// converted by Cubit (crates/cubit-bedrock/src/looks.rs) and judged by both
// games; and riders Bedrock would not seat, named.
//
// Java to Bedrock. The Java 26.3 server makes, each named and in a stone
// cell of its own (water in it for those that live in water): cats of the
// witch hut's black (young, with the royal voice) and of Java's `black`,
// a woods wolf with the cute voice, a horse creamy with white fields, a
// lime sheep and a light gray one, a young warm pig, a snow fox, a wild
// axolotl, a tropical fish of every byte set, a large salmon, a weak
// panda, a screaming goat, a lime shulker, a cold frog, a gold rabbit, a
// brown llama, a brown mooshroom, a young zombie, a weathered copper
// golem and an unaffected one (Java turns an oxidized one into a statue
// block in seconds), a coral (warm) zombie nautilus, a yellow-blue parrot, a killer
// bunny (which Bedrock has not), a grown zombie riding a pig (Bedrock
// seats none on a pig without a saddle but a young zombie) and a young
// zombie riding a chicken. Through the app's native module
// (convert-paste.mjs) the cells are copied into a Bedrock world the
// Bedrock Dedicated Server made, and saved. The paste names the killer
// bunny and the zombie on the pig, which the game, opening the world,
// leaves standing beside it. The Bedrock server opens the world and
// tells, through its Script API, each one's variant, mark variant,
// colours, size, youth and properties as Java's mean them; it drops lime
// and light gray wool from the two sheep, killed (the game's loot table
// colours the wool by the sheep's colour); the young zombie rides the
// chicken.
//
// Bedrock to Java. When the Bedrock server has saved them, the cells are
// copied back into a new Java world, and the Java server tells (`data get
// entity`) each one's fields as they were made. And the Bedrock server
// makes mobs whose looks it chooses (cats, horses, sheep, rabbits,
// axolotls, tropical fish, a llama, a parrot, a fox, a panda, a frog, a
// mooshroom, a young pig and a young horse), tells each one's look, and
// the Java server, after Cubit copied them, has each of the same look.
//
// With --negative Cubit pastes the blocks without the entities: the
// checks of the entities fail.
//
//   cargo build --release -p cubit-cli; (cd app; npm run native)
//   node tools/gate/bedrock-entity-looks.mjs [--negative] [--out <folder>] [--server <version>]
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

// The meanings of Bedrock's values in Java's terms, from the two games (see looks.rs).
const CATS = ['white', 'black', 'red', 'siamese', 'british_shorthair', 'calico', 'persian', 'ragdoll', 'tabby', 'all_black', 'jellie'];
const AXOLOTLS = { 0: 0, 3: 1, 2: 2, 1: 3, 4: 4 };
const FROGS = ['temperate', 'cold', 'warm'];
const PANDAS = ['normal', 'lazy', 'worried', 'playful', 'brown', 'weak', 'aggressive'];
const pandaShown = (main, hidden) => (['weak', 'brown'].includes(main) && main !== hidden ? 'normal' : main);

// ----- The entities Java makes, each named: its summon, whether it lives in water, and what Bedrock must have.
const P = 'PersistenceRequired:1b';
// Each one is named Cubit and a word: a selector by name also finds an unnamed one whose type has the name (a pig the world made is "Pig").
const N = (name) => `Cubit${name}`;
const made = [
  ['Cat1', `cat {variant:"minecraft:all_black",sound_variant:"minecraft:royal",Age:-24000,${P}}`, false, (l) => l.variant === 9 && l.baby && l.sound_variant === 'royal'],
  ['Cat2', `cat {variant:"minecraft:black",${P}}`, false, (l) => l.variant === 1 && !l.baby],
  ['Wolf', `wolf {variant:"minecraft:woods",sound_variant:"minecraft:cute",${P}}`, false, (l) => l.variant === 8 && l.sound_variant === 'cute'],
  ['Horse', `horse {Variant:513,${P}}`, false, (l) => l.variant === 1 && l.mark_variant === 2],
  ['Lime', `sheep {Color:5b,${P}}`, false, (l) => l.color === 5],
  ['Gray', `sheep {Color:8b,${P}}`, false, (l) => l.color === 8],
  ['Pig', `pig {variant:"minecraft:warm",Age:-24000,${P}}`, false, (l) => l.climate_variant === 'warm' && l.baby],
  ['Fox', `fox {Type:"snow",${P}}`, false, (l) => l.variant === 1],
  ['Axolotl', `axolotl {Variant:1,${P}}`, true, (l) => l.variant === 3],
  ['Fish', `tropical_fish {Variant:${1 | (3 << 8) | (14 << 16) | (4 << 24)},${P}}`, true, (l) => l.variant === 1 && l.mark_variant === 3 && l.color === 14 && l.color2 === 4],
  ['Salmon', `salmon {type:"large",${P}}`, true, (l) => Math.abs(l.scale - 1.5) < 1e-6],
  ['Panda', `panda {MainGene:"weak",HiddenGene:"weak",${P}}`, false, (l) => l.variant === 5],
  ['Goat', `goat {IsScreamingGoat:1b,${P}}`, false, (l) => l.variant === 1],
  ['Shulker', `shulker {Color:5b,${P}}`, false, (l) => l.variant === 10],
  ['Frog', `frog {variant:"minecraft:cold",${P}}`, false, (l) => l.variant === 1],
  ['Rabbit', `rabbit {RabbitType:4,${P}}`, false, (l) => l.variant === 4],
  ['Llama', `llama {Variant:2,${P}}`, false, (l) => l.variant === 2],
  ['Moo', `mooshroom {Type:"brown",${P}}`, false, (l) => l.variant === 1],
  ['Kid', `zombie {IsBaby:1b,${P}}`, false, (l) => l.baby],
  ['Golem', `copper_golem {weather_state:"weathered",${P}}`, false, (l) => l.oxidation_level === 'weathered'],
  ['Shiny', `copper_golem {weather_state:"unaffected",${P}}`, false, (l) => l.oxidation_level === 'unoxidized'],
  ['Naut', `zombie_nautilus {variant:"minecraft:warm",${P}}`, true, (l) => l.variant === 'coral'],
  ['Parrot', `parrot {Variant:3,${P}}`, false, (l) => l.variant === 3],
  ['Killer', `rabbit {RabbitType:99,${P}}`, false, null],
  ['PigRide', `pig {${P},Passengers:[{id:"minecraft:zombie",CustomName:"${N('Rider')}",${P}}]}`, false, null],
  ['Jockey', `chicken {${P},Passengers:[{id:"minecraft:zombie",IsBaby:1b,CustomName:"${N('Little')}",${P}}]}`, false, null],
];
// Cells on a grid of five: inside 3 by 3 by 3, the corner of cell n at (100 + 5 (n mod 5), 199, 100 + 5 floor(n / 5)).
const cell = (n) => [100 + 5 * (n % 5), 100 + 5 * Math.floor(n / 5)];
const ROWS = Math.ceil(made.length / 5);
const javaCells = (n, water) => {
  const [x, z] = cell(n);
  return [`fill ${x + 1} 200 ${z + 1} ${x + 3} 202 ${z + 3} ${water ? 'water' : 'air'}`];
};
const box = [100, 199, 100, 124, 203, 100 + 5 * ROWS - 1];

// ----- Java to Bedrock.
const J = prepareJava(out, 'entity-looks-java', '26.4.1', 25631);
const summons = made.map(([name, s], n) => {
  const [x, z] = cell(n);
  const [type, nbt] = [s.slice(0, s.indexOf(' ')), s.slice(s.indexOf(' ') + 1)];
  return `summon ${type} ${x + 2.5} 200 ${z + 2.5} {CustomName:"${N(name)}",${nbt.slice(1)}`;
});
const jlog = await runServer(J.dir, J.java, [
  'forceload add 96 96 128 136',
  'say LOADED',
  '',
  '',
  `fill ${box[0]} ${box[1]} ${box[2]} ${box[3]} ${box[4]} ${box[5]} stone`,
  ...made.flatMap(([, , water], n) => javaCells(n, water)),
  ...summons,
]);
const summoned = (jlog.match(/Summoned new/g) ?? []).length;
if (summoned !== summons.length) throw new Error(`the Java server summoned ${summoned} of ${summons.length}:\n${jlog.slice(-3000)}`);

const B = prepareBedrock(out, 'entity-looks-bedrock', version);
scriptProbe(B.dir, B.world);
let s = server(B.dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false', 'doentitydrops true', 'naturalregeneration false']) await s.command(`gamerule ${r}`);
await s.command('tickingarea add 0 0 0 47 0 47 work true');
const chunks = await loaded(s, [[0, 0, 47, 47]]);
await touch(s, chunks);
await s.stop();
const at = [0, 199, 0];
const fitJB = negative ? paste(J.world, B.world, [100, 199, 100, 100, 199, 100], at) : paste(J.world, B.world, box, at);
check(
  'The paste names the killer bunny, which Bedrock has not, and the zombie on the pig, which Bedrock does not seat',
  /minecraft:rabbit RabbitType 99/.test(lostText(fitJB)) && /minecraft:zombie's seat on minecraft:pig, which Bedrock does not give/.test(lostText(fitJB)),
  `${fitJB?.converted} converted; ${lostText(fitJB)}`,
);

s = server(B.dir);
await s.until(/Server started/);
await loaded(s, [[0, 0, 47, 47]]);
const seen = await gameEntities(s);
const named = (name) => seen.find((e) => e.name === N(name));
for (const [name, , , expect] of made) {
  if (!expect) continue;
  const e = named(name);
  check(`In Bedrock: ${name} looks as in Java`, !!e && expect(e.look ?? {}), JSON.stringify(e ? { type: e.type, look: e.look } : null));
}
const little = named('Little');
check('In Bedrock: the young zombie rides the chicken', !!little && little.rides === named('Jockey')?.id, `rides ${little?.rides}, chicken ${named('Jockey')?.id}`);
const rider = named('Rider');
check(
  'In Bedrock: the grown zombie the paste named stands beside the pig, not on it, as the game seats none',
  !!rider && !!named('PigRide') && rider.rides === null,
  rider ? `rides ${rider.rides ?? 'nothing'}` : 'not there',
);
// The sheep killed: the game colours their wool by their colour.
const before = new Set(seen.map((e) => e.id));
for (const n of ['Lime', 'Gray']) await s.command(`kill @e[type=sheep,name=${N(n)}]`, 15000);
await new Promise((r) => setTimeout(r, 3000));
const wool = (await gameEntities(s)).filter((e) => !before.has(e.id) && e.type === 'minecraft:item').map((e) => e.stack?.type);
check('In Bedrock: the two sheep, killed, drop lime and light gray wool', wool.includes('minecraft:lime_wool') && wool.includes('minecraft:light_gray_wool'), wool.join(' '));

// Mobs whose looks Bedrock chooses, in a row of cells of their own beside the others (z from 32).
const chosen = [
  ['cat', 3], ['horse', 3], ['sheep', 2], ['rabbit', 2], ['axolotl', 2, true], ['tropicalfish', 2, true], ['llama', 1], ['parrot', 1], ['fox', 1], ['panda', 1], ['frog', 1], ['mooshroom', 1],
  ['pig', 1, false, 'minecraft:entity_born'], ['horse', 1, false, 'minecraft:entity_born'],
].flatMap(([type, count, water, event]) => Array.from({ length: count }, () => [type, water, event]));
const run = async (c) => {
  const a = await s.command(c, 15000);
  if (/error|unknown|syntax|cannot|invalid|unable|no targets/i.test(a)) throw new Error(`the Bedrock server refused ${c}: ${a}`);
};
await run('fill 0 199 32 39 203 46 stone');
for (const [n, [type, water, event]] of chosen.entries()) {
  const [x, z] = [5 * (n % 8), 32 + 5 * Math.floor(n / 8)];
  await run(`fill ${x + 1} 200 ${z + 1} ${x + 3} 202 ${z + 3} ${water ? 'water' : 'air'}`);
  await run(`summon ${type} ${x + 2.5} 200 ${z + 2.5} 0 0 ${event ?? 'minecraft:entity_spawned'} B${n}`);
}
await new Promise((r) => setTimeout(r, 2000));
const chosenSeen = (await gameEntities(s)).filter((e) => /^B\d+$/.test(e.name ?? ''));
await touch(s, chunks);
await s.stop();

// ----- Bedrock to Java.
const J2 = prepareJava(out, 'entity-looks-java-back', '26.4.1', 25632);
const fitBJ = negative ? paste(B.world, J2.world, [0, 199, 0, 0, 199, 0], [100, 199, 100]) : paste(B.world, J2.world, [0, 199, 0, 24, 203, 5 * ROWS - 1], [100, 199, 100]);
console.log(`      back to Java: converted ${fitBJ?.converted}; left out: ${lostText(fitBJ)}`);
const fitBJ2 = negative ? paste(B.world, J2.world, [0, 199, 32, 0, 199, 32], [100, 199, 140]) : paste(B.world, J2.world, [0, 199, 32, 39, 203, 46], [100, 199, 140]);
console.log(`      the chosen ones to Java: converted ${fitBJ2?.converted}; left out: ${lostText(fitBJ2)}`);
// The killed sheep are gone; the chosen ones are named B and a number.
const names = [...made.filter(([n, , , e]) => e && !['Lime', 'Gray'].includes(n)).map(([n]) => N(n)), N('Little'), N('Jockey'), ...chosenSeen.map((e) => e.name)];
const jl = await runServer(J2.dir, J2.java, ['forceload add 96 96 144 192', 'say LOADED', '', '', ...names.map((n) => `data get entity @e[name=${n},limit=1]`)]);
const data = (name) => new RegExp(`: ${/^B\d+$/.test(name) ? name : N(name)} has the following entity data: (.*)`).exec(jl)?.[1] ?? '';
const field = (d, k) => new RegExp(`(?:\\{|, )${k}: ("[^"]*"|-?\\d+)`).exec(d)?.[1]?.replace(/"/g, '');
const javaBack = {
  Cat1: (d) => field(d, 'variant') === 'minecraft:all_black' && field(d, 'sound_variant') === 'minecraft:royal' && Number(field(d, 'Age')) < 0,
  Cat2: (d) => field(d, 'variant') === 'minecraft:black',
  Wolf: (d) => field(d, 'variant') === 'minecraft:woods' && field(d, 'sound_variant') === 'minecraft:cute',
  Horse: (d) => field(d, 'Variant') === '513',
  Pig: (d) => field(d, 'variant') === 'minecraft:warm' && Number(field(d, 'Age')) < 0,
  Fox: (d) => field(d, 'Type') === 'snow',
  Axolotl: (d) => field(d, 'Variant') === '1',
  Fish: (d) => field(d, 'Variant') === String(1 | (3 << 8) | (14 << 16) | (4 << 24)),
  Salmon: (d) => field(d, 'type') === 'large',
  Panda: (d) => field(d, 'MainGene') === 'weak' && field(d, 'HiddenGene') === 'weak',
  Goat: (d) => field(d, 'IsScreamingGoat') === '1',
  Shulker: (d) => field(d, 'Color') === '5',
  Frog: (d) => field(d, 'variant') === 'minecraft:cold',
  Rabbit: (d) => field(d, 'RabbitType') === '4',
  Llama: (d) => field(d, 'Variant') === '2',
  Moo: (d) => field(d, 'Type') === 'brown',
  Kid: (d) => field(d, 'IsBaby') === '1',
  Golem: (d) => field(d, 'weather_state') === 'weathered',
  Shiny: (d) => field(d, 'weather_state') === 'unaffected',
  Naut: (d) => field(d, 'variant') === 'minecraft:warm',
  Parrot: (d) => field(d, 'Variant') === '3',
  Little: (d) => field(d, 'IsBaby') === '1',
};
for (const [name, expect] of Object.entries(javaBack)) {
  const d = data(name);
  check(`Back in Java, after Bedrock saved it: ${name} as it was made`, !!d && expect(d), d ? d.slice(0, 160) : 'not there');
}
const jockey = data('Jockey');
check('Back in Java: the young zombie rides the chicken', new RegExp(`Passengers: \\[\\{.*CustomName: "${N('Little')}"`).test(jockey), jockey.slice(0, 160) || 'no chicken');

// The chosen ones: Java has each of the look Bedrock gave it.
const meaning = {
  'minecraft:cat': (l, d) => field(d, 'variant') === `minecraft:${CATS[l.variant ?? 0]}`,
  'minecraft:horse': (l, d) => field(d, 'Variant') === String((l.variant ?? 0) | ((l.mark_variant ?? 0) << 8)) && (!l.baby || Number(field(d, 'Age')) < 0),
  'minecraft:sheep': (l, d) => field(d, 'Color') === String(l.color ?? 0),
  'minecraft:rabbit': (l, d) => field(d, 'RabbitType') === String(l.variant ?? 0),
  'minecraft:axolotl': (l, d) => field(d, 'Variant') === String(AXOLOTLS[l.variant ?? 0]),
  'minecraft:tropicalfish': (l, d) => field(d, 'Variant') === String((l.variant ?? 0) | ((l.mark_variant ?? 0) << 8) | ((l.color ?? 0) << 16) | ((l.color2 ?? 0) << 24)),
  'minecraft:llama': (l, d) => field(d, 'Variant') === String(l.variant ?? 0),
  'minecraft:parrot': (l, d) => field(d, 'Variant') === String(l.variant ?? 0),
  'minecraft:fox': (l, d) => field(d, 'Type') === ['red', 'snow'][l.variant ?? 0],
  'minecraft:panda': (l, d) => pandaShown(field(d, 'MainGene'), field(d, 'HiddenGene')) === PANDAS[l.variant ?? 0],
  'minecraft:frog': (l, d) => field(d, 'variant') === `minecraft:${FROGS[l.variant ?? 0]}`,
  'minecraft:mooshroom': (l, d) => field(d, 'Type') === ['red', 'brown'][l.variant ?? 0],
  'minecraft:pig': (l, d) => field(d, 'variant') === `minecraft:${l.climate_variant}` && (!l.baby || Number(field(d, 'Age')) < 0),
};
for (const e of chosenSeen) {
  const d = data(e.name);
  check(`Bedrock's own ${e.type.slice(10)} ${e.name} has its look in Java`, !!d && meaning[e.type](e.look ?? {}, d), `${JSON.stringify(e.look)}; ${d.slice(0, 120) || 'not there'}`);
}
check('Bedrock made every mob it was asked to', chosenSeen.length === chosen.length, `${chosenSeen.length} of ${chosen.length}`);

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
