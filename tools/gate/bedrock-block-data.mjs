// Blocks whose Java state Bedrock keeps partly in a block entity, placed in
// a Bedrock world through a stage as the app places them, saved, and judged
// by the game: the gate for crates/cubit-bedrock/src/block_data.rs.
//
// The Bedrock Dedicated Server makes a world with a behavior pack whose
// script tells what the game has (scriptProbe in bedrock.mjs), lays a stone
// floor, and puts a double chest with diamonds in it. Then, through the
// app's native module (bedrock-block-data-edit.mjs): a bed and a banner of
// each of the 16 colours (banners standing, each its own rotation, and on
// walls), every head at a rotation of its own, double chests of each kind
// facing each way, a lone left half, every potted plant, a note block of
// each note, shulker boxes facing each way, a copper golem statue in each
// pose, extended pistons (powered) and a retracted one, the server's chest pair moved, and
// Save. Opened again, placing the same blocks changes none of them: Cubit
// reads each back as placed.
//
// The game judges: it opens the world without repairing its database; it
// names each bed's and each banner's colour by its item, a different one
// for each colour and Java's own name wherever it uses the same; it gives
// each pot its plant as the pot's item; each double chest 54 slots and the
// lone half and a single chest 27; the moved pair 54, with its diamonds;
// each piston its state. Then it saves every chunk again: every block
// entity it writes is the one Cubit wrote, so it read each value with the
// kind it keeps it as (the heads' rotations, the shulker boxes' facings,
// the notes and the poses, which it does not tell otherwise).
//
// With --negative the edits are discarded: the checks of what they did fail.
//
//   cargo build --release -p cubit-cli; (cd app; npm run native)
//   node tools/gate/bedrock-block-data.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { existsSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { blockInfo, loaded, prepare, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { nativeModule, repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
if (!existsSync(nativeModule)) throw new Error(`${nativeModule} is missing; run npm run native in app/`);
const { dir, world } = prepare(out, 'bedrock-block-data', version);
const env = { ...process.env, CUBIT_BACKUPS: path.join(dir, 'backups'), CUBIT_STAGES: path.join(dir, 'stages') };

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

// ----- The plan, on a floor at y 199.
const Y = 200;
const COLOURS = ['white', 'orange', 'magenta', 'light_blue', 'yellow', 'lime', 'pink', 'gray', 'light_gray', 'cyan', 'purple', 'blue', 'brown', 'green', 'red', 'black'];
const blocks = [];
const put = (at, block, family, extra = {}) => blocks.push({ at, block, family, ...extra });
COLOURS.forEach((c, i) => {
  // A bed's facing points from its foot to its head.
  put([2 + 5 * i, Y, 2], `${c}_bed[part=foot,facing=north]`, 'bed', { colour: c });
  put([2 + 5 * i, Y, 1], `${c}_bed[part=head,facing=north]`, 'bed', { colour: c });
  put([2 + 5 * i, Y, 6], `${c}_banner[rotation=${i}]`, 'banner', { colour: c });
  put([2 + 5 * i, Y, 11], 'stone', 'support');
  put([2 + 5 * i, Y, 10], `${c}_wall_banner[facing=north]`, 'banner', { colour: c });
});
['skeleton_skull', 'wither_skeleton_skull', 'zombie_head', 'player_head', 'creeper_head', 'dragon_head', 'piglin_head'].forEach((h, i) => {
  put([2 + 4 * i, Y, 14], `${h}[rotation=${(i * 5 + 3) % 16}]`, 'head');
});
const AROUND = ['north', 'east', 'south', 'west'];
const step = ([x, y, z], d) => ({ north: [x, y, z - 1], south: [x, y, z + 1], west: [x - 1, y, z], east: [x + 1, y, z] })[d];
['chest', 'trapped_chest', 'copper_chest'].forEach((kind, k) => {
  AROUND.forEach((facing, f) => {
    const left = [4 + 6 * (k * 4 + f) % 90, Y, 20 + 4 * Math.floor((k * 4 + f) / 15)];
    // A left half's other half is clockwise of its facing.
    const right = step(left, AROUND[(f + 1) % 4]);
    put(left, `${kind}[type=left,facing=${facing}]`, 'chest', { pair: right });
    put(right, `${kind}[type=right,facing=${facing}]`, 'chest', { pair: left });
  });
});
put([4, Y, 28], 'chest[type=left,facing=north]', 'lone chest');
put([10, Y, 28], 'chest[type=single,facing=north]', 'single chest');
const POTS = ['potted_oak_sapling', 'potted_spruce_sapling', 'potted_birch_sapling', 'potted_jungle_sapling', 'potted_acacia_sapling', 'potted_cherry_sapling', 'potted_dark_oak_sapling', 'potted_pale_oak_sapling', 'potted_mangrove_propagule', 'potted_fern', 'potted_dandelion', 'potted_poppy', 'potted_blue_orchid', 'potted_allium', 'potted_azure_bluet', 'potted_red_tulip', 'potted_orange_tulip', 'potted_white_tulip', 'potted_pink_tulip', 'potted_oxeye_daisy', 'potted_cornflower', 'potted_lily_of_the_valley', 'potted_wither_rose', 'potted_red_mushroom', 'potted_brown_mushroom', 'potted_dead_bush', 'potted_cactus', 'potted_bamboo', 'potted_crimson_fungus', 'potted_warped_fungus', 'potted_crimson_roots', 'potted_warped_roots', 'potted_azalea_bush', 'potted_flowering_azalea_bush', 'potted_torchflower', 'potted_open_eyeblossom', 'potted_closed_eyeblossom'];
POTS.forEach((p, i) => put([2 + 2 * i, Y, 32], p, 'pot'));
for (let note = 0; note <= 24; note++) put([2 + 3 * note, Y, 36], `note_block[note=${note}]`, 'note');
['down', 'up', 'north', 'south', 'west', 'east'].forEach((facing, i) => put([2 + 4 * i, Y + 1, 40], `${['shulker_box', 'red_shulker_box', 'blue_shulker_box'][i % 3]}[facing=${facing}]`, 'shulker'));
['standing', 'sitting', 'running', 'star'].forEach((pose, i) => put([2 + 4 * i, Y, 44], `${['copper_golem_statue', 'exposed_copper_golem_statue', 'weathered_copper_golem_statue', 'waxed_oxidized_copper_golem_statue'][i]}[copper_golem_pose=${pose},facing=north]`, 'statue'));
// An extended piston stays so only while powered: the game retracts an unpowered one when it updates it.
put([3, Y, 48], 'redstone_block', 'support');
put([7, Y, 48], 'redstone_block', 'support');
put([2, Y, 48], 'piston[extended=true,facing=up]', 'piston', { expect: 'Expanded' });
put([2, Y + 1, 48], 'piston_head[facing=up,type=normal]', 'piston head');
put([6, Y, 48], 'sticky_piston[extended=true,facing=up]', 'piston', { expect: 'Expanded' });
put([6, Y + 1, 48], 'piston_head[facing=up,type=sticky]', 'piston head');
put([10, Y, 48], 'piston[extended=false,facing=up]', 'piston', { expect: 'Retracted' });
const pairFrom = [[60, Y, 60], [61, Y, 60]];
const moves = [{ from: pairFrom[0], to: pairFrom[1], by: [0, 0, 6] }];
const pairTo = pairFrom.map(([x, y, z]) => [x, y, z + 6]);
const planFile = path.join(dir, 'plan.json');
writeFileSync(planFile, JSON.stringify({ blocks: blocks.map(({ at, block, family }) => ({ at, block, lone: family === 'lone chest' })), moves }));
const area = [0, 0, 95, 95];

// ----- 1. The server makes the world, a floor, and a chest pair with diamonds.
scriptProbe(dir, world);
let s = server(dir);
await s.until(/Server started/);
for (const rule of ['randomtickspeed 0', 'dofiretick false', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false']) await s.command(`gamerule ${rule}`);
s.send(`tickingarea add ${area[0]} 0 ${area[1]} ${area[2]} 0 ${area[3]} work true`);
await s.until(/1\/10 ticking areas in use/);
const chunks = await loaded(s, [area]);
await touch(s, chunks);
const floor = await s.command(`fill 0 ${Y - 1} 0 95 ${Y - 1} 95 stone`);
const made = [];
for (const at of pairFrom) made.push(await s.command(`setblock ${at.join(' ')} chest ["minecraft:cardinal_direction"="north"]`));
const filled = await s.command(`replaceitem block ${pairFrom[0].join(' ')} slot.container 0 diamond 5`);
const before = await blockInfo(s, pairFrom[0]);
await s.stop();
check('The server laid a floor and made a double chest with diamonds', /\d+ blocks filled/.test(floor) && made.every((m) => m === 'Block placed') && before.slots === 54 && before.holds.includes('minecraft:diamond*5'), `${floor}; ${made.join(', ')}; ${filled}; ${JSON.stringify(before)}`);

// ----- 2. The edits, through the app's native module.
const edit = spawnSync(process.execPath, [path.join(path.dirname(fileURLToPath(import.meta.url)), 'bedrock-block-data-edit.mjs'), nativeModule, world, planFile, ...(negative ? ['--negative'] : [])], { encoding: 'utf8', env });
console.log(edit.stdout.trimEnd());
check('Every block is placed and saved as the app does', edit.status === 0 && /saved: \{"operations":\d+/.test(edit.stdout), edit.status === 0 ? '' : edit.stderr.split(/\r?\n/).slice(-4).join(' | '));
check('Placing the same blocks again changes none: Cubit reads each back as placed', /\n  again: 0 blocks/.test(edit.stdout), /\n  again: .*/.exec(edit.stdout)?.[0]?.trim() ?? '');
check('The lone left half reads back as the single chest Bedrock keeps: placed again as a half, it changes', /lone half again: 1 blocks/.test(edit.stdout), /lone half again: .*/.exec(edit.stdout)?.[0] ?? '');
check('cubit verify: every record writes back byte for byte after the save', spawnSync(cubitExe, ['verify', world], { encoding: 'utf8' }).status === 0);

/** The block entity Cubit reads at each position, as SNBT; '' where none. */
const entities = (positions) =>
  positions.map((at) => /^Its data\s+(.*)$/m.exec(spawnSync(cubitExe, ['block-at', world, ...at.map(String)], { encoding: 'utf8' }).stdout)?.[1] ?? '');
const withEntity = blocks.filter((b) => !['support', 'piston head'].includes(b.family));
const written = entities([...withEntity.map((b) => b.at), ...pairTo]);

// ----- 3. The game judges.
s = server(dir);
await s.until(/Server started/);
await loaded(s, [area]);
const repaired = /repair|corrupt/i.test(s.log) || existsSync(path.join(world, 'db', 'lost'));
const told = new Map();
for (const b of [...withEntity, ...pairTo.map((at) => ({ at, family: 'moved chest' }))]) told.set(b.at.join(' '), await blockInfo(s, b.at));
const info = (b) => told.get(b.at.join(' '));
check('The server opens the world without repairing its database', !repaired);

const colourName = (b) => /^item\.(?:bed|banner)\.(\w+)\.name$/.exec(info(b).name ?? '')?.[1] ?? `(${info(b).name})`;
const coloured = withEntity.filter((b) => b.family === 'bed' || b.family === 'banner');
const byColour = new Map();
for (const b of coloured) byColour.set(`${b.family} ${b.colour}`, [...(byColour.get(`${b.family} ${b.colour}`) ?? []), colourName(b)]);
const split = [...byColour].filter(([, names]) => new Set(names).size !== 1);
const bedNames = COLOURS.map((c) => byColour.get(`bed ${c}`)?.[0]);
const bannerNames = COLOURS.map((c) => byColour.get(`banner ${c}`)?.[0]);
const wrongWord = coloured.filter((b) => !b.colour.includes('_') && colourName(b) !== b.colour && !(b.colour === 'light_gray'));
check(
  "The game names each bed's and each banner's colour by its item: one name for each colour, Java's own wherever it uses the same word",
  split.length === 0 && new Set(bedNames).size === 16 && new Set(bannerNames).size === 16 && bedNames.join() === bannerNames.join() && wrongWord.length === 0,
  `${wrongWord.length ? `wrong: ${wrongWord.slice(0, 3).map((b) => `${b.block} named ${colourName(b)}`).join(', ')}; ` : ''}${COLOURS.map((c, i) => (c === bedNames[i] ? null : `${c}=${bedNames[i]}`)).filter(Boolean).join(', ')}`,
);
const pots = withEntity.filter((b) => b.family === 'pot');
const potItems = pots.map((b) => info(b).item);
const potWrong = pots.filter((b, i) => !potItems[i] || potItems[i] === 'minecraft:flower_pot');
check("The game gives each pot its plant as the pot's item, a different one for each plant", potWrong.length === 0 && new Set(potItems).size === pots.length, potWrong.length ? potWrong.slice(0, 4).map((b) => `${b.block}: ${info(b).item}`).join(', ') : `${pots.length} pots`);
const chests = withEntity.filter((b) => b.family === 'chest');
const unpaired = chests.filter((b) => info(b).slots !== 54);
const loneSlots = withEntity.filter((b) => b.family === 'lone chest' || b.family === 'single chest').map((b) => info(b).slots);
check('Each double chest has 54 slots on both halves, of each kind and facing; a lone left half and a single chest 27', unpaired.length === 0 && loneSlots.every((n) => n === 27), unpaired.length ? `${unpaired.length} of ${chests.length} halves, first ${unpaired[0].block} at ${unpaired[0].at}: ${info(unpaired[0]).slots}` : `${chests.length} halves; ${loneSlots.join(', ')}`);
const moved = pairTo.map((at) => told.get(at.join(' ')));
check("The server's chest pair, moved, is still a double chest, with its diamonds", moved.every((m) => m.slots === 54) && moved.some((m) => m.holds.includes('minecraft:diamond*5')), JSON.stringify(moved));
const pistons = withEntity.filter((b) => b.family === 'piston');
const pistonWrong = pistons.filter((b) => info(b).piston !== b.expect);
check('Each piston is in the state placed: extended ones expanded, a retracted one retracted', pistonWrong.length === 0, pistons.map((b) => `${b.block}: ${info(b).piston}`).join(', '));

// ----- 4. The game saves every chunk again: each block entity it writes is the one Cubit wrote.
await touch(s, chunks);
await s.stop();
const resaved = entities([...withEntity.map((b) => b.at), ...pairTo]);
const differs = withEntity.filter((_, i) => resaved[i] !== written[i]);
check(
  'The game writes back every block entity Cubit wrote, as Cubit wrote it (heads, shulker boxes, notes and poses included)',
  differs.length === 0 && written.slice(0, withEntity.length).every((w) => w !== ''),
  differs.length ? `${differs.length}, first ${differs[0].block}: ${written[withEntity.indexOf(differs[0])]} -> ${resaved[withEntity.indexOf(differs[0])]}` : `${withEntity.length} block entities`,
);
check('cubit verify: every record writes back byte for byte after the server saved', spawnSync(cubitExe, ['verify', world], { encoding: 'utf8' }).status === 0);
check('The server repaired nothing', !/repair|corrupt/i.test(s.log));

const failed = results.filter((r) => !r.ok);
if (negative) {
  const mustFail = [
    'Placing the same blocks again changes none: Cubit reads each back as placed',
    "The game names each bed's and each banner's colour by its item: one name for each colour, Java's own wherever it uses the same word",
    "The game gives each pot its plant as the pot's item, a different one for each plant",
    'Each double chest has 54 slots on both halves, of each kind and facing; a lone left half and a single chest 27',
    "The server's chest pair, moved, is still a double chest, with its diamonds",
    'Each piston is in the state placed: extended ones expanded, a retracted one retracted',
    'The game writes back every block entity Cubit wrote, as Cubit wrote it (heads, shulker boxes, notes and poses included)',
  ];
  const off = results.filter((r) => mustFail.includes(r.name) === r.ok);
  console.log(off.length === 0 ? `NEGATIVE OK: the ${mustFail.length} checks of what the edits did failed, the others passed` : `NEGATIVE WRONG: ${off.map((r) => r.name).join('; ')}`);
  process.exitCode = off.length === 0 ? 0 : 1;
} else {
  console.log(`${results.length - failed.length} of ${results.length} passed`);
  process.exitCode = failed.length === 0 ? 0 : 1;
}
if (!process.exitCode && !argv.includes('--keep')) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
