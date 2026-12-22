// A server run with players in it: what the gates about players share.
import { execFileSync, spawn } from 'node:child_process';
import { appendFileSync, existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { joinServer, packetIds, protocolOf } from './bot.mjs';
import { corpus, prepare, repo } from './lib.mjs';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * [prepare], open to whoever joins, and with no monsters to hurt them; the difficulty stays easy, as peaceful would heal
 * and feed them. Packets go uncompressed: 26.4 frames compressed ones another way, which bot.mjs does not speak.
 */
export function prepareOpen(out, name, version, port) {
  const prepared = prepare(out, name, version, port);
  appendFileSync(path.join(prepared.dir, 'server.properties'), 'spawn-monsters=false\nnetwork-compression-threshold=-1\nwhite-list=false\nenforce-whitelist=false\n');
  return prepared;
}

/**
 * Runs the server in `dir`; once it is up, the players named log in and
 * `withPlayers(say, bots)` runs, `say` sending console commands; then the server
 * stops, saving them. Resolves with the server's log. `jvm` is what to run,
 * `-jar server.jar` unless given, `args` what the server is told besides,
 * `seen` gets each packet the players are sent.
 */
export function session({ dir, java, version, port, players = ['Cubit'], jvm = ['-jar', 'server.jar'], args = [], seen }, withPlayers) {
  return new Promise((resolve, reject) => {
    const heap = process.env.CUBIT_GATE_HEAP ?? '4G';
    const server = spawn(java, [`-Xmx${heap}`, ...jvm, ...args, 'nogui'], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
    let log = '';
    let started = false;
    const say = (c) => server.stdin.write(`${c}\n`);
    const onData = (d) => {
      log += d;
      if (started || !/Done \(/.test(log)) return;
      started = true;
      (async () => {
        const protocol = protocolOf(version);
        const ids = protocol >= 764 ? packetIds(version, java) : null;
        const bots = [];
        for (const name of players) bots.push(await joinServer({ port, protocol, ids, name, log: (l) => console.log(`  ${name}: ${l}`), seen }));
        // The server places the players a moment after the login.
        await sleep(2500);
        await withPlayers(say, bots);
        await sleep(1500);
        say('stop');
        await sleep(500);
        for (const bot of bots) bot.close();
      })().catch((e) => {
        log += `\nGATE: ${e.message}\n`;
        say('stop');
      });
    };
    server.stdout.on('data', onData);
    server.stderr.on('data', onData);
    const timer = setTimeout(() => server.kill(), 300000);
    server.on('exit', (code) => {
      clearTimeout(timer);
      writeFileSync(path.join(dir, `run-${Date.now()}.log`), log);
      code === 0 ? resolve(log) : reject(new Error(`server exited ${code}`));
    });
  });
}

/**
 * The stack of `id` in what the server printed of a player, as text with
 * everything nested in it: the braces after the `{` that holds
 * `id: "minecraft:<id>"` at its own level, quotes respected. Found by its
 * `id:` key, as the recipe book names items too.
 */
export function stackText(data, id) {
  const at = data.search(new RegExp(`\\bid: ?"minecraft:${id}"`));
  if (at < 0) return '';
  let depth = 0;
  let quote = null;
  let start = -1;
  for (let i = at; i >= 0; i--) {
    const ch = data[i];
    if (ch === '}') depth++;
    else if (ch === '{') {
      if (depth === 0) {
        start = i;
        break;
      }
      depth--;
    }
  }
  if (start < 0) return '';
  depth = 0;
  for (let i = start; i < data.length; i++) {
    const ch = data[i];
    if (quote) {
      if (ch === '\\') i++;
      else if (ch === quote) quote = null;
    } else if (ch === '"' || ch === "'") quote = ch;
    else if (ch === '{' || ch === '[') depth++;
    else if (ch === '}' || ch === ']') {
      depth--;
      if (depth === 0) return data.slice(start, i + 1);
    }
  }
  return '';
}

/**
 * A copy of the version's server in `dir` that takes whoever joins for the
 * world's owner (OwnerPatch.java), as `jvm` for [session].
 */
export function ownerServer(dir, version) {
  const home = path.join(corpus, 'servers', version);
  const inner = path.join(home, 'versions', version, `server-${version}.jar`);
  const jar = existsSync(inner) ? inner : path.join(home, 'server.jar');
  let names = { type: 'net/minecraft/server/dedicated/DedicatedServer', method: 'isSingleplayerOwner', argument: 'net/minecraft/server/players/NameAndId' };
  const mappings = path.join(corpus, 'mappings', `${version}.txt`);
  // Since 26.1 the server's names are its own.
  if (existsSync(mappings)) {
    const lines = readFileSync(mappings, 'utf8').split(/\r?\n/);
    const obfuscated = (name) => lines.find((l) => l.startsWith(`${name} -> `))?.match(/-> (\S+):/)?.[1];
    const type = lines.findIndex((l) => l.startsWith('net.minecraft.server.dedicated.DedicatedServer -> '));
    const method = lines.slice(type).find((l) => /boolean isSingleplayerOwner\(/.test(l)).match(/\((\S+)\) -> (\S+)/);
    names = { type: obfuscated('net.minecraft.server.dedicated.DedicatedServer'), method: method[2], argument: obfuscated(method[1]) ?? method[1] };
  }
  const jdk = path.join(corpus, 'java', 'jdk');
  const java = path.join(jdk, readdirSync(jdk)[0], 'bin', process.platform === 'win32' ? 'java.exe' : 'java');
  execFileSync(java, [path.join(repo, 'tools', 'gate', 'OwnerPatch.java'), jar, names.type.replaceAll('.', '/'), names.method, names.argument.replaceAll('.', '/'), path.join(dir, 'owner.jar')], { stdio: 'inherit' });
  const jars = (d) => (existsSync(d) ? readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? jars(path.join(d, e.name)) : e.name.endsWith('.jar') ? [path.join(d, e.name)] : [])) : []);
  const main = /^1\.1[45]/.test(version) ? 'net.minecraft.server.MinecraftServer' : 'net.minecraft.server.Main';
  return ['-cp', ['owner.jar', ...jars(path.join(home, 'libraries'))].join(path.delimiter), main];
}
