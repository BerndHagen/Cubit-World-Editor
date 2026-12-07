import { useEffect, useState } from 'react';

import { formatCount, formatDuration } from '../lib/format';
import { cancellable, jobShare, kindLabel, progressText, type Job } from '../lib/jobs';
import { ProgressBar } from './ProgressBar';
import './JobsPanel.css';

/** The time now, updated a few times a second while `active`. */
export function useNow(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, [active]);
  return now;
}

/** What a job came to, in words. */
function outcomeText(job: Job): string {
  switch (job.outcome) {
    case 'done':
      if ((job.kind === 'undo' || job.kind === 'redo') && !job.summary) return `Nothing to ${job.kind}`;
      return 'Done';
    case 'cancelled':
      return 'Cancelled; nothing changed';
    case 'failed':
      return `Failed: ${job.error ?? 'unknown error'}`;
    default:
      return '';
  }
}

/** The editor's jobs, newest first: the running one with its progress and Cancel, then what earlier ones came to. */
export function JobsTable({ jobs, onCancel }: { jobs: Job[]; onCancel(): void }) {
  const running = jobs.some((j) => j.outcome === null);
  const now = useNow(running);
  return (
    <div className="history-table" role="table" aria-label="Jobs">
      <div className="history-row jobs-row history-header" role="row">
        <span role="columnheader">#</span>
        <span role="columnheader">Job</span>
        <span role="columnheader">Status</span>
        <span role="columnheader" className="num">
          Blocks
        </span>
        <span role="columnheader" className="num">
          Chunks
        </span>
        <span role="columnheader" className="num">
          Time
        </span>
        <span role="columnheader">
          <span className="visually-hidden">Action</span>
        </span>
      </div>
      <div className="history-body jobs-body">
        {jobs.length === 0 ? (
          <p className="history-empty">Previews, operations, undo, redo and saves appear here while they run. A long preview or operation can be cancelled; it then changes nothing.</p>
        ) : (
          jobs.map((job) => {
            const active = job.outcome === null;
            const text = active ? (job.stopping ? 'Stopping...' : progressText(job)) : outcomeText(job);
            return (
              <div key={job.id} className={`history-row jobs-row${active ? ' running' : ''}${job.outcome === 'failed' ? ' failed' : ''}`} role="row">
                <span role="cell" className="mono">
                  {job.id}
                </span>
                <span role="cell" className="history-name" title={job.name}>
                  <span className="jobs-kind">{kindLabel(job.kind)}</span>
                  {job.name}
                </span>
                <span role="cell" className="jobs-status" title={text}>
                  {active && <ProgressBar value={jobShare(job)} label={`${kindLabel(job.kind)} progress`} />}
                  <span className="jobs-status-text">{text}</span>
                </span>
                <span role="cell" className="mono num">
                  {job.summary ? formatCount(job.summary.blocks) : ''}
                </span>
                <span role="cell" className="mono num">
                  {job.summary ? formatCount(job.summary.chunks) : ''}
                </span>
                <span role="cell" className="mono num">
                  {formatDuration((job.ended ?? now) - job.started)}
                </span>
                <span role="cell">
                  {active && cancellable(job.kind) && (
                    <button className="link-button" disabled={job.stopping} onClick={onCancel}>
                      Cancel
                    </button>
                  )}
                </span>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
