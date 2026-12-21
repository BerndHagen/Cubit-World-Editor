// What the server gates share: a corpus world and its own version's server
// set up in a scratch folder, Cubit's command line, a server run that
// answers checks in its chat, and the report.
//
// A gate stages edits with Cubit, saves them, then starts the game's own
// server on the world and asks it, block by block (`execute if block`),
// whether each edit is where it should be. The server's warnings and errors
// count against it, and `cubit verify` reads every chunk back before and
// after the game saved the world. With --negative the edits are staged but
// discarded, so every check that something is there must fail: the control
// that the checks look at the edits, not at what the world held already.
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { scratch } from './scratch.mjs';

export const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
/** Where tools/corpus/build.mjs keeps the corpus. */
export const corpus =
  process.env.CUBIT_CORPUS ??
  (process.platform === 'win32'
    ? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus')
    : path.join(os.homedir(), '.local', 'share', 'cubit', 'corpus'));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
export const nativeModule = path.join(repo, 'app', 'native', 'cubit_node.node');

/**
 * The command line: versions, `--negative`, `--out <folder>` for the scratch
 * folders (the system's temporary folder by default) and `--keep`, which
 * scratch.mjs reads.
 */
export function parseArgs(argv = process.argv.slice(2)) {
  const versions = [];
  let negative = false;
  let out = path.join(os.tmpdir(), 'cubit-gates');
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--negative') negative = true;
    else if (argv[i] === '--keep') continue;
    else if (argv[i] === '--out') out = path.resolve(argv[++i] ?? out);
    else versions.push(argv[i]);
  }
  if (versions.length === 0) throw new Error('Name corpus versions to run, such as 1.13.2 1.16.5 1.21.11 26.3');
  return { versions, negative, out };
}

/** Cubit's command line, with the stage and backups kept in the gate's folder. */
export function cubit(args, env = {}) {
  const r = spawnSync(cubitExe, args, { encoding: 'utf8', maxBuffer: 1 << 30, env: { ...process.env, ...env } });
  if (r.error) throw new Error(`${cubitExe} did not run (${r.error.message}); build it with cargo build --release -p cubit-cli`);
  return { ok: r.status === 0, out: `${r.stdout}${r.stderr}`.trim() };
}

/** The last line of `cubit verify` on the world. */
export const verify = (world) => cubit(['verify', world]).out.split(/\r?\n/).pop();

/**
 * A fresh copy of a corpus world with its version's server, eula accepted,
 * in `<out>/<name>-<version>`, deleted when the gate passes; the server
 * listens on localhost only.
 */
export function prepare(out, name, version, port) {
  const meta = JSON.parse(readFileSync(path.join(corpus, 'worlds', version, 'corpus.json'), 'utf8'));
  const javaDir = path.join(corpus, 'java', String(meta.java));
  const java = path.join(javaDir, readdirSync(javaDir)[0], 'bin', process.platform === 'win32' ? 'java.exe' : 'java');
  const dir = scratch(path.join(out, `${name}-${version}`));
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const world = path.join(dir, 'world');
  cpSync(path.join(corpus, 'worlds', version), world, { recursive: true });
  rmSync(path.join(world, 'session.lock'), { force: true });
  cpSync(path.join(corpus, 'servers', version, 'server.jar'), path.join(dir, 'server.jar'));
  writeFileSync(path.join(dir, 'eula.txt'), 'eula=true\n');
  writeFileSync(
    path.join(dir, 'server.properties'),
    `level-name=world\nonline-mode=false\nserver-ip=127.0.0.1\nserver-port=${port}\nview-distance=4\nmax-tick-time=-1\nspawn-protection=0\n`,
  );
  const env = { CUBIT_STAGES: path.join(dir, 'stages'), CUBIT_BACKUPS: path.join(dir, 'backups') };
  return { dir, world, java, env, old113: version.startsWith('1.13') };
}

/** Keeps chunks of an area loaded; 1.13 has no forceload, and the gates work near its spawn. */
export const forceload = (version, [x1, z1, x2, z2]) => (version.startsWith('1.13') ? [] : [`forceload add ${x1} ${z1} ${x2} ${z2}`]);

/**
 * Starts the server on the prepared folder and sends `commands` once it is
 * up: the first four at 3 s (forceload and a marker), the rest at 9 s, when
 * forced chunks are loaded; then saves and stops. Resolves with its log,
 * also written to run.log. `args` go to the server before `nogui`, such as
 * `--forceUpgrade`, which rewrites every chunk in the server's version
 * before it starts.
 */
export function runServer(dir, java, commands, args = []) {
  return new Promise((resolve, reject) => {
    // 2 GB is not enough for the 1.20.6 server to upgrade a 1.19.4 world: its DataFixer runs out of memory.
    const heap = process.env.CUBIT_GATE_HEAP ?? '4G';
    const server = spawn(java, [`-Xmx${heap}`, '-jar', 'server.jar', ...args, 'nogui'], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
    let out = '';
    let started = false;
    const onData = (d) => {
      out += d;
      if (!started && /Done \(/.test(out)) {
        started = true;
        setTimeout(() => commands.slice(0, 4).forEach((c) => server.stdin.write(`${c}\n`)), 3000);
        // A number among them waits that many milliseconds: commands sent together run in one tick.
        let at = 9000;
        for (const c of commands.slice(4)) {
          if (typeof c === 'number') at += c;
          else setTimeout(() => server.stdin.write(`${c}\n`), at);
        }
        setTimeout(() => server.stdin.write('save-all flush\n'), at + 6000);
        setTimeout(() => server.stdin.write('stop\n'), at + 11000);
      }
    };
    server.stdout.on('data', onData);
    server.stderr.on('data', onData);
    const timer = setTimeout(() => server.kill(), 600000);
    server.on('exit', (code) => {
      clearTimeout(timer);
      writeFileSync(path.join(dir, 'run.log'), out);
      code === 0 ? resolve(out) : reject(new Error(`server exited ${code}; see ${path.join(dir, 'run.log')}`));
    });
  });
}

/**
 * Has the version's server upgrade the world in `<dir>/world` with
 * `--forceUpgrade` and ends it as it says it is done, before it ticks or
 * saves: what is on disk is its DataFixer's work alone. Resolves with its
 * log, also written to run.log.
 */
export async function upgradeOnly(dir, version, port) {
  const meta = JSON.parse(readFileSync(path.join(corpus, 'worlds', version, 'corpus.json'), 'utf8'));
  const javaDir = path.join(corpus, 'java', String(meta.java));
  const java = path.join(javaDir, readdirSync(javaDir)[0], 'bin', process.platform === 'win32' ? 'java.exe' : 'java');
  cpSync(path.join(corpus, 'servers', version, 'server.jar'), path.join(dir, 'server.jar'));
  writeFileSync(path.join(dir, 'eula.txt'), 'eula=true\n');
  writeFileSync(path.join(dir, 'server.properties'), `level-name=world\nonline-mode=false\nserver-ip=127.0.0.1\nserver-port=${port}\nview-distance=4\nmax-tick-time=-1\n`);
  const heap = process.env.CUBIT_GATE_HEAP ?? '4G';
  const log = await new Promise((resolve) => {
    const server = spawn(java, [`-Xmx${heap}`, '-jar', 'server.jar', '--forceUpgrade', 'nogui'], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
    let text = '';
    const onData = (d) => {
      text += d;
      if (/Done \(/.test(text)) server.kill();
    };
    server.stdout.on('data', onData);
    server.stderr.on('data', onData);
    // Half an hour; a world of a few hundred thousand chunks needs longer (CUBIT_GATE_UPGRADE_MINUTES).
    const minutes = Number(process.env.CUBIT_GATE_UPGRADE_MINUTES ?? 30);
    const timer = setTimeout(() => server.kill(), minutes * 60000);
    server.on('exit', () => {
      clearTimeout(timer);
      writeFileSync(path.join(dir, 'run.log'), text);
      resolve(text);
    });
  });
  if (!/Done \(/.test(log)) throw new Error(`the ${version} server did not finish the upgrade; see ${path.join(dir, 'run.log')}`);
  return log;
}

/**
 * The words the server said. Match the chat line itself: the server echoes
 * a command it cannot parse, so a word anywhere in the log proves nothing.
 */
export const saidIn = (log) => new Set([...log.matchAll(/\[Server\] (\S+)/g)].map((m) => m[1]));

/** The server's warnings and errors, apart from those any offline local server prints. */
export const problemsIn = (log) =>
  log.split(/\r?\n/).filter((l) => /\/(WARN|ERROR)\]/.test(l) && !/offline|OFFLINE|authenticate|hackers|online-mode|Ambiguity|Can't keep up/.test(l));

/** A check that a block is (or with `unless`, is not) there: [word, command]. */
export const blockIs = (word, [x, y, z], block, unless = false) => [word, `execute ${unless ? 'unless' : 'if'} block ${x} ${y} ${z} minecraft:${block} run say ${word}`];

/**
 * Prints how the checks came out and returns whether the gate passed:
 * every check answered and nothing warned, or with `negative` every check
 * that something is there unanswered (the `unless` ones hold either way).
 */
export function report({ expected, log, negative, extraOk = true }) {
  const said = saidIn(log);
  // A check that holds when something is not there, wherever its `unless` stands (after `positioned`, say).
  const positive = expected.filter(([, cmd]) => !/^execute\b.*\bunless\b/.test(cmd));
  const missing = expected.map(([w]) => w).filter((w) => !said.has(w));
  const problems = problemsIn(log);
  console.log(`  server: ${expected.length - missing.length}/${expected.length} answered${missing.length ? `; missing ${missing.join(' ')}` : ''}; ${problems.length} warnings or errors`);
  for (const l of problems.slice(0, 5)) console.log(`    ${l.trim().slice(0, 220)}`);
  const ok = negative ? positive.every(([w]) => !said.has(w)) && problems.length === 0 : missing.length === 0 && problems.length === 0 && extraOk;
  console.log(`  ${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'}`);
  return ok;
}

/** Runs `gate(version)` for each version and exits non-zero when one failed. */
export async function runGates(versions, gate) {
  const failed = [];
  for (const version of versions) {
    console.log(`== ${version}`);
    try {
      if (!(await gate(version))) failed.push(version);
    } catch (e) {
      console.log(`  error: ${e.message}`);
      failed.push(version);
    }
  }
  console.log(failed.length ? `Failed: ${failed.join(' ')}` : 'All passed.');
  process.exitCode = failed.length ? 1 : 0;
}
