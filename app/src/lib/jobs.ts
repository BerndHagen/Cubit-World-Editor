/**
 * Jobs: the editor's steps as the Jobs tab lists them. One runs at a time;
 * a preview or an apply can be cancelled, which changes nothing.
 */
import type { EditProgress, EditSummary } from '../shared/api';
import { formatCount } from './format.ts';

export type JobKind = 'preview' | 'apply' | 'undo' | 'redo' | 'save' | 'discard' | 'copy' | 'cut' | 'select';

export type JobOutcome = 'done' | 'cancelled' | 'failed';

export interface Job {
  id: number;
  kind: JobKind;
  /** What it works on, such as the operation's name. */
  name: string;
  /** Milliseconds since the Unix epoch. */
  started: number;
  ended: number | null;
  /** Chunks done and the total; total is 0 while unknown or for steps that do not count. */
  done: number;
  total: number;
  /** Null while it runs. */
  outcome: JobOutcome | null;
  /** Why it failed. */
  error: string | null;
  summary: EditSummary | null;
  /** Cancel was asked for and the job has not stopped yet. */
  stopping: boolean;
}

/** How many finished jobs the tab keeps. */
export const JOBS_KEPT = 50;

const RUNNING: Record<JobKind, string> = {
  preview: 'Previewing',
  apply: 'Applying',
  undo: 'Undoing',
  redo: 'Redoing',
  save: 'Saving',
  discard: 'Discarding',
  copy: 'Copying',
  cut: 'Cutting',
  select: 'Selecting',
};

const KIND: Record<JobKind, string> = {
  preview: 'Preview',
  apply: 'Apply',
  undo: 'Undo',
  redo: 'Redo',
  save: 'Save',
  discard: 'Discard',
  copy: 'Copy',
  cut: 'Cut',
  select: 'Select',
};

export const cancellable = (kind: JobKind) => kind === 'preview' || kind === 'apply' || kind === 'copy' || kind === 'cut' || kind === 'select';

export const kindLabel = (kind: JobKind) => KIND[kind];

/** "Applying", for a job still running. */
export const runningLabel = (kind: JobKind) => RUNNING[kind];

/** A new job, running. */
export function startJob(id: number, kind: JobKind, name: string, now = Date.now()): Job {
  return { id, kind, name, started: now, ended: null, done: 0, total: 0, outcome: null, error: null, summary: null, stopping: false };
}

/** The share done from 0 to 1, or null while the length is unknown. */
export function jobShare(job: Job): number | null {
  return job.total > 0 ? job.done / job.total : null;
}

/** Jobs with the running one's progress updated; finished jobs keep theirs. */
export function withProgress(jobs: Job[], progress: EditProgress): Job[] {
  return jobs.map((j) => (j.outcome === null ? { ...j, done: progress.done, total: progress.total } : j));
}

/** Jobs with one finished, newest first, keeping at most JOBS_KEPT. */
export function finishJob(jobs: Job[], id: number, outcome: JobOutcome, fields: { summary?: EditSummary | null; error?: string | null } = {}, now = Date.now()): Job[] {
  return jobs
    .map((j) =>
      j.id === id
        ? {
            ...j,
            outcome,
            ended: now,
            stopping: false,
            summary: fields.summary ?? null,
            error: fields.error ?? null,
            // A finished count is complete; a cancelled one stays where it stopped.
            done: outcome === 'done' && j.total > 0 ? j.total : j.done,
          }
        : j,
    )
    .slice(0, JOBS_KEPT);
}

/** "120 of 320 chunks"; for a magic wand, which cannot know its total, "84,000 blocks found"; nothing while the count is unknown. */
export function progressText(job: Job): string {
  if (job.kind === 'select') return job.done > 0 ? `${formatCount(job.done)} ${job.done === 1 ? 'block' : 'blocks'} found` : '';
  return job.total > 0 ? `${formatCount(job.done)} of ${formatCount(job.total)} ${job.total === 1 ? 'chunk' : 'chunks'}` : '';
}
