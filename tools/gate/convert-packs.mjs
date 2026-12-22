// The data packs and the command storage of a converted world, judged by the
// older versions' servers.
//
//   node tools/gate/convert-packs.mjs [<java version>...] [--negative] [--out <folder>]
//
// The 26.4.1 server gets a world with three packs, each with a function that
// speaks: `wide` (a folder, made for 1.15 to 26.4), `new` (a zip file, for
// 26.4 only) and `off` (made for all, switched off in the world), and stores
// something by command. A boss bar and a saved structure are there too, which
// the report must name as left out. Each older version's server (1.16.5 and
// 1.21.4 without any named) must have `wide` on and run its function as it loads and
// when called, have the other two off, and read what was stored.
//
// With --negative the packs and the storage are taken out of the converted
// world: none of it may be found.
import { mkdirSync, readdirSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import path from 'node:path';
import { crc32 } from 'node:zlib';

import { cubit, parseArgs, prepare, runServer } from './lib.mjs';

const named = process.argv.slice(2).some((a, i, all) => !a.startsWith('--') && all[i - 1] !== '--out');
const { versions, negative, out } = parseArgs(named ? undefined : ['1.16.5', '1.21.4', ...process.argv.slice(2)]);
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25697);
const FROM = '26.4.1';
const failed = [];
let where = FROM;
const say = (name, good, detail = '') => {
  if (!good) failed.push(`${where}: ${name}`);
  console.log(`  ${good ? 'PASS' : 'FAIL'}  ${where}: ${name}${detail ? `  (${detail})` : ''}`);
};
/** With --negative everything converted must be missing. */
const check = (name, ok, detail) => say(`${name}${negative ? ' (not there)' : ''}`, negative ? !ok : ok, detail);

/** A pack's files; functions under both names the folder has had. */
const pack = (name, formats) => ({
  'pack.mcmeta': JSON.stringify({ pack: { description: name, ...formats } }),
  [`data/${name}/function/speak.mcfunction`]: `say ${name.toUpperCase()}-SPEAKS\n`,
  [`data/${name}/functions/speak.mcfunction`]: `say ${name.toUpperCase()}-SPEAKS\n`,
  'data/minecraft/tags/function/load.json': JSON.stringify({ values: [`${name}:speak`] }),
  'data/minecraft/tags/functions/load.json': JSON.stringify({ values: [`${name}:speak`] }),
});
/** A zip file of stored entries. */
const zip = (files) => {
  const [parts, directory] = [[], []];
  let at = 0;
  for (const [name, text] of Object.entries(files)) {
    const [n, body] = [Buffer.from(name), Buffer.from(text)];
    const head = Buffer.alloc(26);
    head.writeUInt16LE(10, 0);
    head.writeUInt32LE(crc32(body), 10);
    head.writeUInt32LE(body.length, 14);
    head.writeUInt32LE(body.length, 18);
    head.writeUInt16LE(n.length, 22);
    parts.push(Buffer.from('PK\x03\x04', 'latin1'), head, n, body);
    const tail = Buffer.alloc(14);
    tail.writeUInt32LE(at, 10);
    directory.push(Buffer.from('PK\x01\x02\x0a\x00', 'latin1'), head, tail, n);
    at += 30 + n.length + body.length;
  }
  const list = Buffer.concat(directory);
  const end = Buffer.alloc(22);
  end.write('PK\x05\x06', 0, 'latin1');
  const count = Object.keys(files).length;
  end.writeUInt16LE(count, 8);
  end.writeUInt16LE(count, 10);
  end.writeUInt32LE(list.length, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, list, end]);
};
const wide = { pack_format: 5, supported_formats: [5, 129], min_format: 5, max_format: 129 };

const source = prepare(out, 'convert-packs-source', FROM, PORT);
const folder = path.join(source.world, 'datapacks');
mkdirSync(folder, { recursive: true });
for (const name of ['wide', 'off'])
  for (const [file, text] of Object.entries(pack(name, wide))) {
    mkdirSync(path.dirname(path.join(folder, name, file)), { recursive: true });
    writeFileSync(path.join(folder, name, file), text);
  }
writeFileSync(path.join(folder, 'new.zip'), zip(pack('new', { pack_format: 129, min_format: 129, max_format: 129 })));
const made = await runServer(source.dir, source.java, [
  'bossbar add demo:bar "Bar"',
  'datapack disable "file/off"',
  'data modify storage demo:kept answer set value {n:42,list:["a","b"]}',
  'datapack list',
  'function new:speak',
]);
// Only a player's click saves a structure block's structure to a file, so one is put where the game does.
const saved = path.join(source.world, 'generated', 'demo', 'structures');
mkdirSync(saved, { recursive: true });
writeFileSync(path.join(saved, 'room.nbt'), '');
say('has the packs on and off', /NEW-SPEAKS/.test(made) && /enabled[^\n]*file\/wide/.test(made) && /available[^\n]*file\/off/.test(made), made.split(/\r?\n/).filter((l) => /data pack/.test(l)).join(' | ').slice(0, 400));
for (const d of ['overworld', 'the_nether', 'the_end'])
  for (const kind of ['region', 'entities', 'poi']) {
    const dir = path.join(source.world, 'dimensions', 'minecraft', d, kind);
    for (const f of existsSync(dir) ? readdirSync(dir) : []) if (d !== 'overworld' || f !== 'r.0.0.mca') rmSync(path.join(dir, f));
  }

for (const version of versions) {
  where = version;
  const p = prepare(out, 'convert-packs', version, PORT);
  rmSync(p.world, { recursive: true, force: true });
  const r = cubit(['convert', source.world, p.world, version]);
  const notes = r.out.split(/\r?\n/).filter((l) => /pack|stored/i.test(l));
  say('converted', r.ok, r.ok ? notes.join(' | ') : r.out.slice(-300));
  say('the notes tell which are on, off and not made for it', /copied: wide\./.test(r.out) && /as they were: off\./.test(r.out) && /not made for this version: new\.zip\./.test(r.out));
  say('they name the boss bar and the saved structure as left out', /Boss bars made by command/.test(r.out) && /structure blocks are not converted: 1\./.test(r.out));
  if (negative) {
    rmSync(path.join(p.world, 'datapacks'), { recursive: true, force: true });
    rmSync(path.join(p.world, 'data', 'command_storage_demo.dat'), { force: true });
  }
  const log = await runServer(p.dir, p.java, ['datapack list', 'say NOW', 'function wide:speak', 'data get storage demo:kept answer']);
  const lists = log.split(/\r?\n/).filter((l) => /data pack\(?s?\)? (enabled|available)|data packs? (enabled|available)/.test(l)).join(' | ');
  const [loading, called] = log.split('NOW');
  check('the pack made for it is on', /enabled[^|]*file\/wide/.test(lists), lists.slice(0, 400));
  check('its function runs as the world loads', /WIDE-SPEAKS/.test(loading));
  check('and when called', /WIDE-SPEAKS/.test(called ?? ''));
  check('the others are there and off', /available[^|]*file\/new\.zip/.test(lists) && /available[^|]*file\/off/.test(lists));
  say('and do not run', !/NEW-SPEAKS|OFF-SPEAKS/.test(log));
  check('what was stored is there', /n: 42/.test(log));
}
console.log(failed.length ? `\ngate: FAIL\n  ${failed.join('\n  ')}` : `\n${negative ? 'negative control' : 'gate'}: PASS`);
process.exit(failed.length ? 1 : 0);
