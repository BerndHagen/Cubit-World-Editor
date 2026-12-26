// Writes the block entities of both editions, block by block, as each game
// makes them:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.block-entities.txt
//     One line per Java block that has a block entity, tab-separated: the
//     Java block, its block entity's id, the block entity the Java server
//     made for it when placed (without its id and position), and the
//     record the Bedrock server made for the same block when placed
//     (without its position; `-` where Bedrock keeps none), in Cubit's
//     notation.
//
// The Java 26.4.1 server places every block of its registry in its default
// state (`setblock`, on a stone floor, two apart) and says which has a
// block entity and what it holds (`data get block`). Each of those is
// written with Cubit into a world the Bedrock Dedicated Server made, read
// back as the Bedrock state the game has for it (`cubit block-at`, as the
// game's commands write it), and placed by the server by that state
// (`setblock`), so the server makes the block entity it makes for a block
// placed; when it has saved, Cubit reads every record
// (`cubit block-entities`).
//
//   cargo build --release -p cubit-cli
//   node tools/registry/bedrock-block-entities.mjs [--out <folder>] [--server <version>]
//
// Running the servers accepts the Minecraft EULA (and for Bedrock its
// Privacy Policy).
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { loaded, prepare as prepareBedrock, server, serverVersion, touch } from '../gate/bedrock.mjs';
import { corpus, prepare as prepareJava, repo, runServer } from '../gate/lib.mjs';

const BEDROCK = '1.26.70';
const JAVA = '26.4.1';
const argv = process.argv.slice(2);
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
if (!version.startsWith(BEDROCK)) throw new Error(`The table is for Bedrock ${BEDROCK}; the server is ${version}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const cubit = (args, input) => spawnSync(cubitExe, args, { encoding: 'utf8', input, maxBuffer: 1 << 28 });

/** A compound in Cubit's notation without the given keys of its top level (each a number or a string). */
function withoutKeys(text, keys) {
  const body = text.slice(1, -1);
  const parts = [];
  let depth = 0;
  let quoted = false;
  let start = 0;
  for (let i = 0; i <= body.length; i++) {
    const c = body[i];
    if (quoted) {
      if (c === '\\') i++;
      else if (c === '"') quoted = false;
      continue;
    }
    if (c === '"') quoted = true;
    else if (c === '{' || c === '[') depth++;
    else if (c === '}' || c === ']') depth--;
    else if ((c === ',' || i === body.length) && depth === 0) {
      const part = body.slice(start, i).trim();
      if (part && !keys.includes(part.slice(0, part.indexOf(':')))) parts.push(part);
      start = i + 1;
    }
  }
  return `{${parts.join(', ')}}`;
}

// ----- Every Java block in its default state.
const report = JSON.parse(readFileSync(path.join(corpus, 'reports', JAVA, 'reports', 'blocks.json'), 'utf8'));
const defaults = Object.entries(report)
  .filter(([id]) => id !== 'minecraft:air')
  .map(([id, b]) => {
    const d = b.states.find((s) => s.default);
    const props = Object.entries(d?.properties ?? {}).map(([k, v]) => `${k}=${v}`);
    return { id, state: props.length ? `${id}[${props.join(',')}]` : id };
  });
const WIDTH = 40;
const javaAt = (i) => [2 * (i % WIDTH), 200, 2 * Math.floor(i / WIDTH)];
const rows = Math.ceil(defaults.length / WIDTH);

const J = prepareJava(out, 'block-entities-java', JAVA, 25671);
const log = await runServer(J.dir, J.java, [
  `forceload add 0 0 ${2 * WIDTH} ${2 * rows}`,
  'say LOADED',
  '',
  '',
  `fill 0 199 0 ${2 * WIDTH} 199 ${2 * rows} stone`,
  ...defaults.map((b, i) => `setblock ${javaAt(i).join(' ')} ${b.state}`),
  ...defaults.map((b, i) => `data get block ${javaAt(i).join(' ')}`),
]);
// The answers in order: a block entity's data, or that the block has none.
const answers = [...log.matchAll(/System chat: (?:(-?\d+), (-?\d+), (-?\d+) has the following block data: (.*)|The target block is not a block entity)/g)];
if (answers.length !== defaults.length) throw new Error(`the Java server answered ${answers.length} of ${defaults.length}`);
const java = [];
answers.forEach((m, i) => {
  if (!m[4]) return;
  const data = m[4].trim();
  const id = /(?:\{|, )id: "([^"]+)"/.exec(data)?.[1];
  // Without its id and position: what the block entity holds.
  const held = withoutKeys(data, ['id', 'x', 'y', 'z']);
  java.push({ ...defaults[i], beId: id, held });
});
console.log(`${java.length} of ${defaults.length} Java blocks have a block entity`);

// ----- Bedrock: each such block, as the game's own command writes it.
const B = prepareBedrock(out, 'block-entities-bedrock', version);
let s = server(B.dir);
await s.until(/Server started/);
await s.command('tickingarea add 0 0 0 95 0 95 work true');
let chunks = await loaded(s, [[0, 0, 95, 95]]);
await touch(s, chunks);
await s.stop();
// Cubit writes them at y 250, where nothing is, and reads each back as the game's command form.
const scratchAt = (i) => [2 * (i % WIDTH), 250, 2 * Math.floor(i / WIDTH)];
const placeAt = (i) => [2 * (i % WIDTH), 200, 2 * Math.floor(i / WIDTH)];
// A block Bedrock does not have is refused, and with it the whole write: such a block is left out, and the rest written again.
const absent = new Set();
for (;;) {
  const list = java.map((b, i) => [b, i]).filter(([b]) => !absent.has(b.id));
  const written = cubit(['set-block', B.world, '-'], list.map(([b, i]) => `${scratchAt(i).join(' ')} ${b.state}`).join('\n'));
  if (written.status === 0) break;
  const named = /error: (minecraft:[a-z0-9_]+)/.exec(written.stderr + written.stdout)?.[1];
  if (!named || absent.has(named)) throw new Error(`cubit set-block: ${written.stderr}${written.stdout}`);
  absent.add(named);
}
if (absent.size) console.log(`Bedrock has none of: ${[...absent].join(' ')}`);
const read = cubit(['block-at', B.world, '-'], java.map((_, i) => scratchAt(i).join(' ')).join('\n')).stdout.split(/\r?\n/).filter(Boolean);
const forms = read.map((l, i) => (absent.has(java[i].id) ? null : l.split('\t')[1]));
s = server(B.dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'randomtickspeed 0', 'dofiretick false']) await s.command(`gamerule ${r}`);
chunks = await loaded(s, [[0, 0, 95, 95]]);
await s.command(`fill 0 199 0 ${2 * WIDTH} 199 ${2 * rows} stone`, 15000);
await s.command(`fill 0 250 0 ${2 * WIDTH} 250 ${2 * rows} air`, 15000);
const refused = [];
for (const [i, form] of forms.entries()) {
  if (!form) continue;
  const answer = await s.command(`setblock ${placeAt(i).join(' ')} ${form}`, 15000);
  if (!/placed/i.test(answer)) refused.push(`${java[i].id}: ${answer.trim()}`);
}
await new Promise((r) => setTimeout(r, 2000));
await touch(s, chunks);
await s.stop();
const records = new Map();
for (const l of cubit(['block-entities', B.world]).stdout.split(/\r?\n/).filter(Boolean)) {
  const [, at, record] = l.split('\t');
  records.set(at, record);
}

const lines = java.map((b, i) => {
  const record = records.get(placeAt(i).join(' '));
  const without = record && withoutKeys(record, ['x', 'y', 'z']);
  return [b.id, b.beId, b.held, without ?? '-'].join('\t');
});
const file = path.join(repo, 'crates', 'cubit-registry', 'data', `bedrock-${BEDROCK}.block-entities.txt`);
writeFileSync(
  file,
  `${[`# Java ${JAVA} and Bedrock ${version}: block entities as each game makes them for a block placed. Written by tools/registry/bedrock-block-entities.mjs.`, '# Java block, Java block entity id, Java block entity (without id and position), Bedrock record (without position; - for none)', ...lines].join('\n')}\n`,
);
console.log(`${lines.length} blocks, ${lines.filter((l) => !l.endsWith('\t-')).length} with a Bedrock record; ${path.relative(repo, file)}`);
if (refused.length) console.log(`The Bedrock server refused ${refused.length}: ${refused.slice(0, 10).join('; ')}`);
