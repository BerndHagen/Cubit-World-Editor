// Pruning gate: every chunk outside a kept area deleted, but those players
// spent time in. A player (tools/gate/bot.mjs) stands where it logged in
// for 75 seconds in creative mode, so the server counts time played in the
// chunks around it (their InhabitedTime). The game writes a chunk, and so
// its time, only when something in it changed: the server sets a gold
// marker at Q, where the player stands, so Q's chunk is saved with its
// time. Cubit puts gold markers at K, in the kept area (x -256 to -225,
// z 0 to 15, chunks -16 and -15, 0), and at P far from both (chunk 14,
// -14), saves, prunes the
// dimension down to the kept area keeping chunks played in for a minute
// (`cubit stage ... prune ... inhabited 1`) and saves. Then K's and Q's
// markers must be there, P's chunk gone from disk, and the server, loading
// P, must make it anew without the marker.
//
// With --negative the prune is discarded: P's marker stays, its check fails.
//
// The bot stays only on versions whose keep-alive it answers in play: 1.16.5, and 1.20.6 on.
//
//   node tools/gate/prune.mjs <version>... [--negative] [--out <folder>]
import { spawn } from 'node:child_process';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { gunzipSync } from 'node:zlib';

import { joinServer, packetIds, protocolOf } from './bot.mjs';
import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25617);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** The block names in a one-block export. */
const exported = (file) => [...gunzipSync(readFileSync(file)).toString('latin1').matchAll(/minecraft:[a-z_]+/g)].map((m) => m[0]);

/**
 * The server with the bot logged in for `seconds`, then a gold block set
 * where it stands (so its chunk is saved with the time played), then
 * stopped; resolves with its log.
 */
function played(dir, java, version, seconds) {
  return new Promise((resolve, reject) => {
    const server = spawn(java, [`-Xmx${process.env.CUBIT_GATE_HEAP ?? '4G'}`, '-jar', 'server.jar', 'nogui'], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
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
        const bot = await joinServer({ port: PORT, protocol, ids });
        await sleep(2500);
        // Creative: nothing hurts it. It stays where it logged in (the bot confirms no teleport).
        say('gamemode creative Cubit');
        await sleep(seconds * 1000);
        const at = /Cubit\[[^\]]*\] logged in with entity id \d+ at \((-?[\d.]+), (-?[\d.]+), (-?[\d.]+)\)/.exec(log);
        if (at) say(`setblock ${Math.floor(Number(at[1]))} 120 ${Math.floor(Number(at[3]))} minecraft:gold_block`);
        await sleep(1000);
        say('stop');
        await sleep(500);
        bot.close();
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
      writeFileSync(path.join(dir, 'played.log'), log);
      code === 0 ? resolve(log) : reject(new Error(`server exited ${code}`));
    });
  });
}

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'prune', version, PORT);
  appendFileSync(path.join(dir, 'server.properties'), 'spawn-monsters=false\nwhite-list=false\nenforce-whitelist=false\n');
  const step = (args) => {
    const r = cubit(['stage', world, ...args], env);
    console.log(`  ${args[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    return r;
  };
  const blockAt = (x, y, z) => {
    const file = path.join(dir, `probe-${x}-${y}-${z}.schem`);
    return cubit(['stage', world, 'export', `${x}`, `${y}`, `${z}`, `${x}`, `${y}`, `${z}`, file], env).ok ? exported(file).find((n) => n !== 'minecraft:air') ?? 'minecraft:air' : 'unreadable';
  };

  const log = await played(dir, java, version, 75);
  if (/GATE:/.test(log)) {
    console.log(`  the player could not play: ${/GATE: (.*)/.exec(log)[1]}`);
    return false;
  }
  const K = [-235, 120, 5];
  const at = /Cubit\[[^\]]*\] logged in with entity id \d+ at \((-?[\d.]+), (-?[\d.]+), (-?[\d.]+)\)/.exec(log);
  if (!at) {
    console.log('  the server did not say where the player logged in');
    return false;
  }
  const Q = [Math.floor(Number(at[1])), 120, Math.floor(Number(at[3]))];
  const P = [230, 120, -215];
  for (const [x, y, z] of [K, P]) if (!step(['fill', `${x}`, `${y}`, `${z}`, `${x}`, `${y}`, `${z}`, 'gold_block']).ok) return false;
  if (!step(['save']).ok) return false;
  const pruned = step(['prune', '-256', '0', '-225', '15', 'inhabited', '1']);
  if (!pruned.ok) return false;
  const kept = Number(/, (\d+) kept as players spent long enough in them/.exec(pruned.out)?.[1] ?? 0);
  if (!step([negative ? 'discard' : 'save']).ok) return false;
  const marks = { K: blockAt(...K), Q: blockAt(...Q), P: blockAt(...P) };
  console.log(`  after: K ${marks.K}, Q ${marks.Q}, P ${marks.P}; ${kept} chunks kept for the time played in them`);
  console.log(`  verify: ${verify(world)}`);
  // (A deleted chunk exports as air; the server's check below says whether P's is made anew.)
  const onDisk = marks.K === 'minecraft:gold_block' && marks.Q === 'minecraft:gold_block' && kept > 0;

  const expected = [
    blockIs('KEPT', K, 'gold_block'),
    blockIs('PLAYED', Q, 'gold_block'),
    blockIs('P-MADE-ANEW', P, 'gold_block', true),
  ];
  const served = await runServer(dir, java, [...forceload(version, [224, -224, 239, -209]), ...forceload(version, [-240, 0, -225, 15]), 'say LOADED', '', ...expected.map((e) => e[1])]);
  const ok = report({ expected, log: served, negative, extraOk: onDisk });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
