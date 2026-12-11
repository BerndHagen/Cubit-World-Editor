// Bedrock's database, written by Cubit and read by the game: the gate for
// crates/cubit-leveldb.
//
// The Bedrock Dedicated Server in the corpus makes a world: ten ticking
// areas load about a thousand chunks, so the database has tables as well as
// a log. Cubit then reads it whole (every checksum), and in one write batch
// adds a ticking area named "cbt" (a copy of area a20 under a new key),
// deletes area a00, and puts a 100 KiB value, a record spread over four log
// blocks. The server, started on the world again, must list cbt and not
// a00; while it runs, Cubit must refuse to write. After the server stopped,
// having taken Cubit's log into its own files, Cubit reads the database
// again and finds the large value byte for byte. Last, the server starts
// while Cubit holds the database as it does when writing: it must open the
// world as usual, never repairing it.
//
// With --negative nothing is written: the checks that the server sees
// Cubit's changes must fail.
//
//   cargo build --release -p cubit-leveldb --examples
//   node tools/gate/bedrock-db.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync, copyFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { randomBytes, randomUUID } from 'node:crypto';

import { corpus, repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const servers = path.join(corpus, 'bedrock', 'servers');
const version = opt('--server', existsSync(servers) ? readdirSync(servers).sort().at(-1) : undefined);
if (!version) throw new Error(`No Bedrock server in ${servers}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const exe = (name) => path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? `${name}.exe` : name);
for (const e of ['keys', 'get', 'put', 'hold']) if (!existsSync(exe(e))) throw new Error(`Build the examples first: cargo build --release -p cubit-leveldb --examples (${e} missing)`);

// ----- The server, in a scratch folder of its own, its settings changed.
const dir = path.join(out, `bedrock-db-${version}`);
rmSync(dir, { recursive: true, force: true });
const link = (from, to) => {
  mkdirSync(to, { recursive: true });
  for (const e of readdirSync(from, { withFileTypes: true })) {
    if (e.name === 'bds.zip' || e.name === 'bds.zip.sha256' || e.name === 'worlds') continue;
    const a = path.join(from, e.name);
    const b = path.join(to, e.name);
    if (e.isDirectory()) link(a, b);
    // Large files the server only reads are linked; everything else is copied, so a file the server rewrites never changes the corpus.
    else if (statSync(a).size > 1024 * 1024) linkSync(a, b);
    else copyFileSync(a, b);
  }
};
link(path.join(servers, version), dir);
const props = path.join(dir, 'server.properties');
// Nobody joins: the allow list stays on and empty (the server refuses an allow list without Xbox sign-in, so
// online mode stays on), the server is not shown on the LAN, and its signaling binds to localhost. Bedrock has no
// setting to bind its game port to localhost only.
const set = {
  'level-name': 'gate',
  'level-seed': '12345',
  'server-port': '19232',
  'server-portv6': '19233',
  'allow-list': 'true',
  'online-mode': 'true',
  'enable-lan-visibility': 'false',
  'server-ip': '127.0.0.1',
  'content-log-file-enabled': 'false',
};
writeFileSync(
  props,
  readFileSync(props, 'utf8')
    .split(/\r?\n/)
    .map((l) => {
      const k = l.replace(/^#\s*/, '').split('=')[0];
      return k in set && l.includes('=') ? `${k}=${set[k]}` : l;
    })
    .join('\n'),
);
const db = path.join(dir, 'worlds', 'gate', 'db');

/** Starts the server; `send` types a command, `until` waits for a line, `stop` stops it and waits. */
function server() {
  const p = spawn(path.join(dir, process.platform === 'win32' ? 'bedrock_server.exe' : 'bedrock_server'), [], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
  let log = '';
  const waiters = [];
  const feed = (d) => {
    log += d;
    for (const w of [...waiters]) if (w.re.test(log.slice(w.from))) (waiters.splice(waiters.indexOf(w), 1), w.resolve());
  };
  p.stdout.on('data', feed);
  p.stderr.on('data', feed);
  let gone = null;
  const exited = new Promise((r) =>
    p.once('exit', (code) => {
      gone = code;
      for (const w of waiters.splice(0)) w.reject(new Error(`the server exited (${code}) before it said ${w.re}; it said:\n${log.slice(-2000)}`));
      r();
    }),
  );
  return {
    get log() {
      return log;
    },
    send: (c) => p.stdin.write(`${c}\n`),
    until: (re, ms = 120000, from = 0) =>
      new Promise((resolve, reject) => {
        if (re.test(log.slice(from))) return resolve();
        if (gone !== null) return reject(new Error(`the server exited (${gone}) before it said ${re}`));
        const timer = setTimeout(() => {
          waiters.splice(waiters.indexOf(w), 1);
          reject(new Error(`the server did not say ${re} in ${ms / 1000} s; it said:\n${log.slice(-2000)}`));
        }, ms);
        const done = (f) => (v) => (clearTimeout(timer), f(v));
        const w = { re, from, resolve: done(resolve), reject: done(reject) };
        waiters.push(w);
      }),
    stop: async () => {
      p.stdin.write('stop\n');
      const t = setTimeout(() => p.kill(), 60000);
      await exited;
      clearTimeout(t);
    },
  };
}

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const run = (name, ...args) => spawnSync(exe(name), args, { encoding: 'buffer' });
const text = (r) => `${r.stdout}${r.stderr}`;

// ----- 1. The server makes the world.
let s = server();
await s.until(/Server started/);
for (let i = 0; i < 5; i++) for (let j = 0; j < 2; j++) s.send(`tickingarea add ${i * 160} 0 ${j * 160} ${i * 160 + 150} 0 ${j * 160 + 150} a${i}${j} true`);
await s.until(/10\/10 ticking areas in use/);
await new Promise((r) => setTimeout(r, 45000));
await s.stop();
const tables = readdirSync(db).filter((f) => f.endsWith('.ldb'));
check('The server wrote tables and a log', tables.length > 0 && readdirSync(db).some((f) => f.endsWith('.log')), `${tables.length} tables`);

// ----- 2. Cubit reads it whole and writes one batch.
const listed = text(run('keys', db));
const keyCount = Number(/(\d+) keys/.exec(listed)?.[1] ?? 0);
check('Cubit reads the whole database, every checksum', keyCount > 5000, `${keyCount} keys`);
const names = text(run('keys', db, 'names')).split(/\r?\n/).filter((k) => k.startsWith('tickingarea_'));
const areas = new Map();
for (const key of names) {
  const v = run('get', db, key).stdout;
  const name = /Name\x03\x00(...)/.exec(v.toString('latin1'))?.[1];
  areas.set(name, { key, value: v });
}
check('Cubit finds the ten ticking areas by name', areas.size === 10 && areas.has('a00') && areas.has('a20'), [...areas.keys()].sort().join(' '));
const big = randomBytes(100 * 1024);
const bigFile = path.join(dir, 'big.bin');
writeFileSync(bigFile, big);
if (!negative) {
  const copy = Buffer.from(areas.get('a20').value);
  copy.write('cbt', copy.indexOf('a20', 0, 'latin1'), 'latin1');
  const copyFile = path.join(dir, 'cbt.bin');
  writeFileSync(copyFile, copy);
  const w = run('put', db, `tickingarea_${randomUUID()}=@${copyFile}`, `-${areas.get('a00').key}`, `cubit_big=@${bigFile}`);
  check('Cubit writes one batch: an area added, one deleted, a value over four log blocks', w.status === 0, text(w).trim());
}

// ----- 3. The server reads it.
s = server();
await s.until(/Server started/);
const busy = run('put', db, 'cubit_while_open=1');
check('Cubit refuses to write while the server has the world open', busy.status !== 0 && /open in the game/.test(text(busy)), text(busy).split(/\r?\n/).find((l) => /open in the game|panicked/.test(l)) ?? '');
const from = s.log.length;
s.send('tickingarea list');
await s.until(/ticking areas? in use|no ticking areas/i, 30000, from).catch(() => {});
await new Promise((r) => setTimeout(r, 1500));
const list = s.log.slice(from);
await s.stop();
const listedNames = new Set([...list.matchAll(/^\s*-\s*(\w+):/gm)].map((m) => m[1]));
check('The server lists the area Cubit added', listedNames.has('cbt'), [...listedNames].sort().join(' '));
check('The server no longer lists the area Cubit deleted', !listedNames.has('a00'));
const problems = s.log.split(/\r?\n/).filter((l) => /\b(ERROR|WARN)\b/.test(l) && !/allow ?list|Allow list|TELEMETRY|emit-server-telemetry/i.test(l));
check('The server reported no error about the world', !problems.some((l) => /ERROR|corrupt|LevelDB|db/i.test(l)), problems.slice(0, 3).join(' | '));

// ----- 4. Cubit reads what the server made of it.
const after = run('get', db, 'cubit_big');
check('After the server took Cubit\'s log in, the large value reads back byte for byte', after.status === 0 && Buffer.compare(after.stdout, big) === 0, `${after.stdout.length} bytes`);
const again = Number(/(\d+) keys/.exec(text(run('keys', db)))?.[1] ?? 0);
check('Cubit reads the whole database again', again > 5000, `${again} keys`);

// ----- 5. The server starts while Cubit holds the database.
const holder = spawn(exe('hold'), [db, '90'], { stdio: ['ignore', 'pipe', 'inherit'] });
await new Promise((resolve, reject) => {
  holder.stdout.once('data', resolve);
  holder.once('exit', (code) => reject(new Error(`hold exited with ${code}`)));
});
s = server();
await s.until(/Server started/);
await s.stop();
holder.kill();
check('A server started while Cubit holds the database opens it without repairing it', !/repair/i.test(s.log) && /Opening level/.test(s.log), s.log.split(/\r?\n/).find((l) => /repair|LevelDB/i.test(l)) ?? '');

const failed = results.filter((r) => !r.ok).length;
if (negative) {
  // Without Cubit's changes, the three checks that look for them must fail, and only those.
  const mustFail = ["The server lists the area Cubit added", 'The server no longer lists the area Cubit deleted', "After the server took Cubit's log in, the large value reads back byte for byte"];
  const wrong = results.filter((r) => mustFail.includes(r.name) === r.ok);
  console.log(wrong.length === 0 ? `NEGATIVE OK: the ${mustFail.length} checks of Cubit's changes failed without them` : `NEGATIVE WRONG: ${wrong.map((r) => r.name).join('; ')}`);
  process.exitCode = wrong.length === 0 ? 0 : 1;
} else {
  console.log(`${results.length - failed} of ${results.length} passed`);
  process.exitCode = failed === 0 ? 0 : 1;
}
if (!process.exitCode) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
