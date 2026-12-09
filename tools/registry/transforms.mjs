// Checks Cubit's block state transforms (crates/cubit-world/src/transform.rs)
// against the game's own, for every state of every block of each version:
//
//   node tools/registry/transforms.mjs <version>...
//
// java/cubit/tools/Transforms.java calls the game's BlockState.rotate and
// mirror on the version's client jar (through Mojang's official mappings
// before 26.1, as tools/registry/creative-tabs.mjs does), and the
// transform_check example compares every result with Cubit's. Any
// difference other than the deliberate ones the transform module documents
// fails the check. The version's client jar and corpus server must exist
// (tools/corpus/build.mjs).
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { compileTools, exe, jdk, repo, runGameTool } from './lib.mjs';

const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: transforms.mjs <version>...');

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'transforms');
let failed = false;
try {
  if (spawnSync('cargo', ['build', '--release', '-q', '-p', 'cubit-world', '--example', 'transform_check'], { cwd: repo, stdio: 'inherit' }).status !== 0) {
    throw new Error('could not build transform_check');
  }
  const check = path.join(repo, 'target', 'release', 'examples', exe('transform_check'));

  for (const version of versions) {
    const { stdout } = await runGameTool(classes, version, 'Transforms');
    const work = mkdtempSync(path.join(os.tmpdir(), 'cubit-transforms-check-'));
    try {
      const table = path.join(work, 'transforms.txt');
      writeFileSync(table, stdout);
      console.log(`${version}:`);
      const result = spawnSync(check, [table], { stdio: 'inherit' });
      if (result.status !== 0) failed = true;
    } finally {
      rmSync(work, { recursive: true, force: true, maxRetries: 5 });
    }
  }
} finally {
  remove();
}
process.exit(failed ? 1 : 0);
