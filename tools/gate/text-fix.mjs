// Text upgrade gate: lines of signs and written books of random texts, from
// several older versions, brought into 26.3's form by Cubit and by the
// DataFixer in the 26.3 server's own jar, which must give the same. No
// server runs: some ten thousand take under a minute.
//
//   node tools/gate/text-fix.mjs [of each kind, 1500 unless told] [seed]
//
// Two forms of one text count as the same, as the game reads them so:
// {text: "a"} and "a", and in a list {"": "a"}. So do a tag with its default
// (an original book, a sign's side without words) and none, and the lines of
// before 1.20 the DataFixer leaves beside the new ones.
//
// Where Cubit keeps on purpose what the DataFixer loses:
// - A bare number or truth value in a list (a sign's `[26]`), which 1.21.5
//   drops or leaves in a form 26.3 refuses, is the word of it, as it was
//   shown before. The game gets the same text with the number in quotes.
// - A list with an empty place (`[a,]`), which no version could show, stays
//   the line as it stood; the DataFixer makes it the words `["a",null]`.
// - A click or hover within `with` or within a hover it leaves in the old
//   form, which nothing reads.
// Of the last two there are none in the texts here.
//
// Needs the corpus's Java 25 and tools/registry's unpacked 26.3 server.
import { spawn } from 'node:child_process';
import { readdirSync } from 'node:fs';
import path from 'node:path';

import { corpus, repo } from './lib.mjs';

const count = Number(process.argv[2] ?? 1500);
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
const quote = (s) => `"${s.replace(/[\\"]/g, '\\$&')}"`;

// Stands before a bare number in a list; see `add`.
const BARE = '\u0001';
const NUMBERS = ['12', '1.5', 'true', '300', '70000', '5.00', '1e2', '-3'];
const WORDS = ['Private', 'Buy', 'Buy it', 'lock your chest', '§aAppleloosa', '12', '26', '-1.5', '300', '70000', '3000000000', '1e2', '007', 'true', 'null', 'é', '😀', "Steve's", '=', ''];
const line = () => pick([
  () => pick(WORDS),
  () => `[${Array.from({ length: below(4) }, () => (below(3) ? pick(['Private', 'Buy', '§aApple', '007', '😀', "Steve's"]) : BARE + pick(NUMBERS))).join(pick([',', ', ', ';']))}]`,
  () => `[${pick(['Buy it', '=', 'a}'])}]`,
  () => `[${pick(WORDS)}`,
  () => `"${pick(WORDS)}"`,
  () => `{${pick(WORDS)}}`,
  () => component(0),
])();
const color = () => pick(['red', 'gold', '#ff0000']);
/** A text component as JSON. */
function component(depth, events = true) {
  const inner = () => (depth > 2 ? JSON.stringify(pick(WORDS)) : pick([component, component, () => JSON.stringify(pick(WORDS))])(depth + 1, events));
  const list = () => `[${Array.from({ length: below(4) }, () => (below(5) ? inner() : BARE + pick(NUMBERS))).join(',')}]`;
  if (below(6) === 0) return list();
  const fields = [pick([`"text":${JSON.stringify(pick(WORDS))}`, `"text":${JSON.stringify(pick(WORDS))}`, '"translate":"block.minecraft.stone"', '"keybind":"key.jump"', '"score":{"name":"@p","objective":"kills"}'])];
  if (below(3) === 0) fields.push(`"color":"${color()}"`);
  if (below(4) === 0) fields.push(`"${pick(['bold', 'italic', 'underlined'])}":${pick(['true', 'false'])}`);
  if (below(4) === 0) fields.push(`"extra":${list()}`);
  if (below(6) === 0) fields.push(`"with":[${Array.from({ length: below(3) }, () => (below(4) ? component(depth + 1, false) : BARE + pick(NUMBERS)))}]`);
  if (!events) return `{${fields.join(',')}}`;
  if (below(8) === 0) fields.push(`"clickEvent":{"action":"${pick(['run_command', 'suggest_command', 'open_url', 'change_page', 'copy_to_clipboard'])}","value":"${pick(['/say hi', 'https://example.org', 'HTTP://a.b/%20?q=é#x', 'http://a b', 'https://x/%2', 'ftp://a', '§a', '2', '0'])}"}`);
  if (below(12) === 0) fields.push(`"hoverEvent":{"action":"show_item","contents":{"id":"minecraft:stone","count":${pick([1, 5, 64])}}}`);
  else if (below(12) === 0) fields.push(`"hoverEvent":{"action":"show_entity","contents":{"type":"minecraft:pig","id":"f81d4fae-7dec-11d0-a765-00a0c91e6bf6","name":${component(depth + 1, false)}}}`);
  else if (below(12) === 0) fields.push(`"hoverEvent":{"action":"${pick(['show_item', 'show_entity', 'show_achievement'])}","value":${pick([JSON.stringify('{id:"minecraft:stone",Count:1b,tag:{display:{Name:"é\\n"}}}'), '{"text":"{id:\\"minecraft:pig\\"}","color":"red"}', '"achievement.openInventory"'])}}`);
  else if (below(8) === 0) fields.push(`"hoverEvent":{"action":"show_text","${pick(['contents', 'value'])}":${component(depth + 1, false)}}`);
  return `{${fields.join(',')}}`;
}

const cases = [];
const add = (kind, version, snbt) => {
  // A quote within the SNBT's own quotes.
  const quoted = snbt.replace(new RegExp(`${BARE}([-+.\\w]+)`, 'g'), '\\"$1\\"');
  cases.push([kind, version, snbt.replaceAll(BARE, ''), quoted]);
};
for (let n = 0; n < count; n++) {
  // A sign of before 1.9 (no data version), of 1.12.2, of 1.13.2 and of 1.20.4.
  const lines = () => Array.from({ length: 4 }, line).map(quote);
  const texts = () => Array.from({ length: 4 }, () => component(0)).map(quote);
  add('block_entity', -1, `{id:"Sign",${lines().map((l, i) => `Text${i + 1}:${l}`).join(',')}}`);
  const later = pick([1343, 1631]);
  add('block_entity', later, `{id:"minecraft:sign",${texts().map((l, i) => `Text${i + 1}:${l}`).join(',')}}`);
  add('block_entity', 3700, `{id:"minecraft:sign",is_waxed:0b,front_text:{messages:[${texts()}],color:"black",has_glowing_text:0b},back_text:{messages:[${texts()}],color:"red",has_glowing_text:1b}}`);
  // A written book, whole, in parts, or with nothing in it.
  const version = pick([-1, 1343, 1631, 3700]);
  const page = version < 100 ? line : () => component(0);
  const tag = [];
  if (below(4)) tag.push(`pages:[${Array.from({ length: below(4) }, page).map(quote)}]`);
  if (below(3)) tag.push(`title:${quote(pick(WORDS))}`);
  if (below(3)) tag.push('author:"Steve"');
  if (below(3) === 0) tag.push(`generation:${below(4)}`);
  if (below(3) === 0) tag.push(`resolved:${below(2)}b`);
  if (version === 3700 && below(4) === 0) tag.push(`filtered_title:${quote(pick(WORDS))}`);
  if (version === 3700 && below(4) === 0) tag.push(`filtered_pages:{"${below(3)}":${quote(component(0))}}`);
  const body = below(6) ? `,tag:{${tag}}` : '';
  add('item', version, `{id:${version < 100 ? '387s' : '"minecraft:written_book"'},Count:1b${version < 1451 ? ',Damage:0s' : ''}${body}}`);
  if (n % 4 === 0) add('item', version, `{id:${version < 100 ? '386s' : '"minecraft:writable_book"'},Count:1b${version < 1451 ? ',Damage:0s' : ''}${below(4) ? `,tag:{pages:[${Array.from({ length: below(4) }, () => quote(pick(WORDS)))}]}` : ''}}`);
}
const input = (which) => cases.map((c) => `${c[0]} ${c[1]} ${Buffer.from(c[which], 'utf8').toString('hex')}`).join('\n') + '\n';

const run = (exe, args, lines) => new Promise((done, fail) => {
  const p = spawn(exe, args, { cwd: path.join(repo, 'target') });
  let [out, err] = ['', ''];
  p.stdout.setEncoding('utf8').on('data', (d) => (out += d));
  p.stderr.setEncoding('utf8').on('data', (d) => (err = (err + d).slice(-3000)));
  p.on('error', fail).on('exit', (code) => (code === 0 ? null : fail(new Error(`${exe} ended with ${code}: ${err}`))));
  p.stdout.on('end', () => done(out.split(/\r?\n/)));
  p.stdin.end(lines);
});
const exe = process.platform === 'win32' ? '.exe' : '';
const server = path.join(corpus, 'registry-servers', '26.3');
const jars = readdirSync(path.join(server, 'libraries'), { recursive: true }).map(String).filter((f) => f.endsWith('.jar')).map((f) => path.join(server, 'libraries', f));
const jdk = path.join(corpus, 'java', 'jdk');
const java = path.join(jdk, readdirSync(jdk)[0], 'bin', `java${exe}`);
const classpath = [path.join(server, 'versions', '26.3', 'server-26.3.jar'), ...jars].join(path.delimiter);
const [game, cubit] = await Promise.all([
  run(java, ['-cp', classpath, path.join(repo, 'tools', 'gate', 'DataFix.java')], input(3)),
  run(path.join(repo, 'target', 'release', 'examples', `fix${exe}`), [], input(2)),
]);

const STRING = '"(?:[^"\\\\]|\\\\u\\{[0-9a-f]+\\})*"';
const WORDY = new RegExp(`\\{"(?:text)?":(${STRING}),\\}`, 'g');
const LEFT = new RegExp(`"Text[1-4]":${STRING},|"generation":INT0,|"resolved":BYTE0b,`, 'g');
/** `{"": x}`, what a saved list of several kinds holds for x, as x. */
const unwrap = (s) => {
  const out = [];
  const open = [];
  const parts = s.match(new RegExp(`\\{"":|${STRING}|[{},]|[^{},"]+`, 'g')) ?? [];
  for (let i = 0; i < parts.length; i++) {
    const p = parts[i];
    if (p === '{"":') open.push(true);
    else if (p === '{') { open.push(false); out.push(p); }
    else if (p === '}') { if (!open.pop()) out.push(p); }
    else if (p === ',' && parts[i + 1] === '}' && open.at(-1)) continue;
    else out.push(p);
  }
  return out.join('');
};
/** Data in its one form. */
const plain = (s) => unwrap(s.replace(LEFT, '')).replace(WORDY, '$1');
const kinds = new Map();
cases.forEach(([kind, version, snbt], i) => {
  const name = `${kind === 'item' ? 'book' : 'sign'} of ${version}`;
  const k = kinds.get(name) ?? { all: 0, taken: 0, wrong: 0 };
  kinds.set(name, k);
  k.all++;
  if (game[i] !== 'refused') k.taken++;
  if (game[i] === 'refused' || plain(game[i]) === plain(cubit[i] ?? '')) return;
  if (++k.wrong <= Number(process.env.SHOW ?? 3)) console.log(`${name}: ${snbt}\n  game  ${plain(game[i])}\n  Cubit ${plain(cubit[i] ?? '')}`);
});
let ok = true;
for (const [name, k] of [...kinds].sort()) {
  console.log(`${name}: ${k.all}, ${k.taken} the game upgrades, ${k.wrong} otherwise in Cubit`);
  ok &&= k.wrong === 0 && k.taken > 0;
}
console.log(ok ? 'PASS' : 'FAIL');
process.exit(ok ? 0 : 1);
