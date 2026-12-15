// A Bedrock spawner given its mob by Cubit, against one given the same mob
// by a spawn egg in the game.
//
// The Bedrock Dedicated Server makes a world with the "Beta APIs"
// experiment on, for GameTest's simulated players, and two spawners for
// each of a skeleton, a chicken and a ghast (mobs of very different sizes).
// A simulated player uses the mob's spawn egg on the first, as a person
// would; Cubit (`cubit stage ... object x y z mob <id>`) gives the second
// the mob and saves. The server loads and saves the world again, and each
// pair's records must be the same but for the place and `Delay` (a player
// beside a spawner makes it count down): the mob, and the display fields
// (`DisplayEntityHeight`, `DisplayEntityWidth`, `DisplayEntityScale`), which
// the game does not size to the mob.
//
// With --negative Cubit's changes are discarded: the pairs differ.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-spawner-egg.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { loaded, prepare, server, serverVersion, touch, withExperiments } from './bedrock.mjs';
import { repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const { dir, world } = prepare(out, 'bedrock-spawner-egg', version);
const scratch = path.join(dir, 'cubit');
mkdirSync(scratch, { recursive: true });
const env = { ...process.env, CUBIT_BACKUPS: path.join(scratch, 'backups'), CUBIT_STAGES: path.join(scratch, 'stages') };
const cubit = (args) => spawnSync(cubitExe, args, { encoding: 'utf8', env, maxBuffer: 1 << 28 });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const MOBS = ['skeleton', 'chicken', 'ghast'];
const egged = (i) => [4 + 8 * i, 151, 4];
const cubits = (i) => [4 + 8 * i, 151, 12];

// ----- 1. The world, with Beta APIs for simulated players, and a pack that uses an egg as a player.
let s = server(dir);
await s.until(/Server started/);
await s.stop();
withExperiments(world, ['gametest']);
const uuid = (n) => `c0b17000-0000-4000-8000-0000000002${n}`;
const pack = path.join(world, 'behavior_packs', 'cubit_egg');
mkdirSync(path.join(pack, 'scripts'), { recursive: true });
writeFileSync(
  path.join(pack, 'manifest.json'),
  JSON.stringify({
    format_version: 2,
    header: { name: 'Cubit spawn egg', uuid: uuid('01'), version: [1, 0, 0], min_engine_version: [1, 21, 0] },
    modules: [{ type: 'script', language: 'javascript', uuid: uuid('02'), version: [1, 0, 0], entry: 'scripts/main.js' }],
    dependencies: [
      { module_name: '@minecraft/server', version: '2.0.0' },
      { module_name: '@minecraft/server-gametest', version: '1.0.0-beta' },
    ],
  }),
);
// `scriptevent cubit:egg x y z <egg>`: a simulated player beside the block uses the egg on its top, then leaves.
writeFileSync(
  path.join(pack, 'scripts', 'main.js'),
  `import { world, system, ItemStack, Direction } from '@minecraft/server';
import { spawnSimulatedPlayer } from '@minecraft/server-gametest';
system.afterEvents.scriptEventReceive.subscribe((e) => {
  if (e.id !== 'cubit:egg') return;
  const [x, y, z, egg] = e.message.split(' ').map((v, i) => (i < 3 ? Number(v) : v));
  try {
    const p = spawnSimulatedPlayer({ dimension: world.getDimension('overworld'), x: x + 0.5, y: y + 1, z: z - 1.5 }, 'Cubit', 'Creative');
    system.runTimeout(() => {
      let used = false;
      try {
        p.lookAtBlock({ x, y, z });
        used = p.useItemOnBlock(new ItemStack(egg, 1), { x, y, z }, Direction.Up);
      } catch (err) { console.warn('CUBIT egg ' + e.message + ' error ' + err); }
      try { p.disconnect(); } catch {}
      console.warn('CUBIT egg ' + e.message + ' used ' + used);
    }, 20);
  } catch (err) { console.warn('CUBIT egg ' + e.message + ' error ' + err); }
});
`,
);
writeFileSync(path.join(world, 'world_behavior_packs.json'), JSON.stringify([{ pack_id: uuid('01'), version: [1, 0, 0] }]));
const props = path.join(dir, 'server.properties');
writeFileSync(props, readFileSync(props, 'utf8').replace(/content-log-console-output-enabled=\w+/, 'content-log-console-output-enabled=true'));

// ----- 2. The server places the spawners and uses the eggs.
s = server(dir);
await s.until(/Server started/);
for (const rule of ['randomtickspeed 0', 'domobspawning false', 'dodaylightcycle false']) await s.command(`gamerule ${rule}`);
await s.command('tickingarea add 0 0 0 31 0 15 egg true');
let chunks = await loaded(s, [[0, 0, 31, 15]]);
await s.command('fill 0 150 0 31 150 15 glass', 15000);
for (const [i] of MOBS.entries()) {
  for (const at of [egged(i), cubits(i)]) await s.command(`setblock ${at.join(' ')} mob_spawner`, 15000);
}
const used = [];
for (const [i, mob] of MOBS.entries()) {
  const answer = await s.command(`scriptevent cubit:egg ${egged(i).join(' ')} minecraft:${mob}_spawn_egg`, 30000, /CUBIT egg .* (used|error)/);
  used.push(/used true$/.test(answer) ? mob : `${mob}: ${answer}`);
}
check('A simulated player used each spawn egg on its spawner', used.every((u, i) => u === MOBS[i]), used.join(', '));
await touch(s, chunks);
await s.stop();

// ----- 3. Cubit gives the other spawner of each pair its mob.
for (const [i, mob] of MOBS.entries()) {
  const r = cubit(['stage', world, 'object', ...cubits(i).map(String), 'mob', mob]);
  console.log(`      ${mob}: ${`${r.stdout}${r.stderr}`.trim().split(/\r?\n/).pop()}`);
  if (r.status !== 0) throw new Error(`Cubit could not give the spawner its ${mob}`);
}
const saved = cubit(['stage', world, negative ? 'discard' : 'save']);
console.log(`      ${saved.stdout.trim().split(/\r?\n/).pop()}`);

// ----- 4. The game loads and saves the world again; each pair must be the same.
s = server(dir);
await s.until(/Server started/);
chunks = await loaded(s, [[0, 0, 31, 15]]);
await touch(s, chunks);
await s.stop();
const records = new Map(
  cubit(['block-entities', world]).stdout.split(/\r?\n/).filter(Boolean).map((l) => l.split('\t')).map(([, at, record]) => [at, record ?? '']),
);
// A record without its place and its countdown, which a player beside the spawner runs.
const essence = (r) => r.replace(/, x: -?\d+, y: -?\d+, z: -?\d+/, '').replace(/Delay: -?\d+s, /, '');
for (const [i, mob] of MOBS.entries()) {
  const egg = records.get(egged(i).join(' ')) ?? '';
  const ours = records.get(cubits(i).join(' ')) ?? '';
  check(
    `A ${mob} spawner from Cubit is the game's own from the egg: its mob and display fields`,
    egg.includes(`EntityIdentifier: "minecraft:${mob}"`) && essence(ours) === essence(egg),
    essence(ours) === essence(egg) ? egg.match(/DisplayEntity[^,]+, DisplayEntity[^,]+, DisplayEntity[^,]+/)?.[0] : `egg ${essence(egg)} | Cubit ${essence(ours)}`,
  );
}
const verified = cubit(['verify', world]).stdout.trim().split(/\r?\n/).at(-1) ?? '';
check('cubit verify reads every record back byte for byte', /byte for byte/.test(verified), verified);

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
