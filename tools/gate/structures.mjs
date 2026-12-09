// Structure file gate: the game's own structure files read and pasted by
// Cubit, Cubit's files loaded by the game, and Cubit's files of one version
// imported into another, each checked by that version's server.
//
//   node tools/gate/structures.mjs <version>... [--negative] [--out <folder>]
//
// Needs the vanilla structures unpacked by tools/structures/fetch.mjs.
//
// 1. Each version's server builds a small structure: a floor, stairs, a
//    chest with three diamonds, a log, short grass on dirt, a path block and
//    an armor stand. Cubit exports the box as its own .nbt.
// 2. Cubit imports the game's igloo top and end city ship from the server
//    jar, as Mojang's tools wrote them. The server places the same
//    structures with structure blocks in LOAD mode, and `execute if blocks
//    ... all` must find Cubit's and the game's equal, block entity data
//    included; it also loads Cubit's export as cubit:out, whose blocks,
//    diamonds and armor stand must all be there, without a warning.
// 3. Cubit imports every other given version's export, translated into this
//    version. Every block must be there in this version's form. Chest
//    contents and entities are kept as the other version wrote them: the
//    game does not upgrade data in a chunk already at its own version, so
//    whether they load is reported, not required.
//
// With --negative Cubit's imports are discarded and its export is not
// written, so every check of them must fail.
import { cpSync, mkdirSync, rmSync } from 'node:fs';
import path from 'node:path';
import { blockIs, corpus, cubit, forceload, parseArgs, prepare, problemsIn, report, runServer, saidIn, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

/** Version strings compared as numbers: 1.16.5 < 1.21.11 < 26.3. */
const atLeast = (version, than) => {
  const a = version.split('.').map(Number);
  const b = than.split('.').map(Number);
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  }
  return true;
};
const grassOf = (v) => (atLeast(v, '1.20.3') ? 'short_grass' : 'grass');
const pathOf = (v) => (atLeast(v, '1.17') ? 'dirt_path' : 'grass_path');
/** Three diamonds as an item of a chest, in the version's own form. */
const diamonds = (v) => (atLeast(v, '1.20.5') ? '{Slot:0b,id:"minecraft:diamond",count:3}' : '{Slot:0b,id:"minecraft:diamond",Count:3b}');
/** The jar's structures: data/minecraft/structures before 1.21, structure since. */
const jarFolderOf = (v) => (atLeast(v, '1.21') ? 'structure' : 'structures');
/** Where a structure block finds saved structures: generated/<namespace>/structures before 26.1, structure since. */
const generatedFolderOf = (v) => (atLeast(v, '26.1') ? 'structure' : 'structures');

/**
 * Positions where the game's own placement differs from every other way of
 * placing the block, checked by block state alone. 1.13.2 places the
 * igloo's bed without a block entity (`data get block`: not a block
 * entity), where a bed placed by hand, by /setblock or by Cubit has its
 * `minecraft:bed` one.
 */
const QUIRKS = {
  '1.13.2': { 'igloo/top': [[5, 1, 4, 'red_bed[facing=south,part=foot]'], [5, 1, 5, 'red_bed[facing=south,part=head]']] },
};

/** The size of a structure file, from `cubit structure`. */
function sizeOf(file) {
  const r = cubit(['structure', file]);
  const m = /Size\s+(\d+) x (\d+) x (\d+)/.exec(r.out);
  if (!r.ok || !m) throw new Error(`cubit structure ${file}: ${r.out}`);
  return m.slice(1, 4).map(Number);
}

// The built box: x -250..-246, y 100..101, z -12..-10.
const BOX = ['-250', '100', '-12', '-246', '101', '-10'];
const build = (v) => [
  'fill -250 100 -12 -246 100 -10 minecraft:stone_bricks',
  'setblock -247 100 -11 minecraft:dirt',
  `setblock -246 100 -10 minecraft:${pathOf(v)}`,
  'setblock -250 101 -12 minecraft:oak_stairs[facing=north]',
  `setblock -249 101 -12 minecraft:chest[facing=east]{Items:[${diamonds(v)}]}`,
  'setblock -248 101 -12 minecraft:oak_log[axis=x]',
  `setblock -247 101 -11 minecraft:${grassOf(v)}`,
  'summon minecraft:armor_stand -247.5 101 -10.5 {NoGravity:1b}',
];

/** Checks of the built structure's blocks at `origin`, in version `v`'s forms. */
const blocksAt = (word, v, [x0, y0, z0]) => {
  const at = (dx, dy, dz) => [x0 + dx, y0 + dy, z0 + dz];
  return [
    blockIs(`${word}-FLOOR`, at(0, 0, 0), 'stone_bricks'),
    blockIs(`${word}-DIRT`, at(3, 0, 1), 'dirt'),
    blockIs(`${word}-PATH`, at(4, 0, 2), pathOf(v)),
    blockIs(`${word}-STAIRS`, at(0, 1, 0), 'oak_stairs[facing=north]'),
    blockIs(`${word}-CHEST`, at(1, 1, 0), 'chest[facing=east]'),
    blockIs(`${word}-LOG`, at(2, 1, 0), 'oak_log[axis=x]'),
    blockIs(`${word}-GRASS`, at(3, 1, 1), grassOf(v)),
  ];
};

/** Checks of the chest's three diamonds (from 1.14: 1.13 has no `execute if data`) and the armor stand. */
const dataAt = (word, v, [x0, y0, z0]) => {
  const [cx, cy, cz] = [x0 + 1, y0 + 1, z0];
  const [sx, sy, sz] = [x0 + 2, y0 + 1, z0 + 1];
  const count = atLeast(v, '1.20.5') ? 'count:3' : 'Count:3b';
  return [
    ...(atLeast(v, '1.14')
      ? [[`${word}-DIAMONDS`, `execute if data block ${cx} ${cy} ${cz} Items[{id:"minecraft:diamond",${count}}] run say ${word}-DIAMONDS`]]
      : []),
    [`${word}-STAND`, `execute if entity @e[type=minecraft:armor_stand,x=${sx},y=${sy},z=${sz},dx=0.99,dy=0.99,dz=0.99] run say ${word}-STAND`],
  ];
};

/** A structure block in LOAD mode placing `name` with its lowest corner at `at`, and the redstone that triggers it. */
const load = (name, [x, y, z]) => [
  `setblock ${x - 1} ${y} ${z - 1} minecraft:structure_block{mode:"LOAD",name:"${name}",posX:1,posY:0,posZ:1,ignoreEntities:0b}`,
  `setblock ${x - 2} ${y} ${z - 1} minecraft:redstone_block`,
];

/** Checks that the box of `size` at `a` equals the one at `b`, block entity data included, except at `skip` (local positions). */
function sameBlocks(word, a, b, size, skip = []) {
  const cmd = (w, from, to, at) => [w, `execute if blocks ${from.join(' ')} ${to.join(' ')} ${at.join(' ')} all run say ${w}`];
  const add = (p, d) => p.map((v, i) => v + d[i]);
  if (skip.length === 0) return [cmd(word, a, add(a, size.map((s) => s - 1)), b)];
  // Rows along x, split around the skipped positions.
  const checks = [];
  for (let y = 0; y < size[1]; y++) {
    for (let z = 0; z < size[2]; z++) {
      const cut = skip.filter(([, sy, sz]) => sy === y && sz === z).map(([sx]) => sx);
      let start = 0;
      for (const end of [...cut.sort((p, q) => p - q), size[0]]) {
        if (end > start) checks.push(cmd(`${word}-${y}-${z}-${start}`, add(a, [start, y, z]), add(a, [end - 1, y, z]), add(b, [start, y, z])));
        start = end + 1;
      }
    }
  }
  return checks;
}

/** The jar structures compared: Cubit's import at `cubit`, the game's at `game`. */
const JAR = [
  { id: 'igloo/top', cubit: [-240, 100, 0], game: [-240, 100, 40] },
  { id: 'end_city/ship', cubit: [-215, 100, 0], game: [-215, 100, 40] },
];
const AREA = [-256, -16, -170, 80];
const LOADED_AT = [-230, 100, 20];
const fromAt = (k) => [-240, 100, 70 + 6 * k];

/** Runs Cubit's stage steps on the world, printing each answer; false when one failed. */
function stage(world, env, steps) {
  let ok = true;
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    for (const line of r.out.split(/\r?\n/).filter(Boolean)) console.log(`  ${s[0]}${s[1] ? ` ${path.basename(s[1])}` : ''}: ${line}`);
    if (!r.ok) ok = false;
  }
  return ok;
}

const runs = {};
const failed = new Set();

// 1. Each version's game builds the structure; Cubit exports it.
for (const [i, version] of versions.entries()) {
  console.log(`== ${version}: the game builds, Cubit exports`);
  const run = prepare(out, 'structures', version, 25620 + i);
  await runServer(run.dir, run.java, [...forceload(version, AREA), 'say LOADED', '', '', ...build(version)]);
  const exported = path.join(run.dir, `cubit-${version}.nbt`);
  const r = cubit(['stage', run.world, 'export', ...BOX, exported], run.env);
  console.log(`  export: ${r.out}`);
  if (r.ok) runs[version] = { ...run, exported };
  else failed.add(version);
}

// 2. Cubit imports the jar's structures; the game places them and Cubit's export, and compares.
for (const version of versions.filter((v) => runs[v])) {
  console.log(`== ${version}: the game's files in Cubit, Cubit's file in the game`);
  const { dir, world, java, env, exported } = runs[version];
  const jarDir = path.join(corpus, 'structures', 'vanilla', version, 'data', 'minecraft', jarFolderOf(version));
  let ok = stage(world, env, [...JAR.map((s) => ['import', path.join(jarDir, `${s.id}.nbt`), ...s.cubit.map(String)]), [negative ? 'discard' : 'save']]);
  const generated = path.join(world, 'generated', 'cubit', generatedFolderOf(version));
  mkdirSync(generated, { recursive: true });
  rmSync(path.join(generated, 'out.nbt'), { force: true });
  if (!negative) cpSync(exported, path.join(generated, 'out.nbt'));
  console.log(`  verify: ${verify(world)}`);
  const quirks = QUIRKS[version] ?? {};
  const expected = [
    ...JAR.flatMap((s) => {
      const word = `SAME-${s.id.replace(/\W/g, '-').toUpperCase()}`;
      const skip = quirks[s.id] ?? [];
      return [
        ...sameBlocks(word, s.cubit, s.game, sizeOf(path.join(jarDir, `${s.id}.nbt`)), skip),
        ...skip.map(([x, y, z, block]) => blockIs(`${word}-QUIRK-${x}-${y}-${z}`, [s.cubit[0] + x, s.cubit[1] + y, s.cubit[2] + z], block)),
      ];
    }),
    ...blocksAt('LOADED', version, LOADED_AT),
    ...dataAt('LOADED', version, LOADED_AT),
  ];
  const placing = [...JAR.flatMap((s) => load(`minecraft:${s.id}`, s.game)), ...load('cubit:out', LOADED_AT)];
  const log = await runServer(dir, java, [...forceload(version, AREA), 'say LOADED', '', '', ...placing, ...expected.map((e) => e[1])]);
  if (!report({ expected, log, negative })) ok = false;
  console.log(`  verify after the game saved: ${verify(world)}`);
  if (!ok) failed.add(version);
}

// 3. Every other version's export, translated into this one.
for (const version of versions.filter((v) => runs[v])) {
  const others = versions.filter((v) => v !== version && runs[v]);
  if (others.length === 0) continue;
  console.log(`== ${version}: other versions' files translated`);
  const { dir, world, java, env } = runs[version];
  let ok = stage(world, env, [...others.map((v, k) => ['import', runs[v].exported, ...fromAt(k).map(String)]), [negative ? 'discard' : 'save']]);
  console.log(`  verify: ${verify(world)}`);
  const blocks = others.flatMap((v, k) => blocksAt(`FROM-${v}`, version, fromAt(k)));
  const data = others.flatMap((v, k) => dataAt(`FROM-${v}`, version, fromAt(k)));
  const log = await runServer(dir, java, [...forceload(version, AREA), 'say LOADED', '', '', ...blocks.map((e) => e[1]), ...data.map((e) => e[1])]);
  // Blocks must be translated; warnings here come from the other versions' entity data, which step 2 covers within one version.
  const said = saidIn(log);
  const missing = blocks.map(([w]) => w).filter((w) => !said.has(w));
  console.log(`  blocks: ${blocks.length - missing.length}/${blocks.length}${missing.length ? `; missing ${missing.join(' ')}` : ''}`);
  const blocksOk = negative ? blocks.every(([w]) => !said.has(w)) : missing.length === 0;
  console.log(`  ${negative ? 'negative control' : 'gate'}: ${blocksOk ? 'PASS' : 'FAIL'}`);
  if (!blocksOk) ok = false;
  const kept = data.filter(([w]) => said.has(w)).map(([w]) => w);
  const lost = data.filter(([w]) => !said.has(w)).map(([w]) => w);
  console.log(`  data kept as written (reported): loads ${kept.join(' ') || 'none'}; does not load ${lost.join(' ') || 'none'}`);
  for (const l of problemsIn(log).slice(0, 6)) console.log(`    ${l.trim().slice(0, 200)}`);
  console.log(`  verify after the game saved: ${verify(world)}`);
  if (!ok) failed.add(version);
}

console.log(failed.size ? `Failed: ${[...failed].join(' ')}` : 'All passed.');
process.exitCode = failed.size ? 1 : 0;
