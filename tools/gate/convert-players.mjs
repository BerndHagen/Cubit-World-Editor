// Player gate of the conversion: what players have and where they are, made
// by the game, converted by Cubit, and told by the game that loads them.
//
// The 26.3 server makes the source: Cubit rides a tamed horse, carries a
// named, worn and enchanted sword, diamonds, a shulker box of gold, things
// older versions do not have, wears a helmet, holds a shield, has emeralds
// in the ender chest, levels, two recipes, an effect, a respawn point, and a sitting wolf
// of their own; Alex stands in the stone at y -40. A parrot on Cubit's
// shoulder is added to the saved data, and Cubit named as the world's host.
//
// To each Java version named, twice:
//   - Cubit and Alex join its server, which says what it loaded;
//   - a Guest joins a copy of the server that takes whoever joins for the
//     world's owner (OwnerPatch.java), with the players' own files gone
//     before 26.1: what they get is the host's data as the game finds them
//     in a world played alone.
// To Bedrock: Cubit's record as Cubit reads it, the horse and the wolf in
// the world, the Bedrock server loading it; then that world back to each
// Java version, where the Guest gets the Bedrock host's data.
//
// With --negative nobody is converted (player=none to the other edition, the
// player files and the host taken out of a Java world): nothing may be found.
//
//   node tools/gate/convert-players.mjs <java version>... [--negative] [--out <folder>]
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync } from 'node:fs';
import path from 'node:path';

import { prepare as prepareBedrock, server, serverVersion } from './bedrock.mjs';
import { offlineUuid } from './bot.mjs';
import { before, makeSource } from './convert-source.mjs';
import { cubit, parseArgs, problemsIn, repo, saidIn, verify } from './lib.mjs';
import { ownerServer, prepareOpen, session, sleep, stackText } from './player-session.mjs';

const { versions, negative, out } = parseArgs();
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25638);
const failed = [];
let where = '';
/** With --negative every check of something converted must fail. */
const check = (name, ok, detail = '') => {
  const good = negative ? !ok : ok;
  if (!good) failed.push(`${where}: ${name}`);
  console.log(`  ${good ? 'PASS' : 'FAIL'}  ${name}${negative ? ' (not there)' : ''}${detail ? `  (${detail})` : ''}`);
};
const always = (name, ok, detail = '') => {
  if (!ok) failed.push(`${where}: ${name}`);
  console.log(`  ${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const uuid = offlineUuid('Cubit');
const intsOf = (id) => `[I;${[0, 8, 16, 24].map((i) => parseInt(id.replace(/-/g, '').slice(i, i + 8), 16) | 0).join(',')}]`;
const ints = intsOf(uuid);
const quiet = (l) => !/lost connection|left the game|Disconnecting|moved too quickly|moved wrongly/.test(l);

// ----- The source
where = 'source';
console.log('== the source, made by the 26.3 server');
const { source, env, stage } = makeSource(out);
// Walled in and roofed: a horse or parrot that went through Bedrock comes without NoAI and walks off an open platform.
stage('fill', -248, 149, 2, -240, 156, 10, 'glass');
stage('fill', -247, 149, 3, -241, 149, 9, 'stone');
stage('fill', -247, 150, 3, -241, 155, 9, 'air');
stage('save');
const S = prepareOpen(out, 'players-source', '26.3', PORT);
const made = await session({ dir: S.dir, java: S.java, version: '26.3', port: PORT, players: ['Cubit', 'Alex'], args: ['--universe', path.dirname(source), '--world', path.basename(source)] }, async (say) => {
  for (const c of [
    'difficulty easy',
    'kill @e[type=!player,distance=0..,x=-244,y=150,z=6,dx=12,dy=12,dz=12]',
    'gamemode creative Alex',
    'tp Alex -236.5 -40 -2.5',
    'gamemode survival Cubit',
    'tp Cubit -244.5 150 6.5 90 -10',
  ]) say(c);
  await sleep(2000);
  for (const c of [
    `summon horse -244.5 150 6.5 {Tame:1b,NoAI:1b,Invulnerable:1b,Owner:${ints},CustomName:"Rocinante",equipment:{saddle:{id:"minecraft:saddle",count:1}}}`,
    `summon wolf -242.5 150 4.5 {Sitting:1b,NoAI:1b,Invulnerable:1b,Owner:${ints},CustomName:"Fenris"}`,
    'item replace entity Cubit hotbar.0 with diamond 5',
    `item replace entity Cubit hotbar.3 with diamond_sword[enchantments={sharpness:5,unbreaking:3},damage=100,custom_name="Cubits Blade",lore=["Made in Cubit"]]`,
    'item replace entity Cubit inventory.2 with shulker_box[container=[{slot:2,item:{id:"minecraft:gold_ingot",count:9}}]]',
    'item replace entity Cubit inventory.8 with cherry_planks 12',
    'item replace entity Cubit inventory.9 with diamond_spear',
    'item replace entity Cubit armor.head with iron_helmet',
    'item replace entity Cubit weapon.offhand with shield',
    'item replace entity Cubit enderchest.4 with emerald 3',
    'recipe give Cubit minecraft:cake',
    'recipe give Cubit minecraft:ladder',
    'experience set Cubit 12 levels',
    'experience set Cubit 15 points',
    'effect give Cubit night_vision 6000 0',
    'spawnpoint Cubit -243 150 5',
    'ride Cubit mount @e[type=horse,name=Rocinante,limit=1]',
  ]) say(c);
  await sleep(1500);
  say('data get entity Cubit');
  await sleep(500);
});
const loaded = (log, name) => (log.split(/\r?\n/).find((l) => l.includes(`${name} has the following entity data`)) ?? '').replace(/^.*?entity data: /, '');
const first = loaded(made, 'Cubit');
always('the server made the players', /RootVehicle/.test(first) && existsSync(path.join(source, 'players', 'data', `${uuid}.dat`)), made.match(/GATE: .*/)?.[0] ?? '');
const file = `players/data/${uuid}.dat`;
// Hunger and hurt that stay as they are while the servers run: too hungry to heal, too fed to starve.
const was = { health: 9.5, food: 15, level: 12, progress: 0 };
const worn = cubit(['player', source, uuid, 'set', 'health', String(was.health), 'set', 'food', String(was.food), 'set', 'saturation', '2'], env);
always('hurt and hungry', worn.ok, worn.ok ? '' : worn.out);
const raw = cubit(['raw', source, 'add', file, '/', 'ShoulderEntityLeft', `{id: "minecraft:parrot", Variant: 2, Owner: ${ints}, Health: 6.0f}`, 'add', 'level.dat', 'Data', 'singleplayer_uuid', ints], env);
always('a parrot and the host added', raw.ok, raw.ok ? '' : raw.out);
if (failed.length) process.exit(1);
/** A number of the player's own, not of the parrot or the horse: what lies deeper is cut away first. */
function number(text, key) {
  let depth = 0;
  let own = '';
  for (const ch of text) {
    if (ch === '}' || ch === ']') depth--;
    if (depth <= 1) own += ch;
    if (ch === '{' || ch === '[') depth++;
  }
  return Number(own.match(new RegExp(`[{,\\s]${key}: ?(-?[\\d.]+)`))?.[1]);
}
was.progress = number(first, 'XpP');

/**
 * What the server in `version` says of the player called `name`, checked
 * against what the source's said. `edition`: whether it came through
 * Bedrock, which keeps no horse under the player.
 */
async function asks(say, name, version, throughBedrock) {
  // Since 1.17 a chunk's entities load after its blocks, and later than whoever stands in it.
  await sleep(5000);
  const old = before(version, '1.21.5');
  const has = (word, nbt) => say(`execute if entity @a[name=${name},nbt=${nbt}] run say ${word}`);
  const count = (n) => (before(version, '1.20.5') ? `Count:${n}b` : `count:${n}`);
  has('HELMET', old ? '{Inventory:[{Slot:103b,id:"minecraft:iron_helmet"}]}' : '{equipment:{head:{id:"minecraft:iron_helmet"}}}');
  has('SHIELD', old ? '{Inventory:[{Slot:-106b,id:"minecraft:shield"}]}' : '{equipment:{offhand:{id:"minecraft:shield"}}}');
  has('DIAMONDS', `{Inventory:[{Slot:0b,id:"minecraft:diamond",${count(5)}}]}`);
  has('EMERALDS', `{EnderItems:[{Slot:4b,id:"minecraft:emerald",${count(3)}}]}`);
  if (!before(version, '1.19.4')) has('CHERRY', `{Inventory:[{Slot:17b,id:"minecraft:cherry_planks",${count(12)}}]}`);
  if (!before(version, '1.21.11')) has('SPEAR', '{Inventory:[{Slot:18b,id:"minecraft:diamond_spear"}]}');
  // Asked again, as a busy computer loads the entities later still.
  for (let i = 0; i < 4; i++) {
    if (i) await sleep(2500);
    say(`execute if entity @e[type=wolf,name=Fenris,nbt={${before(version, '1.16') ? `OwnerUUID:"${uuid}"` : `Owner:${ints}`}}] run say WOLF`);
    if (throughBedrock) say(`execute if entity @e[type=horse,name=Rocinante,nbt={${before(version, '1.16') ? `OwnerUUID:"${uuid}"` : `Owner:${ints}`}}] run say HORSE`);
    // Older versions send a parrot off the shoulder of whoever rides, and give
    // it to the account that plays: the Guest's, where they get the host's data.
    for (const id of new Set([uuid, offlineUuid(name)])) say(`execute if entity @e[type=parrot,nbt={${before(version, '1.16') ? `OwnerUUID:"${id}"` : `Owner:${intsOf(id)}`}}] run say PARROT`);
  }
  say(`data get entity ${name}`);
  await sleep(1000);
}

function judge(log, name, version, throughBedrock) {
  const said = saidIn(log);
  const data = loaded(log, name);
  const near = (key, want, within = 0.01) => Math.abs(number(data, key) - want) <= within;
  always(`the server tells ${name}'s data`, data !== '', log.match(/GATE: .*/)?.[0] ?? '');
  const pos = data.match(/\bPos: ?\[(-?[\d.]+)d?, ?(-?[\d.]+)d?, ?(-?[\d.]+)d?\]/)?.slice(1).map(Number) ?? [];
  check('stands where they stood', Math.abs(pos[0] + 244.5) < 1 && Math.abs(pos[2] - 6.5) < 1 && pos[1] >= 149.9 && pos[1] < 153, pos.map((n) => n.toFixed(1)).join(' '));
  check('health and food', near('Health', was.health) && near('foodLevel', was.food), `${number(data, 'Health')}, ${number(data, 'foodLevel')}`);
  check('level and progress', near('XpLevel', was.level) && near('XpP', was.progress), `${number(data, 'XpLevel')} and ${number(data, 'XpP')}`);
  const sword = stackText(data, 'diamond_sword');
  check('the sword in its slot, named, worn, Sharpness V and Unbreaking III', /Slot: ?3b/.test(sword) && /Cubits Blade/.test(sword) && /Made in Cubit/.test(sword) && /(Damage|"minecraft:damage"): ?100\b/.test(sword) && /sharpness"(, ?lvl: ?5s|: ?5\b)|lvl: ?5s, ?id: ?"minecraft:sharpness/.test(sword), sword.slice(0, 160));
  check('the shulker box with 9 gold', /gold_ingot/.test(stackText(data, 'shulker_box')) && /[cC]ount: ?9\b|[cC]ount: ?9b/.test(stackText(data, 'shulker_box')));
  for (const [word, what] of [['HELMET', 'the helmet worn'], ['SHIELD', 'the shield in the off hand'], ['DIAMONDS', '5 diamonds in slot 0'], ['EMERALDS', '3 emeralds in the ender chest'], ...(before(version, '1.19.4') ? [] : [['CHERRY', '12 cherry planks']]), ...(before(version, '1.21.11') ? [] : [['SPEAR', 'the diamond spear']])]) check(what, said.has(word));
  if (before(version, '1.21.11')) always('no item the version does not have', !/diamond_spear/.test(data));
  const spawn = /SpawnX: ?-243\b/.test(data) && /SpawnY: ?150\b/.test(data) && /SpawnZ: ?5\b/.test(data);
  check('the respawn point', spawn || /respawn: ?\{[^}]*pos: ?\[I; ?-243, ?150, ?5\]/.test(data));
  check('night vision', /night_vision|\bId: ?16b?\b/.test(data));
  check('knows how to make cake and ladders', ['cake', 'ladder'].every((n) => data.includes(`"minecraft:${n}"`)));
  always('and not a beacon, which nobody taught them', !data.includes('"minecraft:beacon"'));
  if (throughBedrock) {
    check('the horse in the world, theirs', said.has('HORSE'));
    check('the parrot in the world, theirs', said.has('PARROT'));
  } else {
    check('rides Rocinante, whose saddle is on', /RootVehicle/.test(data) && /Rocinante/.test(data) && /minecraft:saddle/.test(data));
    check('the parrot on the shoulder, or beside them and theirs', /id: ?"minecraft:parrot"/.test(data) || said.has('PARROT'));
  }
  // Without the players' data whoever joins stands at the world's spawn, where no wolf of theirs is loaded.
  check('Fenris the wolf is theirs', said.has('WOLF'));
}

/** The players taken out of a converted Java world, for the negative control. */
function without(world) {
  for (const f of ['playerdata', 'players']) rmSync(path.join(world, f), { recursive: true, force: true });
  const level = cubit(['raw', world, 'level.dat'], env).out;
  for (const key of ['Player', 'singleplayer_uuid']) if (new RegExp(`^Data/${key}\\t`, 'm').test(level)) cubit(['raw', world, 'remove', 'level.dat', `Data/${key}`], env);
}

const problems = (log) => {
  const found = problemsIn(log).filter(quiet);
  for (const l of found.slice(0, 6)) console.log(`    ${l.trim().slice(0, 220)}`);
  always('no warning or error of the server', found.length === 0, `${found.length}`);
};

/** The host's data as the game finds them in a world played alone. */
async function asHost(P, version, throughBedrock) {
  where = `${version}${throughBedrock ? ' from Bedrock' : ''}, the host`;
  console.log(`-- ${where}`);
  if (before(version, '26.1')) rmSync(path.join(P.world, 'playerdata'), { recursive: true, force: true });
  // Before 1.19 the game knows the owner by name.
  const jvm = ownerServer(P.dir, version);
  const log = await session({ dir: P.dir, java: P.java, version, port: PORT, players: ['Guest'], jvm, args: before(version, '1.19') ? ['--singleplayer', 'Guest'] : [] }, (say) => asks(say, 'Guest', version, throughBedrock));
  judge(log, 'Guest', version, throughBedrock);
  problems(log);
}

function convertTo(version, from, name, extra = []) {
  const P = prepareOpen(out, name, version, PORT);
  rmSync(P.world, { recursive: true, force: true });
  const r = cubit(['convert', from, P.world, version, ...extra], env);
  console.log(`  ${r.out.split(/\r?\n/)[0]}`);
  for (const l of r.out.split(/\r?\n/).filter((l) => /player|animals|respawn|effect|left out/.test(l)).slice(1, 12)) console.log(`    ${l.slice(0, 180)}`);
  always('converted', r.ok, r.ok ? '' : r.out.slice(-300));
  always('every record reads back', /back byte for byte/.test(verify(P.world)), verify(P.world));
  if (negative) without(P.world);
  return P;
}

// ----- To older Java versions
const java = versions.filter((v) => v !== '26.3');
for (const version of java) {
  where = version;
  console.log(`== ${version}`);
  const P = convertTo(version, source, 'convert-players');
  const asMade = path.join(P.dir, 'as-made');
  cpSync(P.world, asMade, { recursive: true });
  const log = await session({ dir: P.dir, java: P.java, version, port: PORT, players: ['Cubit', 'Alex'] }, async (say) => {
    await asks(say, 'Cubit', version, false);
    say('data get entity Alex');
    say('execute as Alex at @s unless block ~ ~ ~ air unless block ~ ~ ~ cave_air run say INSIDE');
    await sleep(800);
  });
  judge(log, 'Cubit', version, false);
  const alex = loaded(log, 'Alex');
  const y = Number(alex.match(/\bPos: ?\[[^,]+, ?(-?[\d.]+)/)?.[1]);
  const deep = !before(version, '1.18');
  // The column too: anybody new to the world stands on some ground.
  const [x, z] = [/\bPos: ?\[(-?[\d.]+)/, /\bPos: ?\[[^,]+,[^,]+, ?(-?[\d.]+)/].map((r) => Number(alex.match(r)?.[1]));
  const column = Math.abs(x + 236.5) < 1 && Math.abs(z + 2.5) < 1;
  check(deep ? 'Alex at y -40' : 'Alex on the ground above y 0', column && (deep ? Math.abs(y + 40) < 0.5 : y >= 1 && number(alex, 'Health') === 20 && !saidIn(log).has('INSIDE')), `${x} ${y} ${z}`);
  problems(log);
  rmSync(P.world, { recursive: true, force: true });
  cpSync(asMade, P.world, { recursive: true });
  await asHost(P, version, false);
}

// ----- To Bedrock
where = 'Bedrock';
console.log(`== Bedrock ${serverVersion()}`);
const B = prepareBedrock(out, 'convert-players-bedrock', serverVersion());
rmSync(B.world, { recursive: true, force: true });
mkdirSync(path.dirname(B.world), { recursive: true });
const toBedrock = cubit(['convert', source, B.world, 'bedrock', ...(negative ? ['player=none'] : [])], env);
for (const l of toBedrock.out.split(/\r?\n/).filter((l) => /layer|effect|left out/.test(l))) console.log(`    ${l.slice(0, 180)}`);
always('converted', toBedrock.ok, toBedrock.ok ? '' : toBedrock.out.slice(-300));
always('every record reads back', /back byte for byte/.test(verify(B.world)), verify(B.world));
const record = cubit(['player', B.world, '~local_player'], env).out;
const says = (key, want, within = 0.01) => Math.abs(Number(record.match(new RegExp(`^${key}\\t(\\S+)`, 'm'))?.[1]) - want) <= within;
check('health, food, level, progress', says('health', was.health) && says('hunger', was.food) && says('level', was.level) && says('level_progress', was.progress));
check('survival, at the place', says('game_mode', 0) && /^feet\t-244\.5 15\d\S* 6\.5/m.test(record), record.match(/^feet.*/m)?.[0] ?? '');
for (const [what, stack] of [['the sword', /"minecraft:diamond_sword"/], ['the shulker box', /"minecraft:undyed_shulker_box"[^]*gold_ingot|gold_ingot[^]*shulker_box/], ['the helmet', /"minecraft:iron_helmet"/], ['the shield', /"minecraft:shield"/], ['the emeralds', /"minecraft:emerald"/], ['the cherry planks', /"minecraft:cherry_planks"/]]) check(what, stack.test(record));
const learned = execFileSync(path.join(repo, 'target', 'release', 'examples', 'record.exe'), [B.world, '~local_player'], { maxBuffer: 1 << 28 }).toString();
check('knows how to make cake and ladders', ['cake', 'ladder'].every((n) => learned.includes(`"minecraft:${n}"`)));
const entities = cubit(['entities', B.world, 'all', 'records'], env).out;
check('the horse and the wolf in the world, theirs', ['horse', 'wolf'].every((k) => entities.split(/\r?\n/).some((l) => new RegExp(`identifier: "minecraft:${k}"`).test(l) && /OwnerNew: -4294967295L/.test(l))));
check('the parrot in the world, theirs', entities.split(/\r?\n/).some((l) => /identifier: "minecraft:parrot"/.test(l) && /OwnerNew: -4294967295L/.test(l)));
const s = server(B.dir);
await s.until(/Server started/, 600000);
await s.command('tickingarea add -250 140 0 -236 160 12 gate');
await sleep(4000);
for (const [k, name] of [['horse', 'Rocinante'], ['wolf', 'Fenris']]) {
  // The wolf is there whoever was converted; the horse came with its rider.
  (k === 'wolf' ? always : check)(`the Bedrock server finds ${name}`, /found/i.test(await s.command(`testfor @e[type=${k},name=${name}]`)));
}
await s.stop();
const complaints = s.log.split(/\r?\n/).filter((l) => /\b(ERROR|WARN)\b/.test(l) && !/allow-?list|online-mode|telemetry|content.?log|TLS|license/i.test(l));
for (const l of complaints.slice(0, 5)) console.log(`    ${l.slice(0, 200)}`);
const after = cubit(['player', B.world, '~local_player'], env).out;
always('the host still as converted after the server ran', after === record);

// ----- And back to Java, as the host
for (const version of versions) {
  where = `${version} from Bedrock`;
  console.log(`== ${where}`);
  const P = convertTo(version, B.world, 'convert-players-back', [`account=${uuid}`]);
  await asHost(P, version, true);
}

console.log(failed.length ? `\ngate: FAIL\n  ${failed.join('\n  ')}` : `\n${negative ? 'negative control' : 'gate'}: PASS`);
for (const d of readdirSync(out)) if (/^(convert-players|players-source|convert-source)/.test(d) && !process.env.CUBIT_GATE_KEEP) rmSync(path.join(out, d), { recursive: true, force: true });
process.exit(failed.length ? 1 : 0);
