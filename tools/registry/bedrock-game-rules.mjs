// Writes the game rules of Bedrock, as the game lists, stores and names them:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.rules.txt
//     One rule a line, separated by tabs: the rule as `/gamerule` names it
//     (such as doDayLightCycle), the key level.dat keeps it under (or `-`
//     where the game does not keep it there), its kind (`bool`, `int`, or
//     `enum:<value>=<number>,...` for one kept as a number), its default,
//     and its name as the game's own words call it.
//
// The server makes a world and is asked `gamerule`: every rule with its
// value in a new world, the default. Each rule is set to another value
// (`true` and `false` swapped, a number one more; for a rule of words, each
// of a list of likely words, keeping those the game takes); when the server
// has saved and stopped, level.dat is read (tools/gate/bedrock-nbt.mjs, not
// Cubit's reader) for the key that changed to that value. The names come
// from the server's English texts (createWorldScreen.*), else the rule's
// own words.
//
//   node tools/registry/bedrock-game-rules.mjs [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { readLevelDat } from '../gate/bedrock-nbt.mjs';
import { prepare, server, serverVersion } from '../gate/bedrock.mjs';
import { corpus, repo } from '../gate/lib.mjs';

const BEDROCK = '1.26.70';
const argv = process.argv.slice(2);
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
if (!version.startsWith(BEDROCK)) throw new Error(`The table is for Bedrock ${BEDROCK}; the server is ${version}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const WORDS = ['off', 'everyone', 'none', 'friends', 'team', 'teams', 'operators', 'hidden', 'all', 'local'];

const { dir, world } = prepare(out, 'bedrock-game-rules', version);
let s = server(dir);
await s.until(/Server started/);
const from = s.log.length;
s.send('gamerule');
const listed = await s.until(/INFO\] (commandBlockOutput = .*)/, 30000, from);
const rules = /INFO\] (commandBlockOutput = [^\r\n]*)/
  .exec(listed)[1]
  .split(', ')
  .map((p) => p.split(' = '))
  .map(([name, value]) => ({ name, def: value }));
// Each rule set to another value; a rule of words, to each word the game takes. sendCommandFeedback
// last, and without waiting for an answer: set to false, the game answers no command any more.
const silent = rules.find((r) => r.name === 'sendCommandFeedback');
for (const r of [...rules.filter((x) => x !== silent), silent].filter(Boolean)) {
  if (r.def === 'true' || r.def === 'false') {
    r.kind = 'bool';
    r.set = r.def === 'true' ? 'false' : 'true';
  } else if (/^-?\d+$/.test(r.def)) {
    r.kind = 'int';
    // One lower: some numbers are at their highest by default (functionCommandLimit 10000).
    r.set = String(Number(r.def) > 0 ? Number(r.def) - 1 : Number(r.def) + 1);
  } else {
    r.kind = 'enum';
    r.words = [];
    for (const w of [r.def, ...WORDS.filter((x) => x !== r.def)]) {
      const a = await s.command(`gamerule ${r.name} ${w}`, 15000);
      if (!/error|unexpected|syntax/i.test(a)) r.words.push(w);
    }
    continue;
  }
  if (r === silent) {
    s.send(`gamerule ${r.name} ${r.set}`);
    await new Promise((res) => setTimeout(res, 2000));
    r.settable = true;
    continue;
  }
  const a = await s.command(`gamerule ${r.name} ${r.set}`, 15000);
  r.settable = !/error|unexpected|syntax/i.test(a);
}
// For a rule of words, the number each is kept as: one stop and read per word.
await s.stop();
const level = () => readLevelDat(path.join(world, 'level.dat'));
const now = level();
const keyOf = (r) => Object.keys(now).find((k) => k.toLowerCase() === r.name.toLowerCase());
for (const r of rules.filter((x) => x.kind !== 'enum')) {
  const k = keyOf(r);
  if (!k || !r.settable) {
    r.key = '-';
    continue;
  }
  const v = now[k].value;
  const stored = r.kind === 'bool' ? (v ? 'true' : 'false') : String(v);
  if (stored !== r.set) throw new Error(`${r.name}: set to ${r.set}, level.dat keeps ${k} = ${stored}`);
  r.key = k;
}
for (const r of rules.filter((x) => x.kind === 'enum')) {
  const numbers = [];
  for (const w of r.words) {
    s = server(dir);
    await s.until(/Server started/);
    await s.command(`gamerule ${r.name} ${w}`, 15000);
    await s.stop();
    const k = keyOf(r);
    numbers.push(`${w}=${k ? level()[k].value : '?'}`);
    r.key = k ?? '-';
  }
  r.kind = `enum:${numbers.join(',')}`;
}

// Names, from the server's English texts.
const texts = new Map(
  readFileSync(path.join(corpus, 'bedrock', 'servers', version, 'resource_packs', 'vanilla', 'texts', 'en_US.lang'), 'utf8')
    .split(/\r?\n/)
    .map((l) => l.split('\t')[0])
    .filter((l) => l.startsWith('createWorldScreen.') && l.includes('='))
    .map((l) => [l.slice(0, l.indexOf('=')).toLowerCase(), l.slice(l.indexOf('=') + 1).trim()]),
);
const nameOf = (r) => {
  const id = r.name.toLowerCase();
  for (const k of [id, id.replace(/^do/, ''), id.replace(/^show/, '')]) {
    const t = texts.get(`createworldscreen.${k}.name`) ?? texts.get(`createworldscreen.${k}`);
    if (t) return t;
  }
  const words = r.name.replace(/([A-Z])/g, ' $1').toLowerCase().trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
};
const lines = [
  `# Bedrock ${version}: game rules as /gamerule names them, the level.dat key, kind, default and name, separated by tabs.`,
  '# Written by tools/registry/bedrock-game-rules.mjs from what the game lists and stores.',
  ...rules.map((r) => [r.name, r.key, r.kind, r.def, nameOf(r)].join('\t')),
];
const file = path.join(repo, 'crates', 'cubit-registry', 'data', `bedrock-${BEDROCK}.rules.txt`);
writeFileSync(file, `${lines.join('\n')}\n`);
console.log(`${rules.length} rules, ${rules.filter((r) => r.key === '-').length} not kept in level.dat; ${path.relative(repo, file)}`);
