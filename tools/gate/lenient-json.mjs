// Lenient JSON gate: random texts, such as an old sign's `[Private]`, read by
// Cubit (`cubit_json::parse_lenient`) and by the Gson the 26.3 server ships,
// which must give the same value or both refuse.
//
//   node tools/gate/lenient-json.mjs [texts, 400000 unless told] [seed]
//
// Needs the corpus's Java 25 and tools/registry's unpacked 26.3 server.
import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import path from 'node:path';

import { corpus, repo } from './lib.mjs';

const count = Number(process.argv[2] ?? 400000);
let state = Number(process.argv[3] ?? 1) >>> 0;
/** mulberry32: a whole number below n. */
const below = (n) => {
  state = (state + 0x6d2b79f5) >>> 0;
  let t = state;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) % n;
};
const pick = (list) => list[below(list.length)];

const PARTS = ['[', ']', '{', '}', ',', ';', ':', '=', '=>', '>', '"', "'", ' ', '\t', '\n', '\r', '\f', '\\', '/', '//', '/*', '*/', '#', '-', '+', '.', '0', '1', '12', '-0', '1.5', '1e3', '1E+2', '007', '1.', '.5', '-', 'true', 'TRUE', 'false', 'nUll', 'null', 'tru', 'NaN', 'Private', 'amount', 'text', '§a', 'é', '😀', '\\n', '\\"', '\\u00e9', '\\ud83d\\ude00', '\\ud800', '\\x', '\\u12', '\ufeff', '\u00a0', '\u2028', ")]}'\n", '"a"', "'b'", '"text":', 'text:', '[x]', '{a:b}'];
const word = () => pick(['Private', 'Buy', 'lock your chest', '§aAppleloosa', '12', '-1.5', 'true', 'null', '"q"', "'s'", '"a\\"b"', '']);
const value = (depth) => {
  const kind = depth > 3 ? 0 : below(4);
  const space = () => pick(['', '', '', ' ', '\n', '/*c*/', '#c\n']);
  if (kind < 2) return space() + word() + space();
  const items = Array.from({ length: below(4) }, () => (kind === 2 ? '' : pick(['a', '"text"', "'b'", 'a']) + pick([':', ':', '=', '=>'])) + value(depth + 1));
  return space() + (kind === 2 ? '[' : '{') + items.join(pick([',', ',', ';'])) + (kind === 2 ? ']' : '}') + space();
};
const text = (n) => {
  if (n % 3 === 0) return Array.from({ length: 1 + below(8) }, () => pick(PARTS)).join('');
  if (n % 3 === 1) return `[${Array.from({ length: 1 + below(4) }, () => pick(PARTS)).join('')}]`;
  const s = value(0);
  // Now and then one character gone.
  if (below(4) || !s) return s;
  const chars = [...s];
  chars.splice(below(chars.length), 1);
  return chars.join('');
};
const deep = [254, 255, 256, 257].flatMap((n) => ['['.repeat(n) + ']'.repeat(n), '{a:'.repeat(n) + '1' + '}'.repeat(n)]);
const texts = [...deep, ...Array.from({ length: count }, (_, n) => text(n))];
const input = texts.map((t) => Buffer.from(t, 'utf8').toString('hex')).join('\n') + '\n';

const run = (exe, args) => {
  const r = spawnSync(exe, args, { input, encoding: 'utf8', maxBuffer: 1 << 30 });
  if (r.status !== 0) throw new Error(`${exe}: ${r.error?.message ?? r.stderr.slice(0, 2000)}`);
  return r.stdout.split(/\r?\n/);
};
const find = (dir, name) => path.join(dir, readdirSync(dir, { recursive: true }).map(String).find((f) => name.test(f)));
const exe = process.platform === 'win32' ? '.exe' : '';
const gson = find(path.join(corpus, 'registry-servers', '26.3', 'libraries'), /gson-[\d.]+\.jar$/);
const jdk = path.join(corpus, 'java', 'jdk');
const java = path.join(jdk, readdirSync(jdk)[0], 'bin', `java${exe}`);
const game = run(java, ['-Xss64m', '-cp', gson, path.join(repo, 'tools', 'gate', 'LenientJson.java')]);
const cubit = run(path.join(repo, 'target', 'release', 'examples', `lenient${exe}`), []);
let wrong = 0;
let taken = 0;
texts.forEach((t, i) => {
  if (game[i] !== 'refused') taken++;
  if (game[i] !== cubit[i] && ++wrong <= 15) console.log(`${JSON.stringify(t.slice(0, 120))}\n  game  ${game[i].slice(0, 120)}\n  Cubit ${cubit[i]?.slice(0, 120)}`);
});
console.log(`${texts.length} texts, ${taken} the game takes, ${wrong} read otherwise by Cubit: ${wrong ? 'FAIL' : 'PASS'}`);
process.exit(wrong || !taken ? 1 : 0);
