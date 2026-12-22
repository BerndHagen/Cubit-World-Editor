// Script gate: a script's work, staged and saved by `cubit stage script`,
// judged by each version's own server.
//
// In cleared air high above the ground, across a chunk border, a script
//   - lays a floor of two blocks by shares (both must be there, nothing else),
//   - sets stairs and turns them upside down by their property,
//   - fills a named chest with diamonds and copies it into the next chunk,
//   - writes a sign,
//   - stands gold on each floor block a mask finds beside the stairs,
//   - puts a pyramid up by counting, and reads its own blocks back to crown it,
//   - sets a biome (told by the server from 1.19.3),
//   - summons an armor stand with data of its own and removes the one a
//     first script summoned, which that one had saved to the world.
// The server finds each, the stand removed gone.
//
// With --negative the second script is staged and then discarded.
//
//   node tools/gate/world-script.mjs <version>... [--negative] [--out <folder>]
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

const FIRST = `
for (const { x, y, z } of selection) world.set(x, y, z, 'air');
world.summon(-240.5, 181, -14.5, 'armor_stand', '{NoGravity:1b,Tags:["old"]}');
`;
const SECOND = `
// @name The gate's
// @setting high integer 3 1..8 Height
// @setting sign block oak_sign The sign
const { min } = selection;
const Y = 180;
for (const { x, z } of selection.columns) world.set(x, Y, z, '50%stone,50%dirt');
world.set(-250, Y + 1, -10, 'oak_stairs[facing=east]');
world.setProperty(-250, Y + 1, -10, 'half', 'top');
world.set(-248, Y + 1, -10, 'chest');
world.setItem(-248, Y + 1, -10, 4, 'diamond', 7);
world.setName(-248, Y + 1, -10, 'Loot');
world.copy(-248, Y + 1, -10, -236, Y + 1, -10);
world.set(-246, Y + 1, -10, settings.sign);
world.setSign(-246, Y + 1, -10, ['One', '', 'Three']);
let gold = 0;
for (const { x, y, z } of selection) {
  if (y === Y + 1 && world.is(x, y, z, 'air') && world.is(x - 1, y, z, 'oak_stairs')) { world.set(x, y, z, 'gold_block'); gold++; }
}
for (let i = 0; i < settings.high; i++)
  for (let x = -i; x <= i; x++) for (let z = -i; z <= i; z++) world.set(-242 + x, Y + settings.high - i, -5 + z, 'bricks');
const top = world.highest(-242, -5, 'bricks');
world.set(-242, top + 1, -5, 'diamond_block');
// Some cells each way: the game blurs where one biome ends.
for (let x = -254; x <= -246; x += 4) for (let y = Y - 8; y <= Y + 8; y += 4) for (let z = -14; z <= -6; z += 4) world.setBiome(x, y, z, 'mushroom_fields');
world.summon(-244.5, Y + 1, -14.5, 'armor_stand', '{NoGravity:1b,Tags:["new"]}');
let removed = 0;
for (const e of world.entities()) if (e.type === 'armor_stand' && world.entityData(e).Tags.includes('old')) { world.removeEntity(e); removed++; }
print('made', gold, top, removed);
`;

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'world-script', version, Number(process.env.CUBIT_GATE_PORT ?? 25641));
  const [, minor, patch] = version.split('.').map(Number);
  const since = (m, p = 0) => !version.startsWith('1.') || minor > m || (minor === m && (patch || 0) >= p);
  const files = [FIRST, SECOND].map((s, i) => {
    const file = path.join(dir, `script-${i + 1}.js`);
    writeFileSync(file, s);
    return file;
  });
  const area = ['-255', '180', '-18', '-230', '195', '2'];
  const said = [];
  const step = (args) => {
    const r = cubit(['stage', world, ...args], env);
    if (!r.ok) throw new Error(`cubit stage ${args.slice(0, 2).join(' ')}: ${r.out}`);
    console.log(r.out.trim());
    said.push(r.out);
  };
  step(['script', files[0], ...area]);
  step(['save']);
  step(['script', files[1], ...area, 'high=4', `sign=${since(14) ? 'oak_sign' : 'sign'}`]);
  step([negative ? 'discard' : 'save']);
  console.log(verify(world));
  const count = (word, block) => [word, `execute store result score ${word} gate run clone -255 180 -18 -230 180 2 -255 200 -18 filtered minecraft:${block}`];
  const items = `{Items:[{Slot:4b,id:"minecraft:diamond",${since(20, 5) ? 'count:7' : 'Count:7b'}}]}`;
  const sign = since(21, 5)
    ? '{front_text:{messages:["One","","Three",""]}}'
    : since(20, 3) ? `{front_text:{messages:['"One"','""','"Three"','""']}}`
    : since(20) ? `{front_text:{messages:['{"text":"One"}','""','{"text":"Three"}','""']}}` : `{Text1:'{"text":"One"}',Text3:'{"text":"Three"}'}`;
  const data = (word, [x, y, z], nbt) => [word, `execute if block ${x} ${y} ${z} minecraft:${word.startsWith('sign') ? (since(14) ? 'oak_sign' : 'sign') : 'chest'}${nbt} run say ${word}`];
  const signText = since(21, 5) || since(20) || since(14) ? sign : `{Text1:"{\\"text\\":\\"One\\"}",Text3:"{\\"text\\":\\"Three\\"}"}`;
  const checks = [
    blockIs('stairs', [-250, 181, -10], 'oak_stairs[facing=east,half=top]'),
    data('chest', [-248, 181, -10], items),
    data('copied', [-236, 181, -10], items),
    data('sign', [-246, 181, -10], signText),
    blockIs('gold', [-249, 181, -10], 'gold_block'),
    blockIs('base', [-245, 181, -8], 'bricks'),
    blockIs('crown', [-242, 185, -5], 'diamond_block'),
    ['new', 'execute if entity @e[type=armor_stand,tag=new] run say new'],
    ['gone', 'execute unless entity @e[type=armor_stand,tag=old] run say gone'],
    // The floor is all stone or dirt, and some of each.
    ['stone', 'execute if score stone gate matches 150..400 run say stone'],
    ['dirt', 'execute if score dirt gate matches 150..400 run say dirt'],
    ['floor', 'execute if score stone gate matches 546 run say floor'],
    ...(since(19, 3) ? [['biome', 'execute if biome -250 180 -10 minecraft:mushroom_fields run say biome']] : []),
  ];
  const log = await runServer(dir, java, [
    ...forceload(version, [-256, -32, -225, 15]),
    'gamerule sendCommandFeedback true',
    'scoreboard objectives add gate dummy',
    'say ready',
    count('stone', 'stone')[1],
    count('dirt', 'dirt')[1],
    2000,
    ...checks.filter(([w]) => w !== 'floor').map(([, c]) => c),
    'scoreboard players operation stone gate += dirt gate',
    checks.find(([w]) => w === 'floor')[1],
  ]);
  const made = said.some((t) => /^made 1 184 1$/m.test(t));
  if (!made) console.log('The script did not print what it made as it should.');
  return report({ expected: checks, log, negative, extraOk: made });
});
