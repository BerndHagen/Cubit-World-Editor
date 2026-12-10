// Writes the items of game versions into
// crates/cubit-registry/data/<data version>.items.txt:
//
//   node tools/registry/items.mjs <version>...
//
// Which items there are, how many a stack of each holds and how much damage
// it takes before it breaks: since 1.20.5 each item's max_stack_size and
// max_damage components, which the game's data generator
// reports (`--reports`: items.json, since 26.1 one file per item under
// components/item, with the item_name component too); its components are
// bound only when the game loads its data, so a stack cannot be made
// outside it. Before 1.20.5 the item's own size and durability, which
// java/cubit/tools/Items.java asks the game's code for. Names are the
// client jar's English language file. Since 1.20.5 the game drops a stack
// larger than its size when it loads a player, so Cubit never writes one.
// Mappings exist from 1.14.4; 1.13.2 has none, so a world of 1.13 uses the
// 1.14.4 table.
//
// The version's client jar and corpus server must exist (tools/corpus/build.mjs).
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { compileTools, corpus, jarEntry, jdk, repo, runGameTool } from './lib.mjs';

/** The game's data reports for a version, made once by its server's data generator and kept in the corpus. */
function reports(version) {
  const dir = path.join(corpus, 'reports', version);
  if (!existsSync(path.join(dir, 'reports', 'registries.json'))) {
    const meta = JSON.parse(readFileSync(path.join(corpus, 'worlds', version, 'corpus.json'), 'utf8'));
    const javaDir = path.join(corpus, 'java', String(meta.java));
    const java = path.join(javaDir, readdirSync(javaDir)[0], 'bin', process.platform === 'win32' ? 'java.exe' : 'java');
    mkdirSync(dir, { recursive: true });
    const jar = path.join(corpus, 'servers', version, 'server.jar');
    execFileSync(java, ['-DbundlerMainClass=net.minecraft.data.Main', '-jar', jar, '--reports', '--output', dir], { cwd: dir, stdio: 'ignore' });
  }
  return path.join(dir, 'reports');
}

/**
 * The items as the report has them, `[id, most in a stack, most damage, language key]`,
 * or null before 1.20.5, whose report has no components.
 */
function reportedItems(version) {
  // Reports run the server's data generator, a bundler since 1.18; item components since 1.20.5.
  const [major, minor, patch = 0] = version.split('.').map(Number);
  if (major === 1 && (minor < 20 || (minor === 20 && patch < 5))) return null;
  const dir = reports(version);
  const perItem = path.join(dir, 'minecraft', 'components', 'item');
  if (existsSync(perItem)) {
    return readdirSync(perItem).map((f) => {
      const c = JSON.parse(readFileSync(path.join(perItem, f), 'utf8')).components ?? {};
      return [`minecraft:${f.replace(/\.json$/, '')}`, c['minecraft:max_stack_size'] ?? 1, c['minecraft:max_damage'] ?? 0, c['minecraft:item_name']?.translate ?? ''];
    });
  }
  const items = JSON.parse(readFileSync(path.join(dir, 'items.json'), 'utf8'));
  const blocks = JSON.parse(readFileSync(path.join(dir, 'blocks.json'), 'utf8'));
  return Object.entries(items).map(([id, def]) => {
    // A list of { type, value } in 1.20.5 and 1.20.6, an object by type since.
    const component = (type) => (Array.isArray(def.components) ? def.components.find((c) => c.type === type)?.value : def.components?.[type]);
    const name = component('minecraft:item_name')?.translate;
    // As the game names them: an item placing the block of its own id by the block's key.
    const key = name ?? `${id in blocks ? 'block' : 'item'}.${id.replace(':', '.')}`;
    return [id, component('minecraft:max_stack_size') ?? 1, component('minecraft:max_damage') ?? 0, key];
  });
}

const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: items.mjs <version>...');

const clean = (s) => String(s ?? '').replace(/[\t\r\n]+/g, ' ').trim();

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'items');
try {
  for (const version of versions) {
    let rows = reportedItems(version);
    const source = rows ? "the game's data report" : "the game's code";
    let client;
    if (rows) {
      client = path.join(corpus, 'clients', `${version}.jar`);
    } else {
      const ran = await runGameTool(classes, version, 'Items');
      client = ran.client;
      rows = ran.stdout
        .split(/\r?\n/)
        .filter(Boolean)
        .map((line) => line.split('\t'));
    }
    const dataVersion = JSON.parse(jarEntry(bin, client, 'version.json')).world_version;
    if (!Number.isInteger(dataVersion)) throw new Error(`${version}: no world_version in version.json`);
    const lang = JSON.parse(jarEntry(bin, client, 'assets/minecraft/lang/en_us.json'));
    const items = rows
      .map(([id, max, damage, key]) => ({ id, max: Number(max), damage: Number(damage), name: clean(lang[key]) }))
      .filter((i) => i.id !== 'minecraft:air')
      .sort((a, b) => a.id.localeCompare(b.id));
    if (items.length < 500) throw new Error(`${version}: only ${items.length} items`);
    const bad = items.filter((i) => !Number.isInteger(i.max) || i.max < 1 || i.max > 99);
    if (bad.length > 0) throw new Error(`${version}: stack sizes out of 1 to 99: ${bad.map((i) => i.id).join(', ')}`);
    // A damageable item does not stack, as the game's own code requires.
    const worn = items.filter((i) => !Number.isInteger(i.damage) || i.damage < 0 || (i.damage > 0 && i.max !== 1));
    if (worn.length > 0) throw new Error(`${version}: damage out of place: ${worn.map((i) => i.id).join(', ')}`);
    if (!items.some((i) => i.id === 'minecraft:diamond_sword' && i.damage === 1561)) throw new Error(`${version}: no diamond sword of 1561`);
    const unnamed = items.filter((i) => !i.name).map((i) => i.id);
    const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.items.txt`);
    writeFileSync(
      out,
      [
        `# The items of ${version} (data version ${dataVersion}), from ${source} and its English`,
        '# language file: tools/registry/items.mjs. "<id> <most in a stack> <most damage> <name>",',
        '# tab separated; the damage is 0 for an item that does not wear.',
        ...items.map((i) => [i.id, i.max, i.damage, i.name].join('\t')),
        '',
      ].join('\n'),
    );
    console.log(`${version}: ${items.length} items${unnamed.length ? `; no name for ${unnamed.slice(0, 8).join(', ')}${unnamed.length > 8 ? '...' : ''}` : ''} -> ${path.relative(repo, out)}`);
  }
} finally {
  remove();
}
