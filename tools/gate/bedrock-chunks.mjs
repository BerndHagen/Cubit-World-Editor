// Bedrock chunks read by Cubit and judged by the game: the gate for
// crates/cubit-bedrock.
//
// The Bedrock Dedicated Server makes a world (ticking areas load about a
// thousand chunks, negative coordinates included) and places blocks with
// their states: in one sub-chunk more than 256 states (16 bits per block),
// in another 96 (8 bits), in a third 40 (6 bits). After it saved and
// stopped, Cubit reads the world from disk: `cubit verify` must write every
// record back byte for byte, Cubit must read each placed block with the
// states it was given, and the storage widths must be those. The server,
// started again, is then asked about each placed block and 400 random
// positions in the terrain with Cubit's reading, every state included
// (`testforblock`); it must find each.
//
// With --negative nothing is placed and the server is asked about the block
// above each position with Cubit's reading of the one below, so Cubit's
// reading of the placed blocks, their storage widths and the server's
// answers at the random positions must fail.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-chunks.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { prepare, server, serverVersion } from './bedrock.mjs';
import { repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const { dir, world } = prepare(out, 'bedrock-chunks', version);

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ----- What is placed: block states by the sub-chunk they go into.
const colours = ['white', 'orange', 'magenta', 'light_blue', 'yellow', 'lime', 'pink', 'gray', 'light_gray', 'cyan', 'purple', 'blue', 'brown', 'green', 'red', 'black'];
// Bedrock names light grey glazed terracotta "silver".
const glazed = colours.flatMap((c) => [0, 1, 2, 3, 4, 5].map((f) => `${c === 'light_gray' ? 'silver' : c}_glazed_terracotta ["facing_direction"=${f}]`));
const candles = ['candle', ...colours.map((c) => `${c}_candle`)].flatMap((n) => [0, 1, 2, 3].flatMap((k) => [false, true].map((lit) => `${n} ["candles"=${k},"lit"=${lit}]`)));
const plain = [...colours.map((c) => `${c}_wool`), ...colours.map((c) => `${c}_concrete`)];
const groups = [
  // 96 + 136 + 32 = 264 states: 16 bits per block.
  { bits: 16, origin: [32, 160, 32], states: [...glazed, ...candles, ...plain] },
  // 96 states: 8 bits.
  { bits: 8, origin: [48, 160, 32], states: glazed },
  // 32 + 8 = 40 states: 6 bits.
  { bits: 6, origin: [-48, 160, 32], states: [...plain, ...candles.slice(0, 8)] },
];
const placements = groups.flatMap((g) =>
  g.states.map((state, k) => ({ group: g, state, at: [g.origin[0] + (k % 16), g.origin[1] + Math.floor(k / 256), g.origin[2] + (Math.floor(k / 16) % 16)] })),
);

// ----- 1. The server makes the world and places the blocks.
let s = server(dir);
await s.until(/Server started/);
for (let i = -2; i < 3; i++) for (let j = 0; j < 2; j++) s.send(`tickingarea add ${i * 160} 0 ${j * 160} ${i * 160 + 150} 0 ${j * 160 + 150} a${i + 2}${j} true`);
await s.until(/10\/10 ticking areas in use/);
await sleep(40000);
let placed = 0;
if (!negative) {
  const refused = [];
  for (const p of placements) {
    const answer = await s.command(`setblock ${p.at.join(' ')} ${p.state}`);
    if (answer === 'Block placed') placed += 1;
    else refused.push(`${p.state}: ${answer}`);
  }
  if (refused.length) console.log(`      refused: ${refused.slice(0, 3).join(' | ')}`);
}
await s.stop();
check('The server placed every block state', negative || placed === placements.length, `${placed} of ${placements.length}`);

// ----- 2. Cubit reads the world from disk.
const verify = spawnSync(cubitExe, ['verify', world], { encoding: 'utf8' });
const counts = Object.fromEntries([...verify.stdout.matchAll(/^\s+(\d+)\s+(.+)$/gm)].map((m) => [m[2].trim(), Number(m[1])]));
check(
  'cubit verify: every record of the world writes back byte for byte, sub-chunks with a second layer among them',
  verify.status === 0 && counts['Sub-chunks'] > 4000 && counts['of them with a second layer'] > 0,
  `${counts['Sub-chunks']} sub-chunks (${counts['of them with a second layer'] ?? 0} with a second layer), ${counts['Heights and biomes']} heights and biomes, ${counts['Block data and ticks']} block data and ticks`,
);
if (verify.status !== 0) console.log(`${verify.stdout.split(/\r?\n/).filter((l) => /Failures|^  \S/.test(l)).slice(0, 12).join('\n')}\n${verify.stderr}`);

const read = (positions) => {
  const r = spawnSync(cubitExe, ['block-at', world, '-'], { input: positions.map((p) => p.join(' ')).join('\n'), encoding: 'utf8', maxBuffer: 1 << 26 });
  return r.stdout
    .trim()
    .split(/\r?\n/)
    .map((l) => {
      const [pos, block, bits] = l.split('\t');
      return { at: pos.split(' ').map(Number), block, bits: bits ? Number(bits) : 'none stored' };
    });
};
/** A state as commands write it, split: name and {property: value}. */
const parse = (text) => {
  const m = /^(?:minecraft:)?(\S+)(?: \[(.*)\])?$/.exec(text ?? '');
  if (!m) return null;
  const props = Object.fromEntries([...(m[2] ?? '').matchAll(/"([^"]+)"=("[^"]*"|[^,]+)/g)].map((p) => [p[1], p[2]]));
  return { name: m[1], props };
};
const placedReads = read(placements.map((p) => p.at));
const wrong = placements.filter((p, i) => {
  const want = parse(p.state);
  const got = parse(placedReads[i]?.block);
  return !got || got.name !== want.name || Object.entries(want.props).some(([k, v]) => got.props[k] !== v);
});
check('Cubit reads each placed block with the states it was given', wrong.length === 0, wrong.length ? `${wrong.length} wrong, first ${wrong[0].state} read as ${placedReads[placements.indexOf(wrong[0])]?.block}` : `${placements.length} blocks`);
const widths = groups.map((g) => placedReads[placements.findIndex((p) => p.group === g)]?.bits);
check('The sub-chunks are stored with 16, 8 and 6 bits per block, and read', widths.join() === '16,8,6', widths.join(', '));

// ----- 3. The server judges Cubit's readings.
// Positions in the ticking areas, kept where the server generated the chunk (it may not have finished every area).
let seed = 12345;
const random = (lo, hi) => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
  return lo + (seed % (hi - lo + 1));
};
const candidates = Array.from({ length: 1200 }, () => [random(-320, 470), random(-64, 160), random(0, 300)]);
const candidateReads = read(candidates);
const unread = candidateReads.filter((r) => r.block?.startsWith('error'));
check('Cubit reads every position it is asked about without an error', unread.length === 0, unread[0] ? `${unread.length}: ${unread[0].at.join(' ')} ${unread[0].block}` : `${candidates.length} positions`);
const sampleReads = candidateReads.filter((r) => r.block && r.block !== 'none' && !r.block.startsWith('error')).slice(0, 400);
const widthsSeen = [...new Set(sampleReads.map((r) => r.bits))].sort();
check('Cubit reads 400 random positions in generated chunks', sampleReads.length === 400, `${sampleReads.length}; storage widths ${widthsSeen.join(', ')}`);

s = server(dir);
await s.until(/Server started/);
await sleep(20000);
/** Asks the server whether `block` is at `at`; in --negative, at the block above. */
const readable = (r) => r.block && r.block !== 'none' && !r.block.startsWith('error');
const placedAsked = placedReads.filter(readable);
const sampleAsked = sampleReads;
const asked = [...placedAsked, ...sampleAsked];
const answers = new Map();
for (const r of asked) {
  const [x, y, z] = r.at;
  answers.set(r, await s.command(`testforblock ${x} ${negative ? y + 1 : y} ${z} ${r.block}`));
}
await s.stop();
const found = (r) => {
  const [x, y, z] = r.at;
  return answers.get(r) === `Successfully found the block at ${x},${negative ? y + 1 : y},${z}.`;
};
const missPlaced = placedAsked.filter((r) => !found(r));
check("The server finds each placed block as Cubit read it, every state", missPlaced.length === 0 && placedAsked.length === placements.length, `${placedAsked.length - missPlaced.length} of ${placedAsked.length}${missPlaced[0] ? `; first missed ${missPlaced[0].at.join(',')} ${missPlaced[0].block}: ${answers.get(missPlaced[0])}` : ''}`);
const missSamples = sampleAsked.filter((r) => !found(r));
check('The server finds the block Cubit read at each random position, every state', missSamples.length === 0 && sampleAsked.length === 400, `${sampleAsked.length - missSamples.length} of ${sampleAsked.length}${missSamples[0] ? `; first missed ${missSamples[0].at.join(',')} ${missSamples[0].block}: ${answers.get(missSamples[0])}` : ''}`);
const air = sampleAsked.filter((r) => /air$/.test(r.block)).length;
console.log(`      (${air} of the random positions are air, ${sampleAsked.length - air} blocks)`);

const failed = results.filter((r) => !r.ok);
if (negative) {
  // The server's check of the placed blocks cannot fail here: nothing is placed, Cubit reads air, and above it is air
  // too. Cubit's own reading of them is the control there; the random positions show the server's answers can fail.
  const mustFail = [
    'Cubit reads each placed block with the states it was given',
    'The sub-chunks are stored with 16, 8 and 6 bits per block, and read',
    'The server finds the block Cubit read at each random position, every state',
  ];
  // Not judged here: it neither must fail (see above) nor must pass (a placed block's chunk may not be generated).
  const notJudged = ['The server finds each placed block as Cubit read it, every state'];
  const off = results.filter((r) => !notJudged.includes(r.name) && mustFail.includes(r.name) === r.ok);
  console.log(off.length === 0 ? `NEGATIVE OK: the ${mustFail.length} checks of Cubit's readings failed, the others passed (one not judged)` : `NEGATIVE WRONG: ${off.map((r) => r.name).join('; ')}`);
  process.exitCode = off.length === 0 ? 0 : 1;
} else {
  console.log(`${results.length - failed.length} of ${results.length} passed`);
  process.exitCode = failed.length === 0 ? 0 : 1;
}
if (!process.exitCode) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
