// Writes the game rules of game versions into
// crates/cubit-registry/data/<data version>.game-rules.txt:
//
//   node tools/registry/game-rules.mjs <version>...
//
// The rules, their groups and defaults are in the game's code, so
// java/cubit/tools/GameRules.java asks it; their names and descriptions are
// in the client jar's English language file. Since 1.21.11 the rules have
// ids such as minecraft:keep_inventory, while en_us.json keeps the keys of
// the older names and deprecated.json says which key became which; a name
// is found under either. Mappings exist from 1.14.4; 1.13.2 has none, so a
// world of 1.13 uses the 1.14.4 table, under the names its file stores.
//
// The version's client jar and corpus server must exist (tools/corpus/build.mjs).
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { compileTools, jarEntry, jdk, repo, runGameTool } from './lib.mjs';

const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: game-rules.mjs <version>...');

const clean = (s) => String(s ?? '').replace(/[\t\r\n]+/g, ' ').trim();

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'game-rules');
try {
  for (const version of versions) {
    const { stdout, client } = await runGameTool(classes, version, 'GameRules');
    const dataVersion = JSON.parse(jarEntry(bin, client, 'version.json')).world_version;
    if (!Number.isInteger(dataVersion)) throw new Error(`${version}: no world_version in version.json`);
    const lang = JSON.parse(jarEntry(bin, client, 'assets/minecraft/lang/en_us.json'));
    let older = {};
    try {
      const renamed = JSON.parse(jarEntry(bin, client, 'assets/minecraft/lang/deprecated.json')).renamed ?? {};
      older = Object.fromEntries(Object.entries(renamed).map(([from, to]) => [to, from]));
    } catch {
      // Versions without deprecated.json.
    }
    const text = (key) => lang[key] ?? lang[older[key]] ?? '';
    const rules = stdout
      .split(/\r?\n/)
      .filter(Boolean)
      .map((line) => {
        const [id, group, dflt, key] = line.split('\t');
        const type = dflt === 'true' || dflt === 'false' ? 'bool' : /^-?\d+$/.test(dflt) ? 'int' : 'text';
        return { id, group: group.replace(/^minecraft:/, ''), type, dflt, label: text(key), description: text(`${key}.description`) };
      })
      .sort((a, b) => a.id.localeCompare(b.id));
    if (rules.length < 20) throw new Error(`${version}: only ${rules.length} rules`);
    const unnamed = rules.filter((r) => !r.label).map((r) => r.id);
    const groups = [...new Set(rules.map((r) => r.group).filter(Boolean))].sort();
    const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.game-rules.txt`);
    writeFileSync(
      out,
      [
        `# The game rules of ${version} (data version ${dataVersion}), from the game's code and its English`,
        '# language file: tools/registry/game-rules.mjs. "group <key> <name>" for each group of the',
        '# Edit Game Rules screen, then "<id> <group> <bool|int> <default> <name> <description>", tab separated.',
        ...groups.map((g) => `group\t${g}\t${clean(lang[`gamerule.category.${g}`] ?? g)}`),
        ...rules.map((r) => [r.id, r.group, r.type, r.dflt, clean(r.label), clean(r.description)].join('\t')),
        '',
      ].join('\n'),
    );
    console.log(`${version}: ${rules.length} rules in ${groups.length} groups${unnamed.length ? `; no name for ${unnamed.join(', ')}` : ''} -> ${path.relative(repo, out)}`);
  }
} finally {
  remove();
}
