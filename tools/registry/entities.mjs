// Writes the entity types of game versions into
// crates/cubit-registry/data/<data version>.entities.txt:
//
//   node tools/registry/entities.mjs <version>...
//
// Which entity types there are, whether each is living, its most health
// by default and whether /summon (and so a spawner) makes it, as the
// game's code says (java/cubit/tools/Entities.java: DefaultAttributes, from
// 1.16 on; a world of 1.13 to 1.15 uses the 1.16.5 table). The game keeps
// no mob's most health in its record unless it was changed, so Cubit takes
// it from here. Names are the client jar's English language file.
//
// The version's client jar and corpus server must exist (tools/corpus/build.mjs).
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { compileTools, jarEntry, jdk, repo, runGameTool } from './lib.mjs';

const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: entities.mjs <version>...');

const clean = (s) => String(s ?? '').replace(/[\t\r\n]+/g, ' ').trim();

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'entities');
try {
  for (const version of versions) {
    const { stdout, client } = await runGameTool(classes, version, 'Entities');
    const dataVersion = JSON.parse(jarEntry(bin, client, 'version.json')).world_version;
    if (!Number.isInteger(dataVersion)) throw new Error(`${version}: no world_version in version.json`);
    const lang = JSON.parse(jarEntry(bin, client, 'assets/minecraft/lang/en_us.json'));
    const types = stdout
      .split(/\r?\n/)
      .filter(Boolean)
      .map((line) => line.split('\t'))
      .map(([id, living, health, summon, key]) => ({ id, living: living === '1', health, summon: summon === '1', name: clean(lang[key]) }))
      .sort((a, b) => a.id.localeCompare(b.id));
    if (types.length < 60) throw new Error(`${version}: only ${types.length} entity types`);
    const zombie = types.find((t) => t.id === 'minecraft:zombie');
    if (!zombie?.living || Number(zombie.health) !== 20 || !zombie.summon) throw new Error(`${version}: the zombie reads ${JSON.stringify(zombie)}`);
    const bad = types.filter((t) => (t.living ? !(Number(t.health) > 0) : t.health !== '-'));
    if (bad.length > 0) throw new Error(`${version}: health out of place: ${bad.map((t) => t.id).join(', ')}`);
    const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.entities.txt`);
    writeFileSync(
      out,
      [
        `# The entity types of ${version} (data version ${dataVersion}), from the game's code and its English`,
        '# language file: tools/registry/entities.mjs. "<id> <living 1/0> <most health by default, - if not living>',
        '# <summoned 1/0> <name>", tab separated.',
        ...types.map((t) => [t.id, t.living ? 1 : 0, t.health, t.summon ? 1 : 0, t.name].join('\t')),
        '',
      ].join('\n'),
    );
    console.log(`${version}: ${types.length} entity types, ${types.filter((t) => t.living).length} living -> ${path.relative(repo, out)}`);
  }
} finally {
  remove();
}
