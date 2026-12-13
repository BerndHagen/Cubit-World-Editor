// What the Bedrock gates share: the Bedrock Dedicated Server of the corpus
// set up in a scratch folder of its own, and a server run that takes
// commands and waits for what it says.
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawn } from 'node:child_process';
import { copyFileSync, existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { corpus } from './lib.mjs';

/** The newest Bedrock server in the corpus, or the one named. */
export function serverVersion(named) {
  const servers = path.join(corpus, 'bedrock', 'servers');
  const version = named ?? (existsSync(servers) ? readdirSync(servers).sort().at(-1) : undefined);
  if (!version) throw new Error(`No Bedrock server in ${servers}`);
  return version;
}

/**
 * A fresh scratch folder `<out>/<name>-<version>` with the server and the
 * world "gate"; returns the folder and the world's.
 */
export function prepare(out, name, version) {
  const servers = path.join(corpus, 'bedrock', 'servers');
  const dir = path.join(out, `${name}-${version}`);
  rmSync(dir, { recursive: true, force: true });
  const link = (from, to) => {
    mkdirSync(to, { recursive: true });
    for (const e of readdirSync(from, { withFileTypes: true })) {
      if (e.name === 'bds.zip' || e.name === 'bds.zip.sha256' || e.name === 'worlds') continue;
      const a = path.join(from, e.name);
      const b = path.join(to, e.name);
      if (e.isDirectory()) link(a, b);
      // Large files the server only reads are linked; everything else is copied, so a file the server rewrites never changes the corpus.
      else if (statSync(a).size > 1024 * 1024) linkSync(a, b);
      else copyFileSync(a, b);
    }
  };
  link(path.join(servers, version), dir);
  const props = path.join(dir, 'server.properties');
  // Nobody joins: the allow list stays on and empty (the server refuses an allow list without Xbox sign-in, so
  // online mode stays on), the server is not shown on the LAN, and its signaling binds to localhost. Bedrock has no
  // setting to bind its game port to localhost only.
  const set = {
    'level-name': 'gate',
    'level-seed': '12345',
    'server-port': '19232',
    'server-portv6': '19233',
    'allow-list': 'true',
    'online-mode': 'true',
    'enable-lan-visibility': 'false',
    'server-ip': '127.0.0.1',
    'content-log-file-enabled': 'false',
  };
  writeFileSync(
    props,
    readFileSync(props, 'utf8')
      .split(/\r?\n/)
      .map((l) => {
        const k = l.replace(/^#\s*/, '').split('=')[0];
        return k in set && l.includes('=') ? `${k}=${set[k]}` : l;
      })
      .join('\n'),
  );
  return { dir, world: path.join(dir, 'worlds', 'gate') };
}

/** Lines the server logs on its own, never an answer to a command. */
const OWN = /AutoCompaction|Level saved|Saving|autosave|ALLOW LIST|Allow list|allowlist|=====|^\s*$/i;

/**
 * Starts the server in `dir`; `send` types a command, `until` waits for a
 * line, `stop` stops it and waits. Its output is kept as it came, in pieces;
 * each wait looks only at what came since it began, so a run of tens of
 * thousands of commands stays as fast and as small as a short one.
 */
export function server(dir) {
  const p = spawn(path.join(dir, process.platform === 'win32' ? 'bedrock_server.exe' : 'bedrock_server'), [], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
  const pieces = [];
  let length = 0;
  const waiters = [];
  const feed = (d) => {
    const text = d.toString();
    pieces.push(text);
    length += text.length;
    for (const w of [...waiters]) {
      w.seen += text;
      if (w.re.test(w.seen)) (waiters.splice(waiters.indexOf(w), 1), w.resolve(w.seen));
    }
  };
  p.stdout.on('data', feed);
  p.stderr.on('data', feed);
  const log = () => pieces.join('');
  let gone = null;
  const exited = new Promise((r) =>
    p.once('exit', (code) => {
      gone = code;
      for (const w of waiters.splice(0)) w.reject(new Error(`the server exited (${code}) before it said ${w.re}; it said:\n${log().slice(-2000)}`));
      r();
    }),
  );
  /** Waits for `re` in what the server says from character `from` of its output on (by default, all of it). */
  const until = (re, ms = 120000, from = 0) =>
    new Promise((resolve, reject) => {
      const seen = from >= length ? '' : log().slice(from);
      if (re.test(seen)) return resolve(seen);
      if (gone !== null) return reject(new Error(`the server exited (${gone}) before it said ${re}`));
      const timer = setTimeout(() => {
        waiters.splice(waiters.indexOf(w), 1);
        reject(new Error(`the server did not say ${re} in ${ms / 1000} s; it said:\n${log().slice(-2000)}`));
      }, ms);
      const done = (f) => (v) => (clearTimeout(timer), f(v));
      const w = { re, seen, resolve: done(resolve), reject: done(reject) };
      waiters.push(w);
    });
  return {
    get log() {
      return log();
    },
    send: (c) => p.stdin.write(`${c}\n`),
    /**
     * Types a command and waits for the server's answer to it: the first
     * line it logs after it that `answer` matches (any line by default), as
     * a string of its own. Lines the server logs on its own, such as its
     * database compacting, are never taken for an answer; over a long run
     * they come between a command and its answer, so a command whose answer
     * names something, as `testforblock` names its position, should say so.
     * Sent one at a time, as the server drops the answers of commands typed
     * faster than it runs them.
     */
    async command(c, ms = 15000, answer = /./) {
      const from = length;
      p.stdin.write(`${c}\n`);
      const line = (text) =>
        text
          .split(/\r?\n/)
          .slice(0, -1)
          .map((l) => /\] (.*\S)/.exec(l)?.[1])
          .find((l) => l !== undefined && !OWN.test(l) && answer.test(l));
      const seen = await until({ test: (text) => line(text) !== undefined, toString: () => `the answer to ${c}` }, ms, from);
      return Buffer.from(line(seen)).toString();
    },
    until,
    stop: async () => {
      p.stdin.write('stop\n');
      const t = setTimeout(() => p.kill(), 60000);
      await exited;
      clearTimeout(t);
    },
  };
}

/** The answer to a command about a block: one naming its position. */
export const at3 = (x, y, z) => new RegExp(`\\b${x},${y},${z}\\b`);

/**
 * Waits until the server has loaded every chunk of `areas` (each
 * [x1, z1, x2, z2], as ticking areas are given): it answers for the air at
 * the top of each (a chunk it has not generated yet is "outside of the
 * world"). At most ten minutes. Returns the chunks, as "x z".
 */
export async function loaded(s, areas) {
  const chunks = new Set();
  for (const [x1, z1, x2, z2] of areas) {
    for (let cx = Math.floor(x1 / 16); cx <= Math.floor(x2 / 16); cx++) for (let cz = Math.floor(z1 / 16); cz <= Math.floor(z2 / 16); cz++) chunks.add(`${cx} ${cz}`);
  }
  const until = Date.now() + 600000;
  let waiting = [...chunks];
  while (waiting.length) {
    const still = [];
    for (const c of waiting) {
      const [cx, cz] = c.split(' ').map(Number);
      // Answered by the position, or, where the chunk is not loaded, by its being outside the world.
      const answer = await s.command(`testforblock ${cx * 16 + 8} 319 ${cz * 16 + 8} air`, 15000, new RegExp(`${at3(cx * 16 + 8, 319, cz * 16 + 8).source}|outside`, 'i'));
      if (!/^Successfully found/.test(answer)) still.push(c);
    }
    waiting = still;
    if (waiting.length && Date.now() > until) throw new Error(`${waiting.length} of ${chunks.size} chunks of the ticking areas never loaded, first ${waiting[0]}`);
    if (waiting.length) await new Promise((r) => setTimeout(r, 5000));
  }
  console.log(`      ${chunks.size} chunks loaded`);
  return chunks;
}

/** The server saves a chunk it generated only once something in it changed: a block set and taken away again at its top. */
export async function touch(s, chunks) {
  for (const c of chunks) {
    const [cx, cz] = c.split(' ').map(Number);
    const at = `${cx * 16 + 8} 319 ${cz * 16 + 8}`;
    if ((await s.command(`setblock ${at} stone`)) !== 'Block placed' || (await s.command(`setblock ${at} air`)) !== 'Block placed') {
      throw new Error(`The server did not change chunk ${c}`);
    }
  }
}

/**
 * Puts a behavior pack into the world `world` of the server in `dir` whose
 * script tells what the game itself has, through its Script API
 * (@minecraft/server 2.0.0): `scriptevent cubit:cell x1 y1 z1 x2 y2 z2` is
 * answered with each biome of the Overworld's blocks in that box
 * (`Dimension.getBiome`) and how many blocks have it, `scriptevent
 * cubit:names` with every biome the game has, and `scriptevent cubit:block
 * x y z` with a block: its type, its item and the item's name (where the
 * game names a bed's or a banner's colour, or a pot's plant), its slots and
 * what they hold, and a piston's state; `scriptevent cubit:entities <tag>`
 * with every entity loaded ({@link gameEntities}); `scriptevent cubit:types`
 * with every entity type ({@link gameEntityTypes}). The server logs what scripts say
 * only with its content log on the console, which this turns on. Call
 * before the server first opens the world.
 */
export function scriptProbe(dir, world) {
  const uuid = (n) => `c0b17000-0000-4000-8000-00000000000${n}`;
  const pack = path.join(world, 'behavior_packs', 'cubit_probe');
  mkdirSync(path.join(pack, 'scripts'), { recursive: true });
  writeFileSync(
    path.join(pack, 'manifest.json'),
    JSON.stringify({
      format_version: 2,
      header: { name: 'Cubit biome probe', uuid: uuid(1), version: [1, 0, 0], min_engine_version: [1, 21, 0] },
      modules: [{ type: 'script', language: 'javascript', uuid: uuid(2), version: [1, 0, 0], entry: 'scripts/main.js' }],
      dependencies: [{ module_name: '@minecraft/server', version: '2.0.0' }],
    }),
  );
  writeFileSync(
    path.join(pack, 'scripts', 'main.js'),
    `import { BiomeTypes, EntityTypes, system, world } from '@minecraft/server';
system.afterEvents.scriptEventReceive.subscribe((e) => {
  if (e.id === 'cubit:entities') {
    let n = 0;
    for (const dimension of ['overworld', 'nether', 'the_end']) {
      for (const a of world.getDimension(dimension).getEntities()) {
        const r = a.getRotation();
        let rides = null;
        const items = [];
        try { rides = a.getComponent('minecraft:riding')?.entityRidingOn?.id ?? null; } catch {}
        try {
          const c = a.getComponent('minecraft:inventory')?.container;
          if (c) for (let i = 0; i < c.size; i++) { const s = c.getItem(i); if (s) items.push(s.typeId + '*' + s.amount); }
        } catch {}
        console.warn('CUBIT entity ' + e.message + ' ' + JSON.stringify({ dimension, type: a.typeId, id: a.id, at: [a.location.x, a.location.y, a.location.z], rotation: [r.y, r.x], name: a.nameTag, rides, items }));
        n++;
      }
    }
    console.warn('CUBIT entities ' + e.message + ' ' + n);
    return;
  }
  if (e.id === 'cubit:types') {
    console.warn('CUBIT types ' + EntityTypes.getAll().map((t) => t.id).sort().join(' '));
    return;
  }
  if (e.id === 'cubit:names') {
    console.warn('CUBIT names ' + BiomeTypes.getAll().map((b) => b.id).sort().join(' '));
    return;
  }
  if (e.id === 'cubit:block') {
    const [x, y, z] = e.message.split(' ').map(Number);
    const key = 'CUBIT block ' + e.message.replaceAll(' ', ',') + ' ';
    try {
      const b = world.getDimension('overworld').getBlock({ x, y, z });
      const item = b.getItemStack(1, true);
      const inv = b.getComponent('minecraft:inventory');
      const held = [];
      if (inv) for (let i = 0; i < inv.container.size; i++) { const s = inv.container.getItem(i); if (s) held.push(s.typeId + '*' + s.amount); }
      const answer = { type: b.typeId, item: item?.typeId ?? null, name: item?.localizationKey ?? null, slots: inv ? inv.container.size : null, holds: held, piston: b.getComponent('minecraft:piston')?.state ?? null };
      console.warn(key + JSON.stringify(answer));
    } catch (err) {
      console.warn(key + JSON.stringify({ error: String(err) }));
    }
    return;
  }
  if (e.id !== 'cubit:cell') return;
  const [x1, y1, z1, x2, y2, z2] = e.message.split(' ').map(Number);
  const counts = new Map();
  try {
    const d = world.getDimension('overworld');
    for (let x = x1; x <= x2; x++) for (let y = y1; y <= y2; y++) for (let z = z1; z <= z2; z++) {
      const id = d.getBiome({ x, y, z }).id;
      counts.set(id, (counts.get(id) ?? 0) + 1);
    }
    console.warn('CUBIT cell ' + e.message.replaceAll(' ', ',') + ' ' + [...counts].map(([k, v]) => k + '=' + v).join(' '));
  } catch (err) {
    console.warn('CUBIT cell ' + e.message.replaceAll(' ', ',') + ' error ' + String(err).replaceAll(' ', '_'));
  }
});
`,
  );
  writeFileSync(path.join(world, 'world_behavior_packs.json'), JSON.stringify([{ pack_id: uuid(1), version: [1, 0, 0] }]));
  const props = path.join(dir, 'server.properties');
  writeFileSync(props, readFileSync(props, 'utf8').replace(/content-log-console-output-enabled=\w+/, 'content-log-console-output-enabled=true'));
}

/** What the game says of the block at `at`, through {@link scriptProbe}: `{ type, item, name, slots, holds, piston }`. */
export async function blockInfo(s, at) {
  const key = `CUBIT block ${at.join(',')} `;
  const line = await s.command(`scriptevent cubit:block ${at.join(' ')}`, 30000, new RegExp(key));
  return JSON.parse(line.slice(line.indexOf(key) + key.length));
}

/** The game's biomes of the blocks from `from` to `to` (both included), through {@link scriptProbe}: a Map of biome id to count. */
export async function biomesIn(s, from, to) {
  const key = [...from, ...to].join(',');
  const line = await s.command(`scriptevent cubit:cell ${[...from, ...to].join(' ')}`, 30000, new RegExp(`CUBIT cell ${key} `));
  const rest = line.slice(line.indexOf(`CUBIT cell ${key} `) + `CUBIT cell ${key} `.length).trim();
  if (rest.startsWith('error')) throw new Error(`the game could not tell the biomes from ${from} to ${to}: ${rest}`);
  return new Map(rest.split(' ').map((p) => [p.split('=')[0], Number(p.split('=')[1])]));
}

/**
 * Every entity the game has loaded, in all three dimensions, through
 * {@link scriptProbe}: `{ dimension, type, id, at, rotation, name, rides,
 * items }` each, `id` the entity's unique id as a decimal string, `at` its
 * position, as the Script API gives them (`Entity.id`, `location`,
 * `getRotation()` as yaw and pitch, `nameTag`), `rides` the id of the
 * entity it rides or null, `items` what its inventory holds, as
 * `type*amount`.
 */
let entityAsks = 0;
export async function gameEntities(s) {
  const tag = `ask${++entityAsks}`;
  const from = s.log.length;
  const done = new RegExp(`CUBIT entities ${tag} (\\d+)`);
  s.send(`scriptevent cubit:entities ${tag}`);
  const seen = await s.until(done, 60000, from);
  const count = Number(done.exec(seen)[1]);
  const key = `CUBIT entity ${tag} `;
  const entities = s.log
    .slice(from)
    .split(/\r?\n/)
    .filter((l) => l.includes(key))
    .map((l) => JSON.parse(l.slice(l.indexOf(key) + key.length)));
  if (entities.length !== count) throw new Error(`the game told ${entities.length} entities of ${count}`);
  return entities;
}

/** Every entity type the game has, as ids such as minecraft:cow, through {@link scriptProbe}. */
export async function gameEntityTypes(s) {
  const line = await s.command('scriptevent cubit:types', 30000, /CUBIT types /);
  return line.slice(line.indexOf('CUBIT types ') + 'CUBIT types '.length).trim().split(' ');
}

/** Every biome the game has, as ids such as minecraft:plains, through {@link scriptProbe}. */
export async function gameBiomes(s) {
  const line = await s.command('scriptevent cubit:names', 30000, /CUBIT names /);
  return line.slice(line.indexOf('CUBIT names ') + 'CUBIT names '.length).trim().split(' ');
}
