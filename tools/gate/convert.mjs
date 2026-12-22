// Convert gate: a 26.3 world converted to older Java versions with
// `cubit convert`, each loaded by its own version's server and compared with
// the source as Cubit's command line reads it.
//
// The source gets a few things of Cubit's making first: a chest with
// diamonds, a written sign, a named animal, cherry and deepslate blocks, a
// closed dark room and one with a torch, and keepInventory on. Then:
//   - three boxes (the surface, caves, the Nether): for every block the
//     source holds there, under the name the conversion says it gave it, the
//     server's `clone ... filtered` must count as many, and no others fill
//     the box;
//   - the chest's diamonds, the sign's text, the animal by its name;
//   - light: the open sky is bright, the closed room dark and the torch's
//     lit, so the game computed the light Cubit leaves to it;
//   - after the server saved it, the world's name, seed, spawn, difficulty
//     and rule are the source's, and Cubit reads every record back.
// The server's warnings count against it.
//
// With --negative the boxes are counted one block aside in the source: the
// counts must differ.
//
//   node tools/gate/convert.mjs <target version>... [--negative] [--out <folder>]
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { before, makeSource } from './convert-source.mjs';
import { blockIs, cubit, forceload, parseArgs, prepare, problemsIn, runGates, runServer, saidIn, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();
const { source, env, stage, animalAt, settings } = makeSource(out);
const wanted = settings(source);

const BOXES = [
  { name: 'surface', dimension: 'overworld', from: [-250, 60, -16], to: [-220, 91, 14] },
  { name: 'caves', dimension: 'overworld', from: [-250, 5, -16], to: [-220, 36, 14] },
  { name: 'Nether', dimension: 'nether', from: [-15, 30, -15], to: [15, 61, 15] },
];
const VOLUME = 31 * 32 * 31;

await runGates(versions, async (version) => {
  const prepared = prepare(out, 'convert', version, Number(process.env.CUBIT_GATE_PORT ?? 25636));
  const { dir, world, java } = prepared;
  rmSync(world, { recursive: true, force: true });
  const r = cubit(['convert', source, world, version], env);
  console.log(`  ${r.out.split(/\r?\n/).slice(0, 3).join(' ')}`);
  if (!r.ok) return false;
  console.log(`  verify: ${verify(world)}`);
  // Servers before 1.16 name a world after its folder when they save it: the name is read before.
  const named = settings(world).name;
  const renamed = new Map(r.out.split(/\r?\n/).filter((l) => l.startsWith('block\t')).map((l) => l.split('\t').slice(1, 3)));
  // Renames the conversion does not count as replacements: the block is the same, under its older name.
  const older = (b) => (before(version, '1.20.3') && b === 'minecraft:short_grass' ? 'minecraft:grass' : before(version, '1.17') && b === 'minecraft:dirt_path' ? 'minecraft:grass_path' : before(version, '1.21.9') && b === 'minecraft:iron_chain' ? 'minecraft:chain' : b);
  const boxes = BOXES.map((b) => {
    const shift = negative ? 1 : 0;
    const lines = stage('count', b.from[0] + shift, ...b.from.slice(1), b.to[0] + shift, ...b.to.slice(1), 'blocks', ...(b.dimension === 'overworld' ? [] : [b.dimension])).split(/\r?\n/);
    const kinds = new Map();
    for (const [n, block] of lines.filter((l) => /^\d+\t/.test(l)).map((l) => l.split('\t'))) {
      const name = older(renamed.get(block) ?? block);
      kinds.set(name, (kinds.get(name) ?? 0) + Number(n));
    }
    return { ...b, kinds: [...kinds] };
  });
  // A predicate for light, as a data pack: in the command itself only since 1.20.5. Its folder lost its s in 1.21.
  const pack = path.join(world, 'datapacks', 'light');
  const folder = path.join(pack, 'data', 'cubit', before(version, '1.21') ? 'predicates' : 'predicate');
  const predicates = !before(version, '1.15');
  if (predicates) {
    mkdirSync(folder, { recursive: true });
    writeFileSync(path.join(pack, 'pack.mcmeta'), JSON.stringify({ pack: before(version, '1.21.9') ? { pack_format: 5, supported_formats: [5, 999], description: 'light' } : { min_format: 88, max_format: 999, description: 'light' } }));
    for (const [name, light] of [['bright', { min: 14, max: 15 }], ['torch', { min: 12, max: 14 }], ['dark', { min: 0, max: 0 }]]) writeFileSync(path.join(folder, `${name}.json`), JSON.stringify({ condition: 'minecraft:location_check', predicate: { light: { light } } }));
  }
  const lit = (word, [x, y, z], how) => [word, `execute positioned ${x} ${y} ${z} if predicate cubit:${how} run say ${word}`];
  const tile = before(version, '1.17') ? 'stone_brick_stairs' : 'deepslate_tile_stairs';
  const cherry = before(version, '1.19.4') ? 'acacia_stairs' : 'cherry_stairs';
  const text = before(version, '1.20') ? 'Text1' : 'front_text';
  const expected = [
    ['CHEST-ITEMS', `execute if block -240 150 0 minecraft:chest{Items:[{Slot:4b,id:"minecraft:diamond"}]} run say CHEST-ITEMS`],
    blockIs('SIGN', [-238, 150, 0], `oak_sign{${text === 'Text1' ? "Text1:'{\"text\":\"Cubit\"}'" : before(version, '1.21.5') ? "front_text:{messages:['\"Cubit\"','\"was\"','\"here\"','\"\"']}" : 'front_text:{messages:["Cubit","was","here",""]}'}}`),
    // 1.19.4 has cherry as an experiment: it loads it, but its commands do not know it.
    ...(version === '1.19.4' ? [] : [blockIs('CHERRY', [-236, 150, 0], `${cherry}[facing=east]`)]),
    blockIs('TILES', [-234, 150, 0], `${tile}[facing=west]`),
    ['BERTHA', 'execute if entity @e[name=Bertha] run say BERTHA'],
    ...(predicates ? [lit('SKY-BRIGHT', [-240, 170, 0], 'bright'), lit('ROOM-DARK', [-230, 152, 0], 'dark'), lit('TORCH-LIT', [-224, 152, 0], 'torch')] : []),
  ];
  const tick = before(version, '1.21.11') ? 'randomTickSpeed' : 'random_tick_speed';
  const SHIFT = 40;
  const clones = boxes.flatMap((b) => b.kinds.map(([block]) => `${b.dimension === 'overworld' ? '' : 'execute in minecraft:the_nether run '}clone ${b.from.join(' ')} ${b.to.join(' ')} ${b.from[0] + SHIFT} ${b.from[1]} ${b.from[2]} filtered ${block} force`));
  const area = [Math.min(-250, animalAt[0] - 16), Math.min(-16, animalAt[2] - 16), Math.max(-220 + SHIFT, animalAt[0] + 16), Math.max(14, animalAt[2] + 16)];
  const log = await runServer(dir, java, [`gamerule ${tick} 0`, ...forceload(version, area), 'execute in minecraft:the_nether run forceload add -15 -15 55 15', 'say LOADED', ...expected.map((e) => e[1]), ...clones]);
  const said = saidIn(log);
  const missing = expected.map(([w]) => w).filter((w) => !said.has(w));
  console.log(`  things: ${expected.length - missing.length}/${expected.length}${missing.length ? `; missing ${missing.join(' ')}` : ''}`);
  const answers = [...log.matchAll(/Successfully cloned (\d+) block|No blocks were cloned|(\d+) blocks? cloned/g)].map((m) => Number(m[1] ?? m[2] ?? 0));
  let at = 0;
  let same = answers.length === clones.length;
  for (const b of boxes) {
    const wrong = [];
    let sum = 0;
    for (const [block, n] of b.kinds) {
      const game = answers[at++] ?? NaN;
      sum += game;
      if (game !== n) wrong.push(`${block.replace('minecraft:', '')} ${n}, the game ${game}`);
    }
    if (sum !== VOLUME) wrong.push(`together ${sum} of ${VOLUME}`);
    same &&= wrong.length === 0;
    console.log(`  ${b.name}: ${b.kinds.length} kinds of block, ${wrong.length === 0 ? 'every count the source\'s' : `DIFFERS: ${wrong.slice(0, 8).join('; ')}`}`);
  }
  const problems = problemsIn(log);
  for (const l of problems.slice(0, 6)) console.log(`    ${l.trim().slice(0, 220)}`);
  const now = { ...settings(world), name: named };
  const settled = JSON.stringify(now) === JSON.stringify(wanted);
  console.log(`  settings: ${settled ? "the source's" : `${JSON.stringify(now)}, not ${JSON.stringify(wanted)}`}; ${problems.length} warnings or errors`);
  console.log(`  verify after the game saved: ${verify(world)}`);
  if (negative) {
    console.log(`  negative control: ${same ? 'FAIL' : 'PASS'}`);
    return !same;
  }
  const ok = missing.length === 0 && same && settled && problems.length === 0;
  console.log(`  gate: ${ok ? 'PASS' : 'FAIL'}`);
  return ok;
});
