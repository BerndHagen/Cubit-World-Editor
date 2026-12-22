// Editing a world whose chunks different versions saved. The game upgrades a
// chunk only as it loads it, so a world played since an update keeps land of
// the older version wherever nobody went again. The older server builds two
// places and saves them; the newer one opens the world and loads only one, so
// the other stays as the older version stored it. Cubit copies between them,
// both ways, and moves a minecart out of the old land; the newer server then
// loads both and says what came over: items with their counts, names and
// enchantments, a sign's text, a plant and a wall whose names or states
// changed in between, and that a moved minecart is there once.
//
// The older one from 1.14, whose server can keep far land loaded (forceload).
//
//   node tools/gate/mixed.mjs <older>:<newer>... [--negative] [--keep] [--out <folder>]
import { cpSync, rmSync } from 'node:fs';
import path from 'node:path';

import { cubit, parseArgs, prepare, problemsIn, runGates, runServer } from './lib.mjs';

const { versions, negative, out } = parseArgs();
const at = (p) => p.join(' ');
const FRESH = [200, 100, 200];
const OLD = [1000, 100, 1000];
const area = ([x, , z]) => `forceload add ${x - 8} ${z - 8} ${x + 23} ${z + 23}`;
const plus = ([x, y, z], [dx, dy, dz]) => [x + dx, y + dy, z + dz];
const before = (v, w) => v.split('.').map(Number).reduce((r, n, i) => r || n - (w.split('.')[i] ?? 0), 0) < 0;

/** What each place holds, in the older version's words. Counts stay under 64: every version stacks them. */
function build(p, version) {
  const name = `{"text":"Excalibur"}`;
  // 1.21.5 took the `levels` around them away; it drops a stack that still has it.
  const sharp = before(version, '1.21.5') ? '{levels:{"minecraft:sharpness":5}}' : '{"minecraft:sharpness":5}';
  const items = before(version, '1.20.5')
    ? `[{id:"minecraft:diamond_sword",Count:1b,Slot:0b,tag:{display:{Name:'${name}'},Enchantments:[{id:"minecraft:sharpness",lvl:5s}]}},{id:"minecraft:diamond",Count:23b,Slot:1b}]`
    : `[{id:"minecraft:diamond_sword",count:1,Slot:0b,components:{"minecraft:custom_name":'${name}',"minecraft:enchantments":${sharp}}},{id:"minecraft:diamond",count:23,Slot:1b}]`;
  const line = `'{"text":"Cubit"}'`;
  return [
    `fill ${at(plus(p, [0, -1, 0]))} ${at(plus(p, [8, -1, 4]))} minecraft:dirt`,
    `setblock ${at(p)} minecraft:chest{Items:${items}}`,
    `setblock ${at(plus(p, [2, 0, 0]))} minecraft:oak_sign${before(version, '1.20') ? `{Text1:${line}}` : `{front_text:{messages:[${line},'""','""','""']}}`}`,
    `setblock ${at(plus(p, [4, 0, 0]))} minecraft:${before(version, '1.20.3') ? 'grass' : 'short_grass'}`,
    `setblock ${at(plus(p, [6, 0, 0]))} minecraft:cobblestone_wall`,
    `setblock ${at(plus(p, [7, 0, 0]))} minecraft:cobblestone_wall`,
    `summon minecraft:chest_minecart ${p[0]}.5 ${p[1]} ${p[2] + 3}.5 {NoGravity:1b,Tags:["cart"],Items:${items}}`,
  ];
}

await runGates(versions, async (pair) => {
  const [older, newer] = pair.split(':');
  const a = prepare(out, `mixed-${older}-old`, older, Number(process.env.CUBIT_GATE_PORT ?? 25651));
  const b = prepare(out, `mixed-${older}-to`, newer, Number(process.env.CUBIT_GATE_PORT ?? 25652));
  await runServer(a.dir, a.java, [area(FRESH), area(OLD), 'say built', 5000, ...build(FRESH, older), ...build(OLD, older), 2000, 'forceload remove all', 3000]);
  rmSync(b.world, { recursive: true });
  cpSync(a.world, b.world, { recursive: true });
  rmSync(path.join(b.world, 'session.lock'), { force: true });
  await runServer(b.dir, b.java, [area(FRESH), 'say up', 8000, 'forceload remove all', 3000]);

  const run = (...args) => {
    const r = cubit(args, b.env);
    if (!r.ok) throw new Error(`${args.slice(0, 3).join(' ')}: ${r.out}`);
    return r.out;
  };
  const savedBy = ([x, , z]) => Number(/blocks\/DataVersion\tInt\t(\d+)/.exec(run('chunk', b.world, String(Math.floor(x / 16)), String(Math.floor(z / 16))))?.[1]);
  const [fresh, old] = [savedBy(FRESH), savedBy(OLD)];
  console.log(`  chunks: ${fresh} where the newer version went, ${old} where it did not`);
  if (!(old < fresh)) throw new Error('the world holds no chunk of the older version');

  // With the ground, which the sign and the plant stand on.
  const box = (p) => [...plus(p, [0, -1, 0]), ...plus(p, [8, 0, 1])].map(String);
  const copies = [
    ['old land into new', OLD, plus(FRESH, [0, 10, 0])],
    ['new land into old', FRESH, plus(OLD, [0, 10, 0])],
    ['old land into old', OLD, plus(OLD, [0, 20, 0])],
  ];
  for (const [, from, to] of copies) run('stage', b.world, 'paste', ...box(from), ...plus(to, [0, -1, 0]).map(String));
  // The cart of the old land, gone from there: removed, as a move leaves nothing behind.
  const cart = plus(OLD, [0, 0, 3]);
  console.log(`  ${run('stage', b.world, 'remove-entities', ...cart.map(String), ...plus(cart, [0, 1, 0]).map(String), 'things').split('\n')[0]}`);
  run('stage', b.world, ...(negative ? ['discard'] : ['save']));

  const asks = [];
  copies.forEach(([what, , to], i) => {
    asks.push(`say COPY${i} ${what}`, `data get block ${at(to)} Items`, `data get block ${at(plus(to, [2, 0, 0]))}`);
    asks.push(`execute if block ${at(plus(to, [4, 0, 0]))} minecraft:${before(newer, '1.20.3') ? 'grass' : 'short_grass'} run say PLANT${i}`);
    asks.push(`execute if block ${at(plus(to, [6, 0, 0]))} minecraft:cobblestone_wall[east=low] run say WALL${i}`);
  });
  asks.push('say CARTS', 'execute as @e[type=minecraft:chest_minecart,tag=cart] run say CART');
  const log = await runServer(b.dir, b.java, [area(FRESH), area(OLD), 'say a', 'say b', 6000, ...asks]);
  const part = (i) => log.split(`COPY${i} `)[1]?.split(/COPY\d |\] CARTS/)[0] ?? '';
  const checks = [];
  copies.forEach(([what], i) => {
    const said = part(i);
    checks.push([`${what}: 23 diamonds`, /[cC]ount: 23b?[,}][^}]*diamond"|diamond"[^}]*[cC]ount: 23/.test(said)]);
    checks.push([`${what}: the sword's name and enchantment`, /Excalibur/.test(said) && /sharpness/.test(said)]);
    checks.push([`${what}: the sign's text`, /"?Cubit/.test(said.replace(/COPY.*/, ''))]);
    checks.push([`${what}: the plant, renamed in 1.20.3`, new RegExp(`PLANT${i}`).test(said)]);
    checks.push([`${what}: the wall's sides`, new RegExp(`WALL${i}`).test(said)]);
  });
  // The sender is the cart itself: `[Minecart with Chest] CART`, with words around it that versions change.
  checks.push(['the cart of the old land is gone, the other there', (log.match(/Minecart with Chest\] CART\b/g) ?? []).length === 1]);
  const problems = problemsIn(log);
  for (const [what, ok] of checks) console.log(`  ${ok ? 'PASS' : 'FAIL'}  ${what}`);
  for (const p of problems.slice(0, 5)) console.log(`  server: ${p}`);
  const failed = checks.filter(([, ok]) => !ok).length;
  return negative ? failed === checks.length : failed === 0 && problems.length === 0;
});
