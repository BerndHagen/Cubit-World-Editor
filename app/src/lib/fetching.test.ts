import assert from 'node:assert/strict';
import { createServer, type RequestListener } from 'node:http';
import type { AddressInfo } from 'node:net';
import { test } from 'node:test';

import { fetchFile, fetchText, untilAborted } from './fetching.ts';

async function serving(answer: RequestListener, use: (url: string) => Promise<void>) {
  const server = createServer(answer);
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', r));
  try {
    await use(`http://127.0.0.1:${(server.address() as AddressInfo).port}/`);
  } finally {
    server.closeAllConnections();
    server.close();
  }
}

test('a list from a silent server is asked for twice, then an error', async () => {
  let asked = 0;
  await serving(() => void (asked += 1), async (url) => {
    await assert.rejects(fetchText(url, undefined, 80), /did not answer/);
    assert.equal(asked, 2);
  });
});

test('a list that comes at the second try is taken; an HTTP error is not asked again', async () => {
  let asked = 0;
  await serving((_q, r) => void ((asked += 1) === 2 && r.end('here')), async (url) => assert.equal(await fetchText(url, undefined, 300), 'here'));
  asked = 0;
  await serving((_q, r) => { asked += 1; r.statusCode = 404; r.end(); }, async (url) => {
    await assert.rejects(fetchText(url), /HTTP 404/);
    assert.equal(asked, 1);
  });
});

test('a cancel ends a list, a file and a wait for another\'s request at once', async () => {
  await serving(() => {}, async (url) => {
    for (const task of [(s: AbortSignal) => fetchText(url, s), (s: AbortSignal) => fetchFile(url, { signal: s }), (s: AbortSignal) => untilAborted(new Promise(() => {}), s)]) {
      const abort = new AbortController();
      const started = Date.now();
      setTimeout(() => abort.abort(), 50);
      await assert.rejects(task(abort.signal), { name: 'AbortError' });
      assert.ok(Date.now() - started < 2000);
    }
  });
});

test('a slow file comes whole though it takes longer than the silence allowed; one that stops is an error', async () => {
  await serving((_q, r) => {
    let n = 0;
    const t = setInterval(() => { r.write('abc'); if ((n += 1) === 8) { clearInterval(t); r.end(); } }, 60);
  }, async (url) => {
    let got = 0;
    const bytes = await fetchFile(url, { onBytes: (n) => (got += n), silence: 300 });
    assert.equal(new TextDecoder().decode(bytes), 'abc'.repeat(8));
    assert.equal(got, 24);
  });
  await serving((_q, r) => void r.write('abc'), async (url) => assert.rejects(fetchFile(url, { silence: 80 }), /stopped answering/));
});
