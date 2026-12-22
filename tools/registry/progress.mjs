// Writes what players make progress in, by game version, into
// crates/cubit-registry/data/progress.txt:
//
//   node tools/registry/progress.mjs
//
// The custom statistics (named in the English language file), the
// advancements with their criteria and the recipes (the built-in data pack)
// of every version a world can be converted to, from the client jars of the
// corpus. One file for all versions, as they differ by little: each line
// names a thing and the data versions it is in, `1976-` for all since,
// `1976-4189` for a span with both ends in it.
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { corpus, jarFiles, repo } from './lib.mjs';

const VERSIONS = ['1.14.4', '1.15.2', '1.16.5', '1.17.1', '1.18.2', '1.19.4', '1.20.6', '1.21.1', '1.21.3', '1.21.4', '1.21.5', '1.21.11', '26.1.2', '26.2', '26.3', '26.4.1'];

/** Which tables, by index, each thing is in. */
const found = new Map();
const ids = [];
for (const [at, version] of VERSIONS.entries()) {
  const has = (...what) => {
    const key = what.join('\t');
    found.set(key, [...(found.get(key) ?? []), at]);
  };
  const wanted = /^(version|assets\/minecraft\/lang\/en_us|data\/minecraft\/(recipe|advancement)s?\/.+)\.json$/;
  for (const [file, bytes] of jarFiles(path.join(corpus, 'clients', `${version}.jar`), (name) => wanted.test(name))) {
    const [, kind, name] = /^data\/minecraft\/(recipe|advancement)s?\/(.+)\.json$/.exec(file) ?? [];
    if (file === 'version.json') ids.push(JSON.parse(bytes).world_version);
    else if (!kind) {
      for (const key of Object.keys(JSON.parse(bytes))) if (key.startsWith('stat.minecraft.')) has('stat', key.slice(15));
    } else {
      has(kind, name);
      // Advancements that only teach a recipe have the same two criteria each.
      if (kind === 'advancement' && !name.startsWith('recipes/')) for (const c of Object.keys(JSON.parse(bytes).criteria ?? {})) has('criterion', name, c);
    }
  }
}
for (const [at, version] of VERSIONS.entries()) {
  for (const sure of ['stat\tjump', 'recipe\tstick', 'advancement\tstory/mine_stone', 'criterion\tstory/mine_stone\tget_stone']) {
    if (!found.get(sure)?.includes(at)) throw new Error(`${version}: no ${sure}; the jar was not read right`);
  }
}
const spans = (at) => {
  const out = [];
  for (const i of at) {
    if (out.at(-1)?.[1] === i - 1) out.at(-1)[1] = i;
    else out.push([i, i]);
  }
  return out.map(([a, b]) => `${ids[a]}-${b === VERSIONS.length - 1 ? '' : ids[b]}`).join(' ');
};
const lines = [...found].map(([key, at]) => `${key}\t${spans(at)}`).sort();
const out = path.join(repo, 'crates', 'cubit-registry', 'data', 'progress.txt');
writeFileSync(
  out,
  [
    `# Custom statistics, recipes, advancements and their criteria of ${VERSIONS[0]} to ${VERSIONS.at(-1)}, from the`,
    "# client jars: tools/registry/progress.mjs. \"<kind> <name> [<criterion>] <data versions it is in>\",",
    '# tab separated.',
    ...lines,
    '',
  ].join('\n'),
);
console.log(`${lines.length} lines for ${ids.join(' ')} -> ${path.relative(repo, out)}`);
