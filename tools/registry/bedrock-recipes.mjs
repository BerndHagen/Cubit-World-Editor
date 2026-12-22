// Writes which recipes of the two games are the same into
// crates/cubit-registry/data/bedrock-1.26.70.recipes.txt:
//
//   node tools/registry/bedrock-recipes.mjs [--server <version>]
//
// Bedrock's from the vanilla behavior packs of the Bedrock Dedicated Server,
// a newer pack's in place of an older one's of the same name; Java's from the
// newest client jar of the corpus. A recipe of one is that of the other where
// both are of a kind (crafted, smelted, cut, smithed), make the same item of as
// many things, and Java's takes everything Bedrock's names. Bedrock often has
// one for each wood or colour where Java has one for all.
//
// Each line: a Java recipe, a tab, and Bedrock's, apart by spaces.
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { brarchive } from './brarchive.mjs';
import { corpus, jarFiles, repo } from './lib.mjs';

const JAVA = '26.4.1';
const args = process.argv.slice(2);
const server = args.includes('--server') ? args[args.indexOf('--server') + 1] : '1.26.70.3';
const data = path.join(repo, 'crates', 'cubit-registry', 'data');
const full = (id) => (id.includes(':') ? id : `minecraft:${id}`);

/** Java's item by Bedrock's id and variant, as the table of stacks has them. */
const javaOf = new Map();
for (const line of readFileSync(path.join(data, 'bedrock-1.26.70.item-stacks.txt'), 'utf8').split(/\r?\n/)) {
  if (!line || line.startsWith('#')) continue;
  const [id, variant, java] = line.split('\t');
  if (java && java !== '-') javaOf.set(`${full(id)} ${variant}`, full(java));
}
/** The packs still use names of before Bedrock 1.20: each version's changes in turn, as crates/cubit-bedrock/src/old_items.rs has them. */
const upgrades = readFileSync(path.join(repo, 'crates', 'cubit-bedrock', 'data', 'item-upgrades.json'), 'utf8').split(/\r?\n/).filter(Boolean).map((l) => JSON.parse(l));
const named = (id, variant) => {
  let [now, kind] = [{ 'minecraft:muttonRaw': 'minecraft:mutton', 'minecraft:muttonCooked': 'minecraft:cooked_mutton' }[id] ?? id, variant];
  for (const { renamedIds = {}, remappedMetas = {} } of upgrades) {
    const own = remappedMetas[now]?.[kind];
    if (own) [now, kind] = [own, 0];
    else now = renamedIds[now] ?? now;
  }
  return javaOf.get(`${now} ${kind}`) ?? javaOf.get(`${now} 0`);
};
/** What a Bedrock recipe means by `minecraft:log:1`, `{item, data}` or the like: a Java item, `#tag`, or undefined. */
const bedrockItem = (what) => {
  if (what?.tag) return `#${full(what.tag)}`;
  const [, name, kind] = /^((?:[a-z_]+:)?[A-Za-z_0-9.]+?)(?::(-?\d+))?$/.exec(typeof what === 'string' ? what : (what?.item ?? '')) ?? [];
  if (!name) return undefined;
  const variant = Number(kind ?? (typeof what?.data === 'number' ? what.data : 0));
  // 32767 is any kind.
  const told = variant > 0 && variant < 32767;
  return (told ? undefined : javaOf.get(`${full(name)} 0`)) ?? named(full(name), told ? variant : 0) ?? javaOf.get(`${full(name)} ${variant}`);
};

const packs = path.join(corpus, 'bedrock', 'servers', server, 'behavior_packs');
const parts = (n) => (n.split('_')[1] ?? '0').split('.').map(Number);
const older = (a, b) => {
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
  return 0;
};
const bedrock = new Map();
for (const pack of readdirSync(packs).filter((n) => /^vanilla(_|$)/.test(n)).sort(older)) {
  const file = path.join(packs, pack, '__brarchive', 'recipes.brarchive');
  if (!existsSync(file)) continue;
  for (const text of brarchive(file).values()) {
    const json = JSON.parse(text.replace(/^\s*\/\/.*$/gm, ''));
    const kind = Object.keys(json).find((k) => k.startsWith('minecraft:recipe_'));
    bedrock.set(json[kind].description.identifier, { kind: kind.slice(17), ...json[kind] });
  }
}
const grid = (r) => r.pattern.join('').replaceAll(' ', '').split('').map((c) => r.key[c]);
const repeat = (list) => list.flatMap((i) => Array(i?.count ?? 1).fill(i));
const ours = [];
for (const [id, r] of bedrock) {
  const made = [r.result].flat()[0];
  const recipe = {
    shaped: () => ['craft', made, grid(r)],
    shapeless: () => [r.tags?.includes('stonecutter') ? 'cut' : 'craft', made, repeat(r.ingredients)],
    furnace: () => ['smelt', r.output, [r.input]],
    smithing_transform: () => ['smith', r.result, [r.template, r.base, r.addition]],
  }[r.kind]?.();
  if (!recipe) continue;
  const [kind, makes, of] = recipe;
  ours.push({ id, kind, makes: bedrockItem(makes), of: of.map(bedrockItem) });
}

// Java's, and the items of its tags.
const tags = new Map();
const recipes = new Map();
for (const [file, bytes] of jarFiles(path.join(corpus, 'clients', `${JAVA}.jar`), (n) => /^data\/minecraft\/(recipe|tags\/item)\/.+\.json$/.test(n))) {
  const [, kind, name] = /^data\/minecraft\/(recipe|tags\/item)\/(.+)\.json$/.exec(file);
  (kind === 'recipe' ? recipes : tags).set(`minecraft:${name}`, JSON.parse(bytes));
}
const members = (what) =>
  [what].flat().flatMap((w) => {
    const id = typeof w === 'string' ? w : (w?.item ?? w?.id ?? `#${w?.tag}`);
    return id.startsWith('#') ? [`#${full(id.slice(1))}`, ...members(tags.get(full(id.slice(1)))?.values ?? [])] : [full(id)];
  });
const KINDS = {
  crafting_shaped: (r) => ['craft', grid(r)],
  crafting_shapeless: (r) => ['craft', r.ingredients],
  crafting_transmute: (r) => ['craft', [r.input, r.material]],
  smelting: (r) => ['smelt', [r.ingredient]],
  blasting: (r) => ['smelt', [r.ingredient]],
  smoking: (r) => ['smelt', [r.ingredient]],
  campfire_cooking: (r) => ['smelt', [r.ingredient]],
  stonecutting: (r) => ['cut', [r.ingredient]],
  smithing_transform: (r) => ['smith', [r.template, r.base, r.addition]],
};
const lines = [];
const without = [];
const met = new Set();
for (const [id, r] of [...recipes].sort(([a], [b]) => (a < b ? -1 : 1))) {
  const made = typeof r.result === 'string' ? r.result : r.result?.id;
  const [kind, of] = KINDS[r.type.replace('minecraft:', '')]?.(r) ?? [];
  if (!kind || !made) continue;
  const takes = new Set(of.flatMap(members));
  const same = ours.filter(
    (b) => b.kind === kind && b.makes === full(made) && b.of.length === of.length && b.of.every((i) => i && (i.startsWith('#') || takes.has(i))),
  );
  same.forEach((b) => met.add(b.id));
  if (same.length) lines.push(`${id.slice(10)}\t${same.map((b) => b.id).sort().join(' ')}`);
  else without.push(id.slice(10));
}
const spaced = ours.filter((b) => /\s/.test(b.id));
if (spaced.length) throw new Error(`names with spaces: ${spaced.map((b) => b.id)}`);
if (args.includes('--show')) {
  console.log(`Java alone: ${without.join(' ')}\n\nBedrock alone: ${ours.filter((b) => !met.has(b.id)).map((b) => `${b.id}(${b.makes}<${[...new Set(b.of)]})`).join(' ')}`);
}
for (const sure of ['stick', 'torch', 'crafting_table', 'charcoal', 'white_dye', 'netherite_pickaxe_smithing']) {
  if (!lines.some((l) => l.startsWith(`${sure}\t`))) throw new Error(`no ${sure}; the packs were not read right`);
}
const out = path.join(data, 'bedrock-1.26.70.recipes.txt');
writeFileSync(
  out,
  [
    `# Java's recipes (${JAVA}) and the ones of Bedrock (${server}) that are the same:`,
    '# tools/registry/bedrock-recipes.mjs. "<java recipe> <bedrock recipes, by spaces>", tab separated.',
    ...lines,
    '',
  ].join('\n'),
);
console.log(`${lines.length} of ${lines.length + without.length} Java recipes, ${met.size} of ${ours.length} of Bedrock's -> ${path.relative(repo, out)}`);
