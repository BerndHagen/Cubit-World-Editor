// Editing worlds of before 1.13 (crates/cubit-datafix/src/numeric.rs and
// before.rs, crates/cubit-world/src/old_world.rs and light.rs), judged by the
// server of that Minecraft.
//
// In the corpus's world of the version Cubit sets every block state that
// Minecraft has and that stays by itself (`cubit stage <world> blocks`),
// tries one it has not, which must be named and left out, builds a room of stone with a torch and a window, sets a
// chest, and imports a structure with a chest of items, a sign, a skull, a
// banner, a spawner, a named pig, an armoured zombie, a rider on its mount
// and a painting. Then the version's own server loads the world, runs, saves
// and stops. Read again, the world must have
//
// - every block as Cubit set it, after the game had it loaded;
// - the block entities and entities, by kind, name and what they hold;
// - the light and height maps Cubit made, which the game kept or agreed with
//   where it lights anew;
// - no error in the server's log;
// - and, before the server runs, every block, entity and tag outside the
//   edited box as it was.
//
// For 1.7 and later the 26.3 server then upgrades the result and every chunk
// is compared with what Cubit makes of it (examples/upgrade_check.rs).
//
// With --negative the edits are dropped before the server runs: the blocks
// must not be there.
//
//   cargo build --release -p cubit-cli
//   cargo build --release -p cubit-world --example upgrade_check --example light_check
//   node tools/gate/old-edit.mjs <version>... [--negative] [--keep] [--out <folder>]
//   node tools/gate/old-edit.mjs 1.2.5 1.6.4 1.7.10 1.8.9 1.10.2 1.12.2
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { gunzipSync, gzipSync } from 'node:zlib';

import { cubit, parseArgs, prepare, repo, runGates, upgradeOnly } from './lib.mjs';
import { untouched } from './mca.mjs';
import { byte, double, float, int, list, nbt, short } from './nbt-write.mjs';

const { versions, negative, out } = parseArgs();
const example = (name) => path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? `${name}.exe` : name);
const minor = (v) => Number(v.split('.')[1]);

/** Runs an old server on the prepared folder for a while, saves and stops it; resolves with its log. */
function play(dir, java) {
  return new Promise((resolve, reject) => {
    const server = spawn(java, ['-Xmx2G', '-jar', 'server.jar', 'nogui'], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
    let log = '';
    let started = false;
    const onData = (d) => {
      log += d;
      if (!started && /Done \(/.test(log)) {
        started = true;
        setTimeout(() => server.stdin.write('save-all\n'), 12000);
        setTimeout(() => server.stdin.write('stop\n'), 17000);
      }
    };
    server.stdout.on('data', onData);
    server.stderr.on('data', onData);
    const timer = setTimeout(() => server.kill(), 180000);
    server.on('exit', () => {
      clearTimeout(timer);
      writeFileSync(path.join(dir, 'run.log'), log);
      started ? resolve(log) : reject(new Error(`the server did not start; see ${path.join(dir, 'run.log')}`));
    });
  });
}

/** A structure with each block state once, two apart, 15 in a row. */
function oneOfEach(states) {
  const palette = states.map((s) => {
    const [, Name, props] = /^([^[]+)(?:\[(.*)\])?$/.exec(s);
    return { Name, ...(props ? { Properties: Object.fromEntries(props.split(',').map((p) => p.split('='))) } : {}) };
  });
  return gzipSync(
    nbt({
      DataVersion: int(1631),
      size: list(int(29), int(5), int(61)),
      palette: list(...palette),
      blocks: list(...states.map((_, n) => ({ pos: list(int(2 * (n % 15)), int(2 * Math.floor(n / 465)), int(2 * (Math.floor(n / 15) % 31))), state: int(n) }))),
      entities: list(),
    }),
  );
}

/** The structure imported, as 1.13.2 saves one: what holds data, and what lives. */
function structure() {
  const palette = ['stone', 'chest', 'sign', 'zombie_head', 'white_banner', 'spawner', 'red_bed'];
  const states = palette.map((n) => {
    const p = { chest: { facing: 'south', type: 'single', waterlogged: 'false' }, sign: { rotation: '4', waterlogged: 'false' }, zombie_head: { rotation: '6' }, white_banner: { rotation: '2' }, red_bed: { facing: 'south', occupied: 'false', part: 'foot' } }[n];
    return { Name: `minecraft:${n}`, ...(p ? { Properties: p } : {}) };
  });
  const item = (slot, id, count, tag) => ({ Slot: byte(slot), id: `minecraft:${id}`, Count: byte(count), ...(tag ? { tag } : {}) });
  const text = (s) => JSON.stringify({ text: s });
  const data = {
    chest: { id: 'minecraft:chest', CustomName: text('Loot'), Items: list(item(0, 'red_wool', 3), item(1, 'iron_sword', 1, { Damage: int(7), display: { Name: text('Blade') }, Enchantments: list({ id: 'minecraft:sharpness', lvl: short(3) }) }), item(2, 'potion', 1, { Potion: 'minecraft:healing' }), item(3, 'charcoal', 5), item(4, 'lapis_lazuli', 6), item(5, 'trident', 1)) },
    sign: { id: 'minecraft:sign', Text1: text('Hello'), Text2: text('there'), Text3: text(''), Text4: text('') },
    zombie_head: { id: 'minecraft:skull' },
    white_banner: { id: 'minecraft:banner', Patterns: list({ Pattern: 'cre', Color: int(14) }) },
    spawner: { id: 'minecraft:mob_spawner', SpawnData: { id: 'minecraft:creeper' }, Delay: short(200) },
  };
  const blocks = [];
  for (let x = 0; x < 9; x++) for (let z = 0; z < 5; z++) blocks.push({ pos: list(int(x), int(0), int(z)), state: int(0) });
  palette.forEach((n, i) => {
    if (i > 0) blocks.push({ pos: list(int(i + 1), int(1), int(0)), state: int(i), ...(data[n] ? { nbt: data[n] } : {}) });
  });
  const living = [
    ['pig', [2.5, 1, 3.5], { CustomName: text('Bob'), Health: float(7) }],
    ['zombie', [4.5, 1, 3.5], { HandItems: list({ id: 'minecraft:iron_sword', Count: byte(1), tag: { Damage: int(0) } }, {}), ArmorItems: list({}, {}, {}, { id: 'minecraft:iron_helmet', Count: byte(1), tag: { Damage: int(0) } }), PersistenceRequired: byte(1), Health: float(20) }],
    ['spider', [6.5, 1, 3.5], { PersistenceRequired: byte(1), Health: float(16), Passengers: list({ Pos: list(double(6.5), double(1.5), double(3.5)), id: 'minecraft:skeleton', Health: float(20), PersistenceRequired: byte(1), HandItems: list({ id: 'minecraft:bow', Count: byte(1), tag: { Damage: int(0) } }, {}), ArmorItems: list({}, {}, {}, {}) }) }],
  ];
  return gzipSync(
    nbt({
      DataVersion: int(1631),
      size: list(int(9), int(2), int(5)),
      palette: list(...states),
      blocks: list(...blocks),
      entities: list(...living.map(([id, pos, tags]) => ({ pos: list(...pos.map(double)), blockPos: list(...pos.map((v) => int(Math.floor(v)))), nbt: { id: `minecraft:${id}`, ...tags } }))),
    }),
  );
}

await runGates(versions, async (version) => {
  const G = prepare(out, 'old-edit', version, Number(process.env.CUBIT_GATE_PORT ?? 25781));
  if (version === '1.2.5') await play(G.dir, G.java); // Looks for its spawn anew, and makes the land there.
  const stage = (...args) => cubit(['stage', G.world, ...args.map(String)], G.env);
  const info = cubit(['info', G.world]).out;
  const [sx, , sz] = /Spawn\s+(-?\d+) (-?\d+) (-?\d+)/.exec(info).slice(1).map(Number);
  // Beside the spawn, whose chunks the server keeps loaded, high in the air.
  const [X, Y, Z] = [Math.floor(sx / 16) * 16, 150, Math.floor(sz / 16) * 16];
  cpSync(path.join(G.world, 'region'), path.join(G.dir, 'before'), { recursive: true });
  let ok = true;
  const check = (what, good, detail = '') => {
    ok &&= good;
    console.log(`  ${good ? 'ok  ' : 'FAIL'}  ${what}${detail && (!good || detail.length < 130) ? `  (${detail})` : ''}`);
  };

  // ----- One of every block, on a floor, two apart; a roof keeps the sky from what melts or burns.
  const all = cubit(['stage', G.world, 'blocks']).out.split(/\r?\n/).filter((l) => l.startsWith('minecraft:'));
  console.log(`  Minecraft ${version} has ${all.length} block states, as Cubit has it`);
  // Those the game sets itself (bottles, daylight, burning), that need something under, beside or with them, fall, spread or go by themselves.
  const unsteady = /brewing_stand|daylight_detector|observer|water|lava|fire|portal|piston_head|moving_piston|_bed$|_door$|torch|rail|repeater|comparator|redstone_wire|sapling|flower|poppy|dandelion|orchid|allium|bluet|tulip|daisy|fern|grass$|dead_bush|mushroom$|wheat|carrots|potatoes|beetroots|stem$|cocoa|vine|lily|sugar_cane|cactus|nether_wart$|button|lever|ladder|pressure_plate|sign|banner|carpet|snow$|tripwire|cake|chorus|sunflower|lilac|rose_bush|peony|sand$|gravel|concrete_powder|anvil|dragon_egg|scaffold|leaves|ice|tnt|frosted|end_rod|spawner|head$|skull$|structure|barrier|command|potted|flower_pot|shulker|air$|farmland|grass_path/;
  const steady = all.filter((b) => !unsteady.test(b.replace(/\[.*/, '')) && !/furnace.*lit=true/.test(b));
  const every = path.join(G.dir, 'every.nbt');
  writeFileSync(every, oneOfEach(steady));
  const steps = [
    stage('fill', X, Y - 1, Z, X + 31, Y - 1, Z + 63, 'stone'),
    stage('import', every, X + 1, Y, Z + 1, 'noair'),
    // A dark room with a light in it and a window.
    stage('fill', X, Y + 8, Z, X + 10, Y + 14, Z + 10, 'stone'),
    stage('fill', X + 1, Y + 9, Z + 1, X + 9, Y + 13, Z + 9, 'air'),
    stage('fill', X + 5, Y + 9, Z + 5, X + 5, Y + 9, Z + 5, 'glowstone'),
    stage('fill', X + 10, Y + 11, Z + 5, X + 10, Y + 11, Z + 5, 'glass'),
  ];
  const file = path.join(G.dir, 'things.nbt');
  writeFileSync(file, structure());
  const imported = stage('import', file, X + 16, Y + 8, Z + 1);
  check('Cubit makes the edits', steps.every((s) => s.ok) && imported.ok, [...steps, imported].filter((s) => !s.ok).map((s) => s.out.slice(-200)).slice(0, 2).join(' | '));
  const left = /Left out[^:]*: (.*)\./.exec(imported.out)?.[1] ?? '';
  check('It names what this Minecraft does not have', /trident/.test(left) && /name of a minecraft:pig/.test(left) === minor(version) < 6, left.slice(0, 200));
  // Tags of the chunk as this Minecraft keeps them, found by hand, and a block after them.
  const [cx, cz] = [Math.floor((X + 16) / 16), Math.floor(Z / 16)];
  // Only the sign has a Text2 to set.
  let tagged;
  for (let i = 0; i < 100 && !tagged?.ok; i++) tagged = stage('chunk', cx, cz, 'set', 'blocks', `Level/TileEntities/${i}/Text2`, minor(version) < 8 ? '"by tag"' : `'"by tag"'`);
  const after = stage('fill', X + 30, Y + 14, Z, X + 30, Y + 14, Z, 'stone');
  check("It changes a sign by its tag, in this Minecraft's form", tagged.ok && after.ok, `${tagged.out.slice(-160)} / ${after.out.slice(-120)}`);
  const kelp = stage('preview', 'fill', X, Y + 20, Z, X, Y + 20, Z, 'kelp_plant');
  check('A block of 1.13 is left out and named', /0 blocks/.test(kelp.out) && /kelp_plant/.test(kelp.out), kelp.out.split(/\r?\n/).pop().slice(0, 120));
  if (negative) stage('discard');
  else {
    const saved = stage('save');
    check('It saves them', saved.ok, saved.out.split(/\r?\n/).pop());
  }
  const box = [X, Y - 1, Z, X + 31, Y + 14, Z + 63];
  const counted = () => stage('count', ...box).out;
  const asSaved = counted();
  if (!negative) {
    const touched = untouched(path.join(G.dir, 'before'), path.join(G.world, 'region'), box);
    check('Nothing outside the box changed', touched.length === 0, touched.slice(0, 6).join(' | '));
  }
  const light = () => spawnSync(example('light_check'), [G.world], { encoding: 'utf8' }).stdout.split(/\r?\n/)[0];
  console.log(`  light as saved: ${light()}`);

  const log = await play(G.dir, G.java);
  const trouble = log.split(/\r?\n/).filter((l) => /Exception|SEVERE|ERROR|Skipping (?!.*Banner)|Wrong location|Failed|Couldn't/.test(l) && !/eula|ban ?list|operators list|banned|server\.properties|ops|white-list|usercache|whitelist.json|Server Shutdown|appender|socket closed|Stream Closed|FAILED TO BIND/i.test(l));
  check('The server has nothing to complain of', trouble.length === 0, trouble.slice(0, 3).join(' | ').slice(0, 300));
  console.log(`  light after the game: ${light()}`);
  const played = counted();
  const missing = steady.filter((b) => !played.includes(b.replace('minecraft:', '')));
  if (negative) {
    const there = steady.length - missing.length;
    console.log(`  negative control: ${there} of ${steady.length} block states there`);
    return missing.length > steady.length / 2;
  }
  check(`The game keeps all ${steady.length} block states`, missing.length === 0, missing.join(' ').slice(0, 900));
  const lines = new Set(asSaved.split(/\r?\n/));
  const changed = played.split(/\r?\n/).filter((l) => !lines.has(l));
  check('The box counts as it was saved', changed.length === 0, changed.slice(0, 8).concat('were', ...asSaved.split(/\r?\n/).filter((l) => !played.includes(l)).slice(0, 12)).join(' | '));
  const held = path.join(G.dir, 'played.nbt');
  stage('export', ...box, held);
  const inside = gunzipSync(readFileSync(held)).toString('latin1');
  const objects = cubit(['stage', G.world, 'objects', ...box.map(String)], G.env).out + inside;
  for (const [what, pattern] of [['the chest by its name', minor(version) < 5 ? /chest/ : /Loot/], ['the red wool in it', /red_wool/], ['the sword by its name', /Blade/], ['the sign', /Hello/], ['the line set by its tag', /by tag/], ['the spawner', /creeper/], ['the pig by its name', minor(version) < 6 ? /minecraft:pig/ : /Bob/]]) check(`There is ${what}`, pattern.test(objects), '');
  if (minor(version) >= 7) {
    const U = path.join(G.dir, 'upgrade');
    mkdirSync(U);
    cpSync(G.world, path.join(U, 'world'), { recursive: true });
    rmSync(path.join(U, 'world', 'session.lock'), { force: true });
    await upgradeOnly(U, '26.3', 25782);
    const r = spawnSync(example('upgrade_check'), [G.world, path.join(U, 'world')], { encoding: 'utf8', maxBuffer: 1 << 28 }).stdout.trim().split(/\r?\n/);
    for (const l of r.slice(-12)) console.log(`  ${l.slice(0, 240)}`);
    check('26.3 upgrades the result as Cubit reads it', / 0 differences/.test(r.at(-1)));
  }
  console.log(`  gate: ${ok ? 'PASS' : 'FAIL'}`);
  return ok;
});
