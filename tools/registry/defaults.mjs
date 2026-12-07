// Writes the table of default block states for one game version from the
// official server's data reports, into crates/cubit-registry/data/.
//
//   node tools/registry/defaults.mjs <version>
//
// Since 26.3 a chunk stores a block's default state by its id alone, so
// drawing or editing it needs the default properties, which only the game's
// block registry knows. The server's data generator writes that registry
// as reports/blocks.json. The version's corpus world must exist first
// (node tools/corpus/build.mjs --only <version>): its server and Java are
// used, and its level.dat gives the data version the table is for.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const corpus = path.resolve(
  process.env.CUBIT_CORPUS ??
    (process.platform === 'win32'
      ? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus')
      : path.join(os.homedir(), '.local', 'share', 'cubit', 'corpus')),
);
const version = process.argv[2];
if (!version) throw new Error('usage: defaults.mjs <version>');

const serverDir = path.join(corpus, 'servers', version);
const world = path.join(corpus, 'worlds', version);
if (!existsSync(path.join(serverDir, 'server.jar')) || !existsSync(world)) {
  throw new Error(`no corpus server and world for ${version}; run tools/corpus/build.mjs --only ${version} first`);
}
const { java } = JSON.parse(readFileSync(path.join(world, 'corpus.json'), 'utf8'));
const javaHome = readdirSync(path.join(corpus, 'java', String(java))).map((d) => path.join(corpus, 'java', String(java), d))[0];
const javaExe = path.join(javaHome, 'bin', process.platform === 'win32' ? 'java.exe' : 'java');

// The data version, as cubit reads it from the world.
const cubit = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const build = spawnSync('cargo', ['build', '--release', '-q', '-p', 'cubit-cli'], { cwd: repo, stdio: 'inherit' });
if (build.status !== 0) throw new Error('could not build cubit');
const info = spawnSync(cubit, ['info', world], { encoding: 'utf8' });
const dataVersion = Number(/^DataVersion\s+(\d+)/m.exec(info.stdout)?.[1]);
if (!Number.isInteger(dataVersion)) throw new Error(`no data version in cubit info: ${info.stdout}${info.stderr}`);

const out = mkdtempSync(path.join(os.tmpdir(), 'cubit-reports-'));
try {
  const run = spawnSync(javaExe, ['-DbundlerMainClass=net.minecraft.data.Main', '-jar', 'server.jar', '--reports', '--output', out], {
    cwd: serverDir,
    encoding: 'utf8',
  });
  if (run.status !== 0) throw new Error(`the data generator failed:\n${run.stdout}\n${run.stderr}`);
  const blocks = JSON.parse(readFileSync(path.join(out, 'reports', 'blocks.json'), 'utf8'));
  const lines = [];
  for (const [id, block] of Object.entries(blocks).sort(([a], [b]) => (a < b ? -1 : 1))) {
    const state = block.states.find((s) => s.default);
    if (!state) throw new Error(`${id} has no default state`);
    const properties = Object.entries(state.properties ?? {});
    // Blocks without properties have only the one state; they need no line.
    if (properties.length === 0) continue;
    lines.push(`${id} ${properties.map(([k, v]) => `${k}=${v}`).join(',')}`);
  }
  const file = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.txt`);
  writeFileSync(
    file,
    `# Default block states of Minecraft ${version}, data version ${dataVersion}, from the server's data reports.\n` +
      `# Written by tools/registry/defaults.mjs; one block with properties per line.\n` +
      `${lines.join('\n')}\n`,
  );
  console.log(`${file}: ${lines.length} blocks with properties of ${Object.keys(blocks).length}`);
} finally {
  rmSync(out, { recursive: true, force: true });
}
