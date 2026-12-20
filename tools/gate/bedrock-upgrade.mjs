// Block states older Bedrock versions saved, brought into today's form
// (crates/cubit-bedrock/src/upgrade.rs), judged by the Bedrock server.
//
// Every block name and metadata value of before 1.13, then every state of a
// spread of versions since, go into chunks of their own of a new world, each
// with air around it. The server loads the chunks (it upgrades every state
// as it does), a block is set in each sub-chunk so that it saves it, and it
// stops. In chunks beside them stand the states Cubit makes of the old ones,
// loaded and saved as long: the game must have the same in both, state by
// state (both have ticked: a rail without power is off in both). With
// --negative each is compared with what Cubit makes of the state after it,
// which must fail.
//
// The palettes of the versions are those of PMMP's BedrockBlockPaletteArchive
// (CC0 1.0), in the corpus as bedrock/palettes/<version>.nbt.
//
//   cargo build --release -p cubit-bedrock --examples
//   node tools/gate/bedrock-upgrade.mjs [<version>...] [--negative] [--keep] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { loaded, prepare, server, serverVersion } from './bedrock.mjs';
import { corpus, repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const palettes = path.join(corpus, 'bedrock', 'palettes');
const named = argv.filter((a, i) => !a.startsWith('--') && !['--out', '--server'].includes(argv[i - 1]));
const wanted = named.length ? named : ['metadata', ...readdirSync(palettes).map((f) => f.replace(/\.nbt$/, ''))];
const { dir, world } = prepare(out, 'bedrock-upgrade', version);
const states = (mode, set, cx) => {
  const r = spawnSync(path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'old_states.exe' : 'old_states'), [mode, world, set === 'metadata' ? set : path.join(palettes, `${set}.nbt`), String(cx), '0'], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(`${set}: ${r.stderr}`);
  return r.stdout.trim().split(/\r?\n/);
};

let s = server(dir);
await s.until(/Server started/);
await s.stop();
// Each set in chunks of its own, far from the spawn's, with two chunks between sets. A block that falls or
// is updated by chance does so in one copy and not in the other, another each time; a state Cubit has wrong
// differs every time. So what differed is asked again, up to five times.
const differing = new Map(wanted.map((set) => [set, null]));
const count = new Map();
let cx = 100;
for (let round = 0; round < (negative ? 1 : 5); round++) {
  const open = wanted.filter((set) => differing.get(set) === null || differing.get(set).size > 0);
  if (!open.length) break;
  const sets = open.map((set) => {
    const said = states('write', set, cx).at(-1);
    const chunks = Number(/in (\d+) chunks/.exec(said)[1]);
    cx += chunks + 2;
    return { set, cx: cx - chunks - 2, chunks };
  });
  // Ten ticking areas at most, so a few starts.
  for (let i = 0; i < sets.length; i += 10) {
    s = server(dir);
    await s.until(/Server started/);
    // Nothing grows or drops: what lies on a pressure plate is in one set and not in the other.
    for (const c of ['gamerule randomtickspeed 0', 'gamerule dotiledrops false', 'gamerule domobspawning false']) s.send(c);
    const areas = sets.slice(i, i + 10).map(({ cx, chunks }) => [cx * 16, 0, (cx + chunks - 1) * 16 + 15, 47]);
    areas.forEach(([x1, z1, x2, z2], n) => s.send(`tickingarea add ${x1} 0 ${z1} ${x2} 0 ${z2} u${n}`));
    for (const c of await loaded(s, areas)) {
      const [x, z] = c.split(' ').map(Number);
      // The corner of a sub-chunk touches no state: they are at even places.
      for (let y = 15; y < 256; y += 16) await s.command(`setblock ${x * 16 + 15} ${y} ${z * 16 + 15} glass`);
    }
    areas.forEach((_, n) => s.send(`tickingarea remove u${n}`));
    await s.stop();
  }
  for (const { set, cx } of sets) {
    const lines = states(negative ? 'shifted' : 'read', set, cx);
    count.set(set, lines.pop());
    const now = new Map(lines.map((l) => [l.split(' is ')[0], l]));
    const before = differing.get(set);
    differing.set(set, before === null ? now : new Map([...now].filter(([k]) => before.has(k))));
  }
}
let failed = 0;
for (const set of wanted) {
  const left = [...differing.get(set).values()];
  const [same, all] = /^(\d+) of (\d+)/.exec(count.get(set)).slice(1).map(Number);
  const ok = negative ? same < all / 2 : left.length === 0;
  if (!ok) failed += 1;
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${set}: ${negative ? count.get(set) : `${all} states, ${left.length} of them not as the game has them`}`);
  if (!negative) for (const l of left.slice(0, 12)) console.log(`        ${l}`);
}
console.log(failed ? `${failed} of ${wanted.length} failed` : 'All passed.');
process.exitCode = failed ? 1 : 0;
