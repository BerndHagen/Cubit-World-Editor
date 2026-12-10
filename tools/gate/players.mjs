// Player gate: a player's data changed by Cubit, loaded by the game.
//
// 1. The server runs and a player, Cubit, logs in (tools/gate/bot.mjs). The
//    server gives them a stack of diamonds, a diamond sword in hotbar slot
//    3, an iron helmet and three emeralds in the ender chest's slot 4, and
//    saves them when it stops.
// 2. `cubit player` changes their game mode, health, food, saturation,
//    experience, position, facing, abilities, speed and selected slot,
//    takes the helmet and the emeralds away, makes the diamonds 9, puts 7
//    golden apples in hotbar slot 3, an elytra on their chest and 16 ender
//    pearls in the ender chest's first slot. The sword gets a name in gold,
//    bold and not italic, two lines of lore, Sharpness V and Unbreaking
//    III, 100 damage and Unbreakable; the new elytra 40 damage; an
//    enchanted book in the ender chest's slot 1 Mending to give. 17 ender
//    pearls, more than a stack holds, and 1562 damage, more than a diamond
//    sword takes, are refused.
// 3. The server runs again, Cubit logs in, and the server says what it
//    loaded: `data get entity Cubit`. Each value must be Cubit's, the
//    helmet and the emeralds gone, the new stacks there as written. Then
//    `enchant Cubit minecraft:smite 1`, the sword in hand: the game must
//    refuse it because the sword has Sharpness, which it reads from what
//    Cubit wrote (a sword without it takes Smite).
// 4. After that server saved them, `cubit player` reads the values back.
//
// With --negative step 2 is left out: none of the changed values may be
// found, and the helmet and emeralds are still there.
//
// The host of a singleplayer world (level.dat's Player before 26.1) is not
// loaded by a dedicated server; that form is covered by the core's tests.
//
//   node tools/gate/players.mjs <version>... [--negative] [--out <folder>]
import { spawn } from 'node:child_process';
import { appendFileSync, existsSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { joinServer, offlineUuid, packetIds, protocolOf } from './bot.mjs';
import { cubit, parseArgs, prepare, problemsIn, runGates } from './lib.mjs';

const { versions, negative, out } = parseArgs();
const PORT = 25617;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Runs the server; once it is up, the bot logs in and `withPlayer(say)`
 * runs, `say` sending console commands; then the server stops, saving the
 * player. Resolves with the server's log.
 */
function session(dir, java, version, withPlayer) {
  return new Promise((resolve, reject) => {
    const heap = process.env.CUBIT_GATE_HEAP ?? '4G';
    const server = spawn(java, [`-Xmx${heap}`, '-jar', 'server.jar', 'nogui'], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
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
        const bot = await joinServer({ port: PORT, protocol, ids, log: (l) => console.log(`  bot: ${l}`) });
        // The server places the player a moment after the login.
        await sleep(2500);
        await withPlayer(say);
        await sleep(1500);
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
      writeFileSync(path.join(dir, `run-${Date.now()}.log`), log);
      code === 0 ? resolve(log) : reject(new Error(`server exited ${code}`));
    });
  });
}

/** What the player's data says about a key in the server's SNBT, such as `Health: 7.5f`. */
const snbtValue = (text, key) => text.match(new RegExp(`[{,\\s]${key}: ?(-?[\\d.]+[bsLfd]?|"[^"]*")`))?.[1] ?? null;
const near = (said, want, tolerance = 0.01) => said !== null && Math.abs(parseFloat(said) - want) <= tolerance;

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'players', version, PORT);
  // No monsters to hurt the player; the difficulty stays easy, as peaceful would heal and feed them.
  appendFileSync(path.join(dir, 'server.properties'), 'spawn-monsters=false\nwhite-list=false\nenforce-whitelist=false\n');
  const [major, minor] = version.split('.').map(Number);
  const itemCommand = major === 1 && minor < 17 ? (slot, item) => `replaceitem entity Cubit ${slot} ${item}` : (slot, item) => `item replace entity Cubit ${slot} with ${item}`;
  const uuid = offlineUuid('Cubit');

  // 1. The first visit: items to keep and to take away.
  const first = await session(dir, java, version, async (say) => {
    say('give Cubit minecraft:diamond 5');
    say(itemCommand('hotbar.3', 'minecraft:diamond_sword'));
    say(itemCommand('armor.head', 'minecraft:iron_helmet'));
    say(itemCommand('enderchest.4', 'minecraft:emerald 3'));
    await sleep(1000);
  });
  const file = ['playerdata', 'players/data'].map((f) => `${f}/${uuid}.dat`).find((f) => existsSync(path.join(world, f)));
  console.log(`  first visit: ${file ?? 'no player file'}`);
  if (!file || /GATE:/.test(first)) {
    console.log(`  ${first.match(/GATE: .*/)?.[0] ?? ''}`);
    return false;
  }
  const before = cubit(['player', world, uuid], env).out;
  const posX = Number(before.match(/^pos_x\s+(\S+)/m)?.[1]);
  const posZ = Number(before.match(/^pos_z\s+(\S+)/m)?.[1]);
  const posY = Number(before.match(/^pos_y\s+(\S+)/m)?.[1]);
  const target = { x: Math.floor(posX) + 6.5, y: Math.floor(posY) + 3, z: Math.floor(posZ) - 4.5 };

  // 2. Cubit's changes.
  const edits = [
    ['set', 'game_mode', '1'],
    ['set', 'health', '7.5'],
    ['set', 'food', '5'],
    ['set', 'saturation', '2.5'],
    ['set', 'xp_level', '12'],
    ['set', 'xp_progress', '0.5'],
    ['set', 'pos_x', String(target.x)],
    ['set', 'pos_y', String(target.y)],
    ['set', 'pos_z', String(target.z)],
    ['set', 'yaw', '45'],
    ['set', 'may_fly', 'true'],
    ['set', 'flying', 'true'],
    ['set', 'walk_speed', '0.2'],
    ['set', 'selected_slot', '3'],
    ['remove', 'inventory', 'head'],
    ['remove', 'ender_chest', '4'],
    ['count', 'inventory', '0', '9'],
    ['item', 'inventory', '2', 'golden_apple', '7'],
    ['item', 'inventory', 'chest', 'elytra', '1'],
    ['item', 'ender_chest', '0', 'ender_pearl', '16'],
    ['name', 'inventory', '3', "Cubit's Blade", 'style=gold,bold,noitalic'],
    ['lore', 'inventory', '3', '2', 'Made in Cubit', 'Second line'],
    ['enchantments', 'inventory', '3', 'sharpness=5,unbreaking=3'],
    ['damage', 'inventory', '3', '100'],
    ['unbreakable', 'inventory', '3', 'true'],
    ['damage', 'inventory', 'chest', '40'],
    ['item', 'ender_chest', '1', 'enchanted_book', '1'],
    ['enchantments', 'ender_chest', '1', 'mending=1'],
  ];
  // More than a stack holds: refused, the world untouched.
  const overstack = cubit(['player', world, uuid, 'item', 'inventory', '3', 'ender_pearl', '17'], env);
  const refused = !overstack.ok && /holds 1 to 16/.test(overstack.out);
  // More damage than a diamond sword takes: refused.
  const overworn = cubit(['player', world, uuid, 'damage', 'inventory', '3', '1562'], env);
  const wornRefused = !overworn.ok && /from 0 to 1561/.test(overworn.out);
  if (!negative) {
    const r = cubit(['player', world, uuid, ...edits.flat()], env);
    console.log(`  player: ${r.out.split(/\r?\n/).filter(Boolean).pop()}`);
    if (!r.ok) return false;
  }

  // 3. The second visit: what the game loaded.
  const second = await session(dir, java, version, async (say) => {
    say('data get entity Cubit');
    await sleep(1000);
    say('enchant Cubit minecraft:smite 1');
    await sleep(1000);
  });
  const line = second.split(/\r?\n/).find((l) => /Cubit has the following entity data/.test(l)) ?? '';
  const data = line.replace(/^.*?entity data: /, '');
  const v = (key) => snbtValue(data, key);
  /**
   * The stack of `id` the server printed, if it holds `count`: `count: 9`
   * since 1.20.5, `Count: 9b` before. A stack may hold one level of its own
   * data, such as the `tag: {Damage: 0}` the game gives an elytra it loads.
   */
  const stackOf = (id, count) => {
    const part = '(?:[^{}]|\\{[^{}]*\\})*';
    return [...data.matchAll(new RegExp(`\\{${part}"minecraft:${id}"${part}\\}`, 'g'))].some((m) => new RegExp(`[{,] ?[cC]ount: ?${count}b?[,}]`).test(m[0]));
  };
  /**
   * The stack of `id` the server printed, as text with everything nested in
   * it: the braces after the `{` that holds `id: "minecraft:<id>"` at its
   * own level, quotes respected. Found by its `id:` key, as the recipe book
   * names items too.
   */
  const stackText = (id) => {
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
  };
  const sword = stackText('diamond_sword');
  const book = stackText('enchanted_book');
  const elytra = stackText('elytra');
  /**
   * An enchantment at a level, in the form of either era: `{id: "minecraft:x", lvl: 5s}`
   * (older servers print `lvl` first) or `"minecraft:x": 5`.
   */
  const level = (text, id, n) => new RegExp(`minecraft:${id}"(?:, ?lvl: ?${n}s|: ?${n}\\b)|lvl: ?${n}s, ?id: ?"minecraft:${id}"`).test(text);
  const smite = /(Diamond Sword|Cubit's Blade) cannot support that enchantment/.test(second);
  const checks = [
    ['game mode creative', v('playerGameType') === '1'],
    ['health 7.5', near(v('Health'), 7.5)],
    ['food 5', v('foodLevel') === '5'],
    ['saturation 2.5', near(v('foodSaturationLevel'), 2.5)],
    ['experience level 12', v('XpLevel') === '12'],
    ['experience progress 0.5', near(v('XpP'), 0.5)],
    // Flying, the player does not fall in the moment before the server is asked.
    ['position', new RegExp(`Pos: ?\\[${target.x}d?, ?${target.y}(\\.0)?d?, ?${target.z}d?\\]`).test(data)],
    ['facing 45', /Rotation: ?\[45(\.0)?f/.test(data)],
    ['may fly', v('mayfly') === '1b'],
    ['flying', v('flying') === '1b'],
    ['walk speed 0.2', near(v('walkSpeed'), 0.2, 0.0001)],
    ['selected slot 3', v('SelectedItemSlot') === '3'],
    ['the diamonds kept', /minecraft:diamond"/.test(data)],
    ['the helmet gone', !/iron_helmet/.test(data)],
    ['the emeralds gone', !/minecraft:emerald"/.test(data)],
    ['the diamonds 9', stackOf('diamond', 9)],
    ['7 golden apples', stackOf('golden_apple', 7)],
    ['an elytra worn', stackOf('elytra', 1)],
    ['16 ender pearls in the ender chest', /EnderItems: ?\[[^\]]*"minecraft:ender_pearl"/.test(data) && stackOf('ender_pearl', 16)],
    ['17 ender pearls refused', refused],
    ["the sword named Cubit's Blade", /Cubit\\?'s Blade/.test(sword)],
    ['in gold, bold, not italic', /gold/.test(sword) && /bold\W{1,4}(1b|true)/.test(sword) && /italic\W{1,4}(0b|false)/.test(sword)],
    ['two lines of lore', /Made in Cubit/.test(sword) && /Second line/.test(sword)],
    ['Sharpness V and Unbreaking III', level(sword, 'sharpness', 5) && level(sword, 'unbreaking', 3)],
    ['100 damage', /(Damage|"minecraft:damage"): ?100\b/.test(sword)],
    ['unbreakable', /(Unbreakable: ?1b|"minecraft:unbreakable": ?\{)/.test(sword)],
    ['the game reads the Sharpness: Smite refused', smite],
    ['the new elytra 40 damage', /(Damage|"minecraft:damage"): ?40\b/.test(elytra)],
    ['the book gives Mending', /(StoredEnchantments|stored_enchantments)/.test(book) && level(book, 'mending', 1)],
    ['1562 damage refused', wornRefused],
  ];
  // What holds whether or not Cubit changed anything.
  const either = new Set(['the diamonds kept', '17 ender pearls refused', '1562 damage refused']);
  for (const [name, ok] of checks) console.log(`  ${ok ? 'yes' : 'no '}  ${name}`);
  if (!line) console.log(`  the server did not answer: ${second.match(/GATE: .*/)?.[0] ?? 'no entity data line'}`);

  // 4. Saved by the game, read back by Cubit.
  const after = cubit(['player', world, uuid], env).out;
  const kept = /^game_mode\s+1\b/m.test(after) && /^xp_level\s+12\b/m.test(after) && /^may_fly\s+true/m.test(after);
  console.log(`  ${kept ? 'yes' : 'no '}  kept after the server saved them`);

  const problems = [...problemsIn(first), ...problemsIn(second)].filter((l) => !/lost connection|left the game|Disconnecting|moved too quickly|moved wrongly/.test(l));
  console.log(`  ${problems.length} warnings or errors`);
  for (const l of problems.slice(0, 5)) console.log(`    ${l.trim().slice(0, 200)}`);
  const passed = checks.filter(([, ok]) => ok).length;
  const ok = negative
    ? !!line && checks.every(([name, held]) => either.has(name) || !held) && !kept && problems.length === 0
    : !!line && passed === checks.length && kept && problems.length === 0;
  console.log(`  ${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'} (${passed}/${checks.length})`);
  return ok;
});
