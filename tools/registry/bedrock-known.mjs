// Writes what the game says about each Bedrock block of the block map, so
// Cubit writes blocks as the game would:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.not-in-game.txt
//     A Bedrock block name per line that the Bedrock Dedicated Server of the
//     corpus rejects as unknown: the mappings name it (for a Java block
//     Bedrock has only under another name), the game does not. Commands keep
//     back some it has, such as the end gateway and the double slabs of wool:
//     a script sets each block they do not know, and it counts as missing
//     where another stands there after.
//   crates/cubit-registry/data/bedrock-<bedrock version>.holds-water.txt
//     A Bedrock block name per line that keeps the water it is placed in,
//     in its position's second layer, as the game places it.
//
// The server makes a world, loads chunk 0 0, and is asked, for one state of each block the
// block map names, `testforblock 0 319 0 <state>`: a block it knows is
// answered with the block found or not; one it does not know with a
// syntax error naming it. Then each block the game has is placed into a
// still water source held in by stone, every third column on a stone floor
// at y 300; once the server has saved and stopped, Cubit reads each
// position's second layer: water there, the block holds water.
//
//   node tools/registry/bedrock-known.mjs [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { prepare, scriptProbe, server, serverVersion, setByScript } from '../gate/bedrock.mjs';
import { repo } from '../gate/lib.mjs';

const BEDROCK = '1.26.70';
const argv = process.argv.slice(2);
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
if (!version.startsWith(BEDROCK)) throw new Error(`The tables are for Bedrock ${BEDROCK}; the server is ${version}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const data = path.join(repo, 'crates', 'cubit-registry', 'data');

const types = new Map(
  readFileSync(path.join(data, `bedrock-${BEDROCK}.state-types.txt`), 'utf8')
    .split(/\r?\n/)
    .filter(Boolean)
    .map((l) => l.split(' ')),
);
// One state of each block: the first the block map lists.
const byName = new Map();
for (const l of readFileSync(path.join(data, `bedrock-${BEDROCK}.block-map.txt`), 'utf8').split(/\r?\n/).filter(Boolean)) {
  const key = l.split('\t')[0];
  const name = key.split('[')[0];
  if (!byName.has(name)) byName.set(name, key);
}
const command = (key) => {
  const m = /^([^[]+)(?:\[(.*)\])?$/.exec(key);
  if (!m[2]) return m[1];
  return `${m[1]} [${m[2]
    .split(',')
    .map((p) => {
      const [k, v] = p.split('=');
      const kind = types.get(k);
      return `"${k}"=${kind === 'string' ? `"${v}"` : kind === 'byte' ? (v === '1' ? 'true' : 'false') : v}`;
    })
    .join(',')}]`;
};

const { dir, world } = prepare(out, 'bedrock-known', version);
// The server makes the world first: the script goes into it.
let s = server(dir);
await s.until(/Server started/);
await s.stop();
scriptProbe(dir, world);
s = server(dir);
await s.until(/Server started/);
// The chunk asked about, loaded and kept loaded.
s.send('tickingarea add 0 0 0 0 0 0 known true');
await s.until(/1\/10 ticking areas in use/);
for (let tries = 0; !/^Successfully found/.test(await s.command('testforblock 0 319 0 air', 15000, /0,319,0|outside/i)); tries++) {
  if (tries > 60) throw new Error('chunk 0 0 never loaded');
  await new Promise((r) => setTimeout(r, 2000));
}
const hidden = [];
for (const [name, key] of byName) {
  // Answered with the position (found or not), or with a syntax error that quotes it.
  const answer = await s.command(`testforblock 0 319 0 ${command(key)}`, 15000, /\b0[, ]319[, ]0\b/);
  if (/Syntax error/i.test(answer)) hidden.push(name);
  else if (!/0,319,0/.test(answer)) throw new Error(`${name}: ${answer}`);
}
const unknown = [];
for (const name of hidden) {
  const now = await setByScript(s, [0, 319, 0], name);
  if (now !== name || name === 'minecraft:unknown') unknown.push(name);
}
await setByScript(s, [0, 319, 0], 'minecraft:air');
if (unknown.length === hidden.length && hidden.length > 2) throw new Error('the script sets no block');

// ----- Which blocks keep the water they are placed in.
const known = [...byName].filter(([name]) => !hidden.includes(name));
const SIDE = Math.ceil(Math.sqrt(known.length));
const cell = (i) => [16 + (i % SIDE) * 3, 300, 16 + Math.floor(i / SIDE) * 3];
const far = cell(known.length - 1);
s.send(`tickingarea add 14 0 14 ${16 + SIDE * 3} 0 ${far[2] + 2} cells true`);
await s.until(/2\/10 ticking areas in use/);
for (let tries = 0; ; tries++) {
  const [x, , z] = far;
  if (/^Successfully found/.test(await s.command(`testforblock ${x} 319 ${z} air`, 15000, /,319,|outside/i))) break;
  if (tries > 120) throw new Error('the cells never loaded');
  await new Promise((r) => setTimeout(r, 2000));
}
for (let i = 0; i < known.length; i++) {
  const [x, y, z] = cell(i);
  await s.command(`fill ${x - 1} ${y - 1} ${z - 1} ${x + 1} ${y} ${z + 1} stone`);
  await s.command(`setblock ${x} ${y} ${z} water`);
  await s.command(`setblock ${x} ${y} ${z} ${command(known[i][1])}`);
}
await new Promise((r) => setTimeout(r, 5000));
await s.stop();
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const read = spawnSync(cubitExe, ['block-at', path.join(dir, 'worlds', 'gate'), '-'], { input: known.map((_, i) => cell(i).join(' ')).join('\n'), encoding: 'utf8', maxBuffer: 1 << 26 });
const holds = [];
let notThere = 0;
read.stdout
  .trim()
  .split(/\r?\n/)
  .forEach((l, i) => {
    const [, block, , second] = l.split('\t');
    if (block.split(' ')[0] !== known[i][0]) notThere += 1;
    else if (/^minecraft:(flowing_)?water\b/.test(second ?? '')) holds.push(known[i][0]);
  });
holds.sort();
const holdsFile = path.join(data, `bedrock-${BEDROCK}.holds-water.txt`);
writeFileSync(holdsFile, `${holds.join('\n')}\n`);
console.log(`${known.length} blocks placed into water: ${holds.length} hold it, ${notThere} not there as placed (counted as not holding it)`);
unknown.sort();
const file = path.join(data, `bedrock-${BEDROCK}.not-in-game.txt`);
writeFileSync(file, unknown.length ? `${unknown.join('\n')}\n` : '');
console.log(`${byName.size} blocks asked; ${unknown.length} the game does not have: ${unknown.join(', ')}`);
console.log(`${path.relative(repo, file)}`);
rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
