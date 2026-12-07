// Measures the 3D view in the built app: how long a view distance takes to
// fill, frame times standing and flying, and memory.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/view-bench.mjs <world name> [distance] [output.json]
//
// Frame times are the intervals between animation frames, so they include
// everything the page does per frame. A frame counts as dropped when its
// interval exceeds 1.5 times the display's refresh interval, measured as the
// shortest steady interval while standing.
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';

import { launchApp, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const [worldName, distanceArg = '32', outFile] = process.argv.slice(2);
if (!worldName) throw new Error('usage: view-bench.mjs <world name> [distance] [output.json]');
const distance = Number(distanceArg);
const STAND_MS = 10000;
const FLY_MS = 15000;

/**
 * Working set and private bytes of a process and its descendants, in bytes,
 * in all and by Chromium process type (main, renderer, gpu-process, utility).
 * Windows only.
 */
function processMemory(rootPid) {
  if (process.platform !== 'win32') return null;
  const script = `
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, WorkingSetSize, PrivatePageCount, CommandLine
    $ids = @(${rootPid}); $added = $true
    while ($added) { $added = $false; foreach ($p in $all) { if ($ids -contains $p.ParentProcessId -and -not ($ids -contains $p.ProcessId)) { $ids += $p.ProcessId; $added = $true } } }
    $gpu = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory
    $all | Where-Object { $ids -contains $_.ProcessId } | ForEach-Object {
      $type = if ($_.CommandLine -match '--type=(\\S+)') { $Matches[1] } else { 'main' }
      $prefix = "pid_$($_.ProcessId)_"
      $mine = $gpu | Where-Object { $_.Name.StartsWith($prefix) }
      $dedicated = ($mine | Measure-Object DedicatedUsage -Sum).Sum
      $shared = ($mine | Measure-Object SharedUsage -Sum).Sum
      "{0} {1} {2} {3} {4}" -f $type, $_.WorkingSetSize, $_.PrivatePageCount, [long]$dedicated, [long]$shared
    }`;
  const r = spawnSync('powershell', ['-NoProfile', '-Command', script], { encoding: 'utf8' });
  const byType = {};
  let workingSet = 0;
  let privateBytes = 0;
  let processes = 0;
  for (const line of r.stdout.trim().split(/\r?\n/)) {
    const [type, ws, pb, dedicated, shared] = line.trim().split(/\s+/);
    if (!type) continue;
    const entry = (byType[type] ??= { workingSet: 0, privateBytes: 0, processes: 0, gpuDedicated: 0, gpuShared: 0 });
    entry.workingSet += Number(ws);
    entry.privateBytes += Number(pb);
    // What the GPU holds for the process: in its own memory, and in system memory it shares.
    entry.gpuDedicated += Number(dedicated) || 0;
    entry.gpuShared += Number(shared) || 0;
    entry.processes += 1;
    workingSet += Number(ws);
    privateBytes += Number(pb);
    processes += 1;
  }
  return { workingSet, privateBytes, processes, byType };
}

function summarize(intervals, refresh) {
  const sorted = [...intervals].sort((a, b) => a - b);
  const at = (q) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
  const dropped = intervals.filter((i) => i > refresh * 1.5).length;
  return {
    frames: intervals.length,
    p50: at(0.5),
    p95: at(0.95),
    p99: at(0.99),
    max: sorted.at(-1),
    dropped,
    droppedShare: dropped / Math.max(1, intervals.length),
  };
}

const mib = (b) => `${(b / 1048576).toFixed(0)} MiB`;
const ms = (v) => `${v.toFixed(1)} ms`;

const harness = await launchApp({ saves, port: 9340 });
const { page, app, consoleErrors } = harness;
const report = { world: worldName, distance };
try {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  report.gpu = await page.evaluate(async () => {
    const adapter = await navigator.gpu?.requestAdapter();
    const info = adapter?.info;
    return info ? `${info.vendor} ${info.architecture} ${info.description}`.trim() : 'none';
  });
  report.devicePixelRatio = await page.evaluate(() => window.devicePixelRatio);
  report.memoryBefore = processMemory(app.pid);

  await page.locator('.world-row', { has: page.locator('.world-name', { hasText: new RegExp(`^${worldName}$`) }) }).first().click();
  await page.getByRole('button', { name: 'Open', exact: true }).click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  report.canvas = await page.evaluate(() => {
    const c = document.querySelector('.world-view-canvas');
    return `${c.width}x${c.height}`;
  });

  // Fill: from choosing the distance until nothing is left to load.
  const filling = Date.now();
  await page.locator('.world-view-distance select').selectOption(String(distance));
  // The stream publishes, every tick, the radius it worked to and the columns
  // still to load; the status bar's figure lags by up to half a second.
  await page.waitForFunction(
    (distance) => {
      const c = document.querySelector('.world-view-canvas');
      return c?.dataset.streamRadius === String(distance) && c.dataset.pending === '0';
    },
    distance,
    { timeout: 600000, polling: 'raf' },
  );
  report.fillMs = Date.now() - filling;
  await page.waitForTimeout(1000);
  report.status = (await page.locator('.world-view-status').innerText()).replace(/\s+/g, ' ');

  const sample = (duration) =>
    page.evaluate(
      (duration) =>
        new Promise((resolve) => {
          const intervals = [];
          let last = performance.now();
          const end = last + duration;
          const step = (now) => {
            intervals.push(now - last);
            last = now;
            if (now < end) requestAnimationFrame(step);
            else resolve(intervals.slice(1));
          };
          requestAnimationFrame(step);
        }),
      duration,
    );

  const standing = await sample(STAND_MS);
  // The refresh interval: the median of standing intervals, which vsync holds steady.
  const refresh = [...standing].sort((a, b) => a - b)[Math.floor(standing.length / 2)];
  report.refreshMs = refresh;
  report.standing = summarize(standing, refresh);
  report.memoryStanding = processMemory(app.pid);

  // Fly north at the fastest speed, holding Ctrl, while the view streams.
  const box = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await page.waitForFunction(() => document.pointerLockElement !== null, null, { timeout: 5000 });
  let maxPending = 0;
  let flying = true;
  const watch = (async () => {
    while (flying) {
      const pending = await page.evaluate(() => Number(document.querySelector('.world-view-canvas')?.dataset.pending ?? 0));
      maxPending = Math.max(maxPending, pending);
      await page.waitForTimeout(250);
    }
  })();
  await page.keyboard.down('ControlLeft');
  await page.keyboard.down('KeyW');
  const flight = await sample(FLY_MS);
  await page.keyboard.up('KeyW');
  await page.keyboard.up('ControlLeft');
  flying = false;
  await watch;
  report.flying = summarize(flight, refresh);
  report.flyingMaxPending = maxPending;
  report.statusAfterFlight = (await page.locator('.world-view-status').innerText()).replace(/\s+/g, ' ');
  report.memoryFlying = processMemory(app.pid);
  await page.keyboard.press('Escape');
  report.consoleErrors = consoleErrors;
} finally {
  await harness.close();
}

const line = (name, f) =>
  `${name}: ${f.frames} frames, p50 ${ms(f.p50)}, p95 ${ms(f.p95)}, p99 ${ms(f.p99)}, max ${ms(f.max)}, ${f.dropped} dropped (${(f.droppedShare * 100).toFixed(1)}%)`;
console.log(`${report.world} at ${distance} chunks on ${report.gpu}, canvas ${report.canvas} (DPR ${report.devicePixelRatio})`);
console.log(`refresh interval ${ms(report.refreshMs)}; filled in ${(report.fillMs / 1000).toFixed(1)} s`);
console.log(`status: ${report.status}`);
console.log(line('standing', report.standing));
console.log(line('flying  ', report.flying));
console.log(`most chunks waiting while flying: ${report.flyingMaxPending}`);
for (const key of ['memoryBefore', 'memoryStanding', 'memoryFlying']) {
  const m = report[key];
  if (!m) continue;
  const parts = Object.entries(m.byType).map(([type, t]) => `${type} ${mib(t.privateBytes)}`).join(', ');
  console.log(`${key}: working set ${mib(m.workingSet)}, private ${mib(m.privateBytes)} in ${m.processes} processes (private: ${parts})`);
  const gpu = m.byType['gpu-process'];
  if (gpu) console.log(`${key}: GPU memory of the GPU process: dedicated ${mib(gpu.gpuDedicated)}, shared ${mib(gpu.gpuShared)}`);
}
if (report.consoleErrors?.length) console.log(`console errors: ${report.consoleErrors.slice(0, 3).join(' | ')}`);
if (outFile) writeFileSync(outFile, JSON.stringify(report, null, 2));
