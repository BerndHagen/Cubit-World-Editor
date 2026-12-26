// Writes Bedrock's items as the game has them, for showing and changing what
// players carry:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.item-stacks.txt
//     One line per item stack Cubit can put in a slot, tab-separated:
//     the Bedrock id, its variant (the stack's `Damage`), the Java item it
//     is read and chosen as (`-` for an item Java has not), the most a
//     stack holds, the wear the item takes before it breaks (0 for none),
//     the enchantments it takes (Bedrock's names, `-` for none), its
//     English name for an item Java has not (`-` otherwise: Java's name is
//     shown), and the stack as the game stores a new one, in Cubit's
//     notation, without its `Slot` and `Count`.
//   crates/cubit-registry/data/bedrock-<bedrock version>.enchantment-clashes.txt
//     Two enchantments per line that the game does not put on one item.
//
// Which Java item each Bedrock item is comes from GeyserMC's mappings (MIT,
// pinned like the block mappings of tools/registry/bedrock.mjs). Their
// variant numbers are left over from before Bedrock gave most items ids of
// their own, so only the variants that tell apart Java items sharing one
// Bedrock id (a bed's or a banner's colour) are taken from them, and the
// game is made to show it keeps them. A Java item the mappings give a
// Bedrock item that another Java item already is (a debug stick, given as
// a stick) is not one Bedrock has, and is left out.
//
// Everything else is the game's: the server makes a world with the
// behavior pack of the gates (scriptProbe in tools/gate/bedrock.mjs). Its
// script lists every item type (ItemTypes) with a new stack's size limit,
// durability and name key, and which enchantments each takes
// (canAddEnchantment) and which exclude each other; puts a new stack of
// every item type into barrels; `replaceitem` puts each colour variant in
// too, and the game names each colour. When the server has saved and
// stopped, Cubit reads the barrels (`cubit block-at`): each stack as the
// game stored it. English names are the vanilla resource pack's.
//
//   cargo build --release -p cubit-cli
//   node tools/registry/bedrock-items.mjs [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { blockInfo, loaded, prepare, scriptProbe, server, serverVersion } from '../gate/bedrock.mjs';
import { corpus, repo } from '../gate/lib.mjs';

const BEDROCK = '1.26.70';
const COMMIT = 'cf670a09c538424ed3fa6f80cdf5f27d2f29d5a7';
const ITEMS_SHA = 'f3abd216ba30269595532f4aaa9aaa0c27df4bacab1146892bbfcfc1e1fb4454';
const argv = process.argv.slice(2);
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
if (!version.startsWith(BEDROCK)) throw new Error(`The table is for Bedrock ${BEDROCK}; the server is ${version}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

// ----- GeyserMC's item mappings: Java item -> Bedrock id and variant.
const url = `https://raw.githubusercontent.com/GeyserMC/mappings/${COMMIT}/items.json`;
const res = await fetch(url);
if (!res.ok) throw new Error(`${url}: ${res.status}`);
const bytes = Buffer.from(await res.arrayBuffer());
const sha = createHash('sha256').update(bytes).digest('hex');
if (sha !== ITEMS_SHA) throw new Error(`items.json: SHA-256 ${sha}, expected ${ITEMS_SHA}`);
const geyser = JSON.parse(bytes.toString('utf8'));
/** Bedrock ids several Java items share with different variants: there the variant tells them apart. */
const variantsOf = new Map();
for (const v of Object.values(geyser)) {
  const set = variantsOf.get(v.bedrock_identifier) ?? new Set();
  set.add(v.bedrock_data ?? 0);
  variantsOf.set(v.bedrock_identifier, set);
}
const variantMatters = (id) => (variantsOf.get(id)?.size ?? 0) > 1;
/** Each Bedrock item (id and variant) and the Java items mapped to it. */
const javaOf = new Map();
for (const [java, v] of Object.entries(geyser)) {
  const key = `${v.bedrock_identifier}|${variantMatters(v.bedrock_identifier) ? (v.bedrock_data ?? 0) : 0}`;
  javaOf.set(key, [...(javaOf.get(key) ?? []), java]);
}
/** The one Java item a Bedrock item is: the only one mapped to it, else the one of its own id. */
const javaFor = (key) => {
  const list = javaOf.get(key) ?? [];
  if (list.length === 1) return list[0];
  return list.find((j) => j === key.split('|')[0]) ?? null;
};

// ----- The game.
const { dir, world } = prepare(out, 'bedrock-items', version);
scriptProbe(dir, world);
const s = server(dir);
await s.until(/Server started/);
await s.command('tickingarea add 0 0 0 31 0 31 work true');
await loaded(s, [[0, 0, 31, 31]]);
const [x0, y, z0, width] = [0, 151, 0, 16];
await s.command('fill 0 150 0 31 150 31 stone', 15000);
await s.command('fill 0 151 0 31 160 31 air', 15000);
const collect = async (event, arg, line, done) => {
  const from = s.log.length;
  s.send(`scriptevent ${event} ${arg}`);
  await s.until(done, 10 * 60000, from);
  return s.log
    .slice(from)
    .split(/\r?\n/)
    .filter((l) => l.includes(line))
    .map((l) => l.slice(l.indexOf(line) + line.length));
};
const types = (await collect('cubit:item-types', 't', 'CUBIT itemtype t ', /CUBIT itemtypes t \d+/)).map((l) => JSON.parse(l));
console.log(`      ${types.length} item types, ${types.filter((t) => t.error).length} without a stack`);
const barrelsNeeded = Math.ceil(types.length / 27) + 2;
for (let b = 0; b < barrelsNeeded; b++) await s.command(`setblock ${x0 + (b % width)} ${y} ${z0 + Math.floor(b / width)} barrel`);
const placed = (await collect('cubit:item-barrels', `${x0} ${y} ${z0} ${width}`, 'CUBIT barrel-item ', /CUBIT barrel-items \d+/)).map((l) => JSON.parse(l));
const takes = new Map(
  (await collect('cubit:enchant-items', 'e', 'CUBIT takes e ', /CUBIT enchant-items e done/)).map((l) => {
    const [id, list] = l.trim().split(' ');
    return [id, list ? list.split(',') : []];
  }),
);
const clashes = (await collect('cubit:enchant-items', 'x', 'CUBIT excl x ', /CUBIT enchant-items x done/)).map((l) => l.trim().split(' ').slice(0, 2));
// The colour variants, by command, after the stacks of every type.
let k = placed.filter((p) => p.k !== null).length;
const variants = [];
for (const [id, set] of variantsOf) {
  if (set.size < 2) continue;
  for (const data of [...set].sort((a, b) => a - b)) {
    if (data === 0) continue;
    const b = Math.floor(k / 27);
    const at = [x0 + (b % width), y, z0 + Math.floor(b / width)];
    if (b >= barrelsNeeded) await s.command(`setblock ${at.join(' ')} barrel`);
    const answer = await s.command(`replaceitem block ${at.join(' ')} slot.container ${k % 27} ${id} 1 ${data}`);
    if (!/replaced|placed|success/i.test(answer)) throw new Error(`the game did not put ${id} ${data} into a barrel: ${answer}`);
    variants.push({ k, id, data, at });
    k++;
  }
}
// The game names each variant: its name key tells the colour apart.
const keyOf = new Map();
for (const v of variants) {
  const info = await blockInfo(s, v.at);
  keyOf.set(`${v.id}|${v.data}`, info.keys?.[v.k % 27] ?? null);
}
await s.stop();

// ----- What the game stored.
/** The top-level entries of a compound or list in Cubit's notation, as text. */
function entries(text) {
  const inner = text.trim().slice(1, -1);
  const parts = [];
  let depth = 0;
  let quote = null;
  let start = 0;
  for (let i = 0; i < inner.length; i++) {
    const c = inner[i];
    if (quote) {
      if (c === '\\') i++;
      else if (c === quote) quote = null;
    } else if (c === '"' || c === "'") quote = c;
    else if (c === '{' || c === '[') depth++;
    else if (c === '}' || c === ']') depth--;
    else if (c === ',' && depth === 0) {
      parts.push(inner.slice(start, i).trim());
      start = i + 1;
    }
  }
  if (inner.slice(start).trim()) parts.push(inner.slice(start).trim());
  return parts;
}
const keyName = (entry) => entry.slice(0, entry.indexOf(':')).replace(/^"|"$/g, '');
const valueOf = (entry) => entry.slice(entry.indexOf(':') + 1).trim();
const stored = new Map();
for (let b = 0; b * 27 < k; b++) {
  const at = [x0 + (b % width), y, z0 + Math.floor(b / width)];
  const r = spawnSync(cubitExe, ['block-at', world, ...at.map(String)], { encoding: 'utf8' });
  const data = /Its data\s+(.*)/.exec(r.stdout)?.[1];
  if (!data) throw new Error(`Cubit read no data of the barrel at ${at.join(' ')}: ${r.stdout}${r.stderr}`);
  const items = entries(data).find((e) => keyName(e) === 'Items');
  for (const item of items ? entries(valueOf(items)) : []) {
    const fields = entries(item);
    const slot = Number(/^(\d+)b$/.exec(valueOf(fields.find((f) => keyName(f) === 'Slot')))[1]);
    stored.set(b * 27 + slot, fields);
  }
}

// ----- The table.
const lang = new Map(
  readFileSync(path.join(corpus, 'bedrock', 'servers', version, 'resource_packs', 'vanilla', 'texts', 'en_US.lang'), 'utf8')
    .split(/\r?\n/)
    .map((l) => l.replace(/\t*#.*$/, ''))
    .filter((l) => l.includes('='))
    .map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1).trim()]),
);
const typeOf = new Map(types.map((t) => [t.id, t]));
const rows = [];
const problems = [];
const row = (id, data, kSlot, key) => {
  const t = typeOf.get(id);
  const fields = stored.get(kSlot);
  if (!fields) return problems.push(`${id} ${data}: no stack stored in barrel slot ${kSlot}`);
  const name = valueOf(fields.find((f) => keyName(f) === 'Name') ?? 'Name: ""').replace(/^"|"$/g, '');
  const damage = Number(/^(-?\d+)s$/.exec(valueOf(fields.find((f) => keyName(f) === 'Damage') ?? 'Damage: 0s'))?.[1]);
  if (name !== id) return problems.push(`${id} ${data}: the game stored ${name}`);
  if (damage !== data) return problems.push(`${id} ${data}: the game stored variant ${damage}`);
  const java = javaFor(`${id}|${data}`);
  const fresh = `{${fields.filter((f) => !['Slot', 'Count'].includes(keyName(f))).join(', ')}}`;
  const english = java ? '-' : (lang.get(key ?? t.key) ?? lang.get(`${key ?? t.key}.name`) ?? null);
  if (!java && !english) problems.push(`${id}: no Java item and no English name for ${key ?? t.key}`);
  rows.push([id, data, java ?? '-', t.max, t.durability ?? 0, (takes.get(id) ?? []).join(',') || '-', english ?? '-', fresh]);
};
for (const p of placed) if (p.k !== null) row(p.id, 0, p.k, null);
for (const v of variants) row(v.id, v.data, v.k, keyOf.get(`${v.id}|${v.data}`));
// Each colour named apart: as many name keys as variants.
for (const [id, set] of variantsOf) {
  if (set.size < 2) continue;
  const keys = new Set([...set].map((d) => (d === 0 ? typeOf.get(id)?.key : keyOf.get(`${id}|${d}`))));
  if (keys.size !== set.size) problems.push(`${id}: ${set.size} variants, the game names ${keys.size} apart`);
}
// No Java item Bedrock has is left without a row, and no row is a Java item twice.
const javaRows = new Map();
for (const r of rows) if (r[2] !== '-') javaRows.set(r[2], [...(javaRows.get(r[2]) ?? []), `${r[0]} ${r[1]}`]);
for (const [java, list] of javaRows) if (list.length > 1) problems.push(`${java} is ${list.join(' and ')}`);
const missing = Object.keys(geyser).filter((j) => !javaRows.has(j) && typeOf.has(geyser[j].bedrock_identifier) && javaFor(`${geyser[j].bedrock_identifier}|${variantMatters(geyser[j].bedrock_identifier) ? (geyser[j].bedrock_data ?? 0) : 0}`) === j);
if (missing.length) problems.push(`Java items Bedrock has without a row: ${missing.join(', ')}`);
// A Bedrock-only id must not be a Java item's id: it would be read as that item.
for (const r of rows) if (r[2] === '-' && geyser[r[0]]) problems.push(`${r[0]} is a Java item's id, and Bedrock's ${r[0]} is not that item`);
if (problems.length) throw new Error(`${problems.length} problems:\n${problems.join('\n')}`);

// Names the game gives several items Java has not (Light, for each of the sixteen light blocks) are told apart.
for (const r of rows) {
  if (r[6] === '-' || rows.filter((o) => o[6] === r[6]).length < 2) continue;
  const n = /_(\d+)$/.exec(r[0]);
  r[6] = n ? `${r[6]} ${n[1]}` : `${r[6]} (${r[0].replace('minecraft:', '')})`;
}
rows.sort((a, b) => (a[0] === b[0] ? a[1] - b[1] : a[0] < b[0] ? -1 : 1));
const notInBedrock = Object.keys(geyser).filter((j) => !javaRows.has(j)).sort();
const header = [
  `# Bedrock ${version}: every item stack Cubit can put in a slot. Written by tools/registry/bedrock-items.mjs from what the game stored.`,
  '# bedrock id, variant, Java item (- none), most in a stack, wear before it breaks, enchantments it takes, English name for one Java has not, a new stack as stored without Slot and Count',
  `# Java items Bedrock has not (${notInBedrock.length}): ${notInBedrock.join(' ')}`,
];
const file = path.join(repo, 'crates', 'cubit-registry', 'data', `bedrock-${BEDROCK}.item-stacks.txt`);
writeFileSync(file, `${[...header, ...rows.map((r) => r.join('\t'))].join('\n')}\n`);
const clashFile = path.join(repo, 'crates', 'cubit-registry', 'data', `bedrock-${BEDROCK}.enchantment-clashes.txt`);
writeFileSync(
  clashFile,
  `${[`# Bedrock ${version}: enchantments the game does not put on one item together. Written by tools/registry/bedrock-items.mjs.`, ...clashes.map((c) => c.join(' ')).sort()].join('\n')}\n`,
);
console.log(`${rows.length} items (${rows.filter((r) => r[2] === '-').length} Java has not), ${notInBedrock.length} Java items Bedrock has not, ${clashes.length} clashing pairs`);
console.log(`${path.relative(repo, file)}, ${path.relative(repo, clashFile)}`);
