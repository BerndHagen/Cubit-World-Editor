// The scoreboard of a converted world, judged by the servers of both games.
//
//   node tools/gate/convert-scores.mjs [<java version>...] [--negative] [--out <folder>]
//
// The 26.4.1 server makes the source: objectives counting by hand, by a
// statistic and by health, scores of a named player, a made-up name, the
// biggest number and an armour stand, a team, and three places of display.
//
//   - Each older version's server (1.14.4 and 1.21.4 without any named) must
//     tell the scores, the objectives with what they count, the team with its
//     member, and find the stand by its score.
//   - The Bedrock server must tell the objectives and scores, find the stand
//     by its score, and add to it.
//   - What Bedrock saved, converted to 26.4.1, must tell the same there.
//
// With --negative the scoreboard is taken out of each converted world: none
// of it may be found.
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';

import { loaded, prepare as prepareBedrock, server, serverVersion } from './bedrock.mjs';
import { cubit, forceload, parseArgs, prepare, repo, runServer } from './lib.mjs';
import { scratch } from './scratch.mjs';

const named = process.argv.slice(2).some((a, i, all) => !a.startsWith('--') && all[i - 1] !== '--out');
const { versions, negative, out } = parseArgs(named ? undefined : ['1.14.4', '1.21.4', ...process.argv.slice(2)]);
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25691);
const FROM = '26.4.1';
const failed = [];
let where = '';
const say = (name, good, detail = '') => {
  if (!good) failed.push(`${where}: ${name}`);
  console.log(`  ${good ? 'PASS' : 'FAIL'}  ${where}: ${name}${detail ? `  (${detail})` : ''}`);
};
/** With --negative everything converted must be missing. */
const check = (name, ok, detail) => say(`${name}${negative ? ' (not there)' : ''}`, negative ? !ok : ok, detail);

const STAND = '@e[type=armor_stand,limit=1]';
const source = prepare(out, 'convert-scores-source', FROM, PORT);
await runServer(source.dir, source.java, [
  ...forceload(FROM, [0, 0, 15, 15]),
  'scoreboard objectives add kills dummy {"text":"Kills","color":"red","bold":true}',
  'scoreboard objectives add hp health',
  'scoreboard objectives add grass minecraft.mined:minecraft.short_grass',
  'scoreboard objectives add ghast minecraft.custom:minecraft.happy_ghast_one_cm',
  'scoreboard objectives setdisplay sidebar kills',
  'scoreboard objectives setdisplay below_name hp',
  'scoreboard objectives setdisplay sidebar.team.red grass',
  'scoreboard players set Alice kills 5',
  'scoreboard players set Alice grass 41',
  'scoreboard players set #fake kills -7',
  'scoreboard players set $top kills 2147483647',
  'setblock 5 99 5 stone',
  'summon armor_stand 5.5 100 5.5 {NoGravity:1b}',
  `scoreboard players set ${STAND} kills 11`,
  'scoreboard players set 00000000-1111-4222-8333-444444444444 kills 1',
  'team add red {"text":"Reds","color":"red"}',
  'team modify red friendlyFire false',
  'team join red Alice',
]);

// The land around the stand is enough, and converts in a second.
for (const d of ['overworld', 'the_nether', 'the_end'])
  for (const kind of ['region', 'entities', 'poi']) {
    const dir = path.join(source.world, 'dimensions', 'minecraft', d, kind);
    for (const f of existsSync(dir) ? readdirSync(dir) : []) if (d !== 'overworld' || f !== 'r.0.0.mca') rmSync(path.join(dir, f));
  }

const without = (world, edition) => {
  if (!negative) return;
  if (edition === 'java') for (const f of ['data/scoreboard.dat', 'data/minecraft/scoreboard.dat']) rmSync(path.join(world, f), { force: true });
  else {
    const empty = path.join(out, 'no-scores.snbt');
    writeFileSync(empty, '{Criteria: [], DisplayObjectives: [], Entries: [], LastUniqueID: 0L, Objectives: []}');
    const r = spawnSync(path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'record.exe' : 'record'), [world, 'scoreboard', empty], { encoding: 'utf8' });
    if (r.status !== 0) throw new Error(`cargo build --release -p cubit-bedrock --example record first: ${r.error ?? r.stderr}`);
  }
};
const convert = (from, to, target, env) => {
  rmSync(to, { recursive: true, force: true });
  const r = cubit(['convert', from, to, target], env);
  if (!r.ok) throw new Error(r.out);
  return r.out;
};

const askJava = async (version, from, port) => {
  const p = prepare(out, 'convert-scores', version, port);
  const said = convert(from, `${p.world}-new`, version, p.env);
  without(`${p.world}-new`, 'java');
  rmSync(p.world, { recursive: true, force: true });
  cpSync(`${p.world}-new`, p.world, { recursive: true });
  const log = await runServer(p.dir, p.java, [
    ...forceload(version, [0, 0, 15, 15]),
    'scoreboard players get Alice kills',
    'scoreboard players get #fake kills',
    'scoreboard players get $top kills',
    'scoreboard players get Alice grass',
    `execute if score ${STAND} kills matches 11 run say STAND`,
    'scoreboard objectives list',
    'team list red',
    'scoreboard players list',
  ]);
  return { said, log, world: p.world };
};
const java = async (version, port, from, back) => {
  const { said, log, world } = await askJava(version, from, port);
  where = back ? `back in Java ${version}` : `Java ${version}`;
  for (const [who, n] of [['Alice', 5], ['#fake', -7], ['$top', 2147483647]]) check(`${who} has ${n}`, log.includes(`${who} has ${n} [Kills]`) || log.includes(`${who} has ${n} [§c§lKills]`));
  check('a statistic of another name still counts', log.includes('Alice has 41 [grass]'));
  check('the armour stand has its own', /\[Server\] STAND/.test(log));
  if (!back) {
    check('the team has its member', /1 member|members?: Alice|: Alice/.test(log.split(/\r?\n/).filter((l) => /Reds/.test(l)).join()));
    check('what is not counted there is named', /happy_ghast_one_cm/.test(said) !== negative);
    const file = path.join(world, 'data', version.startsWith('26') ? 'minecraft' : '', 'scoreboard.dat');
    const stored = existsSync(file) ? cubit(['raw', world, path.relative(world, file).replaceAll('\\', '/')]).out : '';
    check('the game kept what is counted', version === '1.14.4' ? /minecraft\.mined:minecraft\.grass"/.test(stored) : /minecraft\.mined:minecraft\.short_grass"/.test(stored));
    check('and where it is shown', /DisplaySlots\/(slot_1|sidebar)\s+Text\s+"kills"/.test(stored) && /DisplaySlots\/(slot_15|sidebar\.team\.red)\s+Text\s+"grass"/.test(stored));
  }
  say('nothing in it is refused', !/scoreboard/i.test(log.split(/\r?\n/).filter((l) => /WARN|ERROR/.test(l)).join()));
};

const bedrock = async (port) => {
  process.env.CUBIT_GATE_PORT = String(port);
  const { dir, world } = prepareBedrock(out, 'convert-scores-bedrock', serverVersion());
  mkdirSync(path.dirname(world), { recursive: true });
  const said = convert(source.world, world, 'bedrock', source.env);
  without(world, 'bedrock');
  const s = server(dir);
  await s.until(/Server started/);
  await s.command('tickingarea add 0 0 0 15 0 15 a true');
  await loaded(s, [[0, 0, 15, 15]]);
  where = 'Bedrock';
  const list = async (c, until) => {
    const from = s.log.length;
    s.send(c);
    await s.until(until, 15000, from).catch(() => '');
    await new Promise((r) => setTimeout(r, 300));
    return Buffer.from(s.log.slice(from), 'latin1').toString('utf8') + s.log.slice(from);
  };
  const objectives = await list('scoreboard objectives list', /objective/);
  check('four objectives with their names', ['ghast', 'grass', 'hp', 'kills'].every((n) => objectives.includes(`- ${n}: displays as`)) && /lKills/.test(objectives), objectives.split('\n').length);
  for (const [who, n] of [['Alice', 5], ['#fake', -7], ['$top', 2147483647]]) {
    const all = await list(`scoreboard players list "${who}"`, /tracked|no score|recorded|found/i);
    check(`${who} has ${n}`, all.includes(`Kills: ${n} (kills)`));
  }
  const stand = await s.command('scoreboard players test @e[type=armor_stand] kills 11 11', 15000, /./);
  check('the armour stand has its own', /is in range/.test(stand), stand);
  const more = await s.command('scoreboard players add @e[type=armor_stand] kills 0');
  check('and the game adds to it', /now 11/.test(more) || /Added 0/.test(more), more);
  say('the scores of what is gone, the team and what counts by itself are named', ['scores of entities the world', 'a team', 'a sidebar for one team', 'counting of health'].every((w) => said.includes(w)));
  await s.command('setblock 8 200 8 stone');
  await s.stop();
  const saved = scratch(path.join(out, 'convert-scores-saved'));
  rmSync(saved, { recursive: true, force: true });
  cpSync(world, saved, { recursive: true });
  return saved;
};

const runs = await Promise.allSettled([
  ...versions.map((v, i) => java(v, PORT + 10 + i * 10, source.world, false)),
  bedrock(PORT + 60).then((saved) => (negative ? undefined : java(FROM, PORT + 80, saved, true))),
]);
for (const r of runs) if (r.status === 'rejected') failed.push(String(r.reason?.stack ?? r.reason));
console.log(failed.length ? `\ngate: FAIL\n  ${failed.join('\n  ')}` : `\n${negative ? 'negative control' : 'gate'}: PASS`);
process.exit(failed.length ? 1 : 0);
