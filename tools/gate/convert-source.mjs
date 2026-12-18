// What the convert gates share: the 26.3 world they convert, with a few
// things of Cubit's making in it, and how versions and settings compare.
import { cpSync, mkdirSync, rmSync } from 'node:fs';
import path from 'node:path';

import { corpus, cubit } from './lib.mjs';
import { scratch } from './scratch.mjs';

const major = (v) => v.split('.').map(Number);
/** Whether a version came before another. */
export const before = (v, w) => {
  const [a, b] = [major(v), major(w)];
  for (let i = 0; i < 3; i++) if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) < (b[i] ?? 0);
  return false;
};

/** A fresh copy of the corpus's 26.3 world in `<out>/convert-source` with the things the gates look for. */
export function makeSource(out) {
  const source = path.join(out, 'convert-source', 'World');
  rmSync(scratch(path.dirname(source)), { recursive: true, force: true });
  mkdirSync(path.dirname(source), { recursive: true });
  cpSync(path.join(corpus, 'worlds', '26.3'), source, { recursive: true });
  rmSync(path.join(source, 'session.lock'), { force: true });
  const env = { CUBIT_STAGES: path.join(out, 'convert-source', 'stages'), CUBIT_BACKUPS: path.join(out, 'convert-source', 'backups') };
  const must = (args) => {
    const r = cubit(args, env);
    if (!r.ok) throw new Error(`${args.join(' ')}: ${r.out}`);
    return r.out;
  };
  const stage = (...args) => must(['stage', source, ...args.map(String)]);
  const animal = stage('objects', -260, 50, -60, -180, 140, 40).split(/\r?\n/).map((l) => l.split('\t')).find((c) => c[0] === 'entity' && /cow|pig|sheep|chicken/.test(c.join(' ')));
  if (!animal) throw new Error('the corpus world has no animal near the gate');
  const animalAt = animal.map((c) => c.split(' ')).find((c) => c.length === 3 && c.every((n) => Number.isFinite(Number(n)))).map((n) => Math.floor(Number(n)));
  stage('fill', -250, 150, -10, -220, 160, 10, 'air');
  stage('fill', -240, 150, 0, -240, 150, 0, 'chest');
  stage('object', -240, 150, 0, 'item', 4, 'diamond', 7);
  stage('fill', -238, 150, 0, -238, 150, 0, 'oak_sign');
  stage('object', -238, 150, 0, 'sign', 'front', 'Cubit', 'was', 'here', '');
  stage('fill', -236, 150, 0, -236, 150, 0, 'cherry_stairs[facing=east]');
  stage('fill', -234, 150, 0, -234, 150, 0, 'deepslate_tile_stairs[facing=west]');
  for (const [x, inside] of [[-230, 'air'], [-224, 'torch']]) {
    stage('fill', x - 2, 150, -2, x + 2, 154, 2, 'stone');
    stage('fill', x - 1, 151, -1, x + 1, 153, 1, 'air');
    if (inside !== 'air') stage('fill', x, 151, 0, x, 151, 0, inside);
  }
  stage('entity', animal.find((c) => /^[0-9a-f]{8}-/.test(c)), ...animalAt, 'name', 'Bertha');
  stage('save');
  must(['data', source, 'rule', 'minecraft:keep_inventory', 'true']);
  /** A world's name, difficulty, spawn, seed and keepInventory, as Cubit reads them. */
  const settings = (world) => {
    const lines = cubit(['data', world], env).out.split(/\r?\n/);
    const value = (key) => lines.map((l) => l.trim().split(/\s{2,}/)).find((c) => c[0] === key)?.[1];
    return Object.fromEntries(['name', 'difficulty', 'spawn_x', 'spawn_z', 'seed'].map((k) => [k, value(k)]).concat([['keep inventory', value('minecraft:keep_inventory') ?? value('keepInventory')]]));
  };
  return { source, env, stage, animalAt, settings };
}
