// Writes which block states stop movement, for game versions, into
// crates/cubit-registry/data/<data version>.collision.txt:
//
//   node tools/registry/collision.mjs <version>...
//
// The collision of a block is in the game's code, not in any data report,
// so java/cubit/tools/Collision.java asks it: each state's collision shape
// at the origin of an empty level, as an entity with no special rules
// walks into it. The table says, per block, "none" (nothing stops movement:
// air, grass, an open fence gate), "full" (a whole cube) or "partial"
// (slabs, stairs, fences, beds), with the shape's top in sixteenths. A
// block whose states differ is written with the one property that decides
// it (or the two), or with every differing state. Mappings exist from 1.14.4; 1.13.2 has
// none, so a world of 1.13 uses the 1.14.4 table.
//
// The version's client jar and corpus server must exist (tools/corpus/build.mjs).
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { compileTools, jarEntry, jdk, repo, runGameTool } from './lib.mjs';

const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: collision.mjs <version>...');

/** "minecraft:oak_door[facing=north,half=lower]" as its id and properties. */
function parseState(text) {
  const open = text.indexOf('[');
  if (open < 0) return { id: text, props: {} };
  const props = Object.fromEntries(text.slice(open + 1, -1).split(',').map((p) => p.split('=')));
  return { id: text.slice(0, open), props };
}

/** The table lines of one block from its states' collisions. */
function blockLines(id, states) {
  const value = (s) => `${s.kind} ${s.top}`;
  const kinds = new Set(states.map(value));
  if (kinds.size === 1) return [`${id} ${value(states[0])}`];
  // One property that decides the collision on its own, such as open or layers, else a pair, such as open and half.
  const keys = Object.keys(states[0].props);
  const sets = [...keys.map((k) => [k]), ...keys.flatMap((a, i) => keys.slice(i + 1).map((b) => [a, b]))];
  for (const set of sets) {
    const by = new Map();
    let decides = true;
    for (const s of states) {
      const v = set.map((k) => s.props[k]).join(',');
      if (by.has(v) && by.get(v) !== value(s)) {
        decides = false;
        break;
      }
      by.set(v, value(s));
    }
    if (decides) return [`${id} ${set.join(',')} ${[...by].map(([v, k]) => `${v}:${k.replace(' ', ':')}`).join(' ')}`];
  }
  // Otherwise the most common collision, then each state that differs.
  const counts = new Map();
  for (const s of states) counts.set(value(s), (counts.get(value(s)) ?? 0) + 1);
  const common = [...counts].sort((a, b) => b[1] - a[1])[0][0];
  const differing = states.filter((s) => value(s) !== common);
  return [`${id} ${common}`, ...differing.map((s) => `${id}[${Object.entries(s.props).map(([k, v]) => `${k}=${v}`).join(',')}] ${value(s)}`)];
}

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'collision');
try {
  for (const version of versions) {
    const { stdout, client } = await runGameTool(classes, version, 'Collision');
    const dataVersion = JSON.parse(jarEntry(bin, client, 'version.json')).world_version;
    if (!Number.isInteger(dataVersion)) throw new Error(`${version}: no world_version in version.json`);
    const byBlock = new Map();
    for (const line of stdout.split(/\r?\n/).filter((l) => /^\S+ (none|full|partial) \d+$/.test(l))) {
      const [state, kind, top] = line.split(' ');
      const { id, props } = parseState(state);
      if (!byBlock.has(id)) byBlock.set(id, []);
      byBlock.get(id).push({ props, kind, top: Number(top) });
    }
    const check = (id, expected) => {
      const s = byBlock.get(id)?.[0];
      if (!s || s.kind !== expected) throw new Error(`${version}: ${id} is ${s?.kind}, expected ${expected}; the tool is not reading the game right`);
    };
    check('minecraft:stone', 'full');
    check('minecraft:air', 'none');
    if (byBlock.size < 500) throw new Error(`${version}: only ${byBlock.size} blocks`);
    const lines = [...byBlock].sort(([a], [b]) => a.localeCompare(b)).flatMap(([id, states]) => blockLines(id, states));
    const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.collision.txt`);
    writeFileSync(
      out,
      [
        `# Collision of the blocks of ${version} (data version ${dataVersion}), as the game's own code`,
        '# computes it: tools/registry/collision.mjs. "<id> <kind> <top>": kind none (nothing',
        '# stops movement), full (a whole cube) or partial, top in sixteenths. "<id> <property>[,<property>]',
        '# <value>[,<value>]:<kind>:<top>..." when one property or two decide; "<id>[<state>] <kind> <top>" for a',
        '# state that differs from its block\'s line before it.',
        ...lines,
        '',
      ].join('\n'),
    );
    console.log(`${version}: ${byBlock.size} blocks in ${lines.length} lines -> ${path.relative(repo, out)}`);
  }
} finally {
  remove();
}
