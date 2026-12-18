// The folders a gate works in: each holds a whole server and a world, a
// gigabyte for a gate of several versions, so they go as the gate passes. A
// gate that fails keeps them to look into, and --keep keeps them always.
import { rmSync } from 'node:fs';

const folders = new Set();

/** Has `dir` deleted as the process ends, if it ends well. Returns `dir`. */
export function scratch(dir) {
  if (folders.size === 0) {
    process.on('exit', (code) => {
      if (code !== 0 || process.argv.includes('--keep')) return;
      for (const f of folders) {
        try {
          rmSync(f, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
        } catch (e) {
          console.error(`Could not delete ${f}: ${e.message}`);
        }
      }
    });
  }
  folders.add(dir);
  return dir;
}
