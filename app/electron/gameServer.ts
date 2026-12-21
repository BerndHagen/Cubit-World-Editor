/**
 * The game's own server, for what only the game can do: generate land as
 * the world's version generates it, and place its features and structures.
 * Cubit never ships it. It downloads Mojang's server jar of the world's
 * version and the Java runtime Mojang's launcher runs that version with,
 * once each, every file checked against Mojang's published SHA-1, into
 * Cubit's own folder. The server runs only after the user agreed to the
 * Minecraft EULA, on this computer's loopback address with an empty white
 * list, on a world of Cubit's making beside the one being edited; it never
 * opens the user's world.
 */
import { spawn, type ChildProcess } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { app } from 'electron';

import { onlyAroundSpawn } from '../src/lib/worldData';
import type { GameStep } from '../src/shared/api';
import { versionJson } from './gameAssets';
import type { Native } from './native';
import type { Settings } from './settings';


export interface GameProgress {
  step: GameStep;
  /** Bytes for downloads, chunks for generating; total 0 while unknown. */
  done: number;
  total: number;
}

const RUNTIMES_URL = 'https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json';
export const EULA_URL = 'https://aka.ms/MinecraftEULA';

/** Mojang's name for this computer in its runtime list. */
function platform(): string {
  const arm = process.arch === 'arm64';
  switch (process.platform) {
    case 'win32':
      return arm ? 'windows-arm64' : process.arch === 'ia32' ? 'windows-x86' : 'windows-x64';
    case 'darwin':
      return arm ? 'mac-os-arm64' : 'mac-os';
    default:
      return process.arch === 'ia32' ? 'linux-i386' : 'linux';
  }
}

const sha1 = (bytes: Uint8Array) => createHash('sha1').update(bytes).digest('hex');

async function fileSha1(file: string): Promise<string | null> {
  try {
    return sha1(await fs.readFile(file));
  } catch {
    return null;
  }
}

/** Downloads `url` to `file` unless it is there with `hash`; checked, written whole or not at all. */
async function download(url: string, file: string, hash: string, signal: AbortSignal, onBytes?: (n: number) => void): Promise<void> {
  if ((await fileSha1(file)) === hash) {
    onBytes?.((await fs.stat(file)).size);
    return;
  }
  const response = await fetch(url, { signal });
  if (!response.ok || !response.body) throw new Error(`Downloading ${path.basename(file)}: HTTP ${response.status}`);
  const chunks: Uint8Array[] = [];
  const reader = response.body.getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    onBytes?.(value.length);
  }
  const bytes = Buffer.concat(chunks);
  if (sha1(bytes) !== hash) throw new Error(`${path.basename(file)} did not match Mojang's checksum`);
  await fs.mkdir(path.dirname(file), { recursive: true });
  const partial = `${file}.part`;
  await fs.writeFile(partial, bytes);
  await fs.rename(partial, file);
}

interface RuntimeFile {
  type: 'file' | 'directory' | 'link';
  executable?: boolean;
  target?: string;
  downloads?: { raw: { sha1: string; size: number; url: string } };
}

/** A free port on the loopback address, for the server to listen on alone. */
function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const probe = net.createServer();
    probe.once('error', reject);
    probe.listen(0, '127.0.0.1', () => {
      const address = probe.address();
      const port = typeof address === 'object' && address ? address.port : 0;
      probe.close(() => resolve(port));
    });
  });
}

/** What a run asks of the server. */
export interface GameRun {
  version: string;
  /** The folder holding the world Cubit made for it, as `world`. */
  universe: string;
  dimension: 'overworld' | 'nether' | 'end';
  /** The chunks to have generated and saved whole, x and z. */
  chunks: [number, number][];
  /**
   * Commands to send once they are, such as placing a feature, one at a
   * time, each answered before the next; the run then saves and stops.
   */
  commands?: string[];
  onProgress(p: GameProgress): void;
  signal: AbortSignal;
}

export class GameServers {
  constructor(
    private readonly settings: Settings,
    private readonly native: Native,
  ) {}

  private folder(...parts: string[]): string {
    return path.join(app.getPath('userData'), 'game', ...parts);
  }

  /** When the user agreed to the Minecraft EULA; null before. */
  eulaAccepted(): string | null {
    return this.settings.data.minecraftEula ?? null;
  }

  async acceptEula(): Promise<void> {
    this.settings.data.minecraftEula = new Date().toISOString();
    await this.settings.save();
  }

  /** The version's server jar, downloaded once. */
  private async serverJar(version: string, onProgress: (p: GameProgress) => void, signal: AbortSignal): Promise<string> {
    const info = await versionJson(version);
    const server = info.downloads?.server;
    if (!server) throw new Error(`Mojang offers no server for ${version}`);
    const jar = this.folder('servers', version, 'server.jar');
    let done = 0;
    await download(server.url, jar, server.sha1, signal, (n) => onProgress({ step: 'server', done: (done += n), total: server.size }));
    return jar;
  }

  /** The Java runtime Mojang runs the version with, downloaded once: its `java` executable. */
  private async java(version: string, onProgress: (p: GameProgress) => void, signal: AbortSignal): Promise<string> {
    const component = (await versionJson(version)).javaVersion?.component ?? 'jre-legacy';
    const root = this.folder('runtime', component, platform());
    const marker = path.join(root, '.cubit-complete');
    const listResponse = await fetch(RUNTIMES_URL, { signal }).catch(() => null);
    const list = listResponse?.ok ? ((await listResponse.json()) as Record<string, Record<string, { manifest: { sha1: string; url: string } }[]>>) : null;
    const entry = list?.[platform()]?.[component]?.[0];
    const done = await fs.readFile(marker, 'utf8').catch(() => null);
    // Offline, a runtime downloaded before is used as it is.
    if (!entry) {
      if (done) return path.join(root, done.split('\n')[1] ?? '');
      throw new Error(`Mojang offers no Java runtime ${component} for this computer, or it cannot be reached`);
    }
    if (done?.split('\n')[0] === entry.manifest.sha1) return path.join(root, done.split('\n')[1] ?? '');
    const manifestResponse = await fetch(entry.manifest.url, { signal });
    const manifestText = await manifestResponse.text();
    if (sha1(Buffer.from(manifestText)) !== entry.manifest.sha1) throw new Error(`The Java runtime's list did not match Mojang's checksum`);
    const files = Object.entries((JSON.parse(manifestText) as { files: Record<string, RuntimeFile> }).files);
    const total = files.reduce((n, [, f]) => n + (f.downloads?.raw.size ?? 0), 0);
    let received = 0;
    const progress = (n: number) => onProgress({ step: 'java', done: (received += n), total });
    // Directories, then files eight at a time, then links.
    for (const [name, f] of files) if (f.type === 'directory') await fs.mkdir(path.join(root, name), { recursive: true });
    const queue = files.filter(([, f]) => f.type === 'file' && f.downloads);
    await Promise.all(
      Array.from({ length: 8 }, async () => {
        for (let next = queue.shift(); next; next = queue.shift()) {
          const [name, f] = next;
          const target = path.join(root, name);
          await download(f.downloads!.raw.url, target, f.downloads!.raw.sha1, signal, progress);
          if (f.executable && process.platform !== 'win32') await fs.chmod(target, 0o755);
        }
      }),
    );
    if (process.platform !== 'win32') {
      for (const [name, f] of files) {
        if (f.type !== 'link' || !f.target) continue;
        const link = path.join(root, name);
        await fs.rm(link, { force: true });
        await fs.symlink(f.target, link);
      }
    }
    const exe = process.platform === 'win32' ? 'bin/java.exe' : 'bin/java';
    const java = files.map(([name]) => name).filter((n) => n.endsWith(exe)).sort((a, b) => a.length - b.length)[0];
    if (!java) throw new Error(`The Java runtime ${component} has no ${exe}`);
    await fs.writeFile(marker, `${entry.manifest.sha1}\n${java}`);
    return path.join(root, java);
  }

  /**
   * Runs the version's server on `run.universe`'s world until every chunk
   * asked for is saved whole, sends `run.commands`, saves and stops. The
   * user must have agreed to the EULA. Rejects with the server's last words
   * when it fails, or when it makes no progress for STALL_MS; an abort ends
   * it at once.
   *
   * The server runs in `run.universe` itself, its world the folder `world`
   * there: every version reads its settings and world from where it runs,
   * which `--universe` and `--world` do not all take. The jar stays in
   * Cubit's folder of servers, and so do the libraries the servers from
   * 1.18 unpack (their `bundlerRepoDir`), once for every run.
   */
  async run(run: GameRun): Promise<string[]> {
    if (!this.eulaAccepted()) throw new Error('Running the game’s server needs your agreement to the Minecraft EULA first');
    const jar = await this.serverJar(run.version, run.onProgress, run.signal);
    const java = await this.java(run.version, run.onProgress, run.signal);
    const dir = run.universe;
    await fs.writeFile(path.join(dir, 'eula.txt'), `# Agreed in Cubit on ${this.eulaAccepted()} (${EULA_URL})\neula=true\n`);
    const port = await freePort();
    await fs.writeFile(
      path.join(dir, 'server.properties'),
      [
        'server-ip=127.0.0.1',
        `server-port=${port}`,
        'online-mode=false',
        'white-list=true',
        'enforce-whitelist=true',
        'max-players=1',
        'enable-query=false',
        'enable-rcon=false',
        'enable-command-block=false',
        'view-distance=3',
        'simulation-distance=3',
        'spawn-protection=0',
        'max-tick-time=-1',
        'sync-chunk-writes=true',
        'level-name=world',
        '',
      ].join('\n'),
    );
    // An empty white list: nobody joins.
    await fs.writeFile(path.join(dir, 'whitelist.json'), '[]');
    const memory = Math.max(1024, Math.min(4096, Math.floor(os.totalmem() / 1024 / 1024 / 4)));
    run.onProgress({ step: 'start', done: 0, total: 0 });
    const chunkList = run.chunks.flat();
    const world = path.join(dir, 'world');
    const old = onlyAroundSpawn(run.version);
    // 1.2.5 takes the bare word alone.
    const saveAll = /^1\.([2-9]|1[0-2])(\.|$)/.test(run.version) ? 'save-all' : 'save-all flush';
    const replies: string[] = [];
    await new Promise<void>((resolve, reject) => {
      const server: ChildProcess = spawn(
        java,
        [`-Xmx${memory}M`, '-Xms256M', '-Dlog4j2.formatMsgNoLookups=true', `-DbundlerRepoDir=${path.dirname(jar)}`, '-jar', jar, 'nogui'],
        { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true },
      );
      let log = '';
      let phase: 'starting' | 'generating' | 'commands' | 'stopping' = 'starting';
      const commands = [...(run.commands ?? [])];
      const finish = () => {
        phase = 'stopping';
        lastMove = Date.now();
        run.onProgress({ step: 'stop', done: 0, total: 0 });
        say(saveAll);
        say('stop');
      };
      /** Sends the next command, or saves and stops after the last. */
      const next = () => {
        const command = commands.shift();
        if (command === undefined) return finish();
        lastMove = Date.now();
        say(inDimension(command));
      };
      let poll: NodeJS.Timeout | null = null;
      let lastDone = -1;
      let lastMove = Date.now();
      let stalled = false;
      const say = (c: string) => server.stdin?.write(`${c}\n`);
      const inDimension = (c: string) => (run.dimension === 'overworld' ? c : `execute in minecraft:${run.dimension === 'nether' ? 'the_nether' : 'the_end'} run ${c}`);
      const abort = () => server.kill();
      run.signal.addEventListener('abort', abort);
      // Starting may take a while the first time (the libraries unpack); generating moves on every few seconds.
      // A command is answered at once; one unanswered for a minute has gone wrong.
      const watchdog = setInterval(() => {
        if (Date.now() - lastMove > (phase === 'commands' ? COMMAND_MS : STALL_MS)) {
          stalled = true;
          server.kill();
        }
      }, 5000);
      const onData = (data: Buffer) => {
        const text = data.toString();
        log = (log + text).slice(-20000);
        if (phase === 'starting') lastMove = Date.now();
        // A command's answer: the server's own words, success or not.
        if (phase === 'commands') {
          // The console's answer comes after the time and thread, since 1.21 as "System chat: ...".
          const answer = text
            .split(/\r?\n/)
            .map((l) => l.replace(/^\[[^\]]*\] \[[^\]]*\]: (System chat: )?/, '').trim())
            .find((l) => COMMAND_ANSWER.test(l));
          if (answer) {
            replies.push(answer);
            next();
          }
        }
        if (phase === 'starting' && /Done \(/.test(log)) {
          phase = 'generating';
          // Before 1.14 there is no forceload: the spawn's chunks, around the middle of the land, are generated.
          if (!old) for (const box of boxes(run.chunks)) say(inDimension(`forceload add ${box.join(' ')}`));
          poll = setInterval(() => say(saveAll), 2000);
          run.onProgress({ step: 'generate', done: 0, total: run.chunks.length });
        }
        if (phase === 'generating' && /Saved the (game|world)|All chunks are saved|Save complete/.test(text)) {
          void this.native.gameChunksWaiting(world, run.dimension, chunkList).then((waiting) => {
            if (phase !== 'generating') return;
            const done = run.chunks.length - waiting;
            if (done !== lastDone) {
              lastDone = done;
              lastMove = Date.now();
            }
            run.onProgress({ step: 'generate', done, total: run.chunks.length });
            if (waiting > 0) return;
            phase = 'commands';
            if (poll) clearInterval(poll);
            next();
          });
        }
      };
      server.stdout?.on('data', onData);
      server.stderr?.on('data', onData);
      server.on('error', (e) => reject(e));
      server.on('exit', (code) => {
        if (poll) clearInterval(poll);
        clearInterval(watchdog);
        run.signal.removeEventListener('abort', abort);
        void fs.writeFile(path.join(dir, 'server-output.log'), log).catch(() => {});
        if (run.signal.aborted) return reject(new Error('Cancelled'));
        if (phase === 'stopping' && code === 0) return resolve();
        const last = log.trim().split(/\r?\n/).slice(-4).join(' / ');
        if (stalled && phase === 'commands') return reject(new Error(`The game's server did not answer a command and was stopped: ${last}`));
        if (stalled) return reject(new Error(`The game's server made no progress for ${STALL_MS / 60000} minutes and was stopped: ${last}`));
        reject(new Error(`The game's server stopped before it was done (exit ${code}): ${last}`));
      });
    });
    return replies;
  }

  /**
   * A new empty folder for one run's world, under Cubit's folder of game
   * worlds; the worlds of earlier runs are removed first, as only the last
   * one is read from.
   */
  async newUniverse(): Promise<string> {
    const root = this.folder('worlds');
    await fs.rm(root, { recursive: true, force: true });
    const dir = path.join(root, `${Date.now().toString(36)}`);
    await fs.mkdir(dir, { recursive: true });
    return dir;
  }

  /** Removes the worlds of earlier runs. */
  async clearUniverses(): Promise<void> {
    await fs.rm(this.folder('worlds'), { recursive: true, force: true });
  }
}

/**
 * A line of the server answering a command, in the game's own words
 * (assets/minecraft/lang/en_us.json, which the server speaks): placed,
 * generated or loaded (`commands.place.*.success`, GAME_SUCCESS), or why
 * not: nothing could be placed there, no such id, a position out of the
 * world or not loaded, or a command the version does not know.
 */
const COMMAND_ANSWER = /^(Placed "|Generated (structure|jigsaw)|Loaded template "|Failed to (place|generate)|There is no |That position |Expected a |Cannot mix |Unknown or incomplete command|Incorrect argument for command|.*<--\[HERE\])/;

/** The answers of `place` that say it was done. */
export const GAME_SUCCESS = /^(Placed "|Generated (structure|jigsaw)|Loaded template ")/;

/** How long a run may go without starting, generating a chunk more or stopping before it is ended. */
const STALL_MS = 5 * 60_000;
/** How long a command may go unanswered. */
const COMMAND_MS = 60_000;

/** The chunks as boxes of block coordinates the server's forceload takes, at most 256 chunks each. */
export function boxes(chunks: [number, number][]): [number, number, number, number][] {
  if (chunks.length === 0) return [];
  const xs = chunks.map((c) => c[0]);
  const zs = chunks.map((c) => c[1]);
  const [x0, x1, z0, z1] = [Math.min(...xs), Math.max(...xs), Math.min(...zs), Math.max(...zs)];
  const out: [number, number, number, number][] = [];
  for (let x = x0; x <= x1; x += 16) {
    for (let z = z0; z <= z1; z += 16) {
      out.push([x * 16, z * 16, Math.min(x + 15, x1) * 16 + 15, Math.min(z + 15, z1) * 16 + 15]);
    }
  }
  return out;
}
