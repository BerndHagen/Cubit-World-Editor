// Data upgrade gate: block entity data and entities from an older version,
// pasted by Cubit into a newer world, must come out as the newer game's own
// DataFixer makes them.
//
//   node tools/gate/datafix.mjs <from>:<to>... [--negative] [--out <folder>]
//   node tools/gate/datafix.mjs 1.16.5:26.3 1.19.4:1.20.6
//
// 1. The older server builds a box: a chest of varied items (enchanted and
//    named, potions, books, fireworks, dyed armour, a shulker box and a
//    banner with their contents, renamed items), a furnace burning, a sign,
//    a shulker box, an armor stand with equipment, a name and an attribute,
//    an item frame holding a compass, a saddled and armoured horse, a donkey
//    with a chest, a saddled pig under an effect, a wolf with an owner, a
//    villager (a cartographer of level 3; before 1.14 by Profession, Career
//    and CareerLevel), a zombie villager (a weaponsmith) and a tamed ocelot
//    (a cat from 1.14 on, which the upgrade makes of it).
//    Cubit exports the box.
// 2. The newer server opens that world with --forceUpgrade: its DataFixer
//    rewrites every chunk, the box included. Cubit imports its export of the
//    older box into the now newer world, 20 blocks south.
// 3. The newer server compares the two boxes: `execute if blocks ... all`
//    (block entity data as the game holds it, so both pass through its own
//    loading) for the whole box and each block entity, and each entity's
//    data (`data get entity`) without UUID and position.
//
// With --negative Cubit's import is discarded: every comparison must fail.
//
// One difference is Cubit's on purpose: a 1.13 sign stores a line it was
// never given as JSON null, which the 1.13 game shows as an empty line and
// the newer game's upgrade turns into the word "null". Cubit leaves such a
// line empty. The sign is then compared with the game's "null" lines read
// as empty, and the box without the sign's column.
//
// One of the game's: the upgrade to 1.21.5 moves the slots of a donkey's
// chest twice, and loses what that puts below the first. 1.20.6 and 26.3
// move them once, as Cubit does. There the donkey is compared with Cubit's
// slots moved as often.
import { cpSync, existsSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { cubit, forceload, parseArgs, prepare, problemsIn, runServer, saidIn, verify } from './lib.mjs';

const { versions: pairs, negative, out } = parseArgs();

const atLeast = (version, than) => {
  const a = version.split('.').map(Number);
  const b = than.split('.').map(Number);
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  }
  return true;
};

// The box: x -250..-245, y 100..102, z -12..-10; its copy 20 blocks south.
const P = [-250, 100, -12];
const SIZE = [6, 3, 3];
const SHIFT = 20;
const at = (d, shift = 0) => [P[0] + d[0], P[1] + d[1], P[2] + d[2] + shift];
const xyz = (p) => p.join(' ');

/** Text as a quoted SNBT string every version reads (single quotes came in 1.14). */
const q = (text) => JSON.stringify(text);
/** A text component as the game stores it before 1.21.5: JSON in a string. */
const text = (s) => q(JSON.stringify({ text: s }));

/** Items as a version before 1.20.5 writes them in commands. */
function oldItems(v) {
  // Lore was plain text before 1.14 and a text component since.
  const lore = atLeast(v, '1.14') ? text('Old') : q('Old');
  const grass = atLeast(v, '1.20.3') ? 'short_grass' : 'grass';
  const items = [
    '{id:"minecraft:diamond",Count:3b}',
    `{id:"minecraft:diamond_sword",Count:1b,tag:{Damage:5,display:{Name:${text('Blade')},Lore:[${lore}]},Enchantments:[{id:"minecraft:sharpness",lvl:3s}],RepairCost:2,HideFlags:1,cubit_extra:1b}}`,
    '{id:"minecraft:potion",Count:1b,tag:{Potion:"minecraft:healing"}}',
    `{id:"minecraft:written_book",Count:1b,tag:{title:"Notes",author:"Cubit",pages:[${text('hi')}],resolved:1b}}`,
    '{id:"minecraft:leather_chestplate",Count:1b,tag:{display:{color:16711680}}}',
    '{id:"minecraft:firework_rocket",Count:2b,tag:{Fireworks:{Flight:2b,Explosions:[{Type:1b,Colors:[I;16711680],Trail:1b}]}}}',
    '{id:"minecraft:enchanted_book",Count:1b,tag:{StoredEnchantments:[{id:"minecraft:efficiency",lvl:2s}]}}',
    '{id:"minecraft:shulker_box",Count:1b,tag:{BlockEntityTag:{Items:[{Slot:0b,id:"minecraft:apple",Count:5b}]}}}',
    '{id:"minecraft:writable_book",Count:1b,tag:{pages:["draft"]}}',
    `{id:"minecraft:${grass}",Count:7b}`,
    '{id:"minecraft:scute",Count:2b}',
    '{id:"minecraft:filled_map",Count:1b,tag:{map:3}}',
    // An explorer map: its colour and name, a mansion, a player off its edge and a lime banner.
    `{id:"minecraft:filled_map",Count:1b,tag:{map:5,display:{MapColor:5393476,Name:${q(JSON.stringify({ translate: 'filled_map.mansion' }))}},Decorations:[{id:"+",type:8b,x:3.0d,z:4.0d,rot:180.0d},{id:"o",type:7b,x:1.0d,z:1.0d,rot:90.0d},{id:"b",type:15b,x:2.0d,z:2.0d,rot:0.0d}]}}`,
    '{id:"minecraft:white_banner",Count:1b,tag:{BlockEntityTag:{Patterns:[{Pattern:"ld",Color:1},{Pattern:"rud",Color:2},{Pattern:"lud",Color:3},{Pattern:"rd",Color:4},{Pattern:"cr",Color:14}]}}}',
    '{id:"minecraft:tipped_arrow",Count:4b,tag:{Potion:"minecraft:poison"}}',
    '{id:"minecraft:iron_pickaxe",Count:1b,tag:{Unbreakable:1b,CustomModelData:7}}',
    ...(atLeast(v, '1.14') ? ['{id:"minecraft:crossbow",Count:1b,tag:{Charged:1b,ChargedProjectiles:[{id:"minecraft:arrow",Count:1b}]}}'] : []),
  ];
  return items.map((item, i) => item.replace('{', `{Slot:${i}b,`));
}

/** The commands that build the box in an older version (before 1.20.5). */
function build(v) {
  const attribute = atLeast(v, '1.16') ? 'minecraft:generic.max_health' : 'generic.maxHealth';
  const sign = atLeast(v, '1.14') ? 'oak_sign' : 'sign';
  const frame = at([5, 1, 0]);
  return [
    `fill ${xyz(at([0, 0, 0]))} ${xyz(at([5, 0, 2]))} minecraft:stone`,
    `setblock ${xyz(at([0, 1, 0]))} minecraft:chest[facing=south]{Items:[${oldItems(v).join(',')}]}`,
    // Not burning: smelting would make the two copies differ by when they were read.
    `setblock ${xyz(at([1, 1, 0]))} minecraft:furnace[facing=south]{BurnTime:0s,CookTime:5s,CookTimeTotal:200s,Items:[{Slot:0b,id:"minecraft:iron_ore",Count:4b},{Slot:2b,id:"minecraft:iron_ingot",Count:3b}]}`,
    `setblock ${xyz(at([2, 1, 0]))} minecraft:${sign}[rotation=0]{Text1:${text('Hello')},Text2:${text('World')},Color:"red"}`,
    `setblock ${xyz(at([3, 1, 0]))} minecraft:white_shulker_box{Items:[{Slot:0b,id:"minecraft:gold_ingot",Count:9b}],CustomName:${text('Box')}}`,
    `setblock ${xyz(at([4, 1, 0]))} minecraft:white_banner[rotation=0]{Patterns:[{Pattern:"bs",Color:11},{Pattern:"mc",Color:4}],CustomName:${text('Flag')}}`,
    `setblock ${xyz(at([5, 1, 1]))} minecraft:stone`,
    `summon minecraft:armor_stand ${P[0] + 4.5} ${P[1] + 1} ${P[2] + 1.5} {NoGravity:1b,ShowArms:1b,CustomName:${text('Stand')},ArmorItems:[{},{},{},{id:"minecraft:iron_helmet",Count:1b,tag:{Damage:3}}],HandItems:[{id:"minecraft:stick",Count:1b},{}],Attributes:[{Name:"${attribute}",Base:15.0d}]}`,
    ...Object.entries(ANIMALS(v)).map(([name, data]) => {
      const [, d] = ENTITIES[name];
      const type = kindIn(name, v);
      return `summon minecraft:${type} ${P[0] + d[0] + 0.5} ${P[1] + d[1]} ${P[2] + d[2] + 0.5} {NoAI:1b,NoGravity:1b,Silent:1b,PersistenceRequired:1b,${data}}`;
    }),
    `summon minecraft:item_frame ${frame[0]} ${frame[1]} ${frame[2]} {Pos:[${frame[0] + 0.5}d,${frame[1] + 0.5}d,${frame[2] + 0.97}d],Facing:2b,TileX:${frame[0]},TileY:${frame[1]},TileZ:${frame[2]},Item:{id:"minecraft:compass",Count:1b,tag:{display:{Name:${text('North')}}}}}`,
  ];
}

const BLOCK_ENTITIES = { CHEST: [0, 1, 0], FURNACE: [1, 1, 0], SIGN: [2, 1, 0], SHULKER: [3, 1, 0], BANNER: [4, 1, 0] };
const ENTITIES = {
  STAND: ['armor_stand', [4, 1, 1]],
  FRAME: ['item_frame', [5, 1, 0]],
  HORSE: ['horse', [0, 1, 2]],
  DONKEY: ['donkey', [2, 1, 2]],
  PIG: ['pig', [3, 1, 2]],
  WOLF: ['wolf', [1, 1, 1]],
  VILLAGER: ['villager', [0, 1, 1]],
  ZOMBIE_VILLAGER: ['zombie_villager', [2, 1, 1]],
  CAT: ['cat', [3, 1, 1]],
};
/** The kind an entity of the box is in version `v`: a tamed ocelot before 1.14 is a cat after. */
const kindIn = (name, v) => (name === 'CAT' && !atLeast(v, '1.14') ? 'ocelot' : ENTITIES[name][0]);
/** The animals' own data in an older version. */
const ANIMALS = (v) => ({
  HORSE: 'Tame:1b,SaddleItem:{id:"minecraft:saddle",Count:1b},ArmorItem:{id:"minecraft:iron_horse_armor",Count:1b}',
  DONKEY: 'Tame:1b,ChestedHorse:1b,Items:[{Slot:2b,id:"minecraft:apple",Count:3b},{Slot:5b,id:"minecraft:diamond",Count:1b}]',
  PIG: 'Saddle:1b,ActiveEffects:[{Id:1b,Amplifier:1b,Duration:100000,ShowParticles:0b}]',
  WOLF: atLeast(v, '1.16') ? 'Owner:[I;1,2,3,4],CollarColor:3b' : 'OwnerUUID:"00000001-0000-0002-0000-000300000004",CollarColor:3b',
  VILLAGER: atLeast(v, '1.14') ? 'VillagerData:{profession:"minecraft:cartographer",level:3,type:"minecraft:taiga"},Xp:20' : 'Profession:1,Career:2,CareerLevel:3,Riches:4',
  // A helmet, so it does not burn by day: both copies alike.
  ZOMBIE_VILLAGER: `ArmorItems:[{},{},{},{id:"minecraft:leather_helmet",Count:1b,tag:{Unbreakable:1b}}],${atLeast(v, '1.14') ? 'VillagerData:{profession:"minecraft:weaponsmith",level:1,type:"minecraft:plains"}' : 'Profession:3,Career:2'}`,
  CAT: (atLeast(v, '1.16') ? 'Owner:[I;1,2,3,4]' : 'OwnerUUID:"00000001-0000-0002-0000-000300000004"') + (atLeast(v, '1.19') ? ',variant:"minecraft:black"' : ',CatType:1'),
});

/** Reads the SNBT the game prints for `data get`: compounds, lists, typed arrays, strings and numbers. */
function parseSnbt(text) {
  let i = 0;
  const ws = () => {
    while (/\s/.test(text[i] ?? '')) i++;
  };
  const value = () => {
    ws();
    const c = text[i];
    if (c === '{') {
      i++;
      const o = {};
      ws();
      while (text[i] !== '}') {
        const key = text[i] === '"' || text[i] === "'" ? str() : bare();
        ws();
        i++; // :
        o[key] = value();
        ws();
        if (text[i] === ',') i++;
        ws();
      }
      i++;
      return o;
    }
    if (c === '[') {
      i++;
      ws();
      let kind = '';
      if (/[BIL]/.test(text[i]) && text[i + 1] === ';') {
        kind = text[i];
        i += 2;
      }
      const items = [];
      ws();
      while (text[i] !== ']') {
        items.push(value());
        ws();
        if (text[i] === ',') i++;
        ws();
      }
      i++;
      return kind ? { [`[${kind}]`]: items } : items;
    }
    if (c === '"' || c === "'") return { s: str() };
    return bare();
  };
  const str = () => {
    const q = text[i++];
    let s = '';
    while (text[i] !== q) {
      if (text[i] === '\\') i++;
      s += text[i++];
    }
    i++;
    return s;
  };
  const bare = () => {
    const start = i;
    while (i < text.length && !/[,:}\]\s]/.test(text[i])) i++;
    return text.slice(start, i);
  };
  return value();
}

/** Keys that differ between the copies only by where they are, who they are, and how long each has been loaded. */
const PLACE_KEYS = new Set(['duration', 'Duration', 'UUIDMost', 'UUIDLeast', 'LastGossipDecay', 'anger_end_time', 'UUID', 'Pos', 'Motion', 'TileX', 'TileY', 'TileZ', 'block_pos', 'x', 'y', 'z']);

/** A comparable form: keys sorted, place keys gone, attribute lists as sets. */
function canonical(v, key = '') {
  if (Array.isArray(v)) {
    const items = v.map((x) => canonical(x));
    return key === 'Attributes' || key === 'attributes' ? items.sort() : items;
  }
  if (v && typeof v === 'object') {
    return JSON.stringify(
      Object.keys(v)
        .filter((k) => !PLACE_KEYS.has(k))
        .sort()
        .map((k) => [k, canonical(v[k], k)]),
    );
  }
  return v;
}
const normalize = (snbt) => JSON.stringify(canonical(parseSnbt(snbt)));

const failed = new Set();
for (const pair of pairs) {
  const [from, to] = pair.split(':');
  if (!from || !to || atLeast(from, '1.20.5')) throw new Error(`${pair}: name an older version before 1.20.5 and a newer one, such as 1.16.5:26.3`);
  console.log(`== ${from} to ${to}`);
  try {
    // 1. The older game builds; Cubit exports.
    const src = prepare(out, `datafix-${from}`, from, Number(process.env.CUBIT_GATE_PORT ?? 25640));
    await runServer(src.dir, src.java, [...forceload(from, [-256, -16, -230, 16]), 'say LOADED', '', '', ...build(from)]);
    const exported = path.join(src.dir, `box-${from}.nbt`);
    const e = cubit(['stage', src.world, 'export', ...[...at([0, 0, 0]), ...at([5, 2, 2])].map(String), exported], src.env);
    console.log(`  export: ${e.out}`);
    if (!e.ok) throw new Error('export failed');
    // 2. The newer game upgrades the whole world; Cubit imports the old box beside it.
    const dst = prepare(out, `datafix-${from}-${to}`, to, Number(process.env.CUBIT_GATE_PORT ?? 25641));
    rmSync(dst.world, { recursive: true, force: true });
    cpSync(src.world, dst.world, { recursive: true });
    rmSync(path.join(dst.world, 'session.lock'), { force: true });
    const upgrade = await runServer(dst.dir, dst.java, ['say UPGRADED'], ['--forceUpgrade']);
    console.log(`  upgraded by the ${to} server: ${saidIn(upgrade).has('UPGRADED') ? 'started' : 'did not start'}`);
    const steps = [['import', exported, ...at([0, 0, 0], SHIFT).map(String)], [negative ? 'discard' : 'save']];
    for (const s of steps) {
      const r = cubit(['stage', dst.world, ...s], dst.env);
      for (const line of r.out.split(/\r?\n/).filter(Boolean)) console.log(`  ${s[0]}: ${line}`);
      if (!r.ok) throw new Error(`${s[0]} failed`);
    }
    console.log(`  verify: ${verify(dst.world)}`);
    // 3. The newer game compares.
    const [a, b] = [at([0, 0, 0]), at([5, 2, 2])];
    const same = (word, lo, hi) => [word, `execute if blocks ${xyz(at(lo))} ${xyz(at(hi))} ${xyz(at(lo, SHIFT))} all run say ${word}`];
    const [sx, , sz] = BLOCK_ENTITIES.SIGN;
    // The box in parts that leave out the sign: west and east of its column, below, above and behind it.
    const parts = [
      ...(sx > 0 ? [same('PART-WEST', [0, 0, 0], [sx - 1, 2, 2])] : []),
      same('PART-EAST', [sx + 1, 0, 0], [5, 2, 2]),
      same('PART-BELOW', [sx, 0, 0], [sx, 0, 2]),
      same('PART-ABOVE', [sx, 2, 0], [sx, 2, 2]),
      same('PART-BEHIND', [sx, 1, sz + 1], [sx, 1, 2]),
    ];
    const checks = [
      ['SAME-BOX', `execute if blocks ${xyz(a)} ${xyz(b)} ${xyz(at([0, 0, 0], SHIFT))} all run say SAME-BOX`],
      ...Object.entries(BLOCK_ENTITIES).map(([name, d]) => [`SAME-${name}`, `execute if blocks ${xyz(at(d))} ${xyz(at(d))} ${xyz(at(d, SHIFT))} all run say SAME-${name}`]),
    ];
    const dumps = [
      ...Object.values(BLOCK_ENTITIES).flatMap((d) => [`data get block ${xyz(at(d))}`, `data get block ${xyz(at(d, SHIFT))}`]),
      ...Object.entries(ENTITIES).flatMap(([name, [, d]]) => [0, SHIFT].map((s) => [kindIn(name, to), s, d])).map(([type, s, d]) => `data get entity @e[type=minecraft:${type},x=${at(d, s)[0]},y=${at(d, s)[1]},z=${at(d, s)[2]},dx=0.99,dy=0.99,dz=0.99,limit=1]`),
    ];
    const log = await runServer(dst.dir, dst.java, [...forceload(to, [-256, -16, -230, 16]), 'say LOADED', '', '', ...checks.map((c) => c[1]), ...parts.map((c) => c[1]), ...dumps]);
    const said = saidIn(log);
    const data = [...log.matchAll(/has the following (?:block|entity) data: (.*)$/gm)].map((m) => m[1]);
    writeFileSync(path.join(dst.dir, 'dumps.txt'), data.join('\n\n'));
    // A comparison counts only when the game's own copy has the data: a build
    // command the older version refused leaves both copies empty, and so equal.
    const present = (d) => {
      // The key first in its compound or after another.
      const [x, y, z] = at(d).map((v, i) => new RegExp(`(?:\{|, )${'xyz'[i]}: ${v}[,}]`));
      return data.some((line) => line.startsWith('{') && x.test(line) && y.test(line) && z.test(line));
    };
    // The sign compared on its dumps, the game's "null" lines read as empty (see above).
    const signIndex = 2 * Object.keys(BLOCK_ENTITIES).indexOf('SIGN');
    const nullLines = (snbt) => snbt.replace(/messages: \[[^\]]*\]/g, (m) => m.replaceAll('"null"', '""'));
    const [gameSign, ourSign] = [data[signIndex], data[signIndex + 1]];
    const exception = !said.has('SAME-SIGN') && Boolean(gameSign) && Boolean(ourSign) && normalize(nullLines(gameSign)) === normalize(ourSign);
    if (exception) console.log('  the sign differs only by lines the game upgraded to "null"');
    const results = checks.map(([w]) => {
      const name = w.replace('SAME-', '');
      if (name === 'BOX') return [w, said.has(w) || (exception && parts.every(([p]) => said.has(p)))];
      if (name === 'SIGN') return [w, (said.has(w) || exception) && present(BLOCK_ENTITIES.SIGN)];
      return [w, said.has(w) && present(BLOCK_ENTITIES[name])];
    });
    for (const [name, d] of Object.entries(BLOCK_ENTITIES)) if (!present(d)) console.log(`  the ${from} game built no ${name.toLowerCase()}`);
    const blockPairs = Object.keys(BLOCK_ENTITIES).length;
    for (const [i, name] of Object.keys(ENTITIES).entries()) {
      const [game, ours] = [data[2 * blockPairs + 2 * i], data[2 * blockPairs + 2 * i + 1]];
      // 1.21.5 moves a chest's slots twice (see above).
      const twice = (snbt) => snbt.replace(/Items: \[.*?\](?=[,}])/, (m) => `Items: [${[...m.matchAll(/\{[^{}]*\}/g)].map(([i]) => i.replace(/Slot: (\d+)b/, (_, n) => `Slot: ${n - 2}b`)).filter((i) => !/Slot: -/.test(i)).join(', ')}]`);
      const compared = ours && to === '1.21.5' && name === 'DONKEY' ? twice(ours) : ours;
      // Breath the game takes by the tick while both copies are loaded (seen in 26.3 on a world 1.13 made, armor
      // stands too, no water near): a difference counts only where one copy has its full breath.
      const air = (snbt) => Number(/Air: (\d+)s/.exec(snbt ?? '')?.[1] ?? 300);
      const breathing = air(game) < 300 && air(compared) < 300;
      const unbreathed = (snbt) => (breathing ? snbt.replace(/Air: \d+s/, 'Air: 0s') : snbt);
      results.push([`SAME-${name}`, Boolean(game) && Boolean(ours) && normalize(unbreathed(game)) === normalize(unbreathed(compared))]);
    }
    const passed = results.filter(([, ok]) => ok).map(([w]) => w);
    const missing = results.filter(([, ok]) => !ok).map(([w]) => w);
    console.log(`  game: ${passed.length}/${results.length} the same${missing.length ? `; differ ${missing.join(' ')}` : ''} (data in ${path.join(dst.dir, 'dumps.txt')})`);
    for (const l of problemsIn(log).slice(0, 4)) console.log(`    ${l.trim().slice(0, 200)}`);
    const ok = negative ? passed.length === 0 : missing.length === 0;
    console.log(`  ${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'}`);
    if (!ok) failed.add(pair);
    if (!existsSync(dst.world)) failed.add(pair);
  } catch (err) {
    console.log(`  error: ${err.message}`);
    failed.add(pair);
  }
}
console.log(failed.size ? `Failed: ${[...failed].join(' ')}` : 'All passed.');
process.exitCode = failed.size ? 1 : 0;
