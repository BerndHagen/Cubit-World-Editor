// What sets items apart between the editions, judged by both games' own
// servers: every potion and tipped arrow, stews, goat horns, ominous bottles,
// dyed leather, armour trims, banners, a shield, fireworks, a signed book, a
// bundle.
//
//   node tools/gate/convert-items.mjs [java version]... [--negative] [--out <folder>]
//
// The Bedrock server makes the source: by number, in crafters (a stew of each
// flower, a rocket of a star, a shield with a banner), by loot tables and by a
// script. The script also says what each potion does, by the game's own name.
// Converted to each Java version, whose server must
//   - hold in each slot the item of that name, with its potion, flower's
//     effect, sound, colour, trim, patterns, pages or contents;
//   - find nothing wrong.
// The world that server saved is converted back, and the Bedrock server must
// say the same of every potion as in the source and have saved every stack
// with the same number and data.
//
// An item a version has not is left out of its checks. A loaded crossbow is
// not made here: the Bedrock server has nobody to load one.
//
// With --negative the source has plain items only: every check of what sets
// one apart must fail in Java.
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { prepare as prepareBedrock, server, serverVersion } from './bedrock.mjs';
import { cubit, forceload, parseArgs, runServer, prepare, verify } from './lib.mjs';

const given = process.argv.slice(2);
const { versions, negative, out } = parseArgs(given.some((a) => /^\d/.test(a)) ? undefined : [...given, '26.4.1']);
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25693);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const failed = [];
let where = 'source';
const say = (name, good, detail) => {
  if (!good) failed.push(`${where}: ${name}`);
  console.log(`  ${good ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const since = (version, first) => {
  const [a, b] = [version, first].map((v) => v.split('.').map(Number));
  for (let i = 0; i < 3; i++) if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  return true;
};

// ----- The Bedrock server and its script

const uuid = (n) => `c0b17000-0000-4000-8000-00000000020${n}`;
const PACK = { pack_id: uuid(1), version: [1, 0, 0] };
const item = (name, ...functions) => ({ rolls: 1, entries: [{ type: 'item', name: `minecraft:${name}`, weight: 1, functions }] });
const LOOT = {
  pools: [
    item('iron_helmet', { function: 'set_armor_trim', material: 'amethyst', pattern: 'coast' }),
    item('banner', { function: 'set_banner_details', type: 1 }),
    item('banner', { function: 'set_banner_details', type: 'default', base_color: 'red', patterns: [{ pattern: 'creeper', color: 'white' }, { pattern: 'stripe_bottom', color: 'blue' }] }),
    item('leather_helmet', { function: 'random_dye' }),
  ],
};
const SCRIPT = `
import { ItemStack, system, world } from '@minecraft/server';
const say = (...a) => console.warn('CUBIT ' + a.join(' '));
system.afterEvents.scriptEventReceive.subscribe((e) => {
  try {
    const d = world.getDimension('overworld');
    const at = (x) => d.getBlock({ x, y: 100, z: 0 }).getComponent('minecraft:inventory').container;
    if (e.id === 'c:make') {
      const o = at(6);
      const b = new ItemStack('minecraft:writable_book');
      const text = b.getComponent('minecraft:book');
      text.setContents(['one', 'two']);
      text.signBook('Title', 'Me');
      o.setItem(1, b);
      const bundle = new ItemStack('minecraft:bundle');
      const held = bundle.getComponent('minecraft:inventory').container;
      held.addItem(new ItemStack('minecraft:diamond', 5));
      held.addItem(new ItemStack('minecraft:clock', 1));
      o.setItem(2, bundle);
    }
    if (e.id === 'c:read') {
      for (const x of [0, 1]) {
        const k = at(x);
        for (let i = 0; i < k.size; i++) {
          const s = k.getItem(i);
          const p = s?.getComponent('minecraft:potion');
          try {
            if (p) say('potion', x * 27 + i, p.potionEffectType.id, p.potionEffectType.durationTicks);
          } catch (why) {
            say('error', 'potion', x * 27 + i, s.localizationKey, String(why));
          }
        }
      }
    }
  } catch (x) {
    say('error', e.id, String(x));
  }
  say('done', e.id);
});`;

/** The pack in the world of `B`, whose server then runs `work(command, ask)`. */
async function bedrock(B, work) {
  const pack = path.join(B.world, 'behavior_packs', 'items');
  mkdirSync(path.join(pack, 'scripts'), { recursive: true });
  mkdirSync(path.join(pack, 'loot_tables', 'c'), { recursive: true });
  const module = (type, n, more) => ({ type, uuid: uuid(n), version: [1, 0, 0], ...more });
  writeFileSync(path.join(pack, 'manifest.json'), JSON.stringify({
    format_version: 2,
    header: { name: 'items', uuid: PACK.pack_id, version: PACK.version, min_engine_version: [1, 21, 0] },
    modules: [module('script', 2, { language: 'javascript', entry: 'scripts/main.js' }), module('data', 3)],
    dependencies: [{ module_name: '@minecraft/server', version: '2.4.0' }],
  }));
  writeFileSync(path.join(pack, 'loot_tables', 'c', 'items.json'), JSON.stringify(LOOT));
  writeFileSync(path.join(pack, 'scripts', 'main.js'), SCRIPT);
  writeFileSync(path.join(B.world, 'world_behavior_packs.json'), JSON.stringify([PACK]));
  const props = path.join(B.dir, 'server.properties');
  writeFileSync(props, readFileSync(props, 'utf8').replace(/content-log-console-output-enabled=\w+/, 'content-log-console-output-enabled=true'));
  const s = server(B.dir);
  await s.until(/Server started/, 300000);
  await s.command('tickingarea add 0 0 0 31 0 15 items true');
  await sleep(4000);
  const ask = async (id) => {
    const from = s.log.length;
    s.send(`scriptevent ${id} x`);
    const text = await s.until(new RegExp(`CUBIT done ${id}`), 30000, from);
    const lines = text.split(/\r?\n/).filter((l) => l.includes('CUBIT ')).map((l) => l.slice(l.indexOf('CUBIT ') + 6).trim());
    const wrong = lines.filter((l) => l.startsWith('error'));
    if (wrong.length) throw new Error(wrong.join(' | '));
    return lines;
  };
  await work((c) => s.command(c), ask);
  await s.stop();
}

/** What the script says each potion does: slot to name and ticks. */
const potionsIn = (lines) => new Map(lines.filter((l) => l.startsWith('potion ')).map((l) => l.split(' ').slice(1)).map(([n, id, ticks]) => [Number(n), { id: id.replace('minecraft:', ''), ticks }]));

/** What the game writes in some stacks and not in others that are the same, a banner's `Base` beside its number too. */
const MEANS_NOTHING = /WasPickedUp: [01]b|Damage: 0(?![s\d])|xuid: ""|Type: 0|(?<=banner"[^]*)Base: \d+/g;

/** The stacks of the barrels as saved: `x:slot` to the stack's text. */
function stacks(world) {
  const found = new Map();
  for (const line of cubit(['block-entities', world]).out.split(/\r?\n/)) {
    const [, at, text] = line.split('\t');
    const [x, y, z] = (at ?? '').split(' ').map(Number);
    if (y !== 100 || z !== 0 || !text) continue;
    const list = text.slice(text.indexOf('Items: [') + 7);
    let depth = 0;
    let start = 0;
    let quote = false;
    for (let i = 1; i < list.length; i++) {
      if (quote) {
        if (list[i] === '\\') i++;
        else if (list[i] === '"') quote = false;
      } else if (list[i] === '"') quote = true;
      else if ('{['.includes(list[i])) {
        if (depth++ === 0) start = i;
      } else if ('}]'.includes(list[i])) {
        if (depth-- === 0) break;
        if (depth) continue;
        const stack = list.slice(start, i + 1);
        const slot = stack.match(/, Slot: (\d+)b, (?:WasPickedUp|tag)[^]*$/)?.[1];
        found.set(`${x}:${slot}`, stack.replace(MEANS_NOTHING, '').replace(/(, )+(?=[,}])/g, '').replace(/\{, /g, '{').replace(', tag: {}', ''));
      }
    }
  }
  return found;
}

// ----- What there is

const POTIONS = 49;
/** The first potion with an effect: the game takes no arrow of one without. */
const ARROWS = 5;
const HORNS = ['ponder', 'sing', 'seek', 'feel', 'admire', 'call', 'yearn', 'dream'];
// Java's own effect of a stew of each flower.
const FLOWERS = [
  ['poppy', 'night_vision'], ['cornflower', 'jump_boost'], ['red_tulip', 'weakness'], ['azure_bluet', 'blindness'],
  ['lily_of_the_valley', 'poison'], ['dandelion', 'saturation'], ['blue_orchid', 'saturation'], ['allium', 'fire_resistance'],
  ['oxeye_daisy', 'regeneration'], ['wither_rose', 'wither'], ['torchflower', 'night_vision'], ['open_eyeblossom', 'blindness'],
  ['closed_eyeblossom', 'nausea'],
];
/** Numbers of the effects before they had names, 1.20.2. */
const NUMBERS = { night_vision: 16, jump_boost: 8, weakness: 18, blindness: 15, poison: 19, saturation: 23, fire_resistance: 12, regeneration: 10, wither: 20, nausea: 9 };
const BARRELS = 8;

const B = prepareBedrock(out, 'convert-items', serverVersion());
console.log('== the source, made by the Bedrock server');
let said;
await bedrock(B, async (command, ask) => {
  await command('fill 0 98 0 31 104 12 air');
  await command('fill 0 98 0 31 98 12 stone');
  for (let x = 0; x < BARRELS; x++) await command(`setblock ${x} 100 0 barrel`);
  const put = (x, slot, name, n) => command(`replaceitem block ${x} 100 0 slot.container ${slot} ${name} 1 ${negative ? 0 : n}`);
  for (let n = 0; n < POTIONS; n++) {
    await put(n < 27 ? 0 : 1, n % 27, ['potion', 'splash_potion', 'lingering_potion'][n % 3], n);
    if (n >= ARROWS) await put(n < 27 ? 2 : 3, n % 27, 'arrow', n + 1);
  }
  for (let n = 0; n < 8; n++) await put(4, n, 'goat_horn', n);
  for (let n = 0; n < 5; n++) await put(4, n + 8, 'ominous_bottle', n);
  if (negative) {
    for (const [n, i] of ['iron_helmet', 'banner', 'banner', 'leather_helmet'].entries()) await put(5, n, i, 0);
    for (const [n, i] of ['written_book', 'bundle'].entries()) await put(6, n + 1, i, 0);
    for (let n = 0; n < 13; n++) await put(7, n, 'suspicious_stew', 0);
    for (const [n, i] of ['shield'].entries()) await put(7, n + 13, i, 0);
  } else {
    await command('loot insert 5 100 0 loot "c/items"');
    await ask('c:make');
    // Crafters under the barrel above them; what they make is then moved by hand, in the order made.
    const craft = async (x, y, items) => {
      await command(`setblock ${x} ${y} 6 crafter ["orientation"="up_north"]`);
      for (const [i, name] of items.entries()) if (name) await command(`replaceitem block ${x} ${y} 6 slot.container ${i} ${name}`);
    };
    const run = async (x, y) => {
      await command(`setblock ${x} ${y} 7 redstone_block`);
      await sleep(700);
    };
    // A hopper line would mix them; one crafter fills one barrel slot after the other.
    await command('setblock 7 100 0 barrel');
    await command('setblock 7 99 0 crafter ["orientation"="up_north"]');
    const make = async (items) => {
      for (const [i, name] of items.entries()) await command(`replaceitem block 7 99 0 slot.container ${i} ${name}`);
      await command('setblock 7 99 1 redstone_block');
      await sleep(700);
      await command('setblock 7 99 1 air');
      await sleep(300);
    };
    for (const [flower] of FLOWERS) await make(['brown_mushroom', 'red_mushroom', 'bowl', flower]);
    await craft(10, 101, ['paper', 'gunpowder', 'gunpowder']);
    await craft(10, 100, ['gunpowder', 'red_dye', 'blue_dye', 'glowstone_dust', 'diamond', 'fire_charge']);
    await command('setblock 10 102 6 barrel');
    await run(10, 100);
    await run(10, 101);
    await make(['shield', 'banner 1 1']);
  }
  said = potionsIn(await ask('c:read'));
});
const source = stacks(B.world);
const rocket = negative ? '' : cubit(['block-entities', B.world]).out.split(/\r?\n/).find((l) => l.includes('\t10 102 6\t')) ?? '';

/** Every slot: what it is and what its Java form must say, since 1.20.5 and before. */
const slots = [];
const slot = (x, n, name, id, first, now, before) => slots.push({ x, n, name, id, first, now, before });
const JAVA_NAMES = { nightvision: 'night_vision', long_nightvision: 'long_night_vision' };
const potionFirst = (id) => (/freezing/.test(id) ? '26.4' : /wind_charged|weaving|oozing|infested/.test(id) ? '1.20.5' : '1.14');
const WHOLE = [];
for (let n = 0; n < POTIONS; n++) {
  const told = said.get(n);
  if (!told && !negative) throw new Error(`the server says nothing of potion ${n}`);
  WHOLE.push(told?.id ?? '');
}
if (!negative) {
  say('the server tells every potion apart', new Set(WHOLE).size === POTIONS, `${new Set(WHOLE).size}`);
  say('and made every other item', source.size === POTIONS * 2 - ARROWS + 13 + 4 + 2 + 14 && /Fireworks/.test(rocket), `${source.size} stacks`);
  writeFileSync(path.join(out, 'convert-items-potions.json'), JSON.stringify(WHOLE));
}
if (negative) {
  // The names the server gave them in the run before.
  const names = JSON.parse(readFileSync(path.join(out, 'convert-items-potions.json'), 'utf8'));
  WHOLE.splice(0, POTIONS, ...names);
}
for (let n = 0; n < POTIONS; n++) {
  const own = WHOLE[n];
  const java = (JAVA_NAMES[own] ?? own).replace(/^long_mundane$/, 'mundane');
  const decay = own === 'wither';
  const now = decay ? /custom_effects: ?\[\{[^}]*(duration: 800[^}]*"minecraft:wither"|"minecraft:wither"[^}]*duration: 800)/ : new RegExp(`potion: "minecraft:${java}"`);
  const before = decay ? /(custom_potion_effects|CustomPotionEffects): ?\[\{[^}]*(wither|Id: 20b)/ : new RegExp(`Potion: "minecraft:${java}"`);
  slot(n < 27 ? 0 : 1, n % 27, `potion ${own}`, ['potion', 'splash_potion', 'lingering_potion'][n % 3], potionFirst(own), now, before);
  if (n >= ARROWS) slot(n < 27 ? 2 : 3, n % 27, `arrow ${own}`, 'tipped_arrow', potionFirst(own), now, before);
  // Water is what a potion is that says nothing.
  if (java === 'water') slots.at(-1).plain = true;
}
for (const [n, h] of HORNS.entries()) slot(4, n, `horn ${h}`, 'goat_horn', '1.19', new RegExp(`"minecraft:${h}_goat_horn"`), new RegExp(`instrument: "minecraft:${h}_goat_horn"`));
for (let n = 0; n < 5; n++) slot(4, n + 8, `ominous bottle ${n}`, 'ominous_bottle', '1.20.5', new RegExp(`ominous_bottle_amplifier": ${n}\\b`));
// The least is what a bottle is that says nothing, and nothing is what the server saves of it.
Object.assign(slots.at(-5), { plain: true, now: /^(?!.*amplifier": [1-9])/ });
Object.assign(slots.find((s) => s.name === 'horn ponder'), { plain: true, now: /^(?!.*instrument": "minecraft:(?!ponder))/ });
slot(5, 0, 'trim', 'iron_helmet', '1.20', /trim": \{[^}]*material: "minecraft:amethyst"[^}]*pattern: "minecraft:coast"/, /Trim: \{[^}]*material: "minecraft:amethyst"[^}]*pattern: "minecraft:coast"/);
slot(5, 1, 'ominous banner', 'white_banner', '1.14', /pattern: "minecraft:rhombus"[^]*pattern: "minecraft:circle"[^]*pattern: "minecraft:border"/, /Pattern: "mr"[^]*Pattern: "mc"[^]*Pattern: "bo"|Color: 9[^]*Color: 15/);
slot(5, 2, 'banner', 'red_banner', '1.14', /pattern: "minecraft:creeper"[^]*pattern: "minecraft:stripe_bottom"/, /Pattern: "cre"[^]*Pattern: "bs"/);
const colour = Number(source.get('5:3')?.match(/customColor: (-?\d+)/)?.[1] ?? 0) & 0xffffff;
slot(5, 3, 'dyed helmet', 'leather_helmet', '1.14', new RegExp(`dyed_color": (\\{rgb: )?${colour || 1}\\b`), new RegExp(`color: ${colour || 1}\\b`));
slot(6, 1, 'signed book', 'written_book', '1.14', /author: "Me"[^]*one[^]*two|one[^]*two[^]*author: "Me"/, /author: "Me"[^]*|one[^]*two[^]*author: "Me"/);
slot(6, 2, 'bundle', 'bundle', '1.20.5', /diamond[^]*clock|clock[^]*diamond/);
for (const [n, [flower, effect]] of FLOWERS.entries()) slot(7, n, `stew of ${flower}`, 'suspicious_stew', '1.14', new RegExp(`id: "minecraft:${effect}"`), new RegExp(`id: "minecraft:${effect}"|EffectId: ${NUMBERS[effect]}b?\\b`));
// Number 0 is the stew of a poppy, which gives night vision.
for (const s of slots) if (/^stew of (poppy|torchflower)$/.test(s.name)) s.plain = true;
slot(7, 13, 'shield', 'shield', '1.14', /base_color": "red"/, /Base: 14/);

for (const version of versions) {
  where = version;
  console.log(`== ${version}`);
  const P = prepare(out, 'convert-items', version, PORT);
  rmSync(P.world, { recursive: true, force: true });
  const r = cubit(['convert', B.world, P.world, version]);
  say('converted', r.ok, r.ok ? '' : r.out.slice(-300));
  for (const l of r.out.split(/\r?\n/).filter((l) => /potion|tag |banner|firework|effects/i.test(l))) console.log(`    ${l.trim()}`);
  say('every record reads back', /back byte for byte/.test(verify(P.world)), verify(P.world));
  const there = slots.filter((s) => since(version, s.first));
  const log = await runServer(P.dir, P.java, [
    ...forceload(version, [0, 0, 31, 15]),
    // What follows waits until the chunks are there.
    'say 1',
    'say 2',
    'say 3',
    ...there.map((s) => `data get block ${s.x} 100 0 Items[{Slot:${s.n}b}]`),
    'data get block 10 102 6 Items',
    'save-all flush',
  ]);
  const answers = log.split(/\r?\n/).filter((l) => /has the following block data: |Found no elements matching|is not a block entity/.test(l));
  say('the server answers of every slot', answers.length === there.length + 1, `${answers.length} of ${there.length + 1}`);
  const bad = [];
  let apart = 0;
  for (const [i, s] of there.entries()) {
    const text = answers[i] ?? '';
    const form = since(version, '1.20.5') ? s.now : s.before;
    const ok = text.includes(`"minecraft:${s.id}"`) && form.test(text);
    if (negative && s.plain) continue;
    if (ok) apart++;
    if (ok === negative) bad.push(`${s.name}: ${text.slice(text.indexOf('data: ') + 6).slice(0, 160)}`);
  }
  say(negative ? 'no plain item is taken for another' : 'every item is the kind it was', bad.length === 0, bad.length ? `${bad.length} not: ${bad.slice(0, 6).join(' | ')}` : `${apart} items`);
  if (!negative) {
    const star = answers.at(-1) ?? '';
    const parts = since(version, '1.20.5') ? [/firework_rocket/, /large_ball/, /has_trail: 1b/, /has_twinkle: 1b/, /11743532/, /2437522/, /flight_duration: 2b/] : [/firework_rocket/, /Type: 1b/, /Trail: 1b/, /Flicker: 1b/, /11743532/, /2437522/, /Flight: 2b/];
    say('the rocket bursts as it was made to', parts.every((p) => p.test(star)), star.slice(star.indexOf('data: ')).slice(0, 300));
  }
  const wrong = log.split(/\r?\n/).filter((l) => /\/(WARN|ERROR)\]/.test(l) && /item|stack|component|potion|enchant|pars/i.test(l) && !/offline|online-mode|Can't keep up/i.test(l));
  say('the server finds nothing wrong', wrong.length === 0, wrong.slice(0, 3).join(' | ').slice(0, 300));
  if (negative) continue;

  where = `${version} and back`;
  const back = prepareBedrock(out, `convert-items-from-${version}`, serverVersion());
  rmSync(back.world, { recursive: true, force: true });
  mkdirSync(path.dirname(back.world), { recursive: true });
  const b = cubit(['convert', P.world, back.world, 'bedrock']);
  say('converted', b.ok, b.ok ? '' : b.out.slice(-300));
  let again;
  await bedrock(back, async (_, ask) => {
    again = potionsIn(await ask('c:read'));
  });
  // Java has one mundane potion.
  const same = (n) => since(version, potionFirst(WHOLE[n])) && WHOLE[n] !== 'long_mundane';
  const other = WHOLE.map((_, n) => n).filter((n) => same(n) && JSON.stringify(again.get(n)) !== JSON.stringify(said.get(n)));
  say('the Bedrock server says the same of every potion', other.length === 0, other.map((n) => `${n} ${JSON.stringify(again.get(n))}`).slice(0, 6).join(' | '));
  const now = stacks(back.world);
  // A flower whose stew does the same is the same stew in Java.
  const twin = new Set(['dandelion', 'blue_orchid', 'torchflower', 'open_eyeblossom'].map((f) => `stew of ${f}`));
  const differ = there.filter((s) => !/long_mundane/.test(s.name) && !twin.has(s.name) && now.get(`${s.x}:${s.n}`) !== source.get(`${s.x}:${s.n}`));
  say('and saved every stack as it was', differ.length === 0, differ.slice(0, 4).map((s) => `${s.name}: ${source.get(`${s.x}:${s.n}`)} is ${now.get(`${s.x}:${s.n}`)}`).join(' | ').slice(0, 1500));
}
console.log(failed.length ? `\ngate: FAIL\n  ${failed.join('\n  ')}` : `\n${negative ? 'negative control' : 'gate'}: PASS`);
if (!failed.length) for (const v of versions) rmSync(path.join(out, `convert-items-${v}`), { recursive: true, force: true });
process.exit(failed.length ? 1 : 0);
