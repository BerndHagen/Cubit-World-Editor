// Writes the component groups and properties that make a Bedrock entity's
// variant, colour, size and age, from the game's own entity definitions:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.entity-groups.txt
//     One line per group, tab-separated: the entity's identifier, the
//     component the group sets (`variant`, `mark_variant`, `color`,
//     `color2`, `skin_id`, `scale`, `is_baby`), the value (`-` for
//     `is_baby`), and the group as an entity's `definitions` name it.
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.entity-properties.txt
//     One line per enumerated property, tab-separated: the entity's
//     identifier, the property (such as `minecraft:climate_variant`), its
//     default and its values, comma-separated.
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.entity-seats.txt
//     Who may ride what. One line per `minecraft:rideable` (`seats`) and
//     per `minecraft:type_family` (`family`) of an entity, tab-separated:
//     the kind, the identifier, the group that has it (`-` for the
//     entity's own components), and for `seats` the count of seats and the
//     families that may sit (`*` for any), for `family` the families,
//     comma-separated. A group's component takes the place of the entity's
//     own while the entity has the group.
//
// An entity's record lists the groups it has (`definitions`, each `+name`)
// and keeps the values they set (`Variant`, `Color` and so on) and its
// properties (`properties`). So Cubit sets a variant by giving the entity
// the group that sets it, in place of the other groups that set the same
// component, and the value with it.
//
// The definitions are the Bedrock Dedicated Server's vanilla behavior packs
// in the corpus: `vanilla`, then `vanilla_<version>` in the order of their
// versions, each pack's `__brarchive/entities.brarchive` replacing the
// definitions of the identifiers it has (a world made by this server takes
// every layer; the game takes a world made by an older one only up to its
// own base game version, which Cubit does not write to). Entries without
// an identifier patch a component into every entity and are not
// definitions.
//
//   node tools/registry/bedrock-entity-groups.mjs [--server <version>]
import { existsSync, readdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { serverVersion } from '../gate/bedrock.mjs';
import { corpus, repo } from '../gate/lib.mjs';
import { brarchive } from './brarchive.mjs';

const BEDROCK = '1.26.70';
const argv = process.argv.slice(2);
const version = serverVersion(argv.includes('--server') ? argv[argv.indexOf('--server') + 1] : undefined);
if (!version.startsWith(BEDROCK)) throw new Error(`The table is for Bedrock ${BEDROCK}; the server is ${version}`);
const packs = path.join(corpus, 'bedrock', 'servers', version, 'behavior_packs');

/** A pack's version: `vanilla` first, then `vanilla_1.21.70` by its numbers. */
const versionOf = (name) => (name === 'vanilla' ? [0] : name.slice('vanilla_'.length).split('.').map(Number));
const older = (a, b) => {
  const [x, y] = [versionOf(a), versionOf(b)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d) return d;
  }
  return 0;
};
const layers = readdirSync(packs).filter((d) => /^vanilla(_\d+(\.\d+)*)?$/.test(d)).sort(older);
if (layers[0] !== 'vanilla') throw new Error(`${packs} has no vanilla pack`);

const definitions = new Map();
for (const layer of layers) {
  const archive = path.join(packs, layer, '__brarchive', 'entities.brarchive');
  if (!existsSync(archive)) continue;
  for (const [file, text] of brarchive(archive)) {
    const e = JSON.parse(text)['minecraft:entity'];
    if (!e) throw new Error(`${layer}/${file} is not an entity definition`);
    if (!e.description?.identifier) continue;
    definitions.set(e.description.identifier, e);
  }
}

const COMPONENTS = ['variant', 'mark_variant', 'color', 'color2', 'skin_id', 'scale', 'is_baby'];
const groups = [];
const properties = [];
const seats = [];
const seatsOf = (id, group, c) => {
  const r = c['minecraft:rideable'];
  // A seat count left out is the game's default, one.
  if (r) seats.push(['seats', id, group, String(r.seat_count ?? 1), r.family_types?.length ? r.family_types.join(',') : '*']);
  const f = c['minecraft:type_family'];
  if (f) seats.push(['family', id, group, f.family.join(',')]);
};
for (const [id, e] of definitions) {
  seatsOf(id, '-', e.components ?? {});
  for (const [group, c] of Object.entries(e.component_groups ?? {})) {
    seatsOf(id, group, c);
    for (const k of COMPONENTS) {
      const v = c[`minecraft:${k}`];
      if (v === undefined) continue;
      if (k !== 'is_baby' && typeof v.value !== 'number') throw new Error(`${id} ${group} sets ${k} to ${JSON.stringify(v)}`);
      groups.push([id, k, k === 'is_baby' ? '-' : String(v.value), group]);
    }
  }
  for (const [name, p] of Object.entries(e.description.properties ?? {})) {
    if (p.type === 'enum') properties.push([id, name, String(p.default), p.values.join(',')]);
  }
}
const byText = (a, b) => a.join('\t').localeCompare(b.join('\t'));
groups.sort(byText);
properties.sort(byText);
seats.sort(byText);
const write = (suffix, about, columns, rows, idAt = 0) => {
  const file = path.join(repo, 'crates', 'cubit-registry', 'data', `bedrock-${BEDROCK}.${suffix}`);
  writeFileSync(file, `${[`# Bedrock ${version}: ${about}, from the vanilla behavior packs. Written by tools/registry/bedrock-entity-groups.mjs.`, `# ${columns}`, ...rows.map((r) => r.join('\t'))].join('\n')}\n`);
  console.log(`${rows.length} rows of ${new Set(rows.map((r) => r[idAt])).size} types; ${path.relative(repo, file)}`);
};
write('entity-groups.txt', "component groups that set an entity's variant, colour, size or age", 'identifier, component, value (- for is_baby), group', groups);
write('entity-properties.txt', 'enumerated entity properties', 'identifier, property, default, values', properties);
write('entity-seats.txt', 'who may ride what', 'seats, identifier, group (- for its own), seats, families that may sit (* for any); family, identifier, group, families', seats, 1);
