// Generating land from the seed in the built app, on a copy of the corpus's
// 26.3 world. Before the app starts, the command line exports a box of
// 21 x 31 x 41 (x -20 to 0, y 60 to 90, z -20 to 20) as the game first
// generated it, then fills it and its eastern neighbour (to x 20) with gold
// blocks and saves. In the app the western box is selected and Restore
// (Shift+R) is switched to The seed: Preview waits for the agreement to the
// Minecraft EULA, which the panel asks for and records; a first Preview is
// cancelled while Mojang's server is silent, a second
// while the game's server is fetched or starts, which changes
// nothing; the third downloads what it lacks from Mojang (into the run's
// own settings folder), runs the 26.3 server and counts every block of the
// box; Apply stages one step named for it, Save writes it. On disk the
// eastern half alone is gold, and the western box is the land the game
// generates: against the export from before, blocks differ only where the
// game itself is not the same twice (fewer than 0.5 % of the box, see
// tools/gate/regenerate.mjs, which judges each such block).
//
// Of a world from before 1.13 (CUBIT_SEED_WORLD, such as 1.6.4) the boxes lie
// at its spawn, and the panel offers its own Minecraft and those before it.
//
// With CUBIT_SEED_BY as well, an earlier version, that one is chosen, and the
// land must be what that version's server makes there in the corpus's world
// of its own, which has the same seed.
//
//   node scripts/regenerate-check.mjs [output folder]
//
// Needs the corpus's 26.3 world, `cargo build --release -p cubit-cli` and
// `cargo build --release -p cubit-world --example structure_check`; reaches
// Mojang's servers the first time.
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-regenerate-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const exe = (name) => (process.platform === 'win32' ? `${name}.exe` : name);
const cubit = path.join(repoDir, 'target', 'release', exe('cubit'));
const structureCheck = path.join(repoDir, 'target', 'release', 'examples', exe('structure_check'));

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** The box as `version`'s server makes it from the corpus's world of that version, in the folder `into`. */
async function landOf(version, into) {
  const { prepare } = await import('../../tools/gate/lib.mjs');
  const g = prepare(path.join(out, 'reference'), 'reference', version, 25640);
  rmSync(g.world, { recursive: true, force: true });
  const env = { ...process.env, ...g.env };
  const box = [BOX[0], BOX[2], BOX[3], BOX[5]];
  spawnSync(cubit, ['game-world', path.join(corpus, 'worlds', version), g.world, ...box], { env });
  await new Promise((done) => {
    const server = spawn(g.java, ['-jar', 'server.jar', 'nogui'], { cwd: g.dir, stdio: ['pipe', 'ignore', 'ignore'] });
    const poll = setInterval(() => {
      server.stdin.write('save-all\n');
      if (/^0 of/.test(spawnSync(cubit, ['game-world-waiting', g.world, ...box], { encoding: 'utf8', env }).stdout)) {
        clearInterval(poll);
        server.stdin.write('stop\n');
      }
    }, 3000);
    server.on('exit', done);
  });
  cpSync(g.world, into, { recursive: true });
}

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-regenerate-saves-'));
const VERSION = process.env.CUBIT_SEED_WORLD ?? '26.3';
const OLD = /^1\.([2-9]|1[0-2])(\.|$)/.test(VERSION);
const BY = process.env.CUBIT_SEED_BY ?? VERSION;
const quoted = BY.replaceAll('.', '\\.');
const world = path.join(saves, `World ${VERSION}`);
cpSync(path.join(corpus, 'worlds', VERSION), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const [sx, , sz] = OLD ? /Spawn\s+(-?\d+) (-?\d+) (-?\d+)/.exec(spawnSync(cubit, ['info', world], { encoding: 'utf8' }).stdout).slice(1).map(Number) : [0, 0, 0];
const BOX = [sx - 20, 60, sz - 20, sx, 90, sz + 20].map(String);
const VOLUME = 21 * 31 * 41;

// Mojang's lists by way of a server here, which can fall silent: open, and never answering.
const MOJANG = 'https://piston-meta.mojang.com';
let silent = false;
let unanswered = 0;
const lists = createServer(async (request, response) => {
  if (silent) return void (unanswered += 1);
  try {
    const answer = await fetch(MOJANG + request.url);
    const text = await answer.text();
    response.statusCode = answer.status;
    // The list names the versions' files by their address: those come this way too.
    response.end(request.url.includes('version_manifest') ? text.replaceAll(MOJANG, `http://127.0.0.1:${lists.address().port}`) : text);
  } catch {
    response.statusCode = 502;
    response.end();
  }
});
await new Promise((done) => lists.listen(0, '127.0.0.1', done));
const harness = await launchApp({ saves, env: { CUBIT_MANIFEST_URL: `http://127.0.0.1:${lists.address().port}/mc/game/version_manifest_v2.json` } });
const cli = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: harness.stages, CUBIT_BACKUPS: harness.backups } });
const gold = () => cli('stage', world, 'find', 'gold_block').stdout.trim().split(/\r?\n/).at(-1) ?? '';
const firstLand = path.join(out, 'first.schem');
rmSync(firstLand, { force: true });
const first = path.join(saves, 'first');
if (BY !== VERSION) await landOf(BY, first);
cli('stage', BY === VERSION ? world : first, 'export', ...BOX, firstLand);
rmSync(first, { recursive: true, force: true });
cli('stage', world, 'fill', String(sx - 20), '60', String(sz - 20), String(sx + 20), '90', String(sz + 20), 'gold_block');
cli('stage', world, 'save');
check('Before: the land is exported, then both halves are gold', existsSync(firstLand) && /^52111 found/.test(gold()), gold());

try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });

  // The western box.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.5);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.55);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, v] of [['From X', BOX[0]], ['From Y', BOX[1]], ['From Z', BOX[2]], ['To X', BOX[3]], ['To Y', BOX[4]], ['To Z', BOX[5]]]) {
      const f = page.getByRole('textbox', { name, exact: true });
      await f.fill(v);
      await f.press('Enter');
    }
  }

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+R');
  await page.getByRole('radio', { name: 'The seed' }).click();
  const panel = page.locator('.edit-panel');
  await panel.screenshot({ path: path.join(out, 'panel.png') });
  const asks = (await panel.innerText()).replace(/\s+/g, ' ');
  const previewButton = page.getByRole('button', { name: 'Preview', exact: true });
  check(
    'The seed says what it does and asks for the EULA first, Preview waiting for it',
    new RegExp(`as Minecraft ${VERSION.replaceAll('.', '\\.')} generates it from this world's seed`).test(asks) && /never opens this one/.test(asks) && /End User License Agreement/.test(asks) && (await previewButton.isDisabled()),
    asks.slice(asks.indexOf('From the seed'), asks.indexOf('From the seed') + 160),
  );
  const offered = await page.getByRole('combobox', { name: 'The Minecraft whose server makes the land' }).locator('option').allInnerTexts().catch(() => []);
  check(OLD ? 'It offers this Minecraft and those before it' : 'It offers no other version', OLD ? offered[0] === `${VERSION}, this world's` && offered.at(-1) === '1.2.5' : offered.length === 0, offered.join(' | '));
  if (BY !== VERSION) await page.getByRole('combobox', { name: 'The Minecraft whose server makes the land' }).selectOption(BY);
  await page.getByRole('button', { name: 'I agree to the EULA' }).click();
  await page.getByText(/You agreed to the Minecraft EULA on/).waitFor({ timeout: 5000 }).then(
    () => check('Agreeing is recorded and said', true),
    () => check('Agreeing is recorded and said', false),
  );

  // Mojang's server silent: Cancel ends the wait at once all the same.
  silent = true;
  await previewButton.click();
  for (let i = 0; i < 100 && unanswered === 0; i += 1) await page.waitForTimeout(100);
  const pressed = Date.now();
  await page.locator('.edit-status').getByRole('button', { name: 'Cancel' }).click();
  const ended = await page
    .waitForFunction(() => /Cancelled; nothing changed/.test(document.querySelector('.edit-panel')?.textContent ?? ''), null, { timeout: 2000 })
    .then(() => true, () => false);
  check("Mojang's server silent: Cancel ends the wait within two seconds", unanswered > 0 && ended, `${unanswered} unanswered, ${Date.now() - pressed} ms`);
  silent = false;
  if (!ended) await page.waitForFunction(() => !document.querySelector('.edit-status button'), null, { timeout: 60000 }).catch(() => {});

  // A first preview, cancelled while the server is fetched or starts.
  await previewButton.click();
  const early = await page
    .waitForFunction(() => /Downloading|Starting the/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 60000 })
    .then(() => page.locator('.edit-status').innerText(), () => '');
  await page.locator('.edit-status').getByRole('button', { name: 'Cancel' }).click().catch(() => {});
  const cancelled = await page
    .waitForFunction(() => /Cancelled; nothing changed/.test(document.querySelector('.edit-panel')?.textContent ?? ''), null, { timeout: 60000 })
    .then(() => true, () => false);
  check('A preview cancelled while the server is fetched or starts changes nothing', early !== '' && cancelled && /^52111 found/.test(gold()), `${early.replace(/\s+/g, ' ').slice(0, 120)}; ${gold()}`);

  // The preview the land is generated for: what the job says on the way, then the count.
  await previewButton.click();
  const said = new Set();
  const started = Date.now();
  for (;;) {
    const text = (await page.locator('.edit-status').innerText().catch(() => '')).replace(/\s+/g, ' ');
    for (const m of text.matchAll(/(Downloading the [^:]+|Starting the [\d.]+ server|Generating \d+ of \d+ chunks with the [\d.]+ server|Saving the generated land)/g)) said.add(m[1].replace(/\d+ of/, 'n of'));
    if (/Would change/.test(text) || Date.now() - started > 900000) break;
    await page.waitForTimeout(250);
  }
  const preview = (await page.locator('.edit-status').innerText().catch(() => '')).replace(/\s+/g, ' ');
  const blocks = Number(/Would change ([\d.,]+) blocks/.exec(preview)?.[1]?.replace(/[.,]/g, '') ?? 0);
  check('The job says what the game\'s server does', [...said].some((s) => new RegExp(`^Starting the ${quoted} server`).test(s)) && [...said].some((s) => new RegExp(`^Generating n of \\d+ chunks with the ${quoted} server`).test(s)), [...said].join(' | '));
  check(`The preview counts every block of the gold box: ${VOLUME}`, blocks === VOLUME, preview.slice(0, 160));
  await page.screenshot({ path: path.join(out, 'regenerate.png') });

  // Apply: from the land the preview generated, not generated again.
  await page.locator('.world-view-canvas').focus();
  const applyStarted = Date.now();
  await page.keyboard.press('Control+Enter');
  const staged = await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 120000 }).then(() => true, () => false);
  const applySeconds = (Date.now() - applyStarted) / 1000;
  const history = (await page.locator('.history-content').innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('Applying stages one step, named for the seed, without running the server again', staged && /Regenerate from the seed/.test(history) && applySeconds < 30, `${applySeconds.toFixed(1)} s; ${history.slice(0, 120)}`);
  await page.keyboard.press('Control+s');
  const saved = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 180000 }).then(() => true, () => false);
  check('The regenerated land is saved', saved);
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await harness.page.screenshot({ path: path.join(out, 'regenerate-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
const left = gold();
const verified = cli('verify', world).stdout.trim().split(/\r?\n/).at(-1) ?? '';
const regenerated = path.join(out, 'regenerated.schem');
rmSync(regenerated, { force: true });
cli('stage', world, 'export', ...BOX, regenerated);
await harness.close();
check('On disk: the eastern half alone is gold, 20 x 31 x 41', /^25420 found/.test(left), left);
check('The world reads and writes back byte for byte', /byte for byte/.test(verified), verified);
const same = spawnSync(structureCheck, ['--same', firstLand, regenerated], { encoding: 'utf8', env: { ...process.env, CUBIT_SHOW_ALL: '1' } });
const differing = (same.stdout + same.stderr).split(/\r?\n/).filter((l) => /^\s*-?\d+ -?\d+ -?\d+: /.test(l));
check(
  'The western box is the land the game generates: fewer than 0.5 % of its blocks differ from the first',
  existsSync(regenerated) && differing.length < VOLUME * 0.005,
  `${differing.length} of ${VOLUME} differ${differing.length ? `, such as ${differing[0].trim()}` : ''}`,
);
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
