/**
 * Fetching from servers that may stop answering. A request without a limit
 * waits for minutes on a connection that is open and silent, and whoever
 * waits for it cannot even cancel. Lists have a limit for the whole answer;
 * files, which may take long on a slow line, one for the time without a
 * single byte.
 */

/** How long a list may take, answer and all. */
export const LIST_MS = 10_000;
/** How long a file's download may go without a byte. */
export const SILENCE_MS = 30_000;

const host = (url: string) => new URL(url).host;

/** `task`, given up as soon as `signal` aborts; the task itself, which others may wait for too, goes on. */
export function untilAborted<T>(task: Promise<T>, signal?: AbortSignal): Promise<T> {
  if (!signal) return task;
  return new Promise((resolve, reject) => {
    const abort = () => reject(signal.reason as Error);
    if (signal.aborted) return abort();
    signal.addEventListener('abort', abort, { once: true });
    task.then(resolve, reject).finally(() => signal.removeEventListener('abort', abort));
  });
}

/** The text at `url`. A server that does not answer in time is asked once more, then it is an error. */
export async function fetchText(url: string, signal?: AbortSignal, limit = LIST_MS): Promise<string> {
  for (let attempt = 1; ; attempt += 1) {
    const late = AbortSignal.timeout(limit);
    try {
      const response = await fetch(url, { signal: signal ? AbortSignal.any([signal, late]) : late });
      if (!response.ok) throw new Error(`${host(url)}: HTTP ${response.status}`);
      return await response.text();
    } catch (error) {
      signal?.throwIfAborted();
      if (!late.aborted) throw error;
      if (attempt === 2) throw new Error(`${host(url)} did not answer`);
    }
  }
}

/** The file at `url`, `onBytes` told of each piece as it comes. */
export async function fetchFile(url: string, { signal, onBytes, silence = SILENCE_MS }: { signal?: AbortSignal; onBytes?: ((n: number) => void) | undefined; silence?: number } = {}): Promise<Uint8Array> {
  const silent = new AbortController();
  let timer = setTimeout(() => silent.abort(), silence);
  try {
    const response = await fetch(url, { signal: signal ? AbortSignal.any([signal, silent.signal]) : silent.signal });
    if (!response.ok || !response.body) throw new Error(`HTTP ${response.status}`);
    const chunks: Uint8Array[] = [];
    let size = 0;
    const reader = response.body.getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      clearTimeout(timer);
      timer = setTimeout(() => silent.abort(), silence);
      chunks.push(value);
      size += value.length;
      onBytes?.(value.length);
    }
    const bytes = new Uint8Array(size);
    let at = 0;
    for (const c of chunks) {
      bytes.set(c, at);
      at += c.length;
    }
    return bytes;
  } catch (error) {
    signal?.throwIfAborted();
    if (silent.signal.aborted) throw new Error(`${host(url)} stopped answering`);
    throw error;
  } finally {
    clearTimeout(timer);
  }
}
