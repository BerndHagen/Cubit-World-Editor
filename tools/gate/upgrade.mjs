// Upgrade gate: what Cubit makes of older data in a newer version's form
// (crates/cubit-datafix), compared tag by tag with what the newer version's
// own upgrade makes of it.
//
//   node tools/gate/upgrade.mjs <from>:<to>... [--negative] [--keep] [--out <folder>]
//   node tools/gate/upgrade.mjs 1.13.2:26.3 1.16.5:1.18.2 1.19.4:26.3
//
// The older server sets a block of every kind that keeps data, with what it
// can hold (spawners, heads, beacons, hives with bees, lecterns, campfires,
// command blocks, jigsaws, end gateways, conduits, furnaces, locked chests),
// items with every tag Cubit carries (attribute modifiers, adventure mode
// blocks, potion effects, stews, fish in buckets, shields, pots, hives), and
// entities with modifiers, trades and passengers. The newer server upgrades
// the world with --forceUpgrade and is ended before it ticks, so what is on
// disk is its DataFixer's work alone; examples/upgrade_check.rs compares
// every chunk of the world, its own land and mobs included.
//
// With --negative each chunk is compared with the one east of it: the check
// must find differences.
//
//   cargo build --release -p cubit-world --example upgrade_check
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, rmSync } from 'node:fs';
import path from 'node:path';

import { forceload, parseArgs, prepare, repo, runGates, runServer, upgradeOnly } from './lib.mjs';
import { scratch } from './scratch.mjs';

const { versions: pairs, negative, out } = parseArgs();
const check = path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'upgrade_check.exe' : 'upgrade_check');

const atLeast = (version, than) => {
  const [a, b] = [version, than].map((v) => v.split('.').map(Number));
  for (let i = 0; i < 3; i++) if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  return true;
};

const q = (text) => JSON.stringify(text);
const text = (s) => q(JSON.stringify({ text: s }));
const PERSON = { name: 'Steve', old: '00000000-0000-0001-0000-0000000000ff', ints: '[I;0,1,0,255]', value: 'ZXhhbXBsZQ==' };

/** Items of 1.20.5 and later, whose data is components, in the form of their version. */
function componentItems(v) {
  const [to1_21, to1_21_2, to1_21_5] = ['1.21', '1.21.2', '1.21.5'].map((x) => atLeast(v, x));
  const shown = (s) => (to1_21_5 ? q(s) : q(q(s)));
  const item = (id, components) => `{id:"minecraft:${id}",count:1,components:{${Object.entries(components).map(([k, x]) => `"minecraft:${k}":${x}`).join(',')}}}`;
  const list = (key, all, hidden = false) => (to1_21_5 ? `[${all}]` : `{${key}:[${all}]${hidden ? ',show_in_tooltip:0b' : ''}}`);
  const modifier = `{type:"minecraft:${to1_21_2 ? '' : 'generic.'}max_health",amount:2.5d,operation:"add_multiplied_base",slot:"mainhand",${to1_21 ? 'id:"cubit:extra"' : 'uuid:[I;1,2,3,4],name:"Extra"'}}`;
  return [
    item('decorated_pot', { pot_decorations: '["minecraft:brick","minecraft:angler_pottery_sherd","minecraft:brick","minecraft:brick"]' }),
    item('iron_sword', { attribute_modifiers: list('modifiers', modifier, true), custom_name: shown('Blade'), lore: `[${shown('Old')}]`, damage: '3' }),
    item('iron_pickaxe', { can_break: list('predicates', '{blocks:"minecraft:stone"},{blocks:"minecraft:oak_log",state:{axis:"x"}}'), enchantments: to1_21_5 ? '{"minecraft:efficiency":2}' : '{levels:{"minecraft:efficiency":2},show_in_tooltip:0b}' }),
    item('potion', { potion_contents: '{potion:"minecraft:water",custom_color:255,custom_effects:[{id:"minecraft:speed",duration:20}]}' }),
    item('chest', { container: '[{slot:2,item:{id:"minecraft:apple",count:3}}]', lock: to1_21_2 ? '{components:{"minecraft:custom_name":' + shown('key') + '}}' : '"key"' }),
    item('written_book', { written_book_content: `{title:{raw:"T"},author:"A",pages:[{raw:${shown('p')}}]}` }),
    item('player_head', { profile: '{name:"Alex"}' }),
    item('shield', { base_color: '"red"', banner_patterns: '[{pattern:"minecraft:creeper",color:"blue"}]' }),
    item('bee_nest', { bees: '[{entity_data:{id:"minecraft:bee",Health:10.0f},ticks_in_hive:10,min_ticks_in_hive:600}]', block_state: '{honey_level:"5"}' }),
    item('leather_boots', { dyed_color: to1_21_5 ? '255' : '{rgb:255,show_in_tooltip:0b}', unbreakable: '{}' }),
    item('filled_map', { map_id: '3', map_decorations: '{a:{type:"minecraft:mansion",x:1.0d,z:2.0d,rotation:0.0f}}' }),
    item('crossbow', { charged_projectiles: '[{id:"minecraft:arrow",count:1}]' }),
    item('spawner', { block_entity_data: '{id:"minecraft:mob_spawner",SpawnData:{entity:{id:"minecraft:zombie"}}}' }),
    item('oak_sign', { block_entity_data: `{id:"minecraft:sign",front_text:{messages:[${shown('a')},${shown('')},${shown('')},${shown('')}],color:"red"}}` }),
  ];
}

/** Items of a version, without a slot: `{id,Count,tag}` before 1.20.5. */
function items(v) {
  if (atLeast(v, '1.20.5')) return componentItems(v);
  const since = (x, ...list) => (atLeast(v, x) ? list : []);
  const person = `{Name:"${PERSON.name}",Id:${atLeast(v, '1.16') ? PERSON.ints : q(PERSON.old)},Properties:{textures:[{Value:"${PERSON.value}"}]}}`;
  const modifier = (name, slot) => `{AttributeName:"${atLeast(v, '1.16') ? `minecraft:${name[0]}` : name[1]}",Name:"Extra",Amount:2.5d,Operation:1,${atLeast(v, '1.16') ? `UUID:[I;1,2,3,${slot ? 4 : 5}]` : `UUIDMost:4294967298L,UUIDLeast:${slot ? 12884901892 : 12884901893}L`}${slot ? `,Slot:"${slot}"` : ''}}`;
  const effect = atLeast(v, '1.20.2') ? '{id:"minecraft:speed",amplifier:1b,duration:200,show_icon:0b}' : '{Id:1b,Amplifier:1b,Duration:200,ShowParticles:0b}';
  const effects = atLeast(v, '1.20.2') ? 'custom_potion_effects' : 'CustomPotionEffects';
  return [
    `{id:"minecraft:iron_sword",Count:1b,tag:{AttributeModifiers:[${modifier(['generic.attack_damage', 'generic.attackDamage'], 'mainhand')},${modifier(['generic.max_health', 'generic.maxHealth'])}],HideFlags:2}}`,
    '{id:"minecraft:iron_pickaxe",Count:1b,tag:{CanDestroy:["minecraft:stone","minecraft:oak_log[axis=x]","#minecraft:logs"],CanPlaceOn:["minecraft:dirt"]}}',
    '{id:"minecraft:stone",Count:1b,tag:{CanPlaceOn:["minecraft:dirt"],HideFlags:24}}',
    `{id:"minecraft:potion",Count:1b,tag:{${effects}:[${effect}],Potion:"minecraft:water",CustomPotionColor:255}}`,
    `{id:"minecraft:tipped_arrow",Count:1b,tag:{${effects}:[${effect}]}}`,
    '{id:"minecraft:knowledge_book",Count:1b,tag:{Recipes:["minecraft:stick"]}}',
    '{id:"minecraft:tropical_fish_bucket",Count:1b,tag:{BucketVariantTag:65536}}',
    `{id:"minecraft:player_head",Count:1b,tag:{SkullOwner:${person}}}`,
    '{id:"minecraft:player_head",Count:1b,tag:{SkullOwner:"Alex"}}',
    '{id:"minecraft:shield",Count:1b,tag:{BlockEntityTag:{Base:4,Patterns:[{Pattern:"cre",Color:3}]}}}',
    '{id:"minecraft:spawner",Count:1b,tag:{BlockEntityTag:{SpawnData:{id:"minecraft:zombie"}}}}',
    `{id:"minecraft:${atLeast(v, '1.14') ? 'oak_sign' : 'sign'}",Count:1b,tag:{BlockEntityTag:{Text1:${text('hi')},Color:"red"}}}`,
    '{id:"minecraft:zombie_spawn_egg",Count:1b,tag:{EntityTag:{id:"minecraft:zombie",IsBaby:1b,CustomName:"{\\"text\\":\\"Tim\\"}"}}}',
    '{id:"minecraft:armor_stand",Count:1b,tag:{EntityTag:{ShowArms:1b,ArmorItems:[{},{},{},{id:"minecraft:iron_helmet",Count:1b}]}}}',
    '{id:"minecraft:chest",Count:1b,tag:{BlockEntityTag:{LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:5L}}}',
    '{id:"minecraft:chest",Count:1b,tag:{BlockEntityTag:{Lock:"key",Items:[{Slot:1b,id:"minecraft:apple",Count:2b}]}}}',
    '{id:"minecraft:furnace",Count:1b,tag:{BlockEntityTag:{BurnTime:5s,Items:[{Slot:0b,id:"minecraft:apple",Count:2b}]}}}',
    '{id:"minecraft:beacon",Count:1b,tag:{BlockEntityTag:{Primary:1,Levels:4}}}',
    '{id:"minecraft:command_block",Count:1b,tag:{BlockEntityTag:{Command:"say hi",auto:1b}}}',
    '{id:"minecraft:note_block",Count:1b,tag:{BlockStateTag:{note:"5"}}}',
    '{id:"minecraft:horse_spawn_egg",Count:1b,tag:{EntityTag:{id:"minecraft:horse",Tame:1b}}}',
    ...since('1.14', '{id:"minecraft:suspicious_stew",Count:1b,tag:{' + (atLeast(v, '1.20.2') ? 'effects:[{id:"minecraft:speed",duration:100}]' : 'Effects:[{EffectId:1b,EffectDuration:100}]') + '}}',
      '{id:"minecraft:lectern",Count:1b,tag:{BlockEntityTag:{Book:{id:"minecraft:written_book",Count:1b,tag:{title:"T",author:"A",pages:["{\\"text\\":\\"p\\"}"]}},Page:0}}}',
      '{id:"minecraft:campfire",Count:1b,tag:{BlockEntityTag:{Items:[{Slot:0b,id:"minecraft:beef",Count:1b}]}}}'),
    ...since('1.15', '{id:"minecraft:bee_nest",Count:1b,tag:{BlockStateTag:{honey_level:"5"},BlockEntityTag:{Bees:[{EntityData:{id:"minecraft:bee",Health:10.0f,HasStung:0b},TicksInHive:10,MinOccupationTicks:600}]}}}'),
    ...since('1.16', '{id:"minecraft:compass",Count:1b,tag:{LodestonePos:{X:1,Y:2,Z:3},LodestoneDimension:"minecraft:overworld",LodestoneTracked:1b}}'),
    ...since('1.17', '{id:"minecraft:axolotl_bucket",Count:1b,tag:{Variant:2,Age:0,Health:14.0f}}', '{id:"minecraft:bundle",Count:1b,tag:{Items:[{id:"minecraft:stone",Count:3b}]}}'),
    ...since('1.19', '{id:"minecraft:goat_horn",Count:1b,tag:{instrument:"minecraft:ponder_goat_horn"}}'),
    ...since('1.20', '{id:"minecraft:decorated_pot",Count:1b,tag:{BlockEntityTag:{sherds:["minecraft:brick","minecraft:angler_pottery_sherd","minecraft:brick","minecraft:brick"]}}}'),
  ];
}

/** Blocks with their data, each on a block of its own. */
function blocks(v) {
  const since = (x, ...list) => (atLeast(v, x) ? list : []);
  const head = atLeast(v, '1.16') ? `SkullOwner:{Name:"${PERSON.name}",Id:${PERSON.ints},Properties:{textures:[{Value:"${PERSON.value}"}]}}` : `Owner:{Name:"${PERSON.name}",Id:"${PERSON.old}",Properties:{textures:[{Value:"${PERSON.value}"}]}}`;
  const spawned = (id, more = '') => (atLeast(v, '1.18') ? `{entity:{id:"minecraft:${id}"${more}}}` : `{id:"minecraft:${id}"${more}}`);
  const potential = (id) => (atLeast(v, '1.18') ? `{weight:2,data:${spawned(id)}}` : `{Weight:2,Entity:${spawned(id)}}`);
  const held = items(v);
  const chests = Array.from({ length: Math.ceil(held.length / 27) }, (_, i) => `chest{Items:[${held.slice(i * 27, i * 27 + 27).map((it, s) => it.replace('{', `{Slot:${s}b,`)).join(',')}]}`);
  return [
    ...chests,
    `spawner{SpawnData:${spawned('zombie', ',IsBaby:1b')},SpawnPotentials:[${potential('zombie')},${potential('creeper')}],Delay:200s}`,
    `spawner{SpawnData:${spawned('skeleton')}}`,
    `player_head[rotation=3]{${head}}`,
    'skeleton_skull', 'player_head{}',
    'beacon{Primary:1,Secondary:10}', 'beacon',
    `command_block{Command:"say hi",CustomName:${text('Cmd')},auto:0b,TrackOutput:0b}`,
    `chest{CustomName:${text('Loot')},Lock:"key"}`, 'chest{LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:7L}',
    `furnace{BurnTime:0s,CookTime:5s,CookTimeTotal:200s,Items:[{Slot:0b,id:"minecraft:iron_ore",Count:4b}]}`, 'furnace',
    'jukebox{RecordItem:{id:"minecraft:music_disc_cat",Count:1b}}', 'jukebox',
    'brewing_stand{BrewTime:0s,Fuel:3b,Items:[{Slot:0b,id:"minecraft:potion",Count:1b,tag:{Potion:"minecraft:healing"}}]}',
    'enchanting_table', 'hopper', 'dispenser', 'comparator', 'daylight_detector', 'ender_chest', 'trapped_chest', 'red_bed', 'conduit',
    'end_gateway{Age:5L,ExitPortal:{X:5,Y:70,Z:5},ExactTeleport:1b}',
    'structure_block{name:"x",mode:"SAVE",author:"a"}',
    `${atLeast(v, '1.14') ? 'oak_sign' : 'sign'}{Text1:${text('One')},Text2:${q('{"text":"Two","color":"red","clickEvent":{"action":"run_command","value":"/say x"}}')},Text3:${text('')},Text4:${text('')},Color:"blue"}`,
    'white_banner{Patterns:[{Pattern:"bs",Color:11}]}', 'shulker_box{Items:[{Slot:3b,id:"minecraft:apple",Count:1b}]}',
    ...since('1.14', 'lectern[has_book=true]{Book:{id:"minecraft:written_book",Count:1b,tag:{title:"T",author:"A",pages:["{\\"text\\":\\"p\\"}"]}},Page:0}', 'campfire[lit=false]{Items:[{Slot:0b,id:"minecraft:beef",Count:1b}],CookingTimes:[I;1,0,0,0],CookingTotalTimes:[I;600,0,0,0]}', 'barrel{Items:[{Slot:0b,id:"minecraft:stick",Count:1b}]}', 'smoker', 'blast_furnace', 'bell',
      atLeast(v, '1.16') ? 'jigsaw{name:"minecraft:a",target:"minecraft:b",pool:"minecraft:c",final_state:"minecraft:air",joint:"aligned"}' : 'jigsaw{attachement_type:"minecraft:a",target_pool:"minecraft:c",final_state:"minecraft:air"}'),
    ...since('1.15', 'beehive[honey_level=2]{FlowerPos:{X:1,Y:2,Z:3},Bees:[{EntityData:{id:"minecraft:bee",Health:10.0f,HasStung:0b,HasNectar:1b},TicksInHive:10,MinOccupationTicks:60000}]}'),
    ...since('1.19', 'sculk_shrieker', 'sculk_catalyst'),
    ...since('1.20', 'decorated_pot{sherds:["minecraft:brick","minecraft:angler_pottery_sherd","minecraft:brick","minecraft:brick"]}', 'chiseled_bookshelf[slot_0_occupied=true]{Items:[{Slot:0b,id:"minecraft:book",Count:1b}],last_interacted_slot:0}', 'suspicious_sand{LootTable:"minecraft:archaeology/desert_pyramid",LootTableSeed:3L}', 'oak_hanging_sign{front_text:{messages:[' + [text('a'), text(''), text(''), text('')].join(',') + '],color:"red"}}'),
  ];
}

/** UUIDs the game gave its own attribute modifiers before 1.21. */
const MODIFIERS = ['7107de5e-7ce8-4030-940e-514c1f160890', 'af8b6e3f-3328-4c0a-aa36-5ba2bb9dbef3', '55fced67-e92a-486e-9800-b47f202c4386', '648d7064-6a60-4f59-8abe-c2c23a6dd7a9', '22653b89-116e-49dc-9b6b-9971489b5be5', '5d6f0ba2-1186-46ac-b896-c61c5cee99cc', '03c3c89d-7037-4b42-869f-b146bcb64d2e', 'cc5af142-2bd2-4215-b636-2605aed11727', '91aeaa56-376b-4498-935b-2f7f68070635', 'b9766b59-9566-4402-bc1f-2ee2a276d836', '662a6b8d-da3e-4c1c-8813-96ea6097278d', '020e0dfb-87ae-4653-9556-831010e291a0', '5cd17e52-a79a-43d3-a529-90fde04b181e', '9e362924-01de-4ddd-a2b2-d0f7a405a174', '766bfa64-11f3-11ea-8d71-362b9e155667', '49455a49-7ec5-45ba-b886-3b90b23a1718', '7e0292f2-9434-48d5-a29f-9583af7df27f', '87f46a96-686f-4796-b035-22e16ee9e038', '1eaf83ff-7207-4596-b37a-d7a07b3ec4ce', '556e1665-8b10-40c8-8f9d-cf9b1667f295'];
/** A modifier's UUID as version `v` keeps it. */
const uuidOf = (v, text) => {
  const hex = text.replaceAll('-', '');
  if (atLeast(v, '1.16')) return `UUID:[I;${[0, 8, 16, 24].map((i) => Number.parseInt(hex.slice(i, i + 8), 16) | 0).join(',')}]`;
  const [most, least] = [hex.slice(0, 16), hex.slice(16)].map((h) => BigInt.asIntN(64, BigInt(`0x${h}`)));
  return `UUIDMost:${most}L,UUIDLeast:${least}L`;
};

/** Entities beside those of the land: kind and tags. */
function entities(v) {
  const since = (x, ...list) => (atLeast(v, x) ? list : []);
  const n = (snake, camel) => (atLeast(v, '1.16') ? `minecraft:${snake}` : camel);
  const uuid = atLeast(v, '1.16') ? 'UUID:[I;1,2,3,4]' : 'UUIDMost:4294967298L,UUIDLeast:12884901892L';
  const effect = atLeast(v, '1.20.2') ? 'active_effects:[{id:"minecraft:speed",amplifier:1b,duration:200000}]' : 'ActiveEffects:[{Id:1b,Amplifier:1b,Duration:200000}]';
  const spawned = atLeast(v, '1.18') ? '{entity:{id:"minecraft:pig"}}' : '{id:"minecraft:pig"}';
  return [
    ['zombie', `Attributes:[{Name:"${n('generic.max_health', 'generic.maxHealth')}",Base:30.0d,Modifiers:[{Name:"Extra",Amount:2.0d,Operation:1,${uuid}}]}],${effect}`],
    ['zombie', 'HandItems:[{id:"minecraft:iron_sword",Count:1b,tag:{Damage:3}},{}],ArmorItems:[{},{},{id:"minecraft:leather_chestplate",Count:1b,tag:{display:{color:255}}},{}],HandDropChances:[1.0f,0.085f],ArmorDropChances:[0.085f,0.085f,2.0f,0.085f]'],
    // Every effect that changes an attribute, and the modifiers the game names by words.
    ...[1, 2, 3, 4, 5, 18, 21, 26, 27].map((id) => ['zombie', atLeast(v, '1.20.2') ? effect : `ActiveEffects:[{Id:${id}b,Amplifier:0b,Duration:200000}]`]),
    ...['Random spawn bonus', 'Random zombie-spawn bonus', 'Leader zombie bonus', 'Zombie reinforcement callee charge', 'Zombie reinforcement caller charge', 'Baby speed boost', 'Zombie reinforcement charge'].map((name) => ['zombie', `Attributes:[{Name:"${n('generic.max_health', 'generic.maxHealth')}",Base:30.0d,Modifiers:[{Name:"${name}",Amount:2.0d,Operation:1,${uuid}}]}]`]),
    ...MODIFIERS.map((id) => ['zombie', `Attributes:[{Name:"${n('generic.max_health', 'generic.maxHealth')}",Base:30.0d,Modifiers:[{Name:"x",Amount:2.0d,Operation:1,${uuidOf(v, id)}}]}]`]),
    ['skeleton', 'Passengers:[{id:"minecraft:spider",NoAI:1b}]'],
    ['villager', `${atLeast(v, '1.14') ? 'VillagerData:{profession:"minecraft:farmer",level:2,type:"minecraft:plains"}' : 'Profession:0,Career:1,CareerLevel:2'},Offers:{Recipes:[{buy:{id:"minecraft:wheat",Count:20b},sell:{id:"minecraft:emerald",Count:1b},maxUses:16,uses:2,rewardExp:1b}]}`],
    ['painting', `Motive:"minecraft:kebab",${atLeast(v, '1.19') ? 'variant:"minecraft:kebab",' : ''}Facing:2b`],
    ['item_frame', 'Facing:1b,Fixed:1b,Item:{id:"minecraft:filled_map",Count:1b,tag:{map:3}},ItemRotation:3b'],
    ['item', 'Age:-32768s,PickupDelay:32767s,Item:{id:"minecraft:player_head",Count:1b,tag:{SkullOwner:"Alex"}}'],
    ['falling_block', 'BlockState:{Name:"minecraft:oak_log",Properties:{axis:"x"}},Time:1,NoGravity:1b'],
    ['spawner_minecart', `SpawnData:${spawned},Delay:300s`], ['chest_minecart', 'Items:[{Slot:0b,id:"minecraft:apple",Count:1b}]'], ['command_block_minecart', 'Command:"say hi",TrackOutput:0b'],
    ['area_effect_cloud', `Duration:200000,Radius:3.0f,${atLeast(v, '1.20.2') ? 'effects' : 'Effects'}:[${atLeast(v, '1.20.2') ? '{id:"minecraft:speed",duration:20}' : '{Id:1b,Duration:20}'}],Potion:"minecraft:poison",Particle:"${'minecraft:flame'}"`],
    ['shulker', 'Color:5b,AttachFace:0b'], ['slime', 'Size:2'], ['phantom', 'Size:1,AX:1,AY:100,AZ:1'], ['turtle', 'HomePosX:1,HomePosY:64,HomePosZ:1'],
    ['enderman', 'carriedBlockState:{Name:"minecraft:dirt"}'], ['creeper', 'powered:1b,Fuse:30s'], ['sheep', 'Color:4b'], ['parrot', 'Variant:2'], ['tropical_fish', 'Variant:65536'],
    ['llama', 'Tame:1b,Strength:3,ChestedHorse:1b,DecorItem:{id:"minecraft:red_carpet",Count:1b},Items:[{Slot:2b,id:"minecraft:apple",Count:1b}]'], ['horse', 'Tame:1b,SaddleItem:{id:"minecraft:saddle",Count:1b},ArmorItem:{id:"minecraft:iron_horse_armor",Count:1b},Variant:1'],
    ['rabbit', 'RabbitType:2'], atLeast(v, '1.21.2') ? ['birch_boat', ''] : ['boat', 'Type:"birch"'], ['end_crystal', 'BeamTarget:{X:1,Y:2,Z:3},ShowBottom:0b'], ['trident', 'Trident:{id:"minecraft:trident",Count:1b,tag:{Damage:2}}'], ['arrow', 'pickup:1b,damage:2.0d,inGround:1b,NoGravity:1b'],
    [atLeast(v, '1.21.5') ? 'splash_potion' : 'potion', `${atLeast(v, '1.16') ? 'Item' : 'Potion'}:{id:"minecraft:splash_potion",Count:1b,tag:{Potion:"minecraft:healing"}},NoGravity:1b`], ['tnt', 'Fuse:30000s,NoGravity:1b'], ['armor_stand', 'Pose:{Head:[10f,0f,0f]},DisabledSlots:3'], ['iron_golem', 'PlayerCreated:1b'], ['snow_golem', 'Pumpkin:0b'],
    ...since('1.14', ['fox', 'Type:"snow",Sitting:1b'], ['cat', atLeast(v, '1.19') ? 'variant:"minecraft:siamese"' : 'CatType:3'], ['panda', 'MainGene:"lazy"'], ['wandering_trader', 'DespawnDelay:0']),
    ...since('1.15', ['bee', 'HivePos:{X:1,Y:2,Z:3},FlowerPos:{X:4,Y:5,Z:6},HasNectar:1b']),
    ...since('1.16', ['piglin', 'IsImmuneToZombification:1b,Inventory:[{id:"minecraft:gold_ingot",Count:2b}]'], ['strider', 'Saddle:1b'], ['zoglin', '']),
    ...since('1.17', ['axolotl', 'Variant:1'], ['goat', 'IsScreamingGoat:1b'], ['glow_squid', ''], ['marker', 'data:{a:1b}']),
    ...since('1.19', ['frog', 'variant:"minecraft:cold"'], ['allay', 'Inventory:[{id:"minecraft:cookie",Count:1b}]'], [atLeast(v, '1.21.2') ? 'mangrove_chest_boat' : 'chest_boat', 'Type:"mangrove",Items:[{Slot:0b,id:"minecraft:apple",Count:1b}]']),
    ...since('1.19.4', ['block_display', 'block_state:{Name:"minecraft:oak_log",Properties:{axis:"x"}}'], ['item_display', 'item:{id:"minecraft:stone",Count:1b},item_display:"gui"'], ['text_display', `text:'{"text":"hi","color":"red"}'`], ['interaction', 'width:2f']),
    ...since('1.20', ['camel', 'Tame:1b'], ['sniffer', '']),
  ];
}

await runGates(pairs, async (pair) => {
  const [from, to] = pair.split(':');
  const src = prepare(out, `upgrade-${from}`, from, Number(process.env.CUBIT_GATE_PORT ?? 25711));
  const placed = blocks(from);
  const living = entities(from);
  // High above the land, near the spawn, which 1.13 keeps loaded.
  const [X, Y, Z] = [-254, 200, -28];
  const at = (n, dy = 0) => [X + 3 * (n % 10), Y + dy, Z + 3 * Math.floor(n / 10)];
  const still = atLeast(from, '1.21.11')
    ? ['gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule advance_time false']
    : ['gamerule doMobSpawning false', 'gamerule randomTickSpeed 0', 'gamerule doDaylightCycle false'];
  const setup = [
    ...still,
    ...forceload(from, [X, Z, X + 32, Z + 32]), ...(atLeast(from, '1.21.11') ? [] : ['gamerule mobGriefing false', 'gamerule doTileDrops false']),
    `fill ${X - 1} ${Y - 1} ${Z - 1} ${X + 31} ${Y - 1} ${Z + 31} minecraft:stone`,
    ...placed.map((b, n) => `setblock ${at(n).join(' ')} minecraft:${b}`),
    ...living.map(([kind, tags], n) => `summon minecraft:${kind} ${at(n, 20).map((x) => x + 0.5).join(' ')} {NoGravity:1b,NoAI:1b,PersistenceRequired:1b${tags ? `,${tags}` : ''}}`),
  ];
  const built = await runServer(src.dir, src.java, setup);
  const wrong = built.split(/\r?\n/).filter((l) => /INFO\]: .*(Unknown|Incorrect|Invalid|Expected|Could not set|Unable|not loaded|Can't find|<--\[HERE\])/.test(l));
  if (wrong.length) console.log(`  the ${from} server refuses ${wrong.length}: ${wrong.slice(0, 6).map((l) => l.replace(/^.*INFO\]: /, '').slice(0, 130)).join(' | ')}`);

  const dir = scratch(path.join(out, `upgrade-${from}-${to}`));
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const upgraded = path.join(dir, 'world');
  cpSync(src.world, upgraded, { recursive: true });
  rmSync(path.join(upgraded, 'session.lock'), { force: true });
  await upgradeOnly(dir, to, 25712);
  const r = spawnSync(check, [src.world, upgraded, ...(negative ? ['--shift'] : [])], { encoding: 'utf8', maxBuffer: 1 << 28 });
  const lines = `${r.stdout}${r.stderr}`.trim().split(/\r?\n/);
  for (const l of lines.slice(-62)) console.log(`  ${l.slice(0, 260)}`);
  const differences = Number(/; (\d+) differences/.exec(lines.at(-1))?.[1] ?? NaN);
  const compared = Number(/^(\d+) chunks/.exec(lines.at(-1))?.[1] ?? 0);
  return compared > 0 && wrong.length === 0 && (negative ? differences > 0 : differences === 0);
});
