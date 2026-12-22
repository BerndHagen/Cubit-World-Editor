// Whole world upgrade gate without a server: every chunk of a real world,
// and since 1.17 its entity files, upgraded by the DataFixer in the 26.3 server's jar (WorldFix.java), and by
// Cubit, compared (examples/upgrade_check.rs). Reads the world only.
//
//   node tools/gate/world-fix.mjs <world>... [--keep]
//
// Minutes where `--forceUpgrade` takes an hour, and it goes on where that
// gives up: over one chunk the DataFixer fails on, Optimize World leaves the
// rest of the world as it was. Those chunks are named, and Cubit must read
// them. What the server does beside the DataFixer (structures of before
// 1.13, files moved in 26.1) is not looked at.
//
// Needs the corpus's Java 25, tools/registry's unpacked 26.3 server and
// `cargo build --release -p cubit-world --example upgrade_check`.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { corpus, repo } from './lib.mjs';

const keep = process.argv.includes('--keep');
const worlds = process.argv.slice(2).filter((a) => a !== '--keep');
const exe = process.platform === 'win32' ? '.exe' : '';
const server = path.join(corpus, 'registry-servers', '26.3');
const jars = readdirSync(path.join(server, 'libraries'), { recursive: true }).map(String).filter((f) => f.endsWith('.jar')).map((f) => path.join(server, 'libraries', f));
const jdk = path.join(corpus, 'java', 'jdk');
const java = path.join(jdk, readdirSync(jdk)[0], 'bin', `java${exe}`);
let ok = worlds.length > 0;
for (const world of worlds) {
  const out = mkdtempSync(path.join(os.tmpdir(), 'cubit-world-fix-'));
  const started = Date.now();
  const made = spawnSync(java, ['-Xmx6g', '-cp', [path.join(server, 'versions', '26.3', 'server-26.3.jar'), ...jars].join(path.delimiter), path.join(repo, 'tools', 'gate', 'WorldFix.java'), world, path.join(out, 'world')], { encoding: 'utf8', cwd: out, maxBuffer: 1 << 28 });
  console.log(`== ${path.basename(world)}\n  ${(made.status === 0 ? made.stdout : made.stderr.slice(-1500)).trim().split(/\r?\n/).filter((l) => made.status !== 0 || /^the game fails|chunks upgraded/.test(l)).slice(-12).join('\n  ')}  [${Math.round((Date.now() - started) / 1000)} s]`);
  const check = spawnSync(path.join(repo, 'target', 'release', 'examples', `upgrade_check${exe}`), [world, path.join(out, 'world')], { encoding: 'utf8', maxBuffer: 1 << 28 });
  const lines = check.stdout.trim().split(/\r?\n/).filter((l) => !/a chunk the upgrade does not have/.test(l));
  console.log(lines.slice(-25).map((l) => `  ${l.slice(0, 300)}`).join('\n'));
  ok &&= made.status === 0 && lines.length === 2 && !/Cubit cannot read/.test(check.stdout);
  if (keep) console.log(`  kept in ${out}`);
  else rmSync(out, { recursive: true, force: true });
}
console.log(ok ? 'PASS' : 'FAIL');
process.exit(ok ? 0 : 1);
