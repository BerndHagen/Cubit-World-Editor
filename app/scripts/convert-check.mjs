// Converting a world in the built app, on a copy of the corpus's 26.3 world.
//
// The library's Convert offers Bedrock and the Java versions older than the
// world, names the new world for what it becomes, and puts it in the folder
// chosen. Stopped halfway it leaves nothing behind. Run through, it says what
// it made and names every block it replaced; the new world is in the library
// at its version, opens in the 3D view, and reads back whole from the command
// line. The source is the same, byte for byte, as before.
//
// Two players are in the source, as on a server: both go along to the older
// Java version; for Bedrock the panel asks who does, and that one is the new
// world's host, where they stood and with what they carried.
//
//   node scripts/convert-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { gzipSync } from 'node:zlib';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-convert-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-convert-saves-'));
const place = mkdtempSync(path.join(os.tmpdir(), 'cubit-convert-place-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
// ----- Two players, in the form of 26.3
const named = (id, name, payload) => Buffer.concat([Buffer.from([id, 0, name.length]), Buffer.from(name), payload]);
const number = (size, write, v) => {
  const b = Buffer.alloc(size);
  b[write](v);
  return b;
};
const int = (name, v) => named(3, name, number(4, 'writeInt32BE', v));
const text = (name, v) => named(8, name, Buffer.concat([number(2, 'writeUInt16BE', v.length), Buffer.from(v)]));
const listOf = (name, id, items) => named(9, name, Buffer.concat([Buffer.from([id]), number(4, 'writeInt32BE', items.length), ...items]));
const compound = (...entries) => Buffer.concat([...entries, Buffer.from([0])]);
const ANNA = '0f6e1c3a-1111-4abc-8def-0123456789ab';
const BEN = '7c0b1e5a-1111-4a6b-8c9d-0e1f2a3b4c55';
mkdirSync(path.join(world, 'players', 'data'), { recursive: true });
for (const [uuid, x, item] of [[ANNA, -240.5, 'minecraft:diamond'], [BEN, -230.5, 'minecraft:emerald']]) {
  const stack = compound(named(1, 'Slot', Buffer.from([2])), text('id', item), int('count', 5));
  const player = compound(
    int('DataVersion', 5023),
    listOf('Pos', 6, [x, 150, 0.5].map((v) => number(8, 'writeDoubleBE', v))),
    listOf('Rotation', 5, [90, 0].map((v) => number(4, 'writeFloatBE', v))),
    text('Dimension', 'minecraft:overworld'),
    int('playerGameType', 0),
    named(5, 'Health', number(4, 'writeFloatBE', 14)),
    listOf('Inventory', 10, [stack]),
  );
  writeFileSync(path.join(world, 'players', 'data', `${uuid}.dat`), gzipSync(Buffer.concat([Buffer.from([10, 0, 0]), player])));
}
/** Every file of a folder with its contents, in one digest. */
const digest = (folder) => {
  const h = createHash('sha256');
  const walk = (d) => {
    for (const n of readdirSync(d).sort()) {
      const p = path.join(d, n);
      if (statSync(p).isDirectory()) walk(p);
      else h.update(path.relative(folder, p)).update(readFileSync(p));
    }
  };
  walk(folder);
  return h.digest('hex');
};
const before = digest(world);

const harness = await launchApp({ saves, env: { CUBIT_TEST_CONVERT_FOLDER: place } });
const { page, consoleErrors } = harness;
const panel = page.locator('.convert');
const shownText = async () => (await panel.innerText().catch(() => '')).replace(/\s+/g, ' ');
const says = async (re, timeout) => {
  await page.waitForFunction((src) => new RegExp(src).test((document.querySelector('.convert')?.textContent ?? '').replace(/\s+/g, ' ')), re.source, { timeout }).catch(() => {});
  return shownText();
};

try {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.getByRole('button', { name: 'Convert', exact: true }).click();
  const to = page.getByRole('combobox', { name: 'Convert to' });
  await page.waitForFunction(() => document.querySelectorAll('.convert select option').length > 0, null, { timeout: 10000 });
  const offered = await to.locator('option').allInnerTexts();
  check('It offers Bedrock and each older Java version, newest first', /^Bedrock/.test(offered[0] ?? '') && offered[1] === 'Java 26.2' && offered.at(-1) === 'Java 1.14.4' && !offered.includes('Java 26.3'), offered.join(', '));
  const name = page.getByRole('textbox', { name: 'Name of the new world' });
  const first = await name.inputValue();
  const who = page.getByRole('combobox', { name: 'Who goes along' });
  await who.waitFor({ timeout: 10000 }).catch(() => {});
  const people = await who.locator('option').allInnerTexts();
  check('For Bedrock it asks which of the two players goes along, nobody unless chosen', people.includes(ANNA) && people.includes(BEN) && people.at(-1) === 'Nobody' && (await who.inputValue()) === 'none' && /No player goes along/.test(await shownText()), people.join(', '));
  await who.selectOption({ label: ANNA });
  check('With one chosen it says that one goes along', /One player goes along, as the host/.test(await shownText()));
  await page.screenshot({ path: path.join(out, '1-player.png') });
  await to.selectOption({ label: 'Java 1.16.5' });
  check('The name says what it becomes, and follows the choice', /\(Bedrock\)$/.test(first) && /\(1\.16\.5\)$/.test(await name.inputValue()), `${first}, then ${await name.inputValue()}`);
  check('For an older Java version it does not: every player goes along', (await who.count()) === 0 && /Players keep their place and what they carry/.test(await shownText()));
  await page.getByRole('button', { name: 'Change', exact: true }).click();
  await page.waitForFunction((p) => document.querySelector('.convert-place')?.textContent === p, place, { timeout: 10000 }).catch(() => {});
  check('The folder chosen is where it goes', (await page.locator('.convert-place').innerText()) === place);
  await name.fill('Old World');
  await page.screenshot({ path: path.join(out, '1-choose.png') });

  // Stopped halfway.
  await page.getByRole('button', { name: 'Convert to Java 1.16.5' }).click();
  const going = await says(/chunk [1-9][\d.,]* of [1-9]/, 60000);
  await page.screenshot({ path: path.join(out, '2-running.png') });
  await panel.getByRole('button', { name: 'Cancel' }).click();
  const stopped = await says(/Stopped; nothing was made/, 60000);
  check('Progress counts chunks; stopped, it says so and leaves nothing behind', /Converting to Java 1\.16\.5: chunk/.test(going) && /Stopped; nothing was made/.test(stopped) && readdirSync(place).length === 0, `${going.slice(0, 90)} | ${readdirSync(place).join(' ')}`);

  // Run through.
  await page.getByRole('button', { name: 'Convert to Java 1.16.5' }).click();
  const made = await says(/Made for Java 1\.16\.5/, 180000);
  check('It says what it made', /Made for Java 1\.16\.5: 3[.,]888 chunks, [\d.,]+ blocks with data, such as chests, [\d.,]+ entities and 2 players/.test(made), made.slice(0, 200));
  const part = panel.getByRole('button', { name: /kinds of block replaced/ });
  await part.click();
  const rows = await panel.locator('.convert-table tbody tr').allInnerTexts();
  check('Each block replaced is named with what it became, the most first', /deepslate\s+stone\s+[\d.,]+/.test(rows[0] ?? ''), `${rows.length} rows, first ${(rows[0] ?? '').replace(/\s+/g, ' ')}`);
  await page.screenshot({ path: path.join(out, '3-made.png') });
  const fits = await page.locator('.details').evaluate((el) => el.scrollWidth <= el.clientWidth + 1 && [...el.querySelectorAll('.details-actions .button')].every((b) => b.getBoundingClientRect().right <= el.getBoundingClientRect().right - 8));
  check('The panel, its buttons and the report fit the window', fits);
  await panel.getByRole('button', { name: 'Show the new world' }).click();
  await page.waitForFunction(() => document.querySelector('.details-name h2')?.textContent === 'Old World', null, { timeout: 20000 }).catch(() => {});
  const shown = (await page.locator('.details-name').innerText()).replace(/\s+/g, ' ');
  check('The new world is in the library, at its version', /^Old World Java Edition 1\.16\.5/.test(shown), shown);
  await page.locator('.details-open').click();
  const faces = await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 }).then(() => true, () => false);
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, '4-opened.png') });
  check('It opens in the 3D view', faces);

  // To Bedrock, with one of the two.
  await page.locator('.world-view').getByRole('button', { name: /^(Back|Library|Close)/ }).first().click().catch(() => {});
  await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click({ timeout: 15000 });
  // The panel still shows what was made: closed and opened it starts anew.
  await panel.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('button', { name: 'Convert', exact: true }).click();
  await who.waitFor({ timeout: 10000 });
  await page.getByRole('button', { name: 'Change', exact: true }).click();
  await name.fill('Bedrock World');
  await who.selectOption({ label: BEN });
  await panel.getByRole('button', { name: /^Convert to Bedrock/ }).click();
  const bedrock = await says(/Made for Bedrock/, 240000);
  const host = spawnSync(cubit, ['player', path.join(place, 'Bedrock World'), '~local_player'], { encoding: 'utf8' }).stdout;
  check('The player chosen is the host of the Bedrock world, where they stood, with their emeralds', /and 1 player\./.test(bedrock) && /^feet\t-230\.5 150\S* 0\.5/m.test(host) && /Count: 5b[^}]*"minecraft:emerald"/.test(host) && !/minecraft:diamond/.test(host), (host.match(/^feet.*/m) ?? [''])[0]);
  await page.screenshot({ path: path.join(out, '5-bedrock.png') });
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'convert-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

const verified = spawnSync(cubit, ['verify', path.join(place, 'Old World')], { encoding: 'utf8' });
check('Every record of the new world reads and writes back', /back byte for byte/.test(verified.stdout), verified.stdout.trim().split(/\r?\n/).at(-1));
check('The source is the same, byte for byte', digest(world) === before);
rmSync(saves, { recursive: true, force: true });
rmSync(place, { recursive: true, force: true });
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
