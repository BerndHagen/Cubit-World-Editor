import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { ScriptSetting } from '../shared/api.ts';
import { freeName, lineSpan, scriptOperation, scriptProblem, scriptTitle, settingDecimals, settingProblem, type ScriptChoice } from './scripts.ts';

const setting = (over: Partial<ScriptSetting>): ScriptSetting => ({ key: 'n', label: 'Number', kind: 'integer', first: '3', least: 1, most: 8, choices: [], ...over });
const script = (settings: ScriptSetting[], problem: ScriptChoice['info']['problem'] = null): ScriptChoice => ({ id: 'own:a', file: 'a', source: 'print(1)', own: true, info: { name: null, about: null, settings, problem } });

test('a setting says what it lacks', () => {
  const s = setting({});
  assert.equal(settingProblem(s, '8'), null);
  assert.equal(settingProblem(s, '9'), 'Number: at most 8.');
  assert.equal(settingProblem(s, '0'), 'Number: at least 1.');
  assert.equal(settingProblem(s, '2.5'), 'Number: a whole number is needed.');
  assert.equal(settingProblem(s, ''), 'Number: a number is needed.');
  assert.equal(settingProblem(setting({ kind: 'block' }), ' '), 'Number: name a block.');
  assert.equal(settingProblem(setting({ kind: 'blocks' }), ''), null);
});

test('a script runs with what was chosen and what it has itself', () => {
  const s = script([setting({}), setting({ key: 'b', kind: 'block', first: 'stone' })]);
  assert.equal(scriptProblem(null, {}), 'Choose a script.');
  assert.equal(scriptProblem(s, { n: '20' }), 'Number: at most 8.');
  assert.equal(scriptProblem(script([], { message: 'what', line: 4 }), {}), 'The script cannot run, line 4: what');
  const op = scriptOperation('overworld', { kind: 'box', from: [0, 0, 0], to: [1, 1, 1] }, s, { n: '5', gone: 'x' }, 7);
  assert.deepEqual([op.name, op.settings, op.seed], ['a', [{ key: 'n', value: '5' }, { key: 'b', value: 'stone' }], 7]);
  assert.equal(scriptTitle({ file: 'a', info: { ...s.info, name: 'Maze' } }), 'Maze');
});

test('numbers show the places they have', () => {
  assert.equal(settingDecimals(setting({})), 0);
  assert.equal(settingDecimals(setting({ kind: 'number', first: '0.125' })), 3);
  assert.equal(settingDecimals(setting({ kind: 'number', first: '1' })), 2);
});

test('a copy gets a name of its own, and a line is found', () => {
  assert.equal(freeName('maze', ['Maze', 'maze 2']), 'maze 3');
  assert.equal(freeName('maze', []), 'maze');
  assert.deepEqual(lineSpan('ab\ncd\n', 2), [3, 5]);
  assert.deepEqual(lineSpan('ab', 9), [0, 2]);
});
