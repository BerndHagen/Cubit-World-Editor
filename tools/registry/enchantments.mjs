// Writes the enchantments of game versions into
// crates/cubit-registry/data/<data version>.enchantments.txt:
//
//   node tools/registry/enchantments.mjs <version>...
//
// For each enchantment: the highest level the game gives, its English name,
// the enchantments it cannot be combined with and the items it can be put
// on. Since 1.21 enchantments are data: the client jar's
// data/minecraft/enchantment/*.json, whose supported_items and
// exclusive_set name items, enchantments or tags, resolved through the
// jar's own tags (what the anvil and /enchant ask). Before 1.21 they are
// code, which java/cubit/tools/Enchantments.java asks. Two enchantments
// exclude each other when either names the other, as the game decides.
// Names are the client jar's English language file. Mappings exist from
// 1.14.4; a world of 1.13 uses the 1.14.4 table, as with the items.
//
// The version's client jar and corpus server must exist (tools/corpus/build.mjs).
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { compileTools, corpus, download, exe, jarEntries, jarEntry, jdk, repo, runGameTool, versionInfo } from './lib.mjs';

/** `minecraft:x` for `x`, as the game reads an id without its namespace. */
const full = (id) => (id.includes(':') ? id : `minecraft:${id}`);

/**
 * The game's own data in a client jar: its enchantments (since 1.21) and
 * tags, unpacked once; `resolve` reads an id, a #tag or a list of either
 * as the game's HolderSet codec does. Tag folders are singular since 1.21
 * ("item"), plural before ("items").
 */
function gameData(bin, client) {
  const work = mkdtempSync(path.join(os.tmpdir(), 'cubit-enchantments-'));
  const r = spawnSync(path.join(bin, exe('jar')), ['xf', client, 'data/minecraft/enchantment', 'data/minecraft/tags', 'data/minecraft/datapacks'], { cwd: work });
  if (r.status !== 0) throw new Error(`jar xf ${client} failed`);
  const data = path.join(work, 'data', 'minecraft');
  const read = (file) => JSON.parse(readFileSync(file, 'utf8'));
  const tagCache = new Map();
  const tag = (kind, id) => {
    const key = `${kind}:${id}`;
    if (tagCache.has(key)) return tagCache.get(key);
    const [ns, name] = full(id).split(':');
    if (ns !== 'minecraft') throw new Error(`tag ${id} is not the game's`);
    // The game's own tags, else those of its built-in experiment packs (update_1_21 in 1.20.5 and 1.20.6, which tags the mace's enchantments).
    const packs = existsSync(path.join(data, 'datapacks')) ? readdirSync(path.join(data, 'datapacks')).map((p) => path.join(data, 'datapacks', p, 'data', 'minecraft')) : [];
    const file = [data, ...packs].flatMap((root) => [kind, `${kind}s`].map((k) => path.join(root, 'tags', k, `${name}.json`))).find((f) => existsSync(f));
    if (!file) throw new Error(`no ${kind} tag ${id}`);
    const values = new Set();
    tagCache.set(key, values);
    for (const v of read(file).values) {
      const ref = typeof v === 'string' ? v : v.id;
      for (const x of resolve(kind, ref)) values.add(x);
    }
    return values;
  };
  const resolve = (kind, ref) => {
    if (Array.isArray(ref)) return ref.flatMap((r) => [...resolve(kind, r)]);
    return ref.startsWith('#') ? [...tag(kind, ref.slice(1))] : [full(ref)];
  };
  return { data, read, resolve, remove: () => rmSync(work, { recursive: true, force: true, maxRetries: 5 }) };
}

/**
 * The enchantments of a version whose jar holds them as data, as rows
 * `[id, max level, language key, exclusive ids, item ids]`.
 */
function dataEnchantments({ data, read, resolve }) {
  const dir = path.join(data, 'enchantment');
  return readdirSync(dir)
    .filter((f) => f.endsWith('.json'))
    .map((f) => {
      const def = read(path.join(dir, f));
      const id = `minecraft:${f.replace(/\.json$/, '')}`;
      const key = def.description?.translate;
      if (!key || !Number.isInteger(def.max_level)) throw new Error(`${id}: no name or max_level`);
      const exclusive = def.exclusive_set ? resolve('enchantment', def.exclusive_set) : [];
      return [id, def.max_level, key, exclusive, resolve('item', def.supported_items)];
    });
}

const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: enchantments.mjs <version>...');

const clean = (s) => String(s ?? '').replace(/[\t\r\n]+/g, ' ').trim();

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'enchantments');
try {
  for (const version of versions) {
    const info = await versionInfo(version);
    const client = path.join(corpus, 'clients', `${version}.jar`);
    await download(info.downloads.client.url, client, 'sha1', info.downloads.client.sha1);
    const asData = jarEntries(bin, client).some((e) => e.startsWith('data/minecraft/enchantment/'));
    const game = gameData(bin, client);
    let rows;
    try {
      if (asData) {
        rows = dataEnchantments(game);
      } else {
        const ran = await runGameTool(classes, version, 'Enchantments');
        rows = ran.stdout
          .split(/\r?\n/)
          .filter(Boolean)
          .map((line) => {
            const [id, max, key, exclusive, items] = line.split('\t');
            const list = (s) => (s ? s.split(',') : []);
            // 1.20.5 and 1.20.6 name the items by a tag of the jar.
            return [id, Number(max), key, list(exclusive), items.startsWith('#') ? game.resolve('item', items) : list(items)];
          });
      }
    } finally {
      game.remove();
    }
    const dataVersion = JSON.parse(jarEntry(bin, client, 'version.json')).world_version;
    if (!Number.isInteger(dataVersion)) throw new Error(`${version}: no world_version in version.json`);
    const lang = JSON.parse(jarEntry(bin, client, 'assets/minecraft/lang/en_us.json'));
    // The item table of the same version: every item an enchantment names must be one.
    const itemFile = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.items.txt`);
    if (!existsSync(itemFile)) throw new Error(`${version}: no items table ${path.relative(repo, itemFile)}; run items.mjs first`);
    const known = new Set(
      readFileSync(itemFile, 'utf8')
        .split(/\r?\n/)
        .filter((l) => l && !l.startsWith('#'))
        .map((l) => l.split('\t')[0]),
    );
    const ids = new Set(rows.map((r) => r[0]));
    // Exclusion goes both ways, as the game's areCompatible asks both.
    const exclusive = new Map(rows.map(([id]) => [id, new Set()]));
    for (const [id, , , ex] of rows) {
      for (const other of ex) {
        if (other === id) continue;
        if (!ids.has(other)) throw new Error(`${version}: ${id} excludes ${other}, which is not an enchantment`);
        exclusive.get(id).add(other);
        exclusive.get(other).add(id);
      }
    }
    // One line per distinct set of items, which many enchantments share.
    const sets = [];
    const setIndex = new Map();
    const enchantments = rows
      .map(([id, max, key, , items]) => {
        const unknown = items.filter((i) => !known.has(i));
        if (unknown.length > 0) throw new Error(`${version}: ${id} names items the item table lacks: ${unknown.join(', ')}`);
        const list = [...new Set(items)].sort().join(',');
        if (!setIndex.has(list)) {
          setIndex.set(list, sets.length);
          sets.push(list);
        }
        if (!Number.isInteger(max) || max < 1 || max > 255) throw new Error(`${version}: ${id} max level ${max}`);
        return { id, max, name: clean(lang[key]), set: setIndex.get(list), exclusive: [...exclusive.get(id)].sort().join(',') };
      })
      .sort((a, b) => a.id.localeCompare(b.id));
    if (enchantments.length < 25) throw new Error(`${version}: only ${enchantments.length} enchantments`);
    const unnamed = enchantments.filter((e) => !e.name).map((e) => e.id);
    if (unnamed.length > 0) throw new Error(`${version}: no name for ${unnamed.join(', ')}`);
    const sharpness = enchantments.find((e) => e.id === 'minecraft:sharpness');
    if (sharpness?.max !== 5 || !sets[sharpness.set].split(',').includes('minecraft:diamond_sword') || !sharpness.exclusive.includes('minecraft:smite')) {
      throw new Error(`${version}: sharpness is not as the game has it`);
    }
    const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.enchantments.txt`);
    writeFileSync(
      out,
      [
        `# The enchantments of ${version} (data version ${dataVersion}), from ${asData ? "the game's data" : "the game's code"} and its`,
        '# English language file: tools/registry/enchantments.mjs. Tab separated: "set <n> <items>" for',
        '# each set of items, then "<id> <max level> <name> <set of the items it goes on> <excluded>",',
        '# lists comma separated.',
        ...sets.map((s, i) => ['set', i, s].join('\t')),
        ...enchantments.map((e) => [e.id, e.max, e.name, e.set, e.exclusive].join('\t')),
        '',
      ].join('\n'),
    );
    console.log(`${version}: ${enchantments.length} enchantments, ${sets.length} item sets -> ${path.relative(repo, out)}`);
  }
} finally {
  remove();
}
