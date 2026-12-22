// Convert gate for what hangs, hides and is kept inside: a room a 26.3
// server furnishes, converted to Bedrock, loaded and saved by its server,
// and converted back for the Java server to judge.
//
// In the room: every painting both editions have on each of the four walls,
// a chiseled bookshelf with gaps, two hives with bees, a pot of patterns set
// down and one in a chest, an unseen armour stand, a cow under two effects,
// chests, a dispenser and a cart nobody opened, styled signs, names and lore.
// Bedrock's server must keep each record as Cubit wrote it (a painting that
// does not hang drops at once), let the bees of one hive out by day, and
// fill the chests from the loot tables. The Java server then finds every
// painting at its block, facing its way, and the rest.
//
// With --negative the paintings are looked for one block aside.
//
//   node tools/gate/convert-details.mjs [--negative] [--keep] [--out <folder>]
import { cpSync, mkdirSync, rmSync } from 'node:fs';
import path from 'node:path';

import { blockInfo, gameEntities, loaded, prepare as prepareBedrock, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { cubit, forceload, parseArgs, prepare, problemsIn, runServer, saidIn, verify } from './lib.mjs';

const { negative, out } = parseArgs([...process.argv.slice(2), '26.3']);
const port = Number(process.env.CUBIT_GATE_PORT ?? 25661);
const failed = [];
const check = (name, ok, detail = '') => {
  if (!ok) failed.push(name);
  console.log(`  ${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** Java's name, Bedrock's, and the size in blocks. */
const PICTURES = `alban Alban 1 1,aztec Aztec 1 1,aztec2 Aztec2 1 1,backyard backyard 3 4,baroque baroque 2 2,bomb Bomb 1 1,bouquet bouquet 3 3,
burning_skull BurningSkull 4 4,bust Bust 2 2,cavebird cavebird 3 3,changing changing 4 2,cotan cotan 3 3,courbet Courbet 2 1,creebet Creebet 2 1,
dennis dennis 3 3,donkey_kong DonkeyKong 4 3,endboss endboss 3 3,fern fern 3 3,fighters Fighters 4 2,finding finding 4 2,graham Graham 1 2,
humble humble 2 2,kebab Kebab 1 1,lowmist lowmist 4 2,match Match 2 2,meditative meditative 1 1,orb orb 4 4,owlemons owlemons 3 3,passage passage 4 2,
pigscene Pigscene 4 4,plant Plant 1 1,pointer Pointer 4 4,pond pond 3 4,pool Pool 2 1,prairie_ride prairie_ride 1 2,sea Sea 2 1,skeleton Skeleton 4 3,
skull_and_roses SkullAndRoses 2 2,stage Stage 2 2,sunflowers sunflowers 3 3,sunset Sunset 2 1,tides tides 3 3,unpacked unpacked 4 4,void Void 2 2,
wanderer Wanderer 1 2,wasteland Wasteland 1 1,wither Wither 2 2`
  .split(',')
  .map((p) => p.trim().split(' '))
  .map(([java, bedrock, w, h]) => ({ java, bedrock, w: Number(w), h: Number(h) }));

// The room: 64 blocks each way inside, its floor at y 200.
const [X, Y, Z, SIZE] = [0, 200, 0, 64];
const end = SIZE - 1;
/** The walls by the way their paintings face, numbered as both editions number it: south, west, north, east. */
const WALLS = [
  { name: 'south', at: (n, y) => [X + n, y, Z + 1], normal: [0, 1], left: [1, 0], turn: 180 },
  { name: 'west', at: (n, y) => [X + end - 1, y, Z + n], normal: [-1, 0], left: [0, 1], turn: 90 },
  { name: 'north', at: (n, y) => [X + n, y, Z + end - 1], normal: [0, -1], left: [-1, 0], turn: 0 },
  { name: 'east', at: (n, y) => [X + 1, y, Z + n], normal: [1, 0], left: [0, -1], turn: 270 },
];
const COLUMNS = 12;
const paintings = WALLS.flatMap((wall, facing) =>
  PICTURES.map((p, i) => {
    const block = wall.at(4 + (i % COLUMNS) * 5, Y + 3 + Math.floor(i / COLUMNS) * 5);
    // The middle of the picture: half a block to its left and up where its size is even; flat on the wall behind.
    const [aside, up] = [p.w % 2 ? 0 : 0.5, p.h % 2 ? 0 : 0.5];
    const centre = [block[0] + 0.5 + wall.left[0] * aside, block[1] + 0.5 + up, block[2] + 0.5 + wall.left[1] * aside];
    return { ...p, facing, block, centre };
  }),
);

// ----- The room, by the Java server
console.log(`== The room (${paintings.length} paintings)`);
const J = prepare(out, 'convert-details', '26.3', port);
const area = forceload('26.3', [X, Z, X + end, Z + end]);
const [cx, cz] = [X + 32, Z + 32];
const at = {
  shelf: [cx - 8, Y + 1, cz],
  still: [cx - 6, Y + 1, cz],
  busy: [cx - 6, Y + 1, cz + 8],
  pot: [cx - 4, Y + 1, cz],
  chest: [cx - 2, Y + 1, cz],
  ship: [cx, Y + 1, cz],
  buried: [cx + 2, Y + 1, cz],
  trap: [cx + 4, Y + 1, cz],
  sign: [cx + 6, Y + 1, cz],
};
const p = (a) => a.join(' ');
const bee = (min) => `{entity_data:{id:"minecraft:bee"},ticks_in_hive:0,min_ticks_in_hive:${min}}`;
const furnish = [
  'gamerule advance_time false',
  'gamerule spawn_mobs false',
  'time set midnight',
  `fill ${X} ${Y} ${Z} ${X + end} ${Y} ${Z + end} smooth_stone`,
  `fill ${X} ${Y + 1} ${Z} ${X + end} ${Y + 22} ${Z} smooth_stone`,
  `fill ${X} ${Y + 1} ${Z + end} ${X + end} ${Y + 22} ${Z + end} smooth_stone`,
  `fill ${X} ${Y + 1} ${Z} ${X} ${Y + 22} ${Z + end} smooth_stone`,
  `fill ${X + end} ${Y + 1} ${Z} ${X + end} ${Y + 22} ${Z + end} smooth_stone`,
  500,
  ...paintings.map((q) => `summon painting ${p(q.block)} {facing:${q.facing}b,block_pos:[I;${q.block.join(',')}],variant:"minecraft:${q.java}"}`),
  `setblock ${p(at.shelf)} chiseled_bookshelf[facing=north,slot_0_occupied=true,slot_3_occupied=true]{last_interacted_slot:3,Items:[{Slot:0b,id:"minecraft:book",count:1},{Slot:3b,id:"minecraft:enchanted_book",count:1,components:{"minecraft:stored_enchantments":{"minecraft:mending":1}}}]}`,
  `setblock ${p(at.still)} beehive[facing=north]{bees:[${bee(60000)},${bee(60000)}]}`,
  `setblock ${p(at.busy)} bee_nest[facing=north]{bees:[${bee(400)},${bee(400)},${bee(400)}]}`,
  `setblock ${p(at.pot)} decorated_pot[facing=north]{sherds:{back:{id:"minecraft:angler_pottery_sherd"},left:{id:"minecraft:brick"},right:{id:"minecraft:heart_pottery_sherd"},front:{id:"minecraft:skull_pottery_sherd"}}}`,
  `setblock ${p(at.chest)} chest[facing=north]`,
  `item replace block ${p(at.chest)} container.0 with decorated_pot[pot_decorations={back:{id:"minecraft:brick"},left:{id:"minecraft:miner_pottery_sherd"},right:{id:"minecraft:brick"},front:{id:"minecraft:prize_pottery_sherd"}}]`,
  `item replace block ${p(at.chest)} container.1 with diamond_sword[custom_name={text:"Blade",color:"red",italic:false},lore=[{text:"Old",color:"gray",italic:false},{text:"and worn"}]]`,
  `setblock ${p(at.ship)} chest[facing=north]{LootTable:"minecraft:chests/shipwreck_supply",LootTableSeed:7L}`,
  `setblock ${p(at.buried)} chest[facing=north]{LootTable:"minecraft:chests/buried_treasure",LootTableSeed:7L}`,
  `setblock ${p(at.trap)} dispenser[facing=north]{LootTable:"minecraft:chests/jungle_temple_dispenser",LootTableSeed:7L}`,
  `setblock ${p(at.sign)} oak_sign[rotation=8]{front_text:{messages:[{text:"Shop",color:"red",bold:true},{text:"open",color:"red"},{text:"9-5"},{text:""}]}}`,
  `summon armor_stand ${cx - 4.5} ${Y + 1} ${cz + 4}.5 {Invisible:1b,ShowArms:1b,equipment:{head:{id:"minecraft:carved_pumpkin",count:1}}}`,
  `summon armor_stand ${cx - 2.5} ${Y + 1} ${cz + 4}.5 {equipment:{head:{id:"minecraft:iron_helmet",count:1}}}`,
  `summon cow ${cx + 0.5} ${Y + 1} ${cz + 4}.5 {NoAI:1b,PersistenceRequired:1b,CustomName:[{text:"Old ",color:"gold"},{text:"Bess",color:"aqua",bold:true}],CustomNameVisible:1b,active_effects:[{id:"minecraft:regeneration",amplifier:1b,duration:90000,show_particles:1b},{id:"minecraft:slow_falling",duration:-1,show_particles:0b}]}`,
  `summon chest_minecart ${cx + 4.5} ${Y + 1} ${cz + 4}.5 {LootTable:"minecraft:chests/abandoned_mineshaft",LootTableSeed:7L}`,
];
const built = await runServer(J.dir, J.java, [...area, 'say LOADED', '', '', ...furnish, 2000, 'execute as @e[type=painting] run say PAINTING']);
const hung = (built.match(/PAINTING/g) ?? []).length;
const summoned = (built.match(/Summoned new/g) ?? []).length;
check('The Java server hung every painting', hung === paintings.length && summoned === paintings.length + 4, `${hung} hang, ${summoned} summoned`);
if (failed.length) {
  console.log(built.split(/\r?\n/).filter((l) => /rror|xpected|nknown|ncorrect/.test(l)).slice(0, 10).join('\n'));
  process.exit(1);
}
rmSync(path.join(J.world, 'session.lock'), { force: true });

// ----- To Bedrock
console.log('== To Bedrock');
// The records' numbers are those of the older server.
const B = prepareBedrock(out, 'convert-details-bedrock', serverVersion());
rmSync(B.world, { recursive: true, force: true });
mkdirSync(path.dirname(B.world), { recursive: true });
const to = cubit(['convert', J.world, B.world, 'bedrock'], J.env);
console.log(to.out.split(/\r?\n/).filter((l) => /^lost|left|not/i.test(l)).slice(0, 12).map((l) => `  ${l.slice(0, 200)}`).join('\n'));
if (!to.ok) throw new Error(to.out.slice(-800));
check('Cubit reads every record of it back', /back byte for byte/.test(verify(B.world)), verify(B.world));
const converted = path.join(path.dirname(J.dir), 'convert-details-world');
if (process.argv.includes('--keep')) {
  rmSync(converted, { recursive: true, force: true });
  cpSync(B.world, converted, { recursive: true });
}
// A painting two blocks wide and its wall, copied in the Bedrock world: turned either way and mirrored.
const COPIES = [
  { facing: 1, to: [10, Y + 30, 10], how: ['1'], pos: [10.96875, Y + 32, 12] },
  { facing: 3, to: [20, Y + 30, 10], how: ['3'], pos: [21.03125, Y + 32, 12] },
  { facing: 2, to: [30, Y + 30, 10], how: ['0', 'north_south'], pos: [32, Y + 32, 10.96875] },
];
for (const c of COPIES) {
  const r = cubit(['stage', B.world, 'paste', X + 23, Y + 2, Z, X + 26, Y + 5, Z + 1, ...c.to, ...c.how].map(String), J.env);
  if (!r.ok) throw new Error(r.out);
}
const kept = cubit(['stage', B.world, 'save'], J.env);
if (!kept.ok) throw new Error(kept.out);
scriptProbe(B.dir, B.world);
const s = server(B.dir);
await s.until(/Server started/, 600000);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'randomtickspeed 0', 'commandblockoutput false']) await s.command(`gamerule ${r}`);
await s.command('time set noon');
await s.command(`tickingarea add ${X} 0 ${Z} ${X + end} 0 ${Z + end} room true`);
const chunks = await loaded(s, [[X, Z, X + end, Z + end]]);
await new Promise((r) => setTimeout(r, 25000));
const there = await gameEntities(s);
const of = (type) => there.filter((e) => e.type === `minecraft:${type}`);
check('Every painting hangs in Bedrock, and none dropped', of('painting').length === paintings.length + COPIES.length && !of('item').some((e) => /painting/.test(JSON.stringify(e))), `${of('painting').length} paintings, ${of('item').length} items`);
check('The three bees whose time was up came out, the two others stayed', of('bee').length === 3, `${of('bee').length} bees`);
check("The cow's name in its colours", of('cow').some((e) => e.name === '§6Old §r§b§lBess'), JSON.stringify(of('cow').map((e) => e.name)));
// Broken, a chest nobody opened spills what its loot table gives; one whose table the game has not spills only itself.
for (const [name, a, kind] of [['The shipwreck', at.ship, 'chest'], ['The buried treasure', at.buried, 'chest']]) {
  const lying = async () => (await gameEntities(s)).filter((e) => e.type === 'minecraft:item').map((e) => e.stack.type);
  const before = (await lying()).length;
  await s.command(`setblock ${p(a)} air destroy`, 15000);
  await new Promise((r) => setTimeout(r, 500));
  const spilt = (await lying()).slice(before).filter((t) => t !== `minecraft:${kind}`);
  check(`${name} holds its loot`, spilt.length > 0, spilt.join(' '));
}
// A dispenser takes its loot as it first fires.
await s.command(`setblock ${at.trap[0]} ${Y + 2} ${at.trap[2]} redstone_block`);
let shot = false;
for (let i = 0; i < 30 && !shot; i++) {
  await new Promise((r) => setTimeout(r, 500));
  shot = (await gameEntities(s)).some((e) => e.type === 'minecraft:arrow');
}
const arrows = (await blockInfo(s, at.trap)).holds;
check("The jungle temple's dispenser fires its arrows", shot, arrows.join(' '));
await touch(s, chunks);
await s.stop();
const complaints = s.log.split(/\r?\n/).filter((l) => /\b(WARN|ERROR)\]/.test(l) && !/allow ?list|Xbox|authentication|telemetry|content log|=====|WARN\]\s*$|CUBIT|Cannot test for block outside/i.test(l));
check('The server has nothing to complain of', complaints.length === 0, complaints.slice(0, 3).join(' | '));

const records = cubit(['entities', B.world, 'all', 'records']).out.split(/\r?\n/).filter((l) => l.startsWith('record\t'));
const blocks = new Map(cubit(['block-entities', B.world]).out.split(/\r?\n/).map((l) => l.split('\t')).filter((c) => c.length === 3).map((c) => [c[1], c[2]]));
const saved = records.filter((l) => l.includes('identifier: "minecraft:painting"')).map((l) => ({
  motif: /Motif: "([^"]*)"/.exec(l)[1],
  direction: Number(/Direction: (\d)b/.exec(l)[1]),
  dir: Number(/Dir: (\d)b/.exec(l)[1]),
  turn: Number(/Rotation: \[([-\d.]+)f/.exec(l)[1]),
  pos: /Pos: \[([^\]]*)\]/.exec(l)[1].split(', ').map(Number.parseFloat),
}));
const aside = negative ? 1 : 0;
const wrong = paintings.filter((q) => {
  const wall = WALLS[q.facing];
  const c = [q.centre[0] + aside - wall.normal[0] * 0.46875, q.centre[1], q.centre[2] - wall.normal[1] * 0.46875];
  return !saved.some((r) => r.motif === q.bedrock && r.direction === q.facing && Math.abs(r.pos[0] - c[0]) < 0.02 && Math.abs(r.pos[1] - c[1]) < 0.02 && Math.abs(r.pos[2] - c[2]) < 0.02);
});
check('Each is the picture, on the wall and at the place it had', wrong.length === 0, `${wrong.length} wrong ${wrong.slice(0, 4).map((q) => `${q.java} ${WALLS[q.facing].name} ${JSON.stringify(saved.find((r) => r.motif === q.bedrock && r.direction === q.facing))}`).join('; ')}`);
const copied = COPIES.filter((c) => saved.some((r) => r.motif === 'baroque' && r.direction === c.facing && r.turn === WALLS[c.facing].turn && c.pos.every((v, i) => Math.abs(v - r.pos[i]) < 0.02)));
check('Its copies hang on their turned and mirrored walls', copied.length === COPIES.length, JSON.stringify(saved.filter((r) => r.motif === 'baroque' && r.pos[1] > Y + 25)));
const names = (text) => [...(text ?? '').matchAll(/Name: "([^"]*)"/g)].map((m) => m[1]);
const holds = (name, where, re) => check(name, re.test(blocks.get(p(where)) ?? ''), re.test(blocks.get(p(where)) ?? '') ? '' : (blocks.get(p(where)) ?? 'none').slice(0, 500));
check('The bookshelf keeps its two books in their places', names(blocks.get(p(at.shelf))).filter((n) => !n || /book/.test(n)).join() === 'minecraft:book,,,minecraft:enchanted_book,,', names(blocks.get(p(at.shelf))).join());
check('The hive keeps its two bees', (blocks.get(p(at.still))?.match(/ActorIdentifier/g) ?? []).length === 2);
holds('The pot keeps its patterns', at.pot, /sherds: \["minecraft:angler_pottery_sherd", "minecraft:brick", "minecraft:heart_pottery_sherd", "minecraft:skull_pottery_sherd"\]/);
holds('The pot in the chest too', at.chest, /sherds: \["minecraft:brick", "minecraft:miner_pottery_sherd", "minecraft:brick", "minecraft:prize_pottery_sherd"\]/);
holds("The sword's name and lore in their colours", at.chest, /Lore: \["§r§7Old", "and worn"\], Name: "§r§cBlade"/);
holds("The sign's lines in their colours", at.sign, /Text: "§c§lShop\n§r§copen\n§r9-5"|Text: "§c§lShop\\n§r§copen\\n§r9-5"/);
const stands = records.filter((l) => l.includes('identifier: "minecraft:armor_stand"'));
check('One of the two stands is unseen for good', stands.length === 2 && stands.filter((l) => /Duration: -1\b[^}]*\}?[^\]]*Id: 14b/.test(l)).length === 1, stands.map((l) => /ActiveEffects: \[[^\]]*\]/.exec(l)?.[0]).join(' | '));
const cow = records.find((l) => l.includes('Bess"')) ?? '';
check("The cow's two effects", /Id: 10b/.test(cow) && /Id: 27b/.test(cow), /ActiveEffects: \[.*?\}\]/.exec(cow)?.[0]);
check("The cart's loot table", records.some((l) => l.includes('identifier: "minecraft:chest_minecart"') && l.includes('LootTable: "loot_tables/chests/abandoned_mineshaft.json"')));

// ----- And back
console.log('== Back to Java');
const K = prepare(out, 'convert-details-back', '26.3', port + 1);
rmSync(K.world, { recursive: true, force: true });
const back = cubit(['convert', B.world, K.world, '26.3'], J.env);
console.log(back.out.split(/\r?\n/).filter((l) => /^lost|left|not/i.test(l)).slice(0, 12).map((l) => `  ${l.slice(0, 200)}`).join('\n'));
if (!back.ok) throw new Error(back.out.slice(-800));
const asks = [
  ...paintings.map((q, i) => [`P${i}`, `execute if entity @e[type=painting,x=${q.block[0] + aside},y=${q.block[1]},z=${q.block[2]},distance=..2.2,nbt={variant:"minecraft:${q.java}",facing:${q.facing}b,block_pos:[I;${q.block[0] + aside},${q.block[1]},${q.block[2]}]}] run say P${i}`]),
  ['shelf', `execute if data block ${p(at.shelf)} {last_interacted_slot:3,Items:[{Slot:0b,id:"minecraft:book"},{Slot:3b,id:"minecraft:enchanted_book"}]} run say shelf`],
  ['bees', `execute if data block ${p(at.still)} bees[1].entity_data{id:"minecraft:bee"} run say bees`],
  ['pot', `execute if data block ${p(at.pot)} {sherds:{back:{id:"minecraft:angler_pottery_sherd"},right:{id:"minecraft:heart_pottery_sherd"},front:{id:"minecraft:skull_pottery_sherd"}}} run say pot`],
  ['potitem', `execute if items block ${p(at.chest)} container.0 decorated_pot[pot_decorations] run say potitem`],
  ['stand', `execute if entity @e[type=armor_stand,nbt={Invisible:1b}] run say stand`],
  ['seen', `execute if entity @e[type=armor_stand,nbt={Invisible:0b}] run say seen`],
  ['cow', `execute if entity @e[type=cow,nbt={active_effects:[{id:"minecraft:regeneration",amplifier:1b},{id:"minecraft:slow_falling",duration:-1}]}] run say cow`],
  ['cart', `execute if entity @e[type=chest_minecart,nbt={LootTable:"minecraft:chests/abandoned_mineshaft"}] run say cart`],
];
const log = await runServer(K.dir, K.java, [...area, 'say LOADED', '', '', ...asks.map(([, c]) => c), `data get block ${p(at.pot)}`, `data get block ${p(at.shelf)}`, `data get entity @e[type=painting,limit=1]`, 'data get entity @e[type=cow,limit=1]']);
const said = saidIn(log);
const missing = asks.map(([w]) => w).filter((w) => !said.has(w));
const lostPaintings = missing.filter((w) => /^P\d/.test(w));
check('The Java server finds every painting at its block', lostPaintings.length === 0, `${lostPaintings.length} missing ${lostPaintings.slice(0, 6).map((w) => `${paintings[Number(w.slice(1))].java} ${WALLS[paintings[Number(w.slice(1))].facing].name}`).join(', ')}`);
check('And the books, bees, patterns, unseen stand, effects and loot', missing.length === lostPaintings.length, missing.filter((w) => !/^P\d/.test(w)).join(' '));
check('The server has nothing to complain of', problemsIn(log).length === 0, problemsIn(log).slice(0, 3).join(' | ').slice(0, 400));

if (negative) {
  const wanted = ['Each is the picture, on the wall and at the place it had', 'The Java server finds every painting at its block'];
  const ok = failed.length === 2 && wanted.every((w) => failed.includes(w)) && wrong.length === paintings.length && lostPaintings.length === paintings.length;
  console.log(`negative control: ${ok ? 'PASS' : 'FAIL'}`);
  process.exit(ok ? 0 : 1);
}
console.log(failed.length ? `Failed: ${failed.join(', ')}` : 'All passed.');
process.exit(failed.length ? 1 : 0);
