// Flatten gate: worlds 1.12 saved, read by Cubit as 1.13.2 has them after
// the game's own upgrade (crates/cubit-datafix/src/legacy.rs, readable_chunk).
//
// The corpus's 1.12.2 world is copied twice. The 1.13.2 server opens one
// copy with --forceUpgrade, which rewrites every chunk in 1.13.2's form
// before the server says it is done; the server is ended there, before a
// tick could change a block and without saving again, so what is on disk is
// the DataFixer's work alone (Minecraft 1.13 does not settle a finished
// chunk's shapes on loading either). Then every chunk
// of the other copy, as Cubit reads it, is compared with the upgraded one
// (examples/flatten_check.rs): each block, each block entity, each entity
// and the biomes must be the same. Chunks 1.12 had not lit, which the game
// keeps as "empty" to make anew, are counted and left out (Cubit shows what
// 1.12 kept there). Cubit's own copy is also checked to be
// byte for byte as it was: reading changes nothing.
//
// With --negative each chunk is compared with the one east of it: the check
// must find differences.
//
//   cargo build --release -p cubit-cli
//   cargo build --release -p cubit-world --example flatten_check
//   node tools/gate/flatten.mjs [--negative] [--out <folder>]
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { corpus, cubit, parseArgs, repo, runGates } from './lib.mjs';
import { scratch } from './scratch.mjs';

const { negative, out } = parseArgs([...process.argv.slice(2), '1.12.2']);
const check = path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'flatten_check.exe' : 'flatten_check');

/** Every file of a folder with its bytes, to see that reading changed none. */
const snapshot = (dir) => {
  const files = new Map();
  const walk = (d) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else files.set(path.relative(dir, p), readFileSync(p));
    }
  };
  walk(dir);
  return files;
};

await runGates(['1.12.2'], async () => {
  const dir = scratch(path.join(out, 'flatten'));
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const source = path.join(corpus, 'worlds', '1.12.2');
  const ours = path.join(dir, 'ours');
  const upgraded = path.join(dir, 'world');
  for (const to of [ours, upgraded]) {
    cpSync(source, to, { recursive: true });
    rmSync(path.join(to, 'session.lock'), { force: true });
  }
  const meta = JSON.parse(readFileSync(path.join(corpus, 'worlds', '1.13.2', 'corpus.json'), 'utf8'));
  const javaDir = path.join(corpus, 'java', String(meta.java));
  const java = path.join(javaDir, readdirSync(javaDir)[0], 'bin', process.platform === 'win32' ? 'java.exe' : 'java');
  cpSync(path.join(corpus, 'servers', '1.13.2', 'server.jar'), path.join(dir, 'server.jar'));
  writeFileSync(path.join(dir, 'eula.txt'), 'eula=true\n');
  writeFileSync(path.join(dir, 'server.properties'), 'level-name=world\nonline-mode=false\nserver-ip=127.0.0.1\nserver-port=25619\nview-distance=4\nmax-tick-time=-1\n');
  const before = snapshot(ours);

  // The game's upgrade, and no tick after it: the server is ended when it says it is done.
  const log = await new Promise((resolve, reject) => {
    const server = spawn(java, ['-Xmx4G', '-jar', 'server.jar', '--forceUpgrade', 'nogui'], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
    let text = '';
    const onData = (d) => {
      text += d;
      if (/Done \(/.test(text)) server.kill();
    };
    server.stdout.on('data', onData);
    server.stderr.on('data', onData);
    const timer = setTimeout(() => server.kill(), 600000);
    server.on('exit', () => {
      clearTimeout(timer);
      writeFileSync(path.join(dir, 'run.log'), text);
      /Done \(/.test(text) ? resolve(text) : reject(new Error(`the server did not finish the upgrade; see ${path.join(dir, 'run.log')}`));
    });
  });
  const upgradedChunks = /Upgrading|upgrade/i.test(log);
  console.log(`  the 1.13.2 server upgraded the copy${upgradedChunks ? '' : ' (its log names no upgrade)'}`);

  const stages = path.join(dir, 'stages');
  const read = cubit(['info', ours], { CUBIT_STAGES: stages });
  console.log(`  ${read.out.split(/\r?\n/).find((l) => l.startsWith('Version')) ?? read.out}`);
  const r = spawnSync(check, [ours, upgraded, ...(negative ? ['--shift'] : [])], { encoding: 'utf8', maxBuffer: 1 << 28 });
  const lines = `${r.stdout}${r.stderr}`.trim().split(/\r?\n/);
  for (const l of lines.slice(-12)) console.log(`  ${l.slice(0, 240)}`);
  const summary = lines.at(-1) ?? '';
  const differences = Number(/; (\d+) differences/.exec(summary)?.[1] ?? NaN);
  const compared = Number(/^(\d+) chunks/.exec(summary)?.[1] ?? 0);
  const after = snapshot(ours);
  const untouched = before.size === after.size && [...before].every(([f, b]) => after.get(f)?.equals(b));
  console.log(`  Cubit's copy after reading: ${untouched ? 'byte for byte as it was' : 'CHANGED'}`);
  const ok = negative ? differences > 0 && untouched : differences === 0 && compared > 0 && untouched;
  console.log(`  ${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'}`);
  return ok;
});
