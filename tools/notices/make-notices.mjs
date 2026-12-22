// Writes the third-party notices a build of Cubit ships: every Rust crate
// compiled into the app's core and the command line, one of Cubit's own that
// translates the work of others included (cubit-noise), and every npm package
// bundled into the app's page, each with its licence and the licence texts
// its package carries. Electron's and Chromium's own notices are added by
// the packager beside the app.
//
//   node tools/notices/make-notices.mjs [output file]
//
// Defaults to app/resources/THIRD-PARTY-NOTICES.txt. Fails when a package
// has no licence named, or one outside the list Cubit's GPL-3.0-or-later
// can take, so a new dependency is looked at before it ships.
import { execFileSync, execSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const app = path.join(repo, 'app');
const out = path.resolve(process.argv[2] ?? path.join(app, 'resources', 'THIRD-PARTY-NOTICES.txt'));

/** Licences whose terms a GPL-3.0-or-later program may include, as SPDX ids. */
const ACCEPTED = new Set(['MIT', 'Apache-2.0', 'Apache-2.0 WITH LLVM-exception', 'BSD-2-Clause', 'BSD-3-Clause', 'ISC', 'Zlib', 'Unicode-3.0', 'Unicode-DFS-2016', 'OFL-1.1', '0BSD', 'BSL-1.0', 'CC0-1.0', 'Unlicense', 'LGPL-3.0-or-later']);

/**
 * Whether an SPDX expression is fine to ship: every licence it names is one
 * of the accepted, so whichever the expression's ORs and ANDs choose is too.
 */
function acceptable(expression) {
  const ids = expression
    .replace(/[()]/g, ' ')
    .split(/\s+(?:OR|AND)\s+|\//)
    .map((id) => id.trim())
    .filter(Boolean);
  return ids.length > 0 && ids.every((id) => ACCEPTED.has(id));
}

/** The licence and notice files at the top of a package's folder. */
function licenceTexts(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .filter((f) => /^(licen[cs]e|copying|notice|copyright)([-_.].*)?$/i.test(f))
    .sort()
    .map((f) => ({ file: f, text: readFileSync(path.join(dir, f), 'utf8').replace(/\r\n/g, '\n').trim() }));
}

// ----- Rust: the normal dependencies of the core and the command line, for Windows on x64.
const metadata = JSON.parse(
  execFileSync('cargo', ['metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc', '--locked'], { cwd: repo, maxBuffer: 256 * 1024 * 1024 }).toString(),
);
const members = new Set(metadata.workspace_members);
const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]));
const packages = new Map(metadata.packages.map((p) => [p.id, p]));
const roots = metadata.packages.filter((p) => members.has(p.id) && ['cubit-node', 'cubit-cli'].includes(p.name)).map((p) => p.id);
const shipped = new Set();
const walk = (id) => {
  for (const dep of nodes.get(id)?.deps ?? []) {
    // Build scripts' and tests' dependencies are not in what ships.
    if (!dep.dep_kinds.some((k) => k.kind === null)) continue;
    if (shipped.has(dep.pkg)) continue;
    shipped.add(dep.pkg);
    walk(dep.pkg);
  }
};
roots.forEach(walk);
/** Cubit's own crates that are, for the most part, others' work. */
const DERIVED = new Set(['cubit-noise']);
const crates = [...shipped].filter((id) => !members.has(id) || DERIVED.has(packages.get(id).name)).map((id) => packages.get(id)).sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));

// ----- npm: what the page's bundle takes in, the production dependencies and theirs.
const tree = JSON.parse(execSync('npm ls --omit=dev --all --json', { cwd: app, maxBuffer: 64 * 1024 * 1024 }).toString());
const npmPackages = new Map();
const visit = (deps) => {
  for (const [name, d] of Object.entries(deps ?? {})) {
    const dir = path.join(app, 'node_modules', name);
    if (!npmPackages.has(name) && existsSync(path.join(dir, 'package.json'))) {
      const pkg = JSON.parse(readFileSync(path.join(dir, 'package.json'), 'utf8'));
      npmPackages.set(name, { name, version: pkg.version, license: typeof pkg.license === 'string' ? pkg.license : pkg.license?.type ?? '', repository: typeof pkg.repository === 'string' ? pkg.repository : pkg.repository?.url ?? pkg.homepage ?? '', dir });
    }
    visit(d.dependencies);
  }
};
visit(tree.dependencies);

const problems = [];
const sections = [];
const line = '-'.repeat(78);
for (const c of crates) {
  const licence = c.license ?? (c.license_file ? `see ${c.license_file}` : '');
  if (!licence || !acceptable(licence)) problems.push(`crate ${c.name} ${c.version}: ${licence || 'no licence named'}`);
  const texts = licenceTexts(path.dirname(c.manifest_path));
  sections.push([line, `${c.name} ${c.version} (Rust crate)`, `Licence: ${licence}`, c.repository ? `Source: ${c.repository}` : '', '', ...texts.map((t) => `${t.file}:\n\n${t.text}\n`)].filter((s) => s !== undefined).join('\n'));
}
for (const p of [...npmPackages.values()].sort((a, b) => a.name.localeCompare(b.name))) {
  if (!p.license || !acceptable(p.license)) problems.push(`npm ${p.name} ${p.version}: ${p.license || 'no licence named'}`);
  const texts = licenceTexts(p.dir);
  sections.push([line, `${p.name} ${p.version} (npm package)`, `Licence: ${p.license}`, p.repository ? `Source: ${p.repository}` : '', '', ...texts.map((t) => `${t.file}:\n\n${t.text}\n`)].join('\n'));
}
if (problems.length > 0) {
  console.error(`Not written; these need a look first:\n  ${problems.join('\n  ')}`);
  process.exit(1);
}

const head = [
  'Cubit - third-party notices',
  '',
  'Cubit is free software under the GNU General Public License, version 3 or',
  'later (see LICENSE). Its parts below are the work of others, used under the',
  'licences named with each. Electron and Chromium, which Cubit runs on, carry',
  'their own notices beside the app: LICENSE.electron.txt and LICENSES.chromium.html.',
  '',
  'Cubit ships no Minecraft art or data of Mojang\'s: the game files the 3D view',
  'draws with are read from the Minecraft installed on the computer, or fetched',
  'from Mojang\'s servers once. Cubit is not an official Minecraft product and is',
  'not approved by or associated with Mojang or Microsoft.',
  '',
  `${crates.length} Rust crates and ${npmPackages.size} npm packages follow.`,
  '',
].join('\n');
writeFileSync(out, `${head}\n${sections.join('\n')}\n`);
console.log(`Wrote ${out}: ${crates.length} crates, ${npmPackages.size} npm packages`);
