import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isAccount, skinHash } from './accounts.ts';

test('accounts have version 4 UUIDs; offline players version 3', () => {
  assert.equal(isAccount('7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55'), true);
  assert.equal(isAccount('0f6e1c3a-1111-3abc-8def-0123456789ab'), false);
  assert.equal(isAccount('not a uuid'), false);
});

test('the skin hash comes from the profile, only from Mojang’s texture server', () => {
  const property = (url: string) => btoa(JSON.stringify({ textures: { SKIN: { url } } }));
  const hash = '1a4af718455d4aab528e7a61f86fa25e6a369d1768dcb13f7df319a713eb810b';
  assert.equal(skinHash(property(`http://textures.minecraft.net/texture/${hash}`)), hash);
  assert.equal(skinHash(property(`https://evil.example/texture/${hash}`)), null);
  assert.equal(skinHash(btoa(JSON.stringify({ textures: {} }))), null);
  assert.equal(skinHash('%%%'), null);
});
