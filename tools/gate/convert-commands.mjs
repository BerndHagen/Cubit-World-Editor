// The commands of a converted world's command blocks, run by both games.
//
//   node tools/gate/convert-commands.mjs [--words] [--negative] [--out <folder>]
//
// The 26.4.1 server makes a world with a row of command blocks that build,
// count, move and test for each other; what succeeds writes a score. Java
// runs the commands from where the blocks stand, in one copy of the world.
// The other is converted, and the Bedrock server switches its command blocks
// one after another: the scores and the blocks must be the same.
//
// With --words the Bedrock server is given a command for every item, block,
// effect, enchantment, entity type, recipe and rule of Java that is
// translated: it must know every word. (No player is there, so what needs one
// only has to be read.) That takes a server of its own, so it can run beside
// the rest.
//
// With --negative Bedrock is given the commands as Java has them: the scores
// may not come out the same.
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { loaded, prepare as prepareBedrock, scriptProbe, server, serverVersion } from './bedrock.mjs';
import { corpus, cubit, forceload, parseArgs, prepare, repo, runServer } from './lib.mjs';

const words = process.argv.includes('--words');
const { negative, out } = parseArgs(['26.4.1', ...process.argv.slice(2).filter((a) => a !== '--words')]);
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25695);
const FROM = '26.4.1';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const failed = [];
const say = (name, good, detail = '') => {
  if (!good) failed.push(name);
  console.log(`  ${good ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
/** Bedrock's command for each of Java's; `null` where it has none. */
const translated = (commands) =>
  execFileSync(path.join(repo, 'target', 'release', 'examples', 'command.exe'), { input: commands.join('\n'), maxBuffer: 1 << 28 })
    .toString()
    .trim()
    .split(/\r?\n/)
    .map((l) => (l.startsWith('!') ? null : l.slice(2)));
const finish = () => {
  console.log(failed.length ? `\ngate: FAIL\n  ${failed.join('\n  ')}` : `\n${negative ? 'negative control' : 'gate'}: PASS`);
  process.exit(failed.length ? 1 : 0);
};

if (words) {
  const reports = path.join(corpus, 'reports', FROM, 'reports');
  const entries = (name) => Object.keys(JSON.parse(readFileSync(path.join(reports, 'registries.json'), 'utf8'))[`minecraft:${name}`].entries);
  const blocks = JSON.parse(readFileSync(path.join(reports, 'blocks.json'), 'utf8'));
  const table = (name) => readFileSync(path.join(repo, 'crates', 'cubit-registry', 'data', name), 'utf8').split(/\r?\n/).filter((l) => l && !l.startsWith('#')).map((l) => l.split('\t')[0]);
  const kinds = {
    items: entries('item').flatMap((i) => [`give @a ${i} 1`, `clear @a ${i}`]),
    blocks: Object.keys(blocks).map((b) => `setblock 8 200 8 ${b}`),
    'tests for blocks': Object.entries(blocks).flatMap(([b, { properties = {} }]) => [`execute if block 8 200 8 ${b}`, ...Object.entries(properties).flatMap(([k, vs]) => vs.map((v) => `execute if block 8 200 8 ${b}[${k}=${v}]`))]),
    effects: entries('mob_effect').map((e) => `effect give @a ${e} 5 1 true`),
    enchantments: table(readdirSync(path.join(repo, 'crates', 'cubit-registry', 'data')).filter((f) => /^\d+\.enchantments\.txt$/.test(f)).sort().pop()).map((e) => `enchant @a ${e.split(' ')[0]} 1`),
    'entity types': entries('entity_type').flatMap((e) => [`summon ${e} 8 220 8`, `execute if entity @e[type=${e}]`]),
    recipes: table('bedrock-1.26.70.recipes.txt').map((r) => `recipe give @a ${r}`),
    rules: table(readdirSync(path.join(repo, 'crates', 'cubit-registry', 'data')).filter((f) => /^\d+\.game-rules\.txt$/.test(f)).sort((a, b) => parseInt(a) - parseInt(b)).pop()).map((r) => `gamerule ${r.split(' ')[0]}`),
  };
  // As functions of a pack: the server reads every line as it loads and names each it cannot, where
  // its console drops lines that come faster than one a tick.
  const B = prepareBedrock(out, 'convert-commands-words', serverVersion());
  scriptProbe(B.dir, B.world);
  const folder = path.join(B.world, 'behavior_packs', 'cubit_probe', 'functions', 'words');
  mkdirSync(folder, { recursive: true });
  const lines = Object.fromEntries(Object.entries(kinds).map(([kind, java]) => [kind.replaceAll(' ', '_'), [kind, [...new Set(translated(java).filter(Boolean))], java.length]]));
  lines.wrong = ['', ['give @a minecraft:no_such_item 1', 'setblock 8 200 8 minecraft:no_such_block', 'effect @a no_such_effect 5', 'say this is right'], 4];
  for (const [file, [, commands]] of Object.entries(lines)) writeFileSync(path.join(folder, `${file}.mcfunction`), `${commands.join('\n')}\n`);
  const s = server(B.dir);
  await s.until(/Server started/, 600000);
  await sleep(3000);
  await s.command('tickingarea add 0 0 0 15 0 15 all true');
  await loaded(s, [[0, 0, 15, 15]]);
  /** What the server said of a function's lines. */
  const wrong = (file) => {
    const from = s.log.search(new RegExp(`Function words/${file} `));
    if (from < 0) return [];
    const rest = s.log.slice(from).split(/\r?\n/);
    const end = rest.findIndex((l, n) => n > 0 && !/Error on line|^\s*$/.test(l));
    return rest.slice(1, end < 0 ? undefined : end).filter((l) => /Error on line/.test(l)).map((l) => l.trim());
  };
  // A word it does not know must show, or silence would pass for knowledge.
  say('a word Bedrock does not know shows', wrong('wrong').length === 3, wrong('wrong').map((l) => l.match(/>>(.*?)<</)?.[1]).join(' '));
  for (const [file, [kind, commands, of]] of Object.entries(lines)) {
    if (!kind) continue;
    say(`Bedrock reads ${commands.length} commands about ${kind} (of Java's ${of})`, commands.length > 0 && !s.log.includes(`Function words/${file} `), [...new Set(wrong(file).map((l) => l.match(/>>(.*?)<</)?.[1] ?? l))].join(' '));
    // It has the function: one with a wrong line is not there.
    say('and has them', !/Unexpected|not found|Unknown/i.test(await s.command(`function words/${file}`)));
  }
  await s.stop();
  finish();
}

const hit = (n) => `run scoreboard players set r${n} t 1`;
const COMMANDS = [
  'scoreboard objectives add t dummy {"text":"Test","color":"red"}',
  'scoreboard players set #a t 7',
  'scoreboard players set $b t 2',
  'scoreboard players operation #a t %= $b t',
  `execute if score #a t matches 1 ${hit(1)}`,
  `execute unless score nobody t matches ..5 ${hit(2)}`,
  'summon armor_stand 20 100 20',
  'summon minecraft:pig 24.5 100 20.5',
  'tag @e[type=armor_stand,limit=1] add one',
  'execute as @e[type=armor_stand,tag=one,x=20,y=100,z=20,distance=..2] at @s run setblock ~ ~3 ~ oak_log[axis=x]',
  `execute if block 20 103 20 oak_log[axis=x] ${hit(3)}`,
  'setblock 22 100 22 oak_stairs[facing=east,half=top]',
  `execute if block 22 100 22 oak_stairs[half=top] ${hit(4)}`,
  `execute if block 22 100 22 oak_stairs[facing=west] ${hit(5)}`,
  'fill 10 100 20 12 102 22 glass outline',
  'fill 10 100 20 12 102 22 dirt replace glass',
  `execute if block 10 100 20 dirt unless block 11 101 21 dirt ${hit(6)}`,
  'clone 10 100 20 12 102 22 14 100 20 filtered dirt',
  `execute if blocks 10 100 20 12 102 22 14 100 20 masked ${hit(7)}`,
  'setblock 27 100 22 redstone_lamp',
  'setblock 26 100 22 lever[face=floor,facing=south,powered=true]',
  'setblock 27 100 26 redstone_lamp',
  'setblock 26 100 26 lever[face=floor,facing=east,powered=false]',
  `execute if block 27 100 22 redstone_lamp[lit=true] ${hit(8)}`,
  `execute if block 27 100 26 redstone_lamp[lit=true] ${hit(9)}`,
  'tp @e[type=pig] 24.5 100 26.5 90 0',
  `execute positioned 24.5 100 26.5 if entity @e[type=pig,distance=..1.5] ${hit(10)}`,
  'scoreboard players set @e[type=pig] t 4',
  `execute as @e[scores={t=3..5}] ${hit(11)}`,
  'effect give @e[type=pig] resistance 100 1 true',
  'item replace entity @e[type=armor_stand,limit=1] weapon.mainhand with stone 1',
  'kill @e[type=pig]',
  `execute unless entity @e[type=pig] ${hit(12)}`,
  `execute if entity @e[type=armor_stand,x=20,y=100,z=20,dx=0,dy=0,dz=0] ${hit(13)}`,
  `execute if entity @e[type=armor_stand,x=22,y=100,z=20,dx=2,dy=0,dz=0] ${hit(14)}`,
  'execute as @e[type=armor_stand] at @s rotated 90 0 positioned ^ ^ ^3 align xyz run setblock ~ ~ ~ gold_block',
  `execute if block 17 100 20 gold_block ${hit(15)}`,
  'scoreboard players operation #a t >< $b t',
  `execute if score #a t > $b t ${hit(16)}`,
  'setblock ~ ~3 ~ emerald_block',
  'time set 6s',
  'gamerule minecraft:keep_inventory true',
  'tellraw @a ["",{"text":"a","color":"red"},{"selector":"@p"}]',
];
/** What Bedrock has not: these must stay as they were, and be named. */
const KEPT = ['execute store result score x t run data get entity @p Health', 'particle minecraft:flame ~ ~ ~', 'say mail me@home'];
const all = [...COMMANDS, ...KEPT];
const at = all.map((_, i) => [1 + (i % 28), 100, 2 + 3 * Math.floor(i / 28)]);
const quoted = (c) => `"${c.replaceAll('\\', '\\\\').replaceAll('"', '\\"')}"`;
const lift = at[COMMANDS.indexOf('setblock ~ ~3 ~ emerald_block')];
/** Tests of both games for blocks the commands left. */
const LEFT = { gold: [17, 100, 20, 'gold_block'], emerald: [lift[0], 103, lift[2], 'emerald_block'], copy: [16, 102, 22, 'dirt'], log: [20, 103, 20, 'oak_log'] };

const source = prepare(out, 'convert-commands-source', FROM, PORT);
const madeLog = await runServer(source.dir, source.java, [
  ...forceload(FROM, [0, 0, 31, 31]),
  'gamerule minecraft:spawn_mobs false',
  'fill 0 99 0 31 99 31 stone',
  'fill 0 100 0 31 110 31 air',
  'kill @e[type=!player]',
  ...all.map((c, i) => `setblock ${at[i].join(' ')} command_block{Command:${quoted(c)}}`),
]);
say('Java made the command blocks', !/<--\[HERE\]/.test(madeLog), madeLog.match(/.*<--\[HERE\]/)?.[0] ?? '');
for (const d of ['overworld', 'the_nether', 'the_end'])
  for (const kind of ['region', 'entities', 'poi']) {
    const dir = path.join(source.world, 'dimensions', 'minecraft', d, kind);
    for (const f of existsSync(dir) ? readdirSync(dir) : []) if (d !== 'overworld' || f !== 'r.0.0.mca') rmSync(path.join(dir, f));
  }
const keep = path.join(out, 'convert-commands-world');
rmSync(keep, { recursive: true, force: true });
cpSync(source.world, keep, { recursive: true });

// What Java makes of them.
const javaLog = await runServer(source.dir, source.java, [
  ...forceload(FROM, [0, 0, 31, 31]),
  // One tick apart, as blocks switched one after another.
  ...COMMANDS.map((c, i) => `execute positioned ${at[i][0] + 0.5} ${at[i][1] + 0.5} ${at[i][2] + 0.5} run ${c}`),
  ...Array.from({ length: 16 }, (_, i) => `scoreboard players get r${i + 1} t`),
  'scoreboard players get #a t',
  'scoreboard players get $b t',
  ...Object.entries(LEFT).map(([n, [x, y, z, b]]) => `execute if block ${x} ${y} ${z} ${b} run say LEFT-${n}`),
]);
say('Java reads every command', !/<--\[HERE\]/.test(javaLog), javaLog.match(/.*<--\[HERE\]/)?.[0] ?? '');
const scoresOf = (log, re) => Object.fromEntries([...log.matchAll(re)].map((m) => [m[1], Number(m[2])]));
const wanted = scoresOf(javaLog, /(\S+) has (-?\d+) \[Test\]/g);
const left = Object.keys(LEFT).filter((n) => javaLog.includes(`LEFT-${n}`));
console.log(`    in Java: ${Object.entries(wanted).map(([k, v]) => `${k}=${v}`).join(' ')}; left: ${left.join(' ')}`);
say('the commands do something in Java', Object.keys(wanted).length >= 14 && left.length === 4, `${Object.keys(wanted).length} scores`);

const B = prepareBedrock(out, 'convert-commands-bedrock', serverVersion());
rmSync(B.world, { recursive: true, force: true });
mkdirSync(path.dirname(B.world), { recursive: true });
const r = cubit(['convert', keep, B.world, 'bedrock']);
say('converted', r.ok, r.ok ? '' : r.out.slice(-300));
const named = r.out.split(/\r?\n/).filter((l) => /command kept as written/.test(l));
say('what Bedrock has not is named', named.length === KEPT.length, named.map((l) => l.split(': ').pop()).join(' | '));
const records = cubit(['block-entities', B.world]).out.split(/\r?\n/).filter((l) => /id: "CommandBlock"/.test(l));
say('every command block is there', records.length === all.length, `${records.length} of ${all.length}`);
say('and those keep their command', KEPT.every((c) => records.some((l) => l.includes(`Command: ${quoted(c)}`))));

const s = server(B.dir);
await s.until(/Server started/, 600000);
await s.command('gamerule commandblocksenabled true');
await s.command('gamerule doMobSpawning false');
await s.command('tickingarea add 0 0 0 31 0 31 commands true');
await loaded(s, [[0, 0, 31, 31]]);
for (let i = 0; i < COMMANDS.length; i++) {
  if (negative) s.send(COMMANDS[i]);
  else await s.command(`setblock ${at[i][0]} 101 ${at[i][2]} redstone_block`);
  await sleep(200);
}
const got = {};
for (const name of ['#a', '$b', ...Array.from({ length: 16 }, (_, i) => `r${i + 1}`)]) {
  const from = s.log.length;
  s.send(`scoreboard players list "${name}"`);
  await sleep(120);
  const m = s.log.slice(from).match(/: (-?\d+) \(t\)/);
  if (m) got[name] = Number(m[1]);
}
const there = [];
for (const [n, [x, y, z, b]] of Object.entries(LEFT)) if (/Successfully found/.test(await s.command(`testforblock ${x} ${y} ${z} ${b}`))) there.push(n);
await s.stop();
const text = (o) => Object.keys(o).sort().map((k) => `${k}=${o[k]}`).join(' ');
const same = text(got) === text(wanted) && there.join() === left.join();
say(`Bedrock's command blocks did what Java's commands do${negative ? ' (not without the translation)' : ''}`, negative ? !same : same, `${text(got)}; left: ${there.join(' ')}`);
if (!failed.length) for (const f of ['convert-commands-world', `convert-commands-source-${FROM}`]) rmSync(path.join(out, f), { recursive: true, force: true });
finish();
