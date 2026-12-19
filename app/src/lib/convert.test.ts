import assert from 'node:assert/strict';
import { test } from 'node:test';

import { convertedName, convertReportText, madeText, playerChoice, playersText, words } from './convert.ts';

const report = {
  cancelled: false,
  chunks: 1,
  players: 1,
  unfinished: 2,
  shallow: 0,
  entities: 3,
  blockEntities: 1,
  outside: 0,
  blocks: [{ from: 'minecraft:tuff', to: 'minecraft:andesite', count: 7 }],
  biomes: [],
  leftOut: [{ what: 'item minecraft:mace', count: 1 }],
  notes: ['A note.'],
};

test('a converted world is named for what it became, once', () => {
  assert.equal(convertedName('Home', 'Java 1.20.6'), 'Home (1.20.6)');
  assert.equal(convertedName('Home (1.20.6)', 'Bedrock 1.26.70'), 'Home (Bedrock)');
  assert.equal(convertedName('Home (old)', 'Java 1.16.5'), 'Home (old) (1.16.5)');
});

const person = (file: string, host = false, name: string | null = null) => ({ uuid: file, host, name, position: null, rotation: null, dimension: null, lastSeen: null, file });

test('the host goes along to the other edition, or the only player, else whoever is chosen', () => {
  assert.equal(playerChoice([person('a'), person('level.dat', true, 'Bernd')]).usual, 'level.dat');
  assert.deepEqual(playerChoice([person('a'), person('level.dat', true, 'Bernd')]).choices.map((c) => c.label), ['a', 'Bernd (host)']);
  assert.equal(playerChoice([person('a')]).usual, 'a');
  assert.equal(playerChoice([person('a'), person('b')]).usual, null);
  assert.equal(playersText(0, true, false), '');
  assert.match(playersText(3, false, false), /^Players keep/);
  assert.match(playersText(3, true, true), /^One player goes along/);
  assert.match(playersText(3, true, false), /^No player goes along/);
});

test('the report names everything that did not come along as it was', () => {
  assert.equal(words('minecraft:oak_log'), 'oak log');
  assert.equal(madeText(report), '1 chunk, 1 block with data, such as a chest, 3 entities and 1 player.');
  const text = convertReportText('C:/Home', { folder: 'C:/New', report, library: null }, 'Java 1.16.5');
  assert.match(text, /To Java 1\.16\.5: C:\/New/);
  assert.match(text, /7\tminecraft:tuff\tminecraft:andesite/);
  assert.match(text, /Left out:\n1\titem minecraft:mace\n\nNotes:\nA note\./);
  assert.ok(!text.includes('Biomes replaced'), 'no empty parts');
});
