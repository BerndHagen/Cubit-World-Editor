// Development: builds the core, starts Vite with hot reload, compiles the
// main process in watch mode and runs Electron against the dev server.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const appDir = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const shell = process.platform === 'win32';
const run = (cmd, args) => spawnSync(cmd, args, { cwd: appDir, stdio: 'inherit', shell });

if (run('node', ['scripts/build-native.mjs', '--debug']).status !== 0) process.exit(1);
if (run('npx', ['tsc', '-p', 'tsconfig.node.json']).status !== 0) process.exit(1);

const server = await createServer({ root: appDir, configFile: path.join(appDir, 'vite.config.mts') });
await server.listen();
const url = server.resolvedUrls.local[0];

const watcher = spawn('npx', ['tsc', '-p', 'tsconfig.node.json', '--watch', '--preserveWatchOutput'], {
  cwd: appDir,
  stdio: 'ignore',
  shell,
});

const electronBin = path.join(appDir, 'node_modules', '.bin', shell ? 'electron.cmd' : 'electron');
if (!existsSync(electronBin)) throw new Error('Electron is not installed; run npm install');
const electron = spawn(electronBin, ['.'], {
  cwd: appDir,
  stdio: 'inherit',
  shell,
  env: { ...process.env, VITE_DEV_SERVER_URL: url },
});
electron.on('exit', async (code) => {
  watcher.kill();
  await server.close();
  process.exit(code ?? 0);
});
