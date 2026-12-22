// World data gate: settings and game rules written through `cubit data`,
// then the version's own server asked about them: two game rules (one
// true/false, one a number) and the time of day. Rain is read back after
// the server saved the world, as no command says whether it rains. The
// difficulty and the game mode are not asked: a dedicated server takes them
// from server.properties when it starts.
//
//   node tools/gate/data.mjs <version>... [--negative] [--out <folder>]
import { cubit, parseArgs, prepare, problemsIn, runGates, runServer } from './lib.mjs';

const { versions, negative, out } = parseArgs();

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'data', version, Number(process.env.CUBIT_GATE_PORT ?? 25615));
  const [major, minor] = version.split('.').map(Number);
  const named = major === 1 && minor < 21 || (major === 1 && minor === 21 && Number(version.split('.')[2] ?? 0) < 11);
  const keep = named ? 'keepInventory' : 'minecraft:keep_inventory';
  const tick = named ? 'randomTickSpeed' : 'minecraft:random_tick_speed';
  const edits = ['set', 'difficulty', 'hard', 'set', 'day_time', '18000', 'set', 'raining', 'true', 'set', 'rain_time', '200000', 'rule', keep, 'true', 'rule', tick, '10'];
  if (!negative) {
    const r = cubit(['data', world, ...edits], env);
    console.log(`  data: ${r.out.split(/\r?\n/).pop()}`);
    if (!r.ok) return false;
  }
  // A dedicated server sets the difficulty and game mode from server.properties when it starts,
  // so they are read back before it runs.
  const written = /^difficulty\s+hard\s/m.test(cubit(['data', world]).out);
  // 26.1 keeps a clock per dimension and asks the day's timeline; before, one time of day.
  const timeQuery = major >= 26 ? 'time query minecraft:day' : 'time query daytime';
  const log = await runServer(dir, java, [`gamerule ${keep}`, `gamerule ${tick}`, timeQuery]);
  const lines = log.split(/\r?\n/);
  const said = (re) => lines.find((l) => re.test(l));
  const short = (id) => id.replace(/^minecraft:/, '');
  const checks = [
    [`${short(keep)} true`, said(new RegExp(`${short(keep)}[^\\n]*\\btrue\\b`, 'i'))],
    [`${short(tick)} 10`, said(new RegExp(`${short(tick)}[^\\n]*\\b10\\b`, 'i'))],
    // The server ran a few seconds after 18000: the night has just begun.
    ['time of day at 18000', said(/\b(18[0-4]\d\d)\b(?! ?ms)/)],
  ];
  checks.unshift(['difficulty hard, read back before the server', written ? 'difficulty hard' : undefined]);
  const after = cubit(['data', world]).out;
  const raining = /^raining\s+true/m.test(after);
  checks.push(['still raining after the server saved', raining ? 'raining true' : undefined]);
  for (const [name, line] of checks) console.log(`  ${line ? 'yes' : 'no '}  ${name}${line ? `: ${line.replace(/^.*?: /, '').trim().slice(0, 90)}` : ''}`);
  const answered = checks.filter(([, l]) => l).length;
  const problems = problemsIn(log);
  console.log(`  server: ${answered}/${checks.length}; ${problems.length} warnings or errors`);
  for (const l of problems.slice(0, 5)) console.log(`    ${l.trim().slice(0, 200)}`);
  const ok = negative ? answered === 0 && problems.length === 0 : answered === checks.length && problems.length === 0;
  console.log(`  ${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'}`);
  return ok;
});
