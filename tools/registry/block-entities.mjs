// Writes the table of every block with the type of block entity the game
// creates when it places it, or none, for one game version, into
// crates/cubit-registry/data/<data version>.block-entities.txt. Listing the
// blocks without one too tells a world of a later version, read with this
// table, a block without a block entity from one the table does not know.
//
//   node tools/registry/block-entities.mjs <version>
//
// When the game places such a block it creates its block entity at once; an
// edit must do the same, and remove the old block's block entity when the
// block changes. Which blocks have one, and of which type, is decided by the
// game's code and is in none of its data reports, so this asks the official
// server: it places every block of the version's registry in turn and reads
// back the block's data, which names the block entity type, or says there is
// none. The version's corpus world must exist (tools/corpus/build.mjs); a
// copy of it is used, near its spawn.
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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
if (!version) throw new Error('usage: block-entities.mjs <version>');

const serverDir = path.join(corpus, 'servers', version);
const world = path.join(corpus, 'worlds', version);
if (!existsSync(path.join(serverDir, 'server.jar')) || !existsSync(world)) {
  throw new Error(`no corpus server and world for ${version}; run tools/corpus/build.mjs --only ${version} first`);
}
const { java } = JSON.parse(readFileSync(path.join(world, 'corpus.json'), 'utf8'));
const javaHome = readdirSync(path.join(corpus, 'java', String(java))).map((d) => path.join(corpus, 'java', String(java), d))[0];
const javaExe = path.join(javaHome, 'bin', process.platform === 'win32' ? 'java.exe' : 'java');

const cubit = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
if (spawnSync('cargo', ['build', '--release', '-q', '-p', 'cubit-cli'], { cwd: repo, stdio: 'inherit' }).status !== 0) {
  throw new Error('could not build cubit');
}
const info = spawnSync(cubit, ['info', world], { encoding: 'utf8' }).stdout;
const dataVersion = Number(/^DataVersion\s+(\d+)/m.exec(info)?.[1]);
if (!Number.isInteger(dataVersion)) throw new Error(`no data version in cubit info: ${info}`);

const work = mkdtempSync(path.join(os.tmpdir(), 'cubit-block-entities-'));
try {
  // The block registry, from the data generator. Servers from 1.18 on are bundles.
  const [major, minor] = version.split('.').map(Number);
  const bundled = major > 1 || minor >= 18;
  const reports = path.join(work, 'reports-out');
  const generator = bundled
    ? ['-DbundlerMainClass=net.minecraft.data.Main', '-jar', path.join(serverDir, 'server.jar'), '--reports', '--output', reports]
    : ['-cp', path.join(serverDir, 'server.jar'), 'net.minecraft.data.Main', '--reports', '--output', reports];
  const gen = spawnSync(javaExe, generator, { cwd: work, encoding: 'utf8' });
  if (gen.status !== 0) throw new Error(`the data generator failed:\n${gen.stdout}\n${gen.stderr}`);
  const blocks = Object.keys(JSON.parse(readFileSync(path.join(reports, 'reports', 'blocks.json'), 'utf8'))).sort();

  // A server on a copy of the corpus world.
  const server = path.join(work, 'server');
  mkdirSync(server);
  cpSync(path.join(serverDir, 'server.jar'), path.join(server, 'server.jar'));
  cpSync(world, path.join(server, 'world'), { recursive: true });
  rmSync(path.join(server, 'world', 'session.lock'), { force: true });
  writeFileSync(path.join(server, 'eula.txt'), 'eula=true\n');
  writeFileSync(
    path.join(server, 'server.properties'),
    'level-name=world\nonline-mode=false\nserver-ip=127.0.0.1\nserver-port=25605\nview-distance=2\nmax-tick-time=-1\nspawn-protection=0\n',
  );
  // Near spawn, which every corpus world has generated and keeps loaded, in the air.
  const [x, y, z] = [-240, 100, -32];
  // Each block between markers, in each setting, so every answer
  // belongs to one block in one setting. Some blocks do not stay on
  // their own: rails and fire need ground, hanging vines a ceiling,
  // kelp water. The first setting a block stays in counts.
  const settings = [
    [],
    [`setblock ${x} ${y - 1} ${z} minecraft:stone`, `setblock ${x} ${y + 1} ${z} minecraft:stone`],
    [`fill ${x - 1} ${y} ${z - 1} ${x + 1} ${y + 1} ${z + 1} minecraft:water`, `setblock ${x} ${y - 1} ${z} minecraft:stone`],
    // Vine and kelp bodies stay bodies only between more of themselves.
    (block) => [`setblock ${x} ${y - 1} ${z} ${block}`, `setblock ${x} ${y + 1} ${z} ${block}`],
    (block) => [
      `fill ${x - 1} ${y - 1} ${z - 1} ${x + 1} ${y + 1} ${z + 1} minecraft:water`,
      `setblock ${x} ${y - 2} ${z} minecraft:stone`,
      `setblock ${x} ${y - 1} ${z} ${block}`,
      `setblock ${x} ${y + 1} ${z} ${block}`,
    ],
    [`setblock ${x} ${y - 1} ${z} minecraft:soul_soil`],
    // Bubble columns last only in water above soul sand.
    [`fill ${x - 1} ${y} ${z - 1} ${x + 1} ${y + 1} ${z + 1} minecraft:water`, `setblock ${x} ${y - 1} ${z} minecraft:soul_sand`],
  ];
  const clear = `fill ${x - 1} ${y - 2} ${z - 1} ${x + 1} ${y + 1} ${z + 1} minecraft:air`;
  const forceload = major === 1 && minor === 13 ? [] : [`forceload add ${x} ${z}`];
  const log = await new Promise((resolve, reject) => {
    const proc = spawn(javaExe, ['-Xmx2G', '-jar', 'server.jar', 'nogui'], { cwd: server, stdio: ['pipe', 'pipe', 'pipe'] });
    let out = '';
    let sent = false;
    const send = (c) => proc.stdin.write(`${c}\n`);
    const onData = (d) => {
      out += d;
      if (!sent && /Done \(/.test(out)) {
        sent = true;
        for (const c of forceload) send(c);
        for (const block of blocks) {
          settings.forEach((setting, s) => {
            send(clear);
            for (const c of typeof setting === 'function' ? setting(block) : setting) send(c);
            send(`say CUBIT-BEGIN ${s} ${block}`);
            send(`setblock ${x} ${y} ${z} ${block}`);
            send(`data get block ${x} ${y} ${z}`);
            // An answer counts only if the block is still there.
            send(`execute if block ${x} ${y} ${z} ${block} run say CUBIT-PLACED`);
            send(`say CUBIT-END ${s} ${block}`);
          });
        }
        send('say CUBIT-DONE');
      }
      if (/CUBIT-DONE/.test(out) && !out.includes('Stopping')) {
        send('stop');
      }
    };
    proc.stdout.on('data', onData);
    proc.stderr.on('data', onData);
    const timer = setTimeout(() => proc.kill(), 15 * 60 * 1000);
    proc.on('exit', (code) => {
      clearTimeout(timer);
      code === 0 && out.includes('CUBIT-DONE') ? resolve(out) : reject(new Error(`the server exited with ${code}`));
    });
  });

  const lines = [];
  const unplaced = [];
  // The answers of one block in one setting.
  const answers = new Map();
  for (const m of log.matchAll(/CUBIT-BEGIN (\d) (\S+)\r?\n([\s\S]*?)CUBIT-END \1 \2/g)) {
    answers.set(`${m[1]} ${m[2]}`, m[3]);
  }
  // Blocks the registry lists but the server refuses, such as those of a
  // feature not enabled in this version (the 1.20 blocks in 1.19.4). The
  // table leaves them out, so a world of a later version asks a newer table.
  const disabled = [];
  for (const block of blocks) {
    // The chat line itself: an error message repeats the command, marker included.
    const placed = settings.map((_, s) => answers.get(`${s} ${block}`)).find((a) => /\[Server\] CUBIT-PLACED\b/.test(a ?? ''));
    if (process.env.CUBIT_DEBUG_BLOCKS?.split(',').includes(block)) console.log(`${block}:\n${placed ?? answers.get(`0 ${block}`)}`);
    const unknown = `Unknown block type '${block}'`;
    if (!placed && settings.every((_, s) => answers.get(`${s} ${block}`)?.includes(unknown))) {
      disabled.push(block);
      continue;
    }
    if (!placed) {
      unplaced.push(`${block}: did not stay placed in any setting`);
      continue;
    }
    const id = /\bid: ?"([a-z0-9_.:-]+)"/.exec(placed)?.[1];
    if (id) {
      lines.push(`${block} ${id.includes(':') ? id : `minecraft:${id}`}`);
    } else if (/not a block entity/i.test(placed)) {
      lines.push(`${block} -`);
    } else {
      unplaced.push(`${block}: ${placed.split(/\r?\n/).join(' | ').slice(0, 200)}`);
    }
  }
  if (unplaced.length) throw new Error(`answers neither naming a block entity nor saying there is none:\n${unplaced.join('\n')}`);
  const file = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.block-entities.txt`);
  writeFileSync(
    file,
    `# Every block of Minecraft ${version}, data version ${dataVersion}, with the type of block entity the game creates\n` +
      `# when it places the block, or - for none, as the server reports them.\n` +
      (disabled.length ? `# Left out, as the server does not accept them: ${disabled.join(' ')}\n` : '') +
      `# Written by tools/registry/block-entities.mjs; one block per line.\n` +
      `${lines.join('\n')}\n`,
  );
  const withEntity = lines.filter((l) => !l.endsWith(' -')).length;
  console.log(`${file}: ${withEntity} of ${lines.length} blocks have a block entity; ${disabled.length} not accepted by the server`);
} finally {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
