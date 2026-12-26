// Bedrock structure files (.mcstructure) written and read by Cubit
// (crates/cubit-bedrock/src/structure.rs, crates/cubit-world/src/structure.rs),
// judged by both games.
//
// Java to Bedrock. The Java 26.3 server builds a row: a chest with
// diamonds in its fifth slot, an oak sign reading "Hello", oak stairs
// facing east, a waterlogged oak slab and a gold block; a pig named
// CubitPig stands on the floor, penned in glass so it is where it was
// placed when the Bedrock server is asked. Cubit saves the box as an .mcstructure
// (`cubit stage ... export`), the Bedrock server loads it from a behavior
// pack (`/structure load cubit:row`) and tells through its Script API each
// block, the chest's items slot by slot, the sign's text, the slab in
// water, the stairs' direction, and the pig by its name where it was.
//
// Bedrock to Bedrock and to Java. The Bedrock server builds its own row
// (a chest with diamonds, a sign reading "Bedrock", a stone brick slab in
// water, oak stairs, a gold block, a structure void over an air gap) with a
// sheep named CubitSheep, and saves it (`/structure save ... disk`); Cubit
// reads it out of the world (`cubit structures`), saves it again as an
// .mcstructure and as a Java structure block file (.nbt). The Bedrock
// server loads Cubit's .mcstructure and tells the same as of its own; the
// Java server places the .nbt (`/place template`) and tells (`data get`,
// `execute if block`) the chest's diamonds, the sign, the slab
// waterlogged, the gold block and the sheep by its name. The structure
// void leaves the block under it: the Java server finds the stone it was
// placed over.
//
// With --negative every file Cubit writes is of the row's floor only: the
// checks of what the row holds fail.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-structures.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the servers accepts the Minecraft EULA and Privacy Policy.
import { copyFileSync, existsSync, mkdirSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { blockInfo, gameEntities, loaded, prepare as prepareBedrock, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { cubit, prepare as prepareJava, runServer } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const files = path.join(out, 'structures-files');
mkdirSync(files, { recursive: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const run = (args, env) => {
  const r = cubit(args, env);
  console.log(`  cubit ${args[0]} ${args[1] === 'export' || args[0] === 'stage' ? args.slice(1, 3).join(' ') : ''}: ${r.out.split(/\r?\n/).pop()}`);
  if (!r.ok) throw new Error(`cubit ${args.join(' ')} failed: ${r.out}`);
  return r.out;
};

// ----- Java to Bedrock: Java's row, x 100 to 108 at y 200, z 100; the floor at y 199.
const J = prepareJava(out, 'structures-java', '26.4.1', 25691);
const row = [
  ['chest', 'chest[facing=south]{Items:[{Slot:4b,id:"minecraft:diamond",count:5}]}'],
  ['sign', 'oak_sign[rotation=0]{front_text:{messages:["Hello","","",""]}}'],
  ['stairs', 'oak_stairs[facing=east]'],
  ['slab', 'oak_slab[type=bottom,waterlogged=true]'],
  ['gold', 'gold_block'],
];
const jAt = (n) => [100 + 2 * n, 200, 100];
const jlog = await runServer(J.dir, J.java, [
  'forceload add 96 96 112 112',
  'say LOADED',
  '',
  '',
  'fill 99 199 99 109 199 102 stone',
  'fill 99 200 99 109 203 102 air',
  ...row.map(([, block], n) => `setblock ${jAt(n).join(' ')} ${block}`),
  'fill 100 200 101 100 201 101 glass',
  'fill 102 200 101 102 201 101 glass',
  'fill 101 200 100 101 201 100 glass',
  'fill 101 200 102 101 201 102 glass',
  'summon pig 101.5 200 101.5 {CustomName:"CubitPig",NoAI:1b,PersistenceRequired:1b}',
]);
const placed = (jlog.match(/Changed the block/g) ?? []).length;
if (placed !== row.length) throw new Error(`the Java server placed ${placed} of ${row.length}:\n${jlog.slice(-2000)}`);
const javaFile = path.join(files, 'row.mcstructure');
// The box x 100 to 108, y 199 to 201, z 100 to 102; the negative run, the floor only.
run(['stage', J.world, 'export', '100', '199', '100', '108', negative ? '199' : '201', '102', javaFile], J.env);

// ----- Bedrock's own row, at x 0 to 8, y 200, z 0; the floor at y 199.
const B = prepareBedrock(out, 'structures-bedrock', version);
scriptProbe(B.dir, B.world);
let s = server(B.dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'randomtickspeed 0', 'domobloot false']) await s.command(`gamerule ${r}`);
await s.command('tickingarea add 0 0 0 63 0 15 work true');
let chunks = await loaded(s, [[0, 0, 63, 15]]);
const c = (cmd) => s.command(cmd, 15000);
await c('fill 0 199 0 8 199 1 stone');
await c('fill 0 200 0 8 202 1 air');
await c('setblock 0 200 0 chest ["minecraft:cardinal_direction"="south"]');
await s.command('scriptevent cubit:fill 0 200 0 4 minecraft:diamond 5', 15000, /CUBIT filled/);
await c('setblock 2 200 0 standing_sign');
await s.command('scriptevent cubit:sign 2 200 0 front - - Bedrock', 15000, /CUBIT signed/);
await c('setblock 4 200 0 oak_stairs ["weirdo_direction"=0,"upside_down_bit"=false]');
await c('setblock 6 200 0 water');
await c('setblock 6 200 0 stone_block_slab ["stone_slab_type"="stone_brick","minecraft:vertical_half"="bottom"]');
await c('setblock 8 200 0 gold_block');
// A structure void over the gap at 7 199 0 the stone was taken from: the structure leaves the block there.
await c('setblock 7 199 0 structure_void');
await c('summon sheep 1.5 200 1.5 0 0 minecraft:entity_spawned CubitSheep');
await c('structure save cubitown 0 199 0 8 201 1 true disk true');
await c('structure save cubitfloor 0 199 0 8 199 1 false disk true');
await touch(s, chunks);
await s.stop();
const exported = path.join(files, 'bedrock-export');
run(['structures', B.world, exported]);
const own = path.join(exported, negative ? 'cubitfloor.mcstructure' : 'cubitown.mcstructure');
const again = path.join(files, 'again.mcstructure');
const forJava = path.join(files, 'bedrock_row.nbt');
run(['structure', own, again]);
run(['structure', own, forJava]);

// ----- The Bedrock server loads both of Cubit's files, from its pack.
const pack = path.join(B.world, 'behavior_packs', 'cubit_probe', 'structures', 'cubit');
mkdirSync(pack, { recursive: true });
copyFileSync(javaFile, path.join(pack, 'row.mcstructure'));
copyFileSync(again, path.join(pack, 'again.mcstructure'));
s = server(B.dir);
await s.until(/Server started/);
chunks = await loaded(s, [[0, 0, 63, 15]]);
// Java's row at 20 199 10 (its blocks at 20, 22, ... along x, z 10), Bedrock's again at 20 199 4.
await c('fill 18 199 2 40 204 14 air');
await c('fill 18 198 2 40 199 14 stone');
const loadRow = await s.command('structure load cubit:row 20 199 10', 15000);
const loadAgain = await s.command('structure load cubit:again 20 199 4', 15000);
check('The Bedrock server loads both files Cubit wrote', !/error|not found|fail/i.test(`${loadRow} ${loadAgain}`), `${loadRow.trim().slice(-120)} | ${loadAgain.trim().slice(-120)}`);
const info = async (at) => (await blockInfo(s, at)) ?? {};
const fromJava = {};
for (const [name] of row) fromJava[name] = await info([20 + 2 * row.findIndex(([n]) => n === name), 200, 10]);
check('In Bedrock, from Java: the chest holds the diamonds in its fifth slot', JSON.stringify(fromJava.chest.at) === '{"4":"minecraft:diamond*5"}', JSON.stringify(fromJava.chest.at ?? fromJava.chest));
check('In Bedrock, from Java: the sign reads "Hello"', fromJava.sign.sign?.front === 'Hello', JSON.stringify(fromJava.sign.sign ?? fromJava.sign));
check('In Bedrock, from Java: the stairs face east', fromJava.stairs.type === 'minecraft:oak_stairs' && fromJava.stairs.states?.weirdo_direction === 0, JSON.stringify(fromJava.stairs.states));
check('In Bedrock, from Java: the oak slab stands in water', fromJava.slab.type === 'minecraft:oak_slab' && fromJava.slab.water === true, `${fromJava.slab.type} water ${fromJava.slab.water}`);
check('In Bedrock, from Java: the gold block', fromJava.gold.type === 'minecraft:gold_block', fromJava.gold.type);
const ownAgain = {};
for (const [name, x] of [['chest', 0], ['sign', 2], ['stairs', 4], ['slab', 6], ['gold', 8]]) ownAgain[name] = await info([20 + x, 200, 4]);
check('In Bedrock, its own saved again by Cubit: the chest with its diamonds, the sign, the slab in water, the gold block',
  JSON.stringify(ownAgain.chest.at) === '{"4":"minecraft:diamond*5"}' && ownAgain.sign.sign?.front === 'Bedrock' && ownAgain.slab.water === true && ownAgain.slab.type === 'minecraft:stone_brick_slab' && ownAgain.gold.type === 'minecraft:gold_block' && ownAgain.stairs.states?.weirdo_direction === 0,
  JSON.stringify([ownAgain.chest.at, ownAgain.sign.sign?.front, ownAgain.slab.type, ownAgain.slab.water, ownAgain.gold.type, ownAgain.stairs.states]));
const voidAt = await info([27, 199, 4]);
check('In Bedrock: the structure void left the stone under it', voidAt.type === 'minecraft:stone', voidAt.type);
const entities = await gameEntities(s);
const named = (n) => entities.find((e) => e.name === n || e.nameTag === n);
const pig = named('CubitPig');
const sheep = named('CubitSheep');
const near = (e, [x, z]) => !!e && Math.abs(e.at?.[0] - x) < 0.6 && Math.abs(e.at?.[2] - z) < 0.6;
// Java's pig at 101.5 101.5 from the box's corner 100 100: at 21.5 11.5. Bedrock's sheep at 1.5 1.5 from 0 0, saved again: at 21.5 5.5, and the game's own at 1.5 1.5.
check('In Bedrock, from Java: the pig CubitPig where it stood', near(pig, [21.5, 11.5]), JSON.stringify(pig?.at ?? null));
const sheepAgain = entities.filter((e) => (e.name ?? e.nameTag) === 'CubitSheep').find((e) => near(e, [21.5, 5.5]));
check('In Bedrock, its own saved again by Cubit: the sheep CubitSheep where it stood', !!sheepAgain, JSON.stringify(entities.filter((e) => (e.name ?? e.nameTag) === 'CubitSheep').map((e) => e.at)));
await touch(s, chunks);
await s.stop();
void sheep;

// ----- The Java server places Cubit's .nbt of Bedrock's row at 100 199 120.
const J2 = prepareJava(out, 'structures-java-target', '26.4.1', 25692);
const templates = path.join(J2.world, 'generated', 'minecraft', 'structure');
mkdirSync(templates, { recursive: true });
copyFileSync(forJava, path.join(templates, 'bedrock_row.nbt'));
const at = (x, y = 200) => `${100 + x} ${y} 120`;
const jl = await runServer(J2.dir, J2.java, [
  'forceload add 96 112 112 128',
  'say LOADED',
  '',
  '',
  'fill 98 198 118 112 204 124 air',
  'fill 98 198 118 112 199 124 stone',
  'place template minecraft:bedrock_row 100 199 120',
  `data get block ${at(0)}`,
  `data get block ${at(2)}`,
  `execute if block ${at(4)} minecraft:oak_stairs run say STAIRS`,
  `execute if block ${at(6)} minecraft:stone_brick_slab[type=bottom,waterlogged=true] run say SLAB`,
  `execute if block ${at(8)} minecraft:gold_block run say GOLD`,
  `execute if block ${at(7, 199)} minecraft:stone run say VOIDSTONE`,
  'execute as @e[type=minecraft:sheep,name=CubitSheep,x=100,y=198,z=119,dx=4,dy=4,dz=4] run say SHEEP',
]);
check('The Java server places the .nbt Cubit wrote', /Loaded template "minecraft:bedrock_row" at 100, 199, 120/.test(jl), (/.*template.*/i.exec(jl) ?? [''])[0].slice(0, 160));
const blockData = (x) => (new RegExp(`${100 + x}, 200, 120 has the following block data: (.*)`).exec(jl) ?? [])[1] ?? '';
const said = new Set([...jl.matchAll(/\[(?:Server|CubitSheep)\] (\S+)/g)].map((m) => m[1]));
check('In Java, from Bedrock: the chest holds the diamonds in its fifth slot', /\{count: 5, Slot: 4b, id: "minecraft:diamond"\}/.test(blockData(0)), blockData(0).slice(0, 200));
check('In Java, from Bedrock: the sign reads "Bedrock"', /messages: \["Bedrock", "", "", ""\]/.test(blockData(2)), blockData(2).slice(0, 200));
check('In Java, from Bedrock: the stairs, the stone brick slab in water, the gold block', said.has('STAIRS') && said.has('SLAB') && said.has('GOLD'), [...said].join(' '));
check('In Java: the structure void left the stone under it', said.has('VOIDSTONE'), [...said].join(' '));
check('In Java, from Bedrock: the sheep CubitSheep', said.has('SHEEP'), [...said].join(' '));
check('Java reads it all without an error', !/Serialization errors|Failed to (load|read)/i.test(jl));

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
if (!existsSync(javaFile)) process.exit(1);
process.exit(failed > 0 ? 1 : 0);
