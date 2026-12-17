// Builds the Rust core as a Node-API addon and copies it to app/native.
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const appDir = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const repo = path.dirname(appDir);
const profile = process.argv.includes('--debug') ? 'debug' : 'release';

const cargo = spawnSync('cargo', ['build', '-p', 'cubit-node', ...(profile === 'release' ? ['--release'] : [])], {
  cwd: repo,
  stdio: 'inherit',
});
if (cargo.status !== 0) process.exit(cargo.status ?? 1);

const built = {
  win32: 'cubit_node.dll',
  darwin: 'libcubit_node.dylib',
  linux: 'libcubit_node.so',
}[process.platform];
if (!built) throw new Error(`Unsupported platform ${process.platform}`);

mkdirSync(path.join(appDir, 'native'), { recursive: true });
// Where Cargo builds: its own answer, so CARGO_TARGET_DIR and .cargo/config are followed.
const metadata = spawnSync('cargo', ['metadata', '--format-version', '1', '--no-deps'], { cwd: repo, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
if (metadata.status !== 0) throw new Error(`cargo metadata failed: ${metadata.stderr}`);
const targetDir = JSON.parse(metadata.stdout).target_directory;
copyFileSync(path.join(targetDir, profile, built), path.join(appDir, 'native', 'cubit_node.node'));
console.log(`Copied ${profile} core to native/cubit_node.node`);
