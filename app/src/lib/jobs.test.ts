import assert from 'node:assert/strict';
import { test } from 'node:test';

import { finishJob, jobShare, JOBS_KEPT, progressText, startJob, withProgress } from './jobs.ts';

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
