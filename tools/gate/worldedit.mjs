// WorldEdit gate: Cubit's .schem files loaded and pasted by WorldEdit itself,
// and WorldEdit's own read by Cubit, judged by the server both stand on.
//
//   node tools/gate/worldedit.mjs <version>... [--negative] [--keep] [--out <folder>]
//
// 1. Paper with the WorldEdit plugin runs on a copy of the corpus world. The
//    server builds a scene (chests, a sign, a banner, a head, a spawner, a
//    lectern, waterlogged and joined blocks, an armor stand, an item frame);
//    WorldEdit copies it with its entities and its two biomes and saves it as
//    Sponge versions 2 and 3.
// 2. Cubit exports the same box as its own .schem and imports each of
//    WorldEdit's files beside it.
// 3. WorldEdit loads Cubit's file and pastes it. For each of the copies the
//    server's `execute if blocks ... all` must find it equal to the scene it
//    built, block data included, count its entities and find its biomes.
//
// With --negative Cubit's imports are discarded and WorldEdit is given no
// file of Cubit's, so every check must fail.
//
// Paper's build comes from fill.papermc.io, WorldEdit's newest release for
// the version from Modrinth, each checked by its hash and kept in the corpus.
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { corpus, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';
import { paperJar } from './paper.mjs';

const { versions, negative, out } = parseArgs();
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25661);

/** WorldEdit's newest release for a server of `version`, a beta where there is no other; downloaded once and checked. */
async function worldEditJar(version) {
  const query = `loaders=${encodeURIComponent('["paper"]')}&game_versions=${encodeURIComponent(JSON.stringify([version]))}`;
  const res = await fetch(`https://api.modrinth.com/v2/project/worldedit/version?${query}`, { headers: { 'User-Agent': 'cubit-gate' } });
  if (!res.ok) throw new Error(`Modrinth: HTTP ${res.status}`);
  const all = await res.json();
  const chosen = all.find((v) => v.version_type === 'release') ?? all[0];
  if (!chosen) throw new Error(`WorldEdit has no build for ${version}`);
  const file = chosen.files.find((f) => f.primary) ?? chosen.files[0];
  const jar = path.join(corpus, 'worldedit', file.filename);
  const sum = (bytes) => createHash('sha512').update(bytes).digest('hex');
  if (!existsSync(jar) || sum(readFileSync(jar)) !== file.hashes.sha512) {
    const bytes = Buffer.from(await (await fetch(file.url, { headers: { 'User-Agent': 'cubit-gate' } })).arrayBuffer());
    if (sum(bytes) !== file.hashes.sha512) throw new Error(`${file.filename}: SHA-512 does not match`);
    mkdirSync(path.dirname(jar), { recursive: true });
    writeFileSync(jar, bytes);
  }
  console.log(`  WorldEdit ${chosen.version_number}`);
  return jar;
}

const SIZE = [12, 6, 6];
const FROM = [-250, 100, -12];
const COPIES = { 'CUBIT-FILE': [-250, 110, -12], 'WE-V3': [-250, 120, -12], 'WE-V2': [-250, 130, -12] };
const plus = (p, d) => p.map((v, i) => v + d[i]);
const end = (p) => plus(p, SIZE.map((s) => s - 1));
const text = (p) => p.join(' ');
const spot = (p) => p.join(',');

/** The scene, in the words of 1.21.5 and later. */
const scene = (at) => [
  // Two cells of each biome side by side, so the points asked for lie well inside whatever way the game blends them.
  'fillbiome -252 100 -12 -245 107 -5 minecraft:cherry_grove',
  'fillbiome -244 100 -12 -237 107 -5 minecraft:warped_forest',
  `fill ${text(at(0, 0, 0))} ${text(at(11, 0, 5))} minecraft:stone_bricks`,
  `setblock ${text(at(1, 1, 1))} minecraft:chest[facing=south]{CustomName:"Stores",Items:[{Slot:0b,id:"minecraft:diamond",count:23},{Slot:5b,id:"minecraft:netherite_sword",count:1,components:{"minecraft:enchantments":{"minecraft:sharpness":5},"minecraft:custom_name":{text:"Excalibur",color:"gold"}}}]}`,
  `setblock ${text(at(3, 1, 1))} minecraft:oak_sign[rotation=4]{front_text:{messages:["Cubit",{text:"red",color:"red"},"",""],has_glowing_text:1b},is_waxed:1b}`,
  `setblock ${text(at(5, 1, 1))} minecraft:white_banner[rotation=3]{patterns:[{pattern:"minecraft:creeper",color:"green"},{pattern:"minecraft:border",color:"black"}]}`,
  `setblock ${text(at(7, 1, 1))} minecraft:player_head[rotation=7]{note_block_sound:"minecraft:block.bell.use"}`,
  `setblock ${text(at(9, 1, 1))} minecraft:spawner{SpawnData:{entity:{id:"minecraft:blaze"}},SpawnRange:7s,RequiredPlayerRange:1s}`,
  `setblock ${text(at(1, 1, 3))} minecraft:lectern[facing=east,has_book=true]{Book:{id:"minecraft:written_book",count:1,components:{"minecraft:written_book_content":{title:"Notes",author:"Cubit",pages:["One","Two"]}}},Page:1}`,
  // Glass around the wet slab keeps its water from spreading while the copies are made.
  ...[[2, 1, 3], [3, 1, 2], [3, 1, 4]].map((p) => `setblock ${text(at(...p))} minecraft:glass`),
  `setblock ${text(at(3, 1, 3))} minecraft:oak_slab[type=bottom,waterlogged=true]`,
  `setblock ${text(at(4, 1, 3))} minecraft:oak_stairs[facing=west,half=top]`,
  `setblock ${text(at(5, 1, 3))} minecraft:oak_door[half=lower,facing=south]`,
  `setblock ${text(at(5, 2, 3))} minecraft:oak_door[half=upper,facing=south]`,
  `setblock ${text(at(7, 1, 3))} minecraft:cobblestone_wall`,
  `setblock ${text(at(8, 1, 3))} minecraft:cobblestone_wall`,
  `setblock ${text(at(10, 1, 3))} minecraft:decorated_pot{sherds:["minecraft:angler_pottery_sherd","minecraft:brick","minecraft:brick","minecraft:heart_pottery_sherd"]}`,
  `setblock ${text(at(10, 1, 5))} minecraft:barrel[facing=up]{Items:[{Slot:13b,id:"minecraft:shulker_box",count:1,components:{"minecraft:container":[{slot:3,item:{id:"minecraft:emerald",count:7}}]}}]}`,
  `summon minecraft:armor_stand ${at(6, 1, 5).map((v, i) => (i === 1 ? v : v + 0.5)).join(' ')} {NoGravity:1b,ShowArms:1b,Tags:["scene"],equipment:{head:{id:"minecraft:golden_helmet",count:1}}}`,
  `summon minecraft:item_frame ${text(at(2, 1, 5))} {Facing:1b,Fixed:1b,Tags:["scene"],Item:{id:"minecraft:clock",count:1},ItemRotation:3b}`,
];

/** What the server is asked of the copy at `p`. */
const checks = (word, p) => {
  const [x, y, z] = p;
  const [dx, dy, dz] = SIZE.map((s) => s - 1);
  const inside = `x=${x},y=${y},z=${z},dx=${dx},dy=${dy},dz=${dz}`;
  return [
    [`${word}-BLOCKS`, `execute if blocks ${text(FROM)} ${text(end(FROM))} ${text(p)} all run say ${word}-BLOCKS`],
    [`${word}-STAND`, `execute if entity @e[type=armor_stand,tag=scene,${inside},nbt={ShowArms:1b,equipment:{head:{id:"minecraft:golden_helmet"}}}] run say ${word}-STAND`],
    [`${word}-FRAME`, `execute if entity @e[type=item_frame,tag=scene,${inside},nbt={Facing:1b,ItemRotation:3b,Item:{id:"minecraft:clock"}}] run say ${word}-FRAME`],
    [`${word}-CHERRY`, `execute if biome ${text([x, y + 2, z + 2])} minecraft:cherry_grove run say ${word}-CHERRY`],
    [`${word}-WARPED`, `execute if biome ${text([x + 10, y + 2, z + 2])} minecraft:warped_forest run say ${word}-WARPED`],
  ];
};

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'worldedit', version, PORT);
  cpSync(await paperJar(version), path.join(dir, 'server.jar'));
  mkdirSync(path.join(dir, 'plugins'), { recursive: true });
  cpSync(await worldEditJar(version), path.join(dir, 'plugins', 'worldedit.jar'));
  const schematics = path.join(dir, 'plugins', 'WorldEdit', 'schematics');
  const area = [...forceload(version, [-256, -16, -230, 0]), 'say LOADED', '', ''];
  const at = (x, y, z) => plus(FROM, [x, y, z]);

  const first = await runServer(dir, java, [...area, ...scene(at), 1500, '//world world', '/placement pos1', `//pos1 ${spot(FROM)}`, `//pos2 ${spot(end(FROM))}`, 500, '//copy -e -b', 1000, '/schem save we3 sponge.3', '/schem save we2 sponge.2', 1500]);
  if (!existsSync(path.join(schematics, 'we3.schem')) || !existsSync(path.join(schematics, 'we2.schem'))) {
    console.log(first.split(/\r?\n/).slice(-45).join('\n'));
    throw new Error('WorldEdit saved no schematic');
  }

  const ours = path.join(schematics, 'cubit.schem');
  const steps = [
    ['export', ...FROM.map(String), ...end(FROM).map(String), ours],
    ['import', path.join(schematics, 'we3.schem'), ...COPIES['WE-V3'].map(String), 'biomes'],
    ['import', path.join(schematics, 'we2.schem'), ...COPIES['WE-V2'].map(String), 'biomes'],
    [negative ? 'discard' : 'save'],
  ];
  for (const s of steps) {
    if (negative && s[0] === 'export') continue;
    const r = cubit(['stage', world, ...s], env);
    console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).join(' / ').slice(0, 300)}`);
    if (!r.ok) return false;
  }
  console.log(`  verify: ${verify(world)}`);

  const expected = Object.entries(COPIES).flatMap(([word, p]) => checks(word, p));
  const log = await runServer(dir, java, [...area, '//world world', '/placement pos1', '/schem load cubit.schem', 1000, `//pos1 ${spot(COPIES['CUBIT-FILE'])}`, '//paste -e -b', 1500, ...expected.map((e) => e[1])]);
  for (const l of log.split(/\r?\n/).filter((l) => /schem|clipboard|pasted/i.test(l) && !/issued/.test(l)).slice(-6)) console.log(`    ${l.trim().slice(0, 200)}`);
  const ok = report({ expected, log, negative });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
