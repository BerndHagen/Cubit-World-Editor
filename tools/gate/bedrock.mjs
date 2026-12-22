// What the Bedrock gates share: the Bedrock Dedicated Server of the corpus
// set up in a scratch folder of its own, and a server run that takes
// commands and waits for what it says.
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawn } from 'node:child_process';
import { copyFileSync, existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { corpus } from './lib.mjs';
import { scratch } from './scratch.mjs';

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
  const dir = scratch(path.join(out, `${name}-${version}`));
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
  // Gates that run side by side each have their own, as with a Java server's.
  const port = process.env.CUBIT_GATE_PORT ? Number(process.env.CUBIT_GATE_PORT) + 2 : 19232;
  const set = {
    'level-name': 'gate',
    'level-seed': '12345',
    'server-port': String(port),
    'server-portv6': String(port + 1),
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

/**
 * Switches on a world's experiments by name (`gametest`, the "Beta APIs"
 * that GameTest's simulated players need), as the game's own world settings
 * keep them: `experiments` in `level.dat` with each one a byte, and
 * `experiments_ever_used` and `saved_with_toggled_experiments` set. The file
 * is an 8-byte header (storage version, length; little-endian) and a
 * little-endian NBT compound, read and written whole; an `experiments`
 * compound already there is replaced. Call while the server is stopped.
 */
export function withExperiments(world, names) {
  const file = path.join(world, 'level.dat');
  const b = readFileSync(file);
  let i = 8;
  const read = (t) => {
    switch (t) {
      case 1: return [t, b.readInt8(i++)];
      case 2: { const v = b.readInt16LE(i); i += 2; return [t, v]; }
      case 3: { const v = b.readInt32LE(i); i += 4; return [t, v]; }
      case 4: { const v = b.readBigInt64LE(i); i += 8; return [t, v]; }
      case 5: { const v = b.readFloatLE(i); i += 4; return [t, v]; }
      case 6: { const v = b.readDoubleLE(i); i += 8; return [t, v]; }
      case 7: { const n = b.readInt32LE(i); const v = b.subarray(i + 4, i + 4 + n); i += 4 + n; return [t, v]; }
      case 8: { const n = b.readUInt16LE(i); const v = b.subarray(i + 2, i + 2 + n); i += 2 + n; return [t, v]; }
      case 9: { const et = b[i]; const n = b.readInt32LE(i + 1); i += 5; const items = []; for (let k = 0; k < n; k++) items.push(read(et)[1]); return [t, { et, items }]; }
      case 10: { const entries = []; for (;;) { const tt = b[i++]; if (tt === 0) return [t, entries]; const n = b.readUInt16LE(i); const name = b.subarray(i + 2, i + 2 + n); i += 2 + n; entries.push([name, read(tt)]); } }
      case 11: { const n = b.readInt32LE(i); const v = b.subarray(i + 4, i + 4 + 4 * n); i += 4 + 4 * n; return [t, v]; }
      case 12: { const n = b.readInt32LE(i); const v = b.subarray(i + 4, i + 4 + 8 * n); i += 4 + 8 * n; return [t, v]; }
      default: throw new Error(`level.dat: tag kind ${t}`);
    }
  };
  const u16 = (n) => { const x = Buffer.alloc(2); x.writeUInt16LE(n); return x; };
  const i32 = (n) => { const x = Buffer.alloc(4); x.writeInt32LE(n); return x; };
  const write = ([t, v]) => {
    switch (t) {
      case 1: return Buffer.from([v & 255]);
      case 2: { const x = Buffer.alloc(2); x.writeInt16LE(v); return x; }
      case 3: return i32(v);
      case 4: { const x = Buffer.alloc(8); x.writeBigInt64LE(v); return x; }
      case 5: { const x = Buffer.alloc(4); x.writeFloatLE(v); return x; }
      case 6: { const x = Buffer.alloc(8); x.writeDoubleLE(v); return x; }
      case 7: return Buffer.concat([i32(v.length), v]);
      case 8: return Buffer.concat([u16(v.length), v]);
      case 9: return Buffer.concat([Buffer.from([v.et]), i32(v.items.length), ...v.items.map((x) => write([v.et, x]))]);
      case 10: return Buffer.concat([...v.map(([name, tag]) => Buffer.concat([Buffer.from([tag[0]]), u16(name.length), name, write(tag)])), Buffer.from([0])]);
      case 11: return Buffer.concat([i32(v.length / 4), v]);
      case 12: return Buffer.concat([i32(v.length / 8), v]);
    }
    throw new Error(`level.dat: tag kind ${t}`);
  };
  if (b[i] !== 10) throw new Error('level.dat does not hold a compound');
  const rootName = b.subarray(i + 3, i + 3 + b.readUInt16LE(i + 1));
  i += 3 + rootName.length;
  const [, root] = read(10);
  const flags = ['experiments_ever_used', ...names, 'saved_with_toggled_experiments'].map((n) => [Buffer.from(n), [1, 1]]);
  const kept = root.filter(([name]) => name.toString() !== 'experiments');
  const body = Buffer.concat([Buffer.from([10]), u16(rootName.length), rootName, write([10, [...kept, [Buffer.from('experiments'), [10, flags]]]])]);
  writeFileSync(file, Buffer.concat([b.subarray(0, 4), i32(body.length), body]));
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

/** The answer to a command about a block: one naming its position (not part of a longer number, a negative one included: `\b` finds no edge before a minus sign). */
export const at3 = (x, y, z) => new RegExp(`(?<![\\d-])${x},${y},${z}(?!\\d)`);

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
 * what they hold (`at`, by slot, and each stack's name, lore, enchantments
 * and damage, `details`), a piston's state, a sign's two sides
 * (text, dye, waxed) and a jukebox's record; `cubit:fill`, `cubit:sign` and
 * `cubit:record` have the game fill a container's slot, write a sign's
 * side and put a record in a jukebox; `scriptevent cubit:entities <tag>`
 * with every entity loaded ({@link gameEntities}); `scriptevent cubit:types`
 * with every entity type ({@link gameEntityTypes}); `scriptevent cubit:world`
 * with the world's difficulty, spawn, time and hardcore ({@link gameWorld});
 * and, for tools/registry/bedrock-items.mjs, `cubit:item-types` (every item
 * type with a new stack's size, durability and name key), `cubit:item-barrels`
 * (a new stack of each into barrels) and `cubit:enchant-items` (the
 * enchantments each item takes, and the pairs the game keeps off one item:
 * it refuses those by throwing, not by answering no). A block's answer
 * names each slot's item by its name key (`keys`), which tells a bed's
 * colour. The server logs what scripts say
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
      // The data module lets the pack hold structures (structures/<namespace>/<name>.mcstructure, loaded as <namespace>:<name>).
      modules: [
        { type: 'script', language: 'javascript', uuid: uuid(2), version: [1, 0, 0], entry: 'scripts/main.js' },
        { type: 'data', uuid: uuid(3), version: [1, 0, 0] },
      ],
      dependencies: [{ module_name: '@minecraft/server', version: '2.0.0' }],
    }),
  );
  writeFileSync(
    path.join(pack, 'scripts', 'main.js'),
    `import { BiomeTypes, BlockPermutation, EnchantmentTypes, EntityTypes, ItemStack, ItemTypes, SignSide, system, world } from '@minecraft/server';
const itemIds = () => ItemTypes.getAll().map((t) => t.id).sort();
const enchantmentTypes = () => EnchantmentTypes.getAll().sort((a, b) => (a.id < b.id ? -1 : 1));
function playerReport(p) {
  const r = {};
  const tryIt = (k, f) => { try { r[k] = f(); } catch (err) { r[k] = 'error: ' + String(err); } };
  tryIt('name', () => p.name);
  tryIt('id', () => p.id);
  tryIt('at', () => [p.location.x, p.location.y, p.location.z]);
  tryIt('rotation', () => { const q = p.getRotation(); return [q.y, q.x]; });
  tryIt('dimension', () => p.dimension.id);
  tryIt('gameMode', () => p.getGameMode());
  tryIt('health', () => p.getComponent('minecraft:health').currentValue);
  for (const a of ['player.hunger', 'player.saturation', 'player.exhaustion']) tryIt(a, () => p.getComponent('minecraft:' + a)?.currentValue ?? null);
  tryIt('level', () => p.level);
  tryIt('xpAtLevel', () => p.xpEarnedAtCurrentLevel);
  tryIt('xpNeeded', () => p.totalXpNeededForNextLevel);
  tryIt('air', () => p.getComponent('minecraft:breathable')?.airSupply ?? null);
  tryIt('totalXp', () => p.getTotalXp());
  tryIt('selectedSlot', () => p.selectedSlotIndex);
  tryIt('flying', () => p.isFlying);
  tryIt('spawn', () => { const s = p.getSpawnPoint(); return s ? [s.x, s.y, s.z, s.dimension.id] : null; });
  const stack = (s) => {
    if (!s) return null;
    const out = { type: s.typeId, amount: s.amount, key: s.localizationKey };
    try { if (s.nameTag) out.name = s.nameTag; } catch {}
    try { const l = s.getLore(); if (l.length) out.lore = l; } catch {}
    try { const e = s.getComponent('minecraft:enchantable')?.getEnchantments(); if (e?.length) out.enchantments = e.map((x) => x.type.id + ':' + x.level); } catch {}
    try { const d = s.getComponent('minecraft:durability'); if (d && d.damage) out.damage = d.damage; } catch {}
    return out;
  };
  tryIt('inventory', () => { const c = p.getComponent('minecraft:inventory').container; const o = {}; for (let i = 0; i < c.size; i++) { const s = stack(c.getItem(i)); if (s) o[i] = s; } return o; });
  tryIt('equipment', () => { const q = p.getComponent('minecraft:equippable'); const o = {}; for (const slot of ['Head', 'Chest', 'Legs', 'Feet', 'Offhand']) { const s = stack(q.getEquipment(slot)); if (s) o[slot] = s; } return o; });
  return r;
}
world.beforeEvents.playerLeave.subscribe((e) => {
  console.warn('CUBIT player-leaving ' + JSON.stringify(playerReport(e.player)));
});
world.afterEvents.playerSpawn.subscribe((e) => {
  console.warn('CUBIT player-spawned ' + JSON.stringify({ initial: e.initialSpawn, ...playerReport(e.player) }));
});
system.afterEvents.scriptEventReceive.subscribe((e) => {
  if (e.id === 'cubit:enchant-chests') {
    // Each enchantment at its highest level on the first of these items that takes it, in chests from x z on, 27 to a chest.
    const [x0, y, z] = e.message.split(' ').map(Number);
    const items = ['minecraft:diamond_sword', 'minecraft:bow', 'minecraft:crossbow', 'minecraft:trident', 'minecraft:mace', 'minecraft:fishing_rod', 'minecraft:diamond_pickaxe', 'minecraft:diamond_helmet', 'minecraft:diamond_chestplate', 'minecraft:diamond_leggings', 'minecraft:diamond_boots', 'minecraft:elytra', 'minecraft:shears', 'minecraft:flint_and_steel', 'minecraft:shield', 'minecraft:carrot_on_a_stick', 'minecraft:brush', 'minecraft:diamond_spear', 'minecraft:book'];
    const d = world.getDimension('overworld');
    const all = (EnchantmentTypes.getAll ? EnchantmentTypes.getAll() : []).map((t) => t.id).sort();
    let n = 0;
    for (const id of all) {
      const type = EnchantmentTypes.get(id);
      let placed = null;
      for (const item of items) {
        try {
          const s = new ItemStack(item, 1);
          const en = s.getComponent('minecraft:enchantable');
          if (!en) continue;
          const want = { type, level: type.maxLevel };
          if (!en.canAddEnchantment(want)) continue;
          en.addEnchantment(want);
          const chest = d.getBlock({ x: x0 + Math.floor(n / 27) * 2, y, z }).getComponent('minecraft:inventory').container;
          chest.setItem(n % 27, s);
          placed = item;
          break;
        } catch {}
      }
      console.warn('CUBIT enchant ' + JSON.stringify({ n: placed ? n : null, id, maxLevel: type.maxLevel, item: placed }));
      if (placed) n++;
    }
    console.warn('CUBIT enchants ' + all.length);
    return;
  }
  if (e.id === 'cubit:spawn') {
    // An entity of a type, at x y z, as the game makes one (an item: a named, enchanted, worn sword on the ground).
    const [type, x, y, z] = e.message.split(' ');
    const at = { x: Number(x), y: Number(y), z: Number(z) };
    const key = 'CUBIT spawn ' + type + ' ';
    try {
      const d = world.getDimension('overworld');
      // An item: a sword named "Dropped", with a line of lore, Sharpness 4 and wear 9.
      const sword = () => {
        const s = new ItemStack('minecraft:diamond_sword', 1);
        s.nameTag = 'Dropped';
        s.setLore(['Lore one']);
        s.getComponent('minecraft:enchantable').addEnchantment({ type: EnchantmentTypes.get('sharpness'), level: 4 });
        s.getComponent('minecraft:durability').damage = 9;
        return s;
      };
      const made = type === 'minecraft:item' ? d.spawnItem(sword(), at) : d.spawnEntity(type, at);
      console.warn(key + JSON.stringify({ id: made.id }));
    } catch (err) {
      console.warn(key + JSON.stringify({ error: String(err) }));
    }
    return;
  }
  if (e.id === 'cubit:world') {
    // What the game says of the world itself: difficulty, spawn, time, weather, hardcore, default game mode.
    const r = {};
    const tryIt = (k, f) => { try { r[k] = f(); } catch (err) { r[k] = 'error: ' + String(err); } };
    tryIt('difficulty', () => world.getDifficulty());
    tryIt('spawn', () => { const s = world.getDefaultSpawnLocation(); return [s.x, s.y, s.z]; });
    tryIt('timeOfDay', () => world.getTimeOfDay());
    tryIt('day', () => world.getDay());
    tryIt('absoluteTime', () => world.getAbsoluteTime());
    tryIt('weather', () => world.getDimension('overworld').getWeather());
    tryIt('hardcore', () => world.isHardcore);
    tryIt('defaultGameMode', () => world.getDefaultGameMode());
    console.warn('CUBIT world ' + e.message + ' ' + JSON.stringify(r));
    return;
  }
  if (e.id === 'cubit:item-types') {
    // Every item type: a new stack's size limit, name key, durability and whether it takes enchantments.
    const tag = e.message;
    const all = itemIds();
    system.runJob((function* () {
      for (const id of all) {
        const r = { id };
        try {
          const s = new ItemStack(id, 1);
          r.max = s.maxAmount;
          r.key = s.localizationKey;
          const d = s.getComponent('minecraft:durability');
          if (d) r.durability = d.maxDurability;
          r.enchantable = !!s.getComponent('minecraft:enchantable');
        } catch (err) { r.error = String(err); }
        console.warn('CUBIT itemtype ' + tag + ' ' + JSON.stringify(r));
        yield;
      }
      console.warn('CUBIT itemtypes ' + tag + ' ' + all.length);
    })());
    return;
  }
  if (e.id === 'cubit:item-barrels') {
    // A new stack of one of every item type into the barrels from x0 y z0 on, \`width\` to a row, 27 to a barrel.
    const [x0, y, z0, width] = e.message.split(' ').map(Number);
    const d = world.getDimension('overworld');
    const all = itemIds();
    system.runJob((function* () {
      let k = 0;
      for (const id of all) {
        try {
          const s = new ItemStack(id, 1);
          const b = Math.floor(k / 27);
          d.getBlock({ x: x0 + (b % width), y, z: z0 + Math.floor(b / width) }).getComponent('minecraft:inventory').container.setItem(k % 27, s);
          console.warn('CUBIT barrel-item ' + JSON.stringify({ k, id }));
          k++;
        } catch (err) {
          console.warn('CUBIT barrel-item ' + JSON.stringify({ k: null, id, error: String(err) }));
        }
        yield;
      }
      console.warn('CUBIT barrel-items ' + k);
    })());
    return;
  }
  if (e.id === 'cubit:enchant-items') {
    // Which enchantments each item takes (at level 1), then the pairs that exclude each other on an item taking both.
    const tag = e.message;
    const types = enchantmentTypes();
    const all = itemIds();
    system.runJob((function* () {
      const takes = new Map();
      for (const id of all) {
        let en = null;
        try { en = new ItemStack(id, 1).getComponent('minecraft:enchantable'); } catch {}
        if (en) {
          const ok = [];
          for (const t of types) { try { if (en.canAddEnchantment({ type: t, level: 1 })) ok.push(t.id); } catch {} }
          console.warn('CUBIT takes ' + tag + ' ' + id + ' ' + ok.join(','));
          for (const x of ok) { if (!takes.has(x)) takes.set(x, []); takes.get(x).push(id); }
        }
        yield;
      }
      // The pairs outside the job: the game adds no enchantment to a stack from within one.
      system.run(() => {
        for (const a of types) for (const b of types) {
          if (a.id >= b.id) continue;
          // Judged on an item that is not a book: the game puts nothing on a plain book, and a book takes every enchantment.
          const on = (takes.get(a.id) ?? []).find((i) => !/book$/.test(i) && (takes.get(b.id) ?? []).includes(i));
          if (!on) continue;
          const clash = (first, second) => {
            // The stack itself is held: its component does nothing once the stack is let go.
            const stack = new ItemStack(on, 1);
            const en = stack.getComponent('minecraft:enchantable');
            en.addEnchantment({ type: EnchantmentTypes.get(first.id), level: 1 });
            const next = { type: EnchantmentTypes.get(second.id), level: 1 };
            // The game refuses a clashing one by throwing (as a level out of bounds), not by answering no.
            try {
              if (!en.canAddEnchantment(next)) return true;
              en.addEnchantment(next);
            } catch {
              return true;
            }
            return false;
          };
          try {
            if (clash(a, b) || clash(b, a)) console.warn('CUBIT excl ' + tag + ' ' + a.id + ' ' + b.id + ' ' + on);
          } catch (err) { console.warn('CUBIT excl-error ' + tag + ' ' + a.id + ' ' + b.id + ' ' + on + ' ' + String(err)); }
        }
        console.warn('CUBIT enchant-items ' + tag + ' done');
      });
    })());
    return;
  }
  if (e.id === 'cubit:dress') {
    // Gives the named player items of every kind Cubit reads: named, with lore, enchanted, worn, armour, the off hand.
    const p = world.getPlayers().find((x) => x.name === e.message);
    const done = [];
    const make = (id, amount, how) => { const s = new ItemStack(id, amount); how?.(s); return s; };
    const enchant = (s, list) => { const en = s.getComponent('minecraft:enchantable'); for (const [id, level] of list) en.addEnchantment({ type: EnchantmentTypes.get(id), level }); };
    const wear = (s, n) => { s.getComponent('minecraft:durability').damage = n; };
    const steps = {
      sword: () => p.getComponent('minecraft:inventory').container.setItem(0, make('minecraft:diamond_sword', 1, (s) => { s.nameTag = 'Cubit Blade'; s.setLore(['First line', 'Zweite Zeile ✓']); enchant(s, [['sharpness', 4], ['unbreaking', 2]]); wear(s, 100); })),
      logs: () => p.getComponent('minecraft:inventory').container.setItem(5, make('minecraft:oak_log', 40)),
      bread: () => p.getComponent('minecraft:inventory').container.setItem(9, make('minecraft:bread', 7)),
      bow: () => p.getComponent('minecraft:inventory').container.setItem(20, make('minecraft:bow', 1, (s) => enchant(s, [['power', 3], ['infinity', 1]]))),
      book: () => p.getComponent('minecraft:inventory').container.setItem(35, make('minecraft:writable_book', 1, (s) => { s.nameTag = 'Notes'; })),
      helmet: () => p.getComponent('minecraft:equippable').setEquipment('Head', make('minecraft:diamond_helmet', 1, (s) => { enchant(s, [['protection', 2]]); wear(s, 30); })),
      boots: () => p.getComponent('minecraft:equippable').setEquipment('Feet', make('minecraft:iron_boots', 1)),
      offhand: () => p.getComponent('minecraft:equippable').setEquipment('Offhand', make('minecraft:shield', 1)),
      slot: () => { p.selectedSlotIndex = 5; },
    };
    for (const [k, f] of Object.entries(steps)) { try { f(); done.push(k); } catch (err) { done.push(k + ' failed: ' + String(err)); } }
    console.warn('CUBIT dressed ' + JSON.stringify(done));
    return;
  }
  if (e.id === 'cubit:players') {
    const all = world.getPlayers();
    for (const p of all) console.warn('CUBIT player ' + e.message + ' ' + JSON.stringify(playerReport(p)));
    console.warn('CUBIT players ' + e.message + ' ' + all.length);
    return;
  }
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
        let health = null;
        let tags = [];
        let stack = null;
        try { health = a.getComponent('minecraft:health')?.currentValue ?? null; } catch {}
        try { tags = a.getTags(); } catch {}
        try {
          const s = a.getComponent('minecraft:item')?.itemStack;
          if (s) {
            stack = { type: s.typeId, amount: s.amount, name: s.nameTag ?? null, lore: s.getLore() };
            try { stack.enchantments = s.getComponent('minecraft:enchantable')?.getEnchantments().map((x) => x.type.id + ':' + x.level) ?? []; } catch {}
            try { stack.damage = s.getComponent('minecraft:durability')?.damage ?? null; } catch {}
          }
        } catch {}
        // What sets it apart from others of its type: the components the game gave it, and its properties.
        const look = {};
        for (const c of ['variant', 'mark_variant', 'color', 'color2', 'skin_id', 'scale']) {
          try { const v = a.getComponent('minecraft:' + c)?.value; if (v !== undefined) look[c] = v; } catch {}
        }
        try { look.baby = !!a.getComponent('minecraft:is_baby'); } catch {}
        try { look.tamed = !!a.getComponent('minecraft:is_tamed'); } catch {}
        try { look.saddled = !!a.getComponent('minecraft:is_saddled'); } catch {}
        try { look.chested = !!a.getComponent('minecraft:is_chested'); } catch {}
        try { const v = a.getComponent('minecraft:strength')?.value; if (v !== undefined) look.strength = v; } catch {}
        try { const v = a.getComponent('minecraft:health')?.effectiveMax; if (v !== undefined) look.maxHealth = v; } catch {}
        // What each slot of its inventory holds, by the slot's number.
        const slots = {};
        try {
          const c = a.getComponent('minecraft:inventory')?.container;
          if (c) for (let i = 0; i < c.size; i++) { const s = c.getItem(i); if (s) slots[i] = s.typeId + '*' + s.amount; }
        } catch {}
        for (const p of ['minecraft:sound_variant', 'minecraft:climate_variant', 'minecraft:variant', 'minecraft:oxidation_level']) {
          try { const v = a.getProperty(p); if (v !== undefined) look[p.slice(10)] = v; } catch {}
        }
        console.warn('CUBIT entity ' + e.message + ' ' + JSON.stringify({ dimension, type: a.typeId, id: a.id, at: [a.location.x, a.location.y, a.location.z], rotation: [r.y, r.x], name: a.nameTag, rides, items, slots, health, tags, stack, look }));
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
  // For gates that have the game fill a block: 'x y z slot item count' into its inventory,
  // a sign's side ('x y z front|back dye waxed text with _ for spaces and | for lines'), a jukebox's record.
  if (e.id === 'cubit:fill') {
    const [x, y, z, slot, id, n] = e.message.split(' ');
    try { world.getDimension('overworld').getBlock({ x: +x, y: +y, z: +z }).getComponent('minecraft:inventory').container.setItem(+slot, new ItemStack(id, +n)); console.warn('CUBIT filled ' + e.message); } catch (err) { console.warn('CUBIT filled ' + e.message + ' error ' + err); }
    return;
  }
  if (e.id === 'cubit:sign') {
    const [x, y, z, side, dye, waxed, text] = e.message.split(' ');
    try {
      const sign = world.getDimension('overworld').getBlock({ x: +x, y: +y, z: +z }).getComponent('minecraft:sign');
      const which = side === 'back' ? SignSide.Back : SignSide.Front;
      sign.setText(text.replaceAll('_', ' ').replaceAll('|', '\\n'), which);
      if (dye !== '-') sign.setTextDyeColor(dye, which);
      if (waxed === 'waxed') sign.setWaxed(true);
      console.warn('CUBIT signed ' + e.message);
    } catch (err) { console.warn('CUBIT signed ' + e.message + ' error ' + err); }
    return;
  }
  if (e.id === 'cubit:record') {
    const [x, y, z, id] = e.message.split(' ');
    try { world.getDimension('overworld').getBlock({ x: +x, y: +y, z: +z }).getComponent('minecraft:record_player').setRecord(id); console.warn('CUBIT recorded ' + e.message); } catch (err) { console.warn('CUBIT recorded ' + e.message + ' error ' + err); }
    return;
  }
  // 'x y z name': sets a block, those too that commands keep back, and names what stands there half a second later.
  if (e.id === 'cubit:set') {
    const [x, y, z, name] = e.message.split(' ');
    const at = { x: Number(x), y: Number(y), z: Number(z) };
    const key = 'CUBIT set ' + [x, y, z].join(',') + ' ';
    try {
      world.getDimension('overworld').setBlockPermutation(at, BlockPermutation.resolve(name));
      system.runTimeout(() => console.warn(key + world.getDimension('overworld').getBlock(at)?.typeId), 10);
    } catch (err) {
      console.warn(key + 'error: ' + String(err));
    }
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
      const keys = {};
      const at = {};
      // A stack's name, lore, enchantments and wear, by slot: the stack held in a variable, or its components fail.
      const details = {};
      if (inv) for (let i = 0; i < inv.container.size; i++) {
        const s = inv.container.getItem(i);
        if (!s) continue;
        held.push(s.typeId + '*' + s.amount); keys[i] = s.localizationKey; at[i] = s.typeId + '*' + s.amount;
        const d = { name: s.nameTag ?? null, lore: s.getLore() };
        try { d.enchantments = s.getComponent('minecraft:enchantable')?.getEnchantments().map((x) => x.type.id + ':' + x.level) ?? []; } catch {}
        try { d.damage = s.getComponent('minecraft:durability')?.damage ?? null; } catch {}
        details[i] = d;
      }
      const answer = { type: b.typeId, item: item?.typeId ?? null, name: item?.localizationKey ?? null, slots: inv ? inv.container.size : null, holds: held, keys, at, details, piston: b.getComponent('minecraft:piston')?.state ?? null, water: b.isWaterlogged, states: b.permutation.getAllStates() };
      try {
        const sign = b.getComponent('minecraft:sign');
        if (sign) answer.sign = { front: sign.getText(SignSide.Front) ?? '', back: sign.getText(SignSide.Back) ?? '', frontDye: sign.getTextDyeColor(SignSide.Front) ?? null, backDye: sign.getTextDyeColor(SignSide.Back) ?? null, waxed: sign.isWaxed };
      } catch (err) { answer.signError = String(err); }
      try { const r = b.getComponent('minecraft:record_player'); if (r) answer.record = r.getRecord()?.typeId ?? null; } catch {}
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

/** Sets a block by the script of {@link scriptProbe}, those too that commands keep back; what stands there after, or `error: ...`. */
export async function setByScript(s, at, name) {
  const key = `CUBIT set ${at.join(',')} `;
  const line = await s.command(`scriptevent cubit:set ${at.join(' ')} ${name}`, 30000, new RegExp(key));
  return line.slice(line.indexOf(key) + key.length).trim();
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
 * `type*amount`, `health` its health now, `tags` its tags, and for an item
 * on the ground `stack` its stack (type, amount, name, lore, enchantments,
 * damage), and `look` what sets it apart from others of its type: the
 * values of its `variant`, `mark_variant`, `color`, `color2`, `skin_id` and
 * `scale` components where it has them, `baby`, `tamed`, `saddled` and
 * `chested` (whether it has `is_baby`, `is_tamed`, `is_saddled`,
 * `is_chested`), its `strength` and `maxHealth`, and its `sound_variant`,
 * `climate_variant`, `variant` and `oxidation_level` properties where it
 * has them; `slots` what each slot of its inventory holds, by number.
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

/**
 * Every player on the server, through {@link scriptProbe}: what the Script
 * API tells of each (name, id, place, dimension, game mode, health, hunger,
 * saturation, exhaustion, level, experience, selected slot, flying, spawn
 * point, inventory and equipment with each stack's name, lore,
 * enchantments and damage). The probe also says `CUBIT player-spawned`
 * with the same when a player spawns, and `CUBIT player-leaving` as they
 * leave: what the server saves of them.
 */
let playerAsks = 0;
export async function gamePlayers(s) {
  const tag = `p${++playerAsks}`;
  const from = s.log.length;
  const done = new RegExp(`CUBIT players ${tag} (\\d+)`);
  s.send(`scriptevent cubit:players ${tag}`);
  const seen = await s.until(done, 60000, from);
  const count = Number(done.exec(seen)[1]);
  const key = `CUBIT player ${tag} `;
  const players = s.log.slice(from).split(/\r?\n/).filter((l) => l.includes(key)).map((l) => JSON.parse(l.slice(l.indexOf(key) + key.length)));
  if (players.length !== count) throw new Error(`the game told ${players.length} players of ${count}`);
  return players;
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

/** What the game says of the world itself, through {@link scriptProbe}: `{ difficulty, spawn, timeOfDay, day, absoluteTime, weather, hardcore, defaultGameMode }`, each an error text where the Script API has none. */
let worldAsks = 0;
export async function gameWorld(s) {
  const key = `CUBIT world w${++worldAsks} `;
  const line = await s.command(`scriptevent cubit:world w${worldAsks}`, 30000, new RegExp(key));
  return JSON.parse(line.slice(line.indexOf(key) + key.length));
}

/** Every game rule with its value, as `/gamerule` lists them: a Map of name to text. */
export async function gameRules(s) {
  const from = s.log.length;
  s.send('gamerule');
  const listed = await s.until(/INFO\] (commandBlockOutput = [^\r\n]*)/, 30000, from);
  return new Map(
    /INFO\] (commandBlockOutput = [^\r\n]*)/
      .exec(listed)[1]
      .split(', ')
      .map((p) => p.split(' = ')),
  );
}
