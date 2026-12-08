/**
 * Cubit's log file: errors of the page and of Chromium's processes, so a
 * failure the user meets can be traced afterwards. It lives in the user
 * data folder as logs/cubit.log; past 1 MB it moves to cubit.old.log.
 */
import fs from 'node:fs';
import path from 'node:path';
import { app } from 'electron';

const MAX_BYTES = 1024 * 1024;

export function logPath(): string {
  return path.join(app.getPath('userData'), 'logs', 'cubit.log');
}

/** Appends one entry; never throws, as logging must not cause a failure of its own. */
export function logError(kind: string, message: string, stack?: string): void {
  try {
    const file = logPath();
    fs.mkdirSync(path.dirname(file), { recursive: true });
    if ((fs.statSync(file, { throwIfNoEntry: false })?.size ?? 0) > MAX_BYTES) {
      fs.renameSync(file, path.join(path.dirname(file), 'cubit.old.log'));
    }
    const lines = [`${new Date().toISOString()} ${kind}: ${message}`, ...(stack ? [stack] : []), ''];
    fs.appendFileSync(file, `${lines.join('\n')}\n`);
    console.error(`${kind}: ${message}`);
  } catch {
    // Nowhere left to report to.
  }
}
