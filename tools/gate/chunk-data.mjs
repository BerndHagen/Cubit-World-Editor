// Chunk data gate: one chunk's stored data changed through `cubit stage
// chunk`, as the Chunk data page does it, saved, and judged by the game.
//
// 1. Cubit lays oak planks over the chunk at x -240 to -225, z 0 to 15
//    (chunk -15, 0) at y 120, and a gold marker at -235 125 5; saved.
// 2. The server summons an armor stand tagged cubit_cd at -230 121 4 and,
//    from 1.14, places a bed at -232 121 8, which the game records as a
//    point of interest (a home with a free place).
// 3. Cubit makes one step of the chunk's changes: section 7's oak planks
//    become spruce planks; InhabitedTime becomes 72000 (in Level before
//    1.18); the stand, in the entities part (in Level before 1.17), is set
//    Invisible 1b and given Glowing 1b, a tag it does not have; from 1.14 the home's free places become 0; from 1.18
//    section 7's biome becomes another (desert, or badlands where it is
//    desert). Saved.
// 4. The server, loading the chunk, finds spruce planks and no oak, the
//    marker still there (so it did not make the chunk anew), the stand
//    invisible and glowing, and from 1.20 the new biome by `execute if biome`; it warns
//    of nothing. After it saved, the chunk on disk still has the time (the
//    game kept what it read), the home with no free place, and the biome.
//
// With --negative the changes are discarded: those checks fail.
//
//   node tools/gate/chunk-data.mjs <version>... [--negative] [--out <folder>]
import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, saidIn, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

const atLeast = (version, [major, minor, patch = 0]) => {
  const [a, b, c = 0] = version.split('.').map(Number);
  return a !== major ? a > major : b !== minor ? b > minor : c >= patch;
};
const [CX, CZ] = [-15, 0];
const AREA = [-250, -12, -227, 11];

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'chunk-data', version, Number(process.env.CUBIT_GATE_PORT ?? 25617));
  const levelled = !atLeast(version, [1, 18]);
  const entitiesApart = atLeast(version, [1, 17]);
  const hasPoi = atLeast(version, [1, 14]);
  const namedBiomes = atLeast(version, [1, 18]);
  const step = (args) => {
    const r = cubit(['stage', world, ...args], env);
    console.log(`  ${args[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    return r.ok;
  };
  /** The chunk as `cubit chunk` lists it: tag lines, then each section's kinds. */
  const shown = () => cubit(['chunk', world, `${CX}`, `${CZ}`], env).out.split(/\r?\n/);

  if (!step(['fill', '-240', '120', '0', '-225', '120', '15', 'oak_planks'])) return false;
  if (!step(['fill', '-235', '125', '5', '-235', '125', '5', 'gold_block'])) return false;
  if (!step(['save'])) return false;
  const bed = ['setblock -232 121 9 minecraft:red_bed[part=head,facing=south]', 'setblock -232 121 8 minecraft:red_bed[part=foot,facing=south]'];
  await runServer(dir, java, [...forceload(version, AREA), 'say LOADED', '', '', 'summon minecraft:armor_stand -230 121 4 {Tags:["cubit_cd"],NoGravity:1b}', ...(hasPoi ? bed : [])]);

  // Where the stand, the home and the biome are, as the chunk keeps them now.
  const lines = shown();
  const entityList = entitiesApart ? 'entities/Entities' : 'blocks/Level/Entities';
  const stand = lines.map((l) => new RegExp(`^${entityList}/(\\d+)/id\\t\\S+\\t"minecraft:armor_stand"`).exec(l)?.[1]).find((n) => n !== undefined);
  const home = lines.map((l) => /^poi\/Sections\/(-?\d+)\/Records\/(\d+)\/type\t\S+\t"minecraft:home"/.exec(l)).find(Boolean);
  const biomeWas = lines.map((l) => /^section 7 biome\t\d+\t(\S+)$/.exec(l)?.[1]).find(Boolean);
  const biome = biomeWas === 'minecraft:desert' ? 'minecraft:badlands' : 'minecraft:desert';
  console.log(`  stand: ${stand ?? 'not found'}; home: ${home ? `${home[1]}/${home[2]}` : 'none'}; section 7 biome: ${biomeWas ?? 'by number'}`);
  if (stand === undefined || (hasPoi && !home) || (namedBiomes && !biomeWas)) return false;

  const [part, at] = entitiesApart ? ['entities', 'Entities'] : ['blocks', 'Level/Entities'];
  const changes = [
    'block', '7', 'minecraft:oak_planks', 'minecraft:spruce_planks',
    'set', 'blocks', levelled ? 'Level/InhabitedTime' : 'InhabitedTime', '72000L',
    'set', part, `${at}/${stand}/Invisible`, '1b',
    'add', part, `${at}/${stand}`, 'Glowing', '1b',
    ...(home ? ['set', 'poi', `Sections/${home[1]}/Records/${home[2]}/free_tickets`, '0'] : []),
    ...(namedBiomes ? ['biome', '7', biomeWas, biome] : []),
  ];
  if (!step(['chunk', `${CX}`, `${CZ}`, ...changes])) return false;
  if (!step([negative ? 'discard' : 'save'])) return false;
  console.log(`  verify: ${verify(world)}`);

  // Holds with the changes and without them: the game did not make the chunk anew.
  const marker = blockIs('MARKER-KEPT', [-235, 125, 5], 'gold_block');
  const changed = [
    blockIs('SPRUCE', [-232, 120, 8], 'spruce_planks'),
    blockIs('SPRUCE-CORNER', [-225, 120, 15], 'spruce_planks'),
    blockIs('NO-OAK', [-240, 120, 0], 'oak_planks', true),
    ['STAND-CHANGED', 'execute if entity @e[tag=cubit_cd,nbt={Invisible:1b,Glowing:1b}] run say STAND-CHANGED'],
    ...(atLeast(version, [1, 20]) ? [['BIOME', `execute if biome -232 120 8 ${biome} run say BIOME`]] : []),
  ];
  const expected = negative ? changed : [marker, ...changed];
  const log = await runServer(dir, java, [...forceload(version, AREA), 'say LOADED', '', '', marker[1], ...changed.map((e) => e[1])]);

  // What the game saved again: it kept the values it read.
  const after = shown();
  const inhabited = Number(/\t(\d+)L$/.exec(after.find((l) => /^blocks\/(Level\/)?InhabitedTime\t/.test(l)) ?? '')?.[1] ?? NaN);
  const record = home ? `poi/Sections/${home[1]}/Records/${home[2]}` : null;
  const stillHome = record !== null && after.some((l) => l.startsWith(`${record}/type\t`) && /"minecraft:home"$/.test(l));
  // From 26.x the game leaves free_tickets out where it is 0, its default; it writes 1 (seen on 26.3, both ways).
  const tickets = record ? (after.find((l) => l.startsWith(`${record}/free_tickets\t`)) ?? (stillHome ? 'left out, so 0' : 'gone')) : null;
  const biomeNow = after.map((l) => /^section 7 biome\t\d+\t(\S+)$/.exec(l)?.[1]).find(Boolean);
  const kept = {
    time: inhabited >= 72000,
    home: !home || (stillHome && /\t0$|so 0$/.test(tickets ?? '')),
    biome: !namedBiomes || biomeNow === biome,
  };
  console.log(`  on disk after the game: InhabitedTime ${inhabited}; home ${tickets ?? 'none'}; section 7 biome ${biomeNow ?? 'by number'}`);
  const keptAll = Object.values(kept).every(Boolean);
  // The negative control: none of what was discarded may be on disk.
  const keptNone = !kept.time && (!home || !kept.home) && (!namedBiomes || !kept.biome);
  const ok = report({ expected, log, negative, extraOk: keptAll });
  const markerKept = saidIn(log).has('MARKER-KEPT');
  if (negative) console.log(`  discarded: ${keptNone ? 'nothing of it on disk' : 'FAIL, some of it on disk'}; the marker ${markerKept ? 'kept' : 'GONE: FAIL'}`);
  console.log(`  verify after the game saved: ${verify(world)}`);
  return negative ? ok && keptNone && markerKept : ok;
});
