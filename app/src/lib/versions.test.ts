import assert from 'node:assert/strict';
import { test } from 'node:test';

import { newerVersion } from './versions.ts';

test('versions are ordered as Semantic Versioning orders them', () => {
  const order = ['0.1.0-alpha', '0.1.0-alpha.1', '0.1.0-beta.2', '0.1.0-beta.11', '0.1.0-rc.1', '0.1.0', '0.1.1', '0.2.0', '0.10.0', '1.0.0'];
  order.forEach((a, i) => order.forEach((b, j) => assert.equal(newerVersion(a, b), i > j, `${a} after ${b}`)));
  assert.equal(newerVersion('0.1.0+build.2', '0.1.0'), false, 'a build says nothing');
});
