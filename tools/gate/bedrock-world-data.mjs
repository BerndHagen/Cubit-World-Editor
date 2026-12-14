// A Bedrock world's settings and game rules, written by Cubit and judged by
// the game: the gate for the writing half of crates/cubit-world/src/bedrock_data.rs.
//
// The Bedrock Dedicated Server makes a world with the behavior pack of the
// gates (scriptProbe in bedrock.mjs) and stops. Cubit writes into its
// level.dat (`cubit data`): the spawn, the time of day, rain and thunder
// with their timers, the world's name, its difficulty, game mode and
// commands, and game rules of each kind (switches, numbers, a rule of
// words) including ones the world does not keep yet. The server opens the
// world again and the game tells:
//
// - the world spawn, the time of day and the day (`getDefaultSpawnLocation`,
//   `getTimeOfDay`, `getDay`), and the weather (`weather query`), as Cubit
//   wrote them; the weather and the time stand still, as Cubit's rules say;
// - every game rule (`gamerule`) as Cubit wrote it, and every other as it was.
//
// The server takes its game mode and difficulty from server.properties and
// shows no name or commands setting, so for those (and the rest) a second
// world is changed by the game itself (`difficulty`, `weather`, `time set`,
// `gamerule`): what Cubit wrote must be what the game writes, key, kind and
// value, read by the gates' own reader (bedrock-nbt.mjs), not Cubit's; the
// game mode, commands and spawn, which the server's console does not set,
// in the kinds the game keeps them in. Then:
//
// - levelname.txt holds the new name, which the game's world list shows;
// - `cubit verify` writes every record back byte for byte;
// - Cubit backed the world up before writing.
//
// With --negative Cubit writes nothing: the checks of the game's answers fail.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-world-data.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { readLevelDat } from './bedrock-nbt.mjs';
import { gameRules, gameWorld, prepare, scriptProbe, server, serverVersion } from './bedrock.mjs';
import { repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const backups = path.join(out, 'bedrock-world-data-backups');
rmSync(backups, { recursive: true, force: true });
mkdirSync(backups, { recursive: true });
const cubit = (args) => spawnSync(cubitExe, args, { encoding: 'utf8', env: { ...process.env, CUBIT_BACKUPS: backups } });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

// What Cubit writes: settings, then rules of each kind: switches, numbers and a rule of words.
const SETTINGS = [
  ['name', 'Cubit Gate Welt'],
  ['difficulty', 'hard'],
  ['game_mode', '1'],
  ['allow_commands', 'true'],
  ['spawn_x', '100'],
  ['spawn_y', '90'],
  ['spawn_z', '-50'],
  ['day_time', '30000'],
  ['raining', 'true'],
  ['rain_time', '5000'],
  ['thundering', 'true'],
  ['thunder_time', '4000'],
];
const RULES = [
  ['doDayLightCycle', 'false'],
  ['doWeatherCycle', 'false'],
  ['keepInventory', 'true'],
  ['showCoordinates', 'true'],
  ['randomTickSpeed', '7'],
  ['spawnRadius', '3'],
  ['playerWaypoints', 'off'],
  ['pvp', 'false'],
];

// ----- A world the game made; Cubit writes into it.
const { dir, world } = prepare(out, 'bedrock-world-data', version);
scriptProbe(dir, world);
let s = server(dir);
await s.until(/Server started/);
const rulesBefore = await gameRules(s);
await s.stop();
const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');
const levelBytesBefore = sha(readFileSync(path.join(world, 'level.dat')));
if (!negative) {
  const args = ['data', world, ...SETTINGS.flatMap(([k, v]) => ['set', k, v]), ...RULES.flatMap(([k, v]) => ['rule', k, v])];
  const r = cubit(args);
  if (r.status !== 0) throw new Error(`cubit data failed: ${r.stdout}${r.stderr}`);
  console.log(`      ${r.stdout.trim()}`);
}
const levelCubit = readLevelDat(path.join(world, 'level.dat'));

// ----- The game opens it and tells.
s = server(dir);
await s.until(/Server started/);
const told = await gameWorld(s);
const weather = await s.command('weather query', 15000, /weather/i);
const rulesAfter = await gameRules(s);
await new Promise((r) => setTimeout(r, 3000));
const later = await gameWorld(s);
await s.stop();

check('The world spawn is where Cubit put it', JSON.stringify(told.spawn) === '[100,90,-50]', `the game: ${JSON.stringify(told.spawn)}`);
check('The time of day and the day are as Cubit set them, and stand still', told.timeOfDay === 6000 && told.day === 1 && later.timeOfDay === 6000, `the game: ${told.timeOfDay} on day ${told.day}, 3 s later ${later.timeOfDay}`);
check('It thunders, as Cubit set it', /thunder/i.test(weather), weather);
const wrongRules = RULES.filter(([k, v]) => rulesAfter.get(k) !== v).map(([k, v]) => `${k} ${rulesAfter.get(k)} not ${v}`);
check('Every game rule Cubit set is as Cubit set it', wrongRules.length === 0, wrongRules.join('; ') || `${RULES.length} rules`);
const moved = [...rulesBefore].filter(([k, v]) => !RULES.some(([r]) => r === k) && rulesAfter.get(k) !== v).map(([k, v]) => `${k} ${v} -> ${rulesAfter.get(k)}`);
check('Every other game rule is as it was', moved.length === 0 && rulesAfter.size === rulesBefore.size, moved.join('; ') || `${rulesBefore.size - RULES.length} rules`);

// ----- The game makes the same changes itself, in a world of its own.
const own = prepare(out, 'bedrock-world-data-game', version);
const g = server(own.dir);
await g.until(/Server started/);
// The rules first, so the time and weather stand still once set.
for (const c of [...RULES.map(([k, v]) => `gamerule ${k} ${v}`), 'difficulty hard', 'time set 30000', 'weather thunder 5000']) {
  // Each answer matched by its words: a refusal names the command, an answer what it set.
  const a = await g.command(c, 15000, /set|chang|difficulty|weather|thunder|rain|time|rule|unknown|syntax|error/i);
  if (/unknown|syntax|error|invalid/i.test(a)) throw new Error(`the game refused ${c}: ${a}`);
}
// Rain and thunder come on gradually; the game keeps them at full once they are.
await new Promise((r) => setTimeout(r, 15000));
await g.stop();
const levelGame = readLevelDat(path.join(own.world, 'level.dat'));
const keyOf = (rule) => readFileSync(path.join(repo, 'crates', 'cubit-registry', 'data', 'bedrock-1.26.70.rules.txt'), 'utf8').split(/\r?\n/).find((l) => l.split('\t')[0] === rule)?.split('\t')[1];
const same = ['Difficulty', 'Time', 'rainLevel', 'lightningLevel', ...RULES.map(([k]) => keyOf(k))];
const differ = same.filter((k) => {
  const a = levelCubit[k];
  const b = levelGame[k];
  return !a || !b || a.type !== b.type || String(a.value) !== String(b.value);
});
const show = (t) => (t ? `${t.type} ${t.value}` : 'none');
check(
  "Each setting and rule is kept as the game keeps it: key, kind and value as the game's own commands write them",
  differ.length === 0,
  differ.map((k) => `${k}: Cubit ${show(levelCubit[k])}, the game ${show(levelGame[k])}`).join('; ') || `${same.length} keys`,
);
// The game mode, commands and spawn: no command of the server sets the first two (its console sets no spawn); kept in the kinds the game keeps them in.
const kinds = [['GameType', 1], ['commandsEnabled', 1], ['SpawnX', 100], ['SpawnY', 90], ['SpawnZ', -50]];
const offKind = kinds.filter(([k, want]) => levelCubit[k]?.type !== levelGame[k]?.type || levelCubit[k]?.value !== want);
check(
  'Game mode, commands and spawn as Cubit set them, in the kinds the game keeps them in',
  offKind.length === 0,
  kinds.map(([k]) => `${k} ${show(levelCubit[k])} (game ${levelGame[k]?.type})`).join(', '),
);
// The timers: Cubit's, and kept in the kinds the game keeps them in.
const timers = ['rainTime', 'lightningTime'].map((k) => [k, levelCubit[k], levelGame[k]]);
check('Rain and thunder timers as Cubit set them, in the kinds the game keeps', timers.every(([, c, gm]) => c?.type === gm?.type) && levelCubit.rainTime?.value === 5000 && levelCubit.lightningTime?.value === 4000, timers.map(([k, c, gm]) => `${k} ${show(c)} (game ${gm?.type})`).join(', '));
const nameFile = existsSync(path.join(world, 'levelname.txt')) ? readFileSync(path.join(world, 'levelname.txt'), 'utf8') : '';
check('The name in level.dat and levelname.txt, which the game lists the world by', levelCubit.LevelName?.value === 'Cubit Gate Welt' && nameFile === 'Cubit Gate Welt', `${show(levelCubit.LevelName)}; levelname.txt "${nameFile}"`);
const v = cubit(['verify', world]);
check('cubit verify: every record writes back byte for byte', v.status === 0, v.stdout.trim().split(/\r?\n/).pop());
// The backup store keeps each file by the SHA-256 of its bytes.
const kept = readdirSync(backups, { recursive: true }).some((f) => path.basename(String(f)) === levelBytesBefore);
check('Cubit backed the world up before writing: its level.dat as it was', kept && !negative, kept ? `object ${levelBytesBefore.slice(0, 12)}` : 'no copy of level.dat as it was');

const failed = results.filter((x) => !x.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
