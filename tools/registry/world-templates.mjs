// Writes the settings files of a new world for each game version, taken from
// the corpus's server-made worlds, into crates/cubit-world/data/templates:
// what a converted world starts from (crates/cubit-world/src/convert.rs),
// which then gets the source world's name, seed, spawn, time and rules.
//
// Java: level.dat, and since 26.1 the settings files it is split into.
// Bedrock: the dedicated server's level.dat, and as player.snbt the host of a
// world the game made. Each file is named by its path with `__` for `/`.
//
//   node tools/registry/world-templates.mjs
//
// Needs the corpus's worlds (tools/corpus/build.mjs, and for Bedrock 1.26.70
// and game-1.26.70) and the release build of the command line.
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { gunzipSync } from 'node:zlib';

import { corpus, cubit, repo } from '../gate/lib.mjs';

const out = path.join(repo, 'crates', 'cubit-world', 'data', 'templates');
rmSync(out, { recursive: true, force: true });

/** The world's data version, from the first DataVersion in its level.dat. */
const dataVersion = (file) => {
  const b = gunzipSync(readFileSync(file));
  const key = Buffer.from([3, 0, 11, ...Buffer.from('DataVersion')]);
  return b.readInt32BE(b.indexOf(key) + key.length);
};

const SPLIT = ['game_rules', 'weather', 'world_clocks', 'world_gen_settings'].map((f) => `data/minecraft/${f}.dat`);
for (const name of readdirSync(path.join(corpus, 'worlds'))) {
  const world = path.join(corpus, 'worlds', name);
  // 1.12 is read only; a converted 1.13 world would stay dark, as 1.13 never computes a chunk's light again.
  if (/^1\.1[23]\./.test(name) || name.includes('-')) continue;
  const version = dataVersion(path.join(world, 'level.dat'));
  const dir = path.join(out, String(version));
  mkdirSync(dir, { recursive: true });
  for (const file of ['level.dat', ...SPLIT]) {
    if (existsSync(path.join(world, file))) copyFileSync(path.join(world, file), path.join(dir, file.replaceAll('/', '__')));
  }
  console.log(`${version}  ${name}: ${readdirSync(dir).join(' ')}`);
}
mkdirSync(path.join(out, 'bedrock'), { recursive: true });
copyFileSync(path.join(corpus, 'bedrock', 'worlds', '1.26.70', 'level.dat'), path.join(out, 'bedrock', 'level.dat'));
// The host of a world the game itself made, as a new player's record; its storage key is bytes, which Cubit makes from the id.
const host = cubit(['player', path.join(corpus, 'bedrock', 'worlds', 'game-1.26.70'), '~local_player']).out.match(/^record\t(.*)$/m)[1];
writeFileSync(path.join(out, 'bedrock', 'player.snbt'), `${host.replace(/internalComponents: \{EntityStorageKeyComponent: \{[^}]*\}\}, /, '')}\n`);
console.log('bedrock  1.26.70');
