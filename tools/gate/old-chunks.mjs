// Chunks from before 1.12 (none of Minecraft 1.8 and older say their data
// version; 1.9 to 1.11 do), read by Cubit (crates/cubit-datafix/src/old.rs
// and legacy.rs) and brought into 26.3's form, as 26.3 upgrades them itself.
//
// The gate writes the chunks itself, as those versions stored them: every
// potion by its damage value, every spawn egg, signs and books whose text is
// plain, JSON or broken JSON, beds with and without a block entity, banners,
// skulls, spawners; each kind of minecart, horse, zombie, skeleton and
// guardian in the form of its time, equipment, drop chances, string UUIDs,
// short and float health, saddles, hanging entities by `Dir` and by
// `Direction`, riders in `Riding`, items by number and by name. The same
// things are stored again under the data versions of 1.9.4, 1.10.2 and
// 1.11.2, for a fix must leave newer data alone. The 26.3 server then opens
// a copy with --forceUpgrade and is ended before it ticks, so what is on
// disk is its DataFixer's work alone, and examples/upgrade_check.rs compares
// every block, block entity and entity, tag by tag.
//
// 1.13.2, whose form Cubit reads them in, is no judge of this: its own
// upgrade of such data loses a chest stored with no facing and swaps what a
// mob holds with what it wears. 26.3 does neither. Both make water of a
// potion and a pig's egg of a spawn egg that have no tag, and Cubit keeps
// what each was: the potions and eggs here have a tag.
//
// With --world <folder> it does the same with a copy of a real world instead.
// With --negative each chunk is compared with the one east of it: the check
// must find differences.
//
//   cargo build --release -p cubit-world --example upgrade_check
//   node tools/gate/old-chunks.mjs [--negative] [--world <folder>] [--out <folder>]
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { corpus, repo, upgradeOnly } from './lib.mjs';
import { byte, double, float, int, ints, list, long, region, short } from './nbt-write.mjs';
import { scratch } from './scratch.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const option = (name) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : undefined);
const out = path.resolve(option('--out') ?? path.join(os.tmpdir(), 'cubit-gates'));
const real = option('--world');
const check = path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'upgrade_check.exe' : 'upgrade_check');

/** The data versions the same data is stored under; null for 1.8 and older, which wrote none. */
const VERSIONS = [null, 184, 512, 922];
/** The version that judges. */
const JUDGE = '26.3';

/** The names 1.11 gave entities and block entities, by their old ones (the game's table). */
const RENAMED = new Map(readFileSync(path.join(repo, 'crates', 'cubit-datafix', 'data', 'flattening.txt'), 'utf8').split(/\r?\n/).map((l) => l.split('\t')).filter(([kind]) => kind === 'entity' || kind === 'blockentity').map(([, old, name]) => [old, name]));

/** The data as `dv` has it: 1.11 on by its new names, and nothing of a form the version no longer had (`null`). */
const asOf = (dv, v) => {
  if (dv !== null && v.EntityId) return null;
  if (dv === null || typeof v === 'string' || Buffer.isBuffer(v)) return v;
  if (v.items) {
    const items = v.items.map((x) => asOf(dv, x));
    return items.includes(null) ? null : list(...items);
  }
  if (typeof v.bytes === 'function') return v;
  if (v.id?.tag === 2) return null;
  const entries = Object.entries(v).map(([k, x]) => [k, k === 'id' && dv >= 705 && typeof x === 'string' ? (RENAMED.get(x) ?? x) : asOf(dv, x)]);
  return entries.some(([, x]) => x === null) ? null : Object.fromEntries(entries);
};

// ----- What the chunks hold

const stack = (id, damage = 0, tag = undefined, more = {}) => ({ id, Count: byte(1), Damage: short(damage), ...(tag ? { tag } : {}), ...more });
const chestful = (items) => list(...items.map((it, slot) => ({ ...it, Slot: byte(slot) })));
/** Stacks shared out over chests of 27. */
const chests = (items) => Array.from({ length: Math.ceil(items.length / 27) }, (_, i) => ({ block: 54, meta: 2, id: 'Chest', Items: chestful(items.slice(i * 27, i * 27 + 27)) }));
/** Lines of text; from 1.9 on a text that is not JSON stops the game's upgrade of its chunk. */
const textsOf = (dv) => ['{"text":"json","color":"red"}', '{"translate":"tile.bed.name"}', '"quoted"', ...(dv === null ? ['plain', '', 'null', '{"text":"broken"', '{text:"lenient"}', '"', "it's § 1", 'é ü 漢'] : [])];

/** Block entities with the block each stands on: placed one by one in the chunk. */
const blockEntities = (dv) => {
  const texts = textsOf(dv);
  return [
  // Every potion value that means something, drunk and thrown, and stray bits above.
  ...chests([...(dv === null ? [...Array.from({ length: 128 }, (_, d) => stack(short(373), d, { k: byte(1) })), ...Array.from({ length: 128 }, (_, d) => stack('minecraft:potion', 16384 + d, { k: byte(1) })), ...[8193, 8257, 8225, 16385, 24577, 32767, 200, -1].map((d) => stack('minecraft:potion', d, { k: byte(1) })), stack('minecraft:potion', 1, { CustomPotionEffects: list({ Id: byte(1), Duration: int(20) }) })] : [stack('minecraft:potion')]), stack('minecraft:potion', 0, { Potion: 'minecraft:swiftness' }), stack('minecraft:splash_potion'), stack('minecraft:lingering_potion'), stack('minecraft:tipped_arrow')]),
  ...chests([...(dv === null ? [...[...Array.from({ length: 13 }, (_, d) => d + 50), 65, 66, 67, 68, 90, 91, 92, 93, 94, 95, 96, 98, 100, 101, 120].filter((d) => d !== 53).map((d) => stack('minecraft:spawn_egg', d, { k: byte(1) })), stack('minecraft:spawn_egg', 120, { display: { Name: 'Bob' } })] : []), stack('minecraft:spawn_egg', 50, { EntityTag: { id: 'Zombie' } }), stack('minecraft:spawn_egg', 0, { EntityTag: { id: 'Villager' } })]),
  ...chests([
    ...texts.map((t) => stack('minecraft:written_book', 0, { title: 'T', author: 'A', pages: list(t, '{"text":"second"}') })),
    stack('minecraft:writable_book', 0, { pages: list('plain', '{"text":"x"}') }),
    stack('minecraft:written_book', 0, { title: 'no pages' }),
    ...[0, 4, 15].map((b) => stack('minecraft:banner', b, { BlockEntityTag: { Base: int(b), Patterns: list({ Pattern: 'cre', Color: int(3) }) } })),
    stack('minecraft:banner', 5),
    stack('minecraft:banner', 0, { BlockEntityTag: { Base: int(9) } }),
    stack('minecraft:banner', 0, { BlockEntityTag: { Base: int(9) }, display: { Lore: list('(+NBT)') } }),
    stack('minecraft:banner', 0, { BlockEntityTag: { Base: int(9) }, display: { Name: 'Flag', Lore: list('(+NBT)') } }),
    stack('minecraft:banner', 0, { BlockEntityTag: { Base: int(9) }, display: { Lore: list('mine') } }),
    stack('minecraft:bed'), stack('minecraft:bed', 3), ...(dv === null ? [stack(short(355)), stack(short(350))] : []),
    stack('minecraft:cooked_fished', 1), stack('minecraft:cooked_fish', 1), stack('minecraft:fish', 2),
    stack('minecraft:totem'), stack('minecraft:skull', 3, { SkullOwner: 'Notch' }), stack('minecraft:skull', 1), stack('minecraft:skull', 3, { SkullOwner: { Name: 'x', Id: '00000000-0000-0001-0000-000000000002' } }),
  ]),
  ...chests([
    ...(dv === null ? [1, 5, 17, 35, 43, 44, 54, 95, 97, 98, 125, 126, 139, 145, 155, 159, 160, 161, 162, 171, 175, 263, 276, 298, 322, 351, 358, 397, 403, 2256, 2267] : []).map((n) => stack(short(n), n === 276 ? 100 : 1)),
    stack('minecraft:diamond_sword', 7, { ench: list({ id: short(16), lvl: short(5) }, { id: short(99), lvl: short(1) }), display: { Name: 'Blade', Lore: list('old') }, RepairCost: int(2) }),
    stack('minecraft:enchanted_book', 0, { StoredEnchantments: list({ id: short(0), lvl: short(4) }) }),
    stack('minecraft:stone', 0, { CanDestroy: list('minecraft:wool', 'minecraft:log'), CanPlaceOn: list('minecraft:stone') }),
    ...(dv === null ? [stack('minecraft:chest', 0, { BlockEntityTag: { id: 'Chest', Items: list(stack('minecraft:potion', 8193, { k: byte(1) }, { Slot: byte(0) }), stack(short(383), 50, { k: byte(1) }, { Slot: byte(1) })) } })] : []),
    
    stack('minecraft:mob_spawner', 0, { BlockEntityTag: { id: 'MobSpawner', EntityId: 'Pig' } }),
    stack('minecraft:sign', 0, { BlockEntityTag: { Text1: '{"text":"hi"}', Text2: '""', Text3: '"x"', Text4: '"q"' } }),
  ]),
  ...Array.from({ length: Math.ceil(texts.length / 4) }, (_, i) => ({ block: 63, meta: i, id: 'Sign', ...Object.fromEntries([0, 1, 2, 3].map((k) => [`Text${k + 1}`, texts[i * 4 + k] ?? '{"text":""}'])) })),
  ...(dv === null ? [{ block: 63, meta: 3, id: 'Sign', Text1: 'one line' }] : []),
  { block: 52, meta: 0, id: 'MobSpawner', EntityId: 'Skeleton', Delay: short(20), SpawnCount: short(4) },
  { block: 52, meta: 0, id: 'MobSpawner', EntityId: 'Zombie', SpawnData: { IsBaby: byte(1) }, SpawnPotentials: list({ Type: 'Zombie', Weight: int(2), Properties: { IsBaby: byte(1) } }, { Type: 'Creeper', Weight: int(1), Properties: {} }) },
  { block: 52, meta: 0, id: 'MobSpawner', EntityId: 'EntityHorse', SpawnData: { Type: int(3) } },
  { block: 52, meta: 0, id: 'MobSpawner', EntityId: 'Minecart', SpawnData: { Type: int(1) } },
  { block: 52, meta: 0, id: 'MobSpawner', SpawnData: { id: 'Skeleton', SkeletonType: byte(1) } },
  { block: 52, meta: 0, id: 'MobSpawner' },
  { block: 144, meta: 1, id: 'Skull', SkullType: byte(3), Rot: byte(4), ExtraType: 'Notch' },
  { block: 144, meta: 1, id: 'Skull', SkullType: byte(3), Rot: byte(4), Owner: { Name: 'x' } },
  { block: 176, meta: 2, id: 'Banner', Base: int(1), Patterns: list({ Pattern: 'bs', Color: int(0) }) },
  // The game gives up on a chunk of 1.9 to 1.11 with either ("Unknown type minecraft:flower_pot").
  ...(dv === null ? [{ block: 140, meta: 0, id: 'FlowerPot', Item: 'minecraft:red_flower', Data: int(3) }, { block: 140, meta: 0, id: 'FlowerPot', Item: int(38), Data: int(3) }, { block: 25, meta: 0, id: 'Music', note: byte(9) }] : []),
  { block: 84, meta: 1, id: 'RecordPlayer', Record: int(2258), RecordItem: stack('minecraft:record_cat') },
  { block: 84, meta: 1, id: 'RecordPlayer', Record: int(2257) },
  { block: 137, meta: 0, id: 'Control', Command: 'say hi', CustomName: '@', LastOutput: '{"text":"x"}' },
  { block: 138, meta: 0, id: 'Beacon', Primary: int(1), Levels: int(0) },
  { block: 117, meta: 0, id: 'Cauldron', BrewTime: int(3), Items: list(stack('minecraft:potion', 16, { k: byte(1) }, { Slot: byte(0) })) },
  { block: 36, meta: 0, id: 'Piston', blockId: int(35), blockData: int(4), facing: int(1), progress: float(0.5), extending: byte(1) },
  { block: 154, meta: 0, id: 'Hopper', CustomName: 'Hop', TransferCooldown: int(0) },
  ...['Furnace:61', 'Trap:23', 'Dropper:158', 'EnderChest:130', 'Comparator:149', 'DLDetector:151', 'Structure:255'].map((t) => ({ block: Number(t.split(':')[1]), meta: 2, id: t.split(':')[0] })),
  ...['EnchantTable:116', 'Airportal:119', 'EndGateway:209'].map((t) => ({ block: Number(t.split(':')[1]), meta: 0, id: t.split(':')[0] })),
  // Beds: before 1.12 none had a block entity, and the upgrade makes it red.
  { block: 26, meta: 8 }, { block: 26, meta: 0 },
  ...(dv === null || dv < 808 ? [] : [{ block: 219, meta: 2, id: 'minecraft:shulker_box', Items: list(stack('minecraft:purple_shulker_box', 0, undefined, { Slot: byte(0) })) }, { block: 229, meta: 1, id: 'minecraft:shulker_box' }]),
  ];
};

const worn = (sword) => list(sword, {}, {}, {}, stack('minecraft:iron_helmet', 3));
const chances = (...f) => list(...f.map((v) => float(v)));
/** Forms only 1.8 and older wrote. */
const olderEntities = [
  { id: 'Zombie', Equipment: worn(stack('minecraft:iron_sword')), DropChances: chances(0.085, 0.085, 0.085, 0.085, 0.085) },
  { id: 'Zombie', Equipment: worn(stack(short(267), 4)), DropChances: chances(2, 0, 0, 0, 1) },
  { id: 'Zombie', DropChances: chances(0, 0, 0, 0, 0) },
  { id: 'Zombie', IsVillager: byte(1), VillagerProfession: int(3) },
  { id: 'Zombie', IsVillager: byte(0), VillagerProfession: int(3) },
  ...[0, 1, 2, 3, 4, 5, 6, 9].map((t) => ({ id: 'Minecart', Type: int(t) })),
  { id: 'MinecartSpawner', EntityId: 'Blaze', SpawnPotentials: list({ Type: 'Blaze', Weight: int(1), Properties: {} }) },
  { id: 'Skeleton', Riding: { id: 'Spider', Pos: list(double(1), double(70), double(1)), Health: short(16) } },
  { id: 'Zombie', Riding: { id: 'Chicken', Riding: { id: 'Boat' } } },
];
/** Kinds a number told apart until 1.11. */
const kindsByNumber = (dv) => [
  { id: 'Zombie', ZombieType: int(0) }, { id: 'Zombie', ZombieType: int(2) }, { id: 'Zombie', ZombieType: int(5) }, { id: 'Zombie', ZombieType: int(6) },
  ...[0, 1, 2].map((t) => ({ id: 'Skeleton', SkeletonType: byte(t) })), { id: 'Skeleton' },
  { id: 'Guardian', Elder: byte(1) }, { id: 'Guardian', Elder: byte(0) }, { id: 'Guardian' },
  ...[0, 1, 2, 3, 4, 7].map((t) => ({ id: 'EntityHorse', Type: int(t), Tame: byte(1), ...(dv === null ? { Saddle: byte(t < 2 ? 1 : 0) } : {}), ChestedHorse: byte(0) })),
  { id: 'EntityHorse', Type: int(0), SaddleItem: stack('minecraft:saddle'), ArmorItem: stack(short(418)) },
  { id: 'EntityHorse', Type: int(1), ChestedHorse: byte(1), Items: list(stack('minecraft:wheat', 0, undefined, { Slot: byte(2) })) },
];
const entities = (dv) => [
  ...(dv === null ? olderEntities : []),
  ...(dv === null || dv < 700 ? kindsByNumber(dv) : []),
  { id: 'Zombie', HandDropChances: chances(0, 0), ArmorDropChances: chances(0, 0, 0, 0) },
  { id: 'Zombie', HandDropChances: chances(0, 0.085), ArmorDropChances: chances(0, 0, 0, 1) },
  ...['MinecartRideable', 'MinecartChest', 'MinecartFurnace', 'MinecartTNT', 'MinecartHopper', 'MinecartCommandBlock'].map((id) => ({ id })),
  { id: 'MinecartRideable', CustomDisplayTile: byte(1), DisplayTile: int(35), DisplayData: int(3), DisplayOffset: int(6) },
  { id: 'MinecartRideable', CustomDisplayTile: byte(1), DisplayTile: 'minecraft:stone', DisplayData: int(1) },
  { id: 'Pig', UUID: '00000000-0000-0001-0000-0000000000ff' },
  { id: 'Pig', Health: short(7) }, { id: 'Pig', Health: short(10), HealF: float(6.5) }, { id: 'Pig', HealF: float(3) }, { id: 'Pig', Health: float(4) },
  { id: 'Pig', Saddle: byte(1) }, { id: 'Pig', CustomName: 'Bob' }, { id: 'Pig', CustomName: '' },
  ...[0, 1, 2, 3].flatMap((d) => [
    { id: 'Painting', Direction: byte(d), Motive: 'Kebab', TileX: int(5), TileY: int(64), TileZ: int(5) },
    { id: 'Painting', Dir: byte(d), Motive: 'SkullAndRoses', TileX: int(5), TileY: int(64), TileZ: int(5) },
    { id: 'ItemFrame', Direction: byte(d), ItemRotation: byte(2), Item: stack(short(358), 3), TileX: int(5), TileY: int(64), TileZ: int(5) },
    { id: 'ItemFrame', Facing: byte(d), ItemRotation: byte(3), TileX: int(5), TileY: int(64), TileZ: int(5) },
  ]),
  { id: 'Painting', Motive: 'Aztec2', TileX: int(5), TileY: int(64), TileZ: int(5) },
  { id: 'ArmorStand', Silent: byte(1) }, { id: 'ArmorStand', Silent: byte(1), Marker: byte(1) }, { id: 'ArmorStand', Silent: byte(1), Marker: byte(0) },
  { id: 'Arrow', inTile: byte(0) }, { id: 'SpectralArrow' },
  { id: 'Item', Item: stack(short(373), 8193, { k: byte(1) }) }, ...(dv === null ? [{ id: 'Item', Item: stack('minecraft:spawn_egg', 54, { k: byte(1) }) }] : []), { id: 'Item', Item: stack(short(26)) },
  { id: 'ThrownPotion', potionValue: int(16388) },
  { id: 'FallingSand', TileID: int(12), Data: byte(1) }, { id: 'FallingSand', Tile: byte(13) }, { id: 'FallingSand', Block: 'minecraft:anvil', Data: byte(4), TileEntityData: { id: 'Chest', Items: list(stack(short(373), 1, { k: byte(1) })) } },
  { id: 'Enderman', carried: short(2), carriedData: short(0) }, { id: 'Enderman', carried: 'minecraft:tnt', carriedData: short(0) }, { id: 'Enderman', carried: short(0) },
  { id: 'Villager', Profession: int(2), Riches: int(0), Offers: { Recipes: list({ buy: stack(short(388)), sell: stack(short(373), 1, { k: byte(1) }), maxUses: int(3) }) }, Inventory: list(stack(short(296))) },
  { id: 'Wolf', CollarColor: byte(14), OwnerUUID: '' }, { id: 'Wolf', Owner: 'Notch' }, { id: 'Ozelot', CatType: int(2) }, { id: 'Sheep', Color: byte(3) },
  { id: 'Shulker' }, { id: 'Shulker', Color: byte(3) }, { id: 'Rabbit', RabbitType: int(99) },
  { id: 'XPOrb', Value: short(3) }, { id: 'PrimedTnt', Fuse: byte(40) }, { id: 'LeashKnot' }, { id: 'EnderCrystal' }, { id: 'Boat' }, { id: 'FireworksRocketEntity', FireworksItem: stack(short(401)) }, { id: 'EyeOfEnderSignal' },
  ...['Creeper', 'Spider', 'Giant', 'Slime', 'Ghast', 'PigZombie', 'CaveSpider', 'Silverfish', 'Blaze', 'LavaSlime', 'EnderDragon', 'WitherBoss', 'Bat', 'Witch', 'Endermite', 'Cow', 'Chicken', 'Squid', 'MushroomCow', 'SnowMan', 'VillagerGolem', 'ThrownEgg', 'Snowball', 'Fireball', 'SmallFireball', 'ThrownEnderpearl', 'ThrownExpBottle', 'WitherSkull', 'AreaEffectCloud', 'ShulkerBullet'].map((id) => ({ id })),
];

/** One chunk under `dv`: a stone floor, the block entities on it in rows of two, the entities above. Each thing has a chunk of its own: where the game cannot upgrade one, it leaves the rest of its chunk half done. */
function chunk(cx, cz, dv, things, living) {
  const blocks = Buffer.alloc(4096);
  const data = Buffer.alloc(2048);
  const put = (x, y, z, id, meta) => {
    const i = (y * 16 + z) * 16 + x;
    blocks[i] = id;
    data[i >> 1] = i & 1 ? (data[i >> 1] & 15) | (meta << 4) : (data[i >> 1] & 240) | meta;
  };
  const tiles = [];
  things.forEach(({ block, meta, ...rest }, n) => {
    const [x, y, z] = [2 * (n % 8), 1 + 2 * Math.floor(n / 64), 2 * (Math.floor(n / 8) % 8)];
    put(x, y, z, block, meta);
    if (rest.id) tiles.push({ ...rest, x: int(cx * 16 + x), y: int(64 + y), z: int(cz * 16 + z) });
  });
  for (let x = 0; x < 16; x++) for (let z = 0; z < 16; z++) put(x, 0, z, 1, 0);
  return {
    ...(dv === null ? {} : { DataVersion: int(dv) }),
    Level: {
      xPos: int(cx), zPos: int(cz), LastUpdate: long(5), InhabitedTime: long(9), V: byte(1), TerrainPopulated: byte(1), LightPopulated: byte(1),
      HeightMap: ints(Array(256).fill(80)), Biomes: Buffer.alloc(256, 4),
      Sections: list({ Y: byte(4), Blocks: blocks, Data: data, BlockLight: Buffer.alloc(2048), SkyLight: Buffer.alloc(2048, 255) }),
      TileEntities: list(...tiles),
      Entities: list(...living.map((e, n) => ({ Pos: list(double(cx * 16 + 8), double(70), double(cz * 16 + 8)), Motion: list(double(0), double(0), double(0)), Rotation: list(float(0), float(0)), UUIDMost: long(1000 * cx + n + 1), UUIDLeast: long(cz + 1), ...e }))),
    },
  };
}

// ----- The world

const dir = scratch(path.join(out, real ? `old-${path.basename(real).replace(/\W+/g, '-')}` : 'old-chunks'));
rmSync(dir, { recursive: true, force: true });
mkdirSync(dir, { recursive: true });
const ours = path.join(dir, 'ours');
if (real) {
  for (const part of ['level.dat', 'region', 'DIM-1', 'DIM1']) if (existsSync(path.join(real, part))) cpSync(path.join(real, part), path.join(ours, part), { recursive: true });
} else {
  mkdirSync(path.join(ours, 'region'), { recursive: true });
  cpSync(path.join(corpus, 'worlds', '1.12.2', 'level.dat'), path.join(ours, 'level.dat'));
  VERSIONS.forEach((dv, rz) => {
    const alone = [...blockEntities(dv).map((b) => [[asOf(dv, b)], []]), ...entities(dv).map((e) => [[], [asOf(dv, e)]])].filter(([b, e]) => !b.includes(null) && !e.includes(null));
    writeFileSync(path.join(ours, 'region', `r.0.${rz}.mca`), region(alone.map(([things, living], n) => [n % 32, n >> 5, chunk(n % 32, rz * 32 + (n >> 5), dv, things, living)])));
  });
}
const upgraded = path.join(dir, 'world');
cpSync(ours, upgraded, { recursive: true });

await upgradeOnly(dir, JUDGE, 25620);
const r = spawnSync(check, [ours, upgraded, ...(negative ? ['--shift'] : [])], { encoding: 'utf8', maxBuffer: 1 << 28 });
const lines = `${r.stdout}${r.stderr}`.trim().split(/\r?\n/);
for (const l of lines.slice(-42)) console.log(`  ${l.slice(0, 400)}`);
const differences = Number(/; (\d+) differences/.exec(lines.at(-1))?.[1] ?? NaN);
const compared = Number(/^(\d+) chunks/.exec(lines.at(-1))?.[1] ?? 0);
const ok = compared > 0 && (negative ? differences > 0 : differences === 0);
console.log(`${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'}`);
process.exit(ok ? 0 : 1);
