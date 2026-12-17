import assert from 'node:assert/strict';
import { test } from 'node:test';

import { formatCount } from './format.ts';
import { finishJob, jobShare, JOBS_KEPT, progressText, saveBadge, startJob, withProgress } from './jobs.ts';

test('progress reaches only the running job', () => {
  const done = finishJob([startJob(1, 'apply', 'Fill stone', 0)], 1, 'done', {}, 5);
  const jobs = withProgress([startJob(2, 'preview', 'Fill glass', 10), ...done], { done: 3, total: 8 });
  assert.equal(jobs[0]?.done, 3);
  assert.equal(jobs[0]?.total, 8);
  assert.equal(jobs[1]?.total, 0);
  assert.equal(jobShare(jobs[0]!), 3 / 8);
  assert.equal(progressText(jobs[0]!), '3 of 8 chunks');
});

test('an unknown length has no share and no text', () => {
  const job = startJob(1, 'save', 'Save', 0);
  assert.equal(jobShare(job), null);
  assert.equal(progressText(job), '');
});

test('a save names its part and counts files', () => {
  const save = startJob(1, 'save', '3 operations', 0);
  assert.equal(saveBadge(save), null, 'nothing before the save counts');
  const [backup] = withProgress([save], { done: 1200, total: 4000, step: 'backup' });
  assert.equal(progressText(backup!), `Step 2 of 4: Backing up the world first: ${formatCount(1200)} of ${formatCount(4000)} files`);
  assert.equal(saveBadge(backup!), 'Backing up 30%');
  assert.equal(jobShare(backup!), 0.3);
  const [write] = withProgress([backup!], { done: 1, total: 1, step: 'write' });
  assert.equal(progressText(write!), 'Step 3 of 4: Writing 1 of 1 changed file');
  const [record] = withProgress([write!], { done: 0, total: 0, step: 'record' });
  assert.equal(saveBadge(record!), 'Finishing');
  assert.equal(finishJob([record!], 1, 'done')[0]?.step, null, 'a finished save names no part');
  assert.equal(saveBadge(withProgress([startJob(2, 'apply', 'Fill', 0)], { done: 1, total: 2 })[0]!), null);
});

test('a magic wand counts the blocks it has found, with no share', () => {
  const [job] = withProgress([startJob(1, 'select', 'stone at 0 64 0', 0)], { done: 3, total: 0 });
  assert.equal(jobShare(job!), null);
  assert.equal(progressText(job!), '3 blocks found');
  assert.equal(progressText(startJob(2, 'select', 'stone', 0)), '');
});

test('a finished job is complete, a cancelled one stays where it stopped', () => {
  const running = withProgress([startJob(1, 'apply', 'Fill', 0)], { done: 2, total: 9 });
  assert.equal(finishJob(running, 1, 'done', {}, 1)[0]?.done, 9);
  const cancelled = finishJob(running, 1, 'cancelled', {}, 1)[0]!;
  assert.equal(cancelled.done, 2);
  assert.equal(cancelled.ended, 1);
  assert.equal(finishJob(running, 1, 'failed', { error: 'boom' }, 1)[0]?.error, 'boom');
});

test('the list keeps the newest jobs', () => {
  const many = Array.from({ length: JOBS_KEPT + 5 }, (_, i) => startJob(JOBS_KEPT + 5 - i, 'undo', 'Undo', i));
  const jobs = finishJob(many, JOBS_KEPT + 5, 'done');
  assert.equal(jobs.length, JOBS_KEPT);
  assert.equal(jobs[0]?.id, JOBS_KEPT + 5);
});

test('generating from the seed names what the game\'s server does, then the restore counts chunks again', () => {
  const start = [startJob(1, 'preview', 'Regenerate from the seed', 0)];
  const downloading = withProgress(start, { done: 1024 * 1024, total: 50 * 1024 * 1024, game: 'server', version: '1.21.11' })[0]!;
  assert.match(progressText(downloading), /^Downloading the 1\.21\.11 server from Mojang, once: /);
  const starting = withProgress(start, { done: 0, total: 0, game: 'start', version: '1.21.11' })[0]!;
  assert.equal(progressText(starting), 'Starting the 1.21.11 server');
  assert.equal(jobShare(starting), null);
  const generating = withProgress(start, { done: 3, total: 16, game: 'generate', version: '1.21.11' })[0]!;
  assert.equal(progressText(generating), 'Generating 3 of 16 chunks with the 1.21.11 server');
  const restoring = withProgress([generating], { done: 2, total: 16 })[0]!;
  assert.equal(restoring.game, null);
  assert.equal(progressText(restoring), '2 of 16 chunks');
  assert.equal(finishJob([generating], 1, 'done', {}, 5)[0]!.game, null);
});
