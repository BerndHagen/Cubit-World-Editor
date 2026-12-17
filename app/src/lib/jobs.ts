/**
 * Jobs: the editor's steps as the Jobs tab lists them. One runs at a time;
 * a preview or an apply can be cancelled, which changes nothing.
 */
import type { EditProgress, EditSummary, GameStep, SaveStep } from '../shared/api';
import { formatBytes, formatCount } from './format.ts';

export type JobKind = 'preview' | 'apply' | 'undo' | 'redo' | 'save' | 'discard' | 'copy' | 'cut' | 'select' | 'find' | 'count' | 'trim';

export type JobOutcome = 'done' | 'cancelled' | 'failed';

export interface Job {
  id: number;
  kind: JobKind;
  /** What it works on, such as the operation's name. */
  name: string;
  /** Milliseconds since the Unix epoch. */
  started: number;
  ended: number | null;
  /** Chunks done and the total, or files for a save's step; total is 0 while unknown or for steps that do not count. */
  done: number;
  total: number;
  /** The part of a save that runs; null for other jobs and before a save has started its first part. */
  step: SaveStep | null;
  /** While the game's server generates land for it: what it does, and the game version whose server it is. */
  game: { step: GameStep; version: string } | null;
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
  find: 'Searching',
  count: 'Counting',
  trim: 'Trimming',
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
  find: 'Find',
  count: 'Count',
  trim: 'Trim',
};

export const cancellable = (kind: JobKind) => kind === 'preview' || kind === 'apply' || kind === 'copy' || kind === 'cut' || kind === 'select' || kind === 'find';

export const kindLabel = (kind: JobKind) => KIND[kind];

/** "Applying", for a job still running. */
export const runningLabel = (kind: JobKind) => RUNNING[kind];

/** A new job, running. */
export function startJob(id: number, kind: JobKind, name: string, now = Date.now()): Job {
  return { id, kind, name, started: now, ended: null, done: 0, total: 0, step: null, game: null, outcome: null, error: null, summary: null, stopping: false };
}

/** The share done from 0 to 1, or null while the length is unknown. */
export function jobShare(job: Job): number | null {
  return job.total > 0 ? job.done / job.total : null;
}

/** Jobs with the running one's progress updated; finished jobs keep theirs. */
export function withProgress(jobs: Job[], progress: EditProgress): Job[] {
  return jobs.map((j) =>
    j.outcome === null ? { ...j, done: progress.done, total: progress.total, step: progress.step ?? null, game: progress.game ? { step: progress.game, version: progress.version ?? '' } : null } : j,
  );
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
            step: null,
            game: null,
          }
        : j,
    )
    .slice(0, JOBS_KEPT);
}

/** A save's parts in order, as the edit panel and the header name them. */
const SAVE_STEPS: Record<SaveStep, { index: number; label: string; text: (done: string, total: string, one: boolean) => string }> = {
  prepare: { index: 1, label: 'Preparing', text: (d, t, one) => `Preparing ${d} of ${t} region ${one ? 'file' : 'files'}` },
  backup: { index: 2, label: 'Backing up', text: (d, t) => `Backing up the world first: ${d} of ${t} files` },
  write: { index: 3, label: 'Writing', text: (d, t, one) => `Writing ${d} of ${t} changed ${one ? 'file' : 'files'}` },
  record: { index: 4, label: 'Finishing', text: (d, t, one) => `Adding ${d} of ${t} written ${one ? 'file' : 'files'} to the backup` },
};

/** "Backing up 37%", short enough for the header while a save runs; null for other jobs and before the save counts. */
export function saveBadge(job: Job): string | null {
  if (job.kind !== 'save' || !job.step) return null;
  const { label } = SAVE_STEPS[job.step];
  return job.total > 0 ? `${label} ${Math.floor((job.done / job.total) * 100)}%` : label;
}

/** "120 of 320 chunks"; for a magic wand, which cannot know its total, "84,000 blocks found"; for a save, its part; nothing while the count is unknown. */
export function progressText(job: Job): string {
  if (job.kind === 'save' && job.step) {
    const step = SAVE_STEPS[job.step];
    return `Step ${step.index} of 4: ${step.text(formatCount(job.done), formatCount(job.total), job.total === 1)}`;
  }
  if (job.game) {
    const { step, version } = job.game;
    const bytes = job.total > 0 ? `: ${formatBytes(job.done)} of ${formatBytes(job.total)}` : '';
    switch (step) {
      case 'server':
        return `Downloading the ${version} server from Mojang, once${bytes}`;
      case 'java':
        return `Downloading the Java runtime it runs on, once${bytes}`;
      case 'start':
        return `Starting the ${version} server`;
      case 'generate':
        return job.total > 0 ? `Generating ${formatCount(job.done)} of ${formatCount(job.total)} ${job.total === 1 ? 'chunk' : 'chunks'} with the ${version} server` : `Generating with the ${version} server`;
      case 'stop':
        return 'Saving the generated land';
    }
  }
  if (job.kind === 'select') return job.done > 0 ? `${formatCount(job.done)} ${job.done === 1 ? 'block' : 'blocks'} found` : '';
  if (job.kind === 'find') return job.total > 0 ? `${formatCount(job.done)} of ${formatCount(job.total)} region files` : '';
  return job.total > 0 ? `${formatCount(job.done)} of ${formatCount(job.total)} ${job.total === 1 ? 'chunk' : 'chunks'}` : '';
}
