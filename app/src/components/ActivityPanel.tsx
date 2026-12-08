import { useRef, useState } from 'react';

import type { Job } from '../lib/jobs';
import type { HistoryEntry } from '../shared/api';
import { HistoryTable } from './HistoryPanel';
import { JobsTable } from './JobsPanel';
import './HistoryPanel.css';

type Tab = 'history' | 'jobs';

interface Props {
  history: HistoryEntry[];
  jobs: Job[];
  /** What saving or discarding did, or why it failed. */
  notice: { text: string; error: boolean } | null;
  onCancel(): void;
}

/** The panel under the view: the staged operations, and the jobs that ran or run. */
export function ActivityPanel({ history, jobs, notice, onCancel }: Props) {
  const [tab, setTab] = useState<Tab>('history');
  const tabs = useRef<Record<Tab, HTMLButtonElement | null>>({ history: null, jobs: null });
  const applied = history.filter((h) => h.applied).length;
  const running = jobs.filter((j) => j.outcome === null).length;
  const select = (next: Tab) => {
    setTab(next);
    tabs.current[next]?.focus();
  };
  const tabProps = (id: Tab) => ({
    ref: (el: HTMLButtonElement | null) => {
      tabs.current[id] = el;
    },
    id: `activity-tab-${id}`,
    role: 'tab',
    'aria-selected': tab === id,
    'aria-controls': `activity-panel-${id}`,
    tabIndex: tab === id ? 0 : -1,
    className: `history-tab${tab === id ? ' active' : ''}`,
    onClick: () => setTab(id),
    onKeyDown: (e: React.KeyboardEvent) => {
      if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End') {
        e.preventDefault();
        select(id === 'history' ? 'jobs' : 'history');
      }
    },
  });
  return (
    <section className="history-panel" aria-label="Activity">
      <div className="history-tabs">
        <div role="tablist" aria-label="Activity" className="history-tablist">
          <button {...tabProps('history')} title="Operations you apply. They stay staged until you save, and each can be undone.">
            History
          </button>
          <button {...tabProps('jobs')} title="Previews, operations, undo, redo and saves while they run. A cancelled preview or operation changes nothing.">
            Jobs
            {running > 0 && <span className="history-tab-count">{running}</span>}
          </button>
        </div>
        <span className="history-count">
          {tab === 'history' ? (
            <>
              {applied === 0 ? 'Nothing staged' : `${applied} staged`}
              {history.length > applied && `, ${history.length - applied} undone`}
            </>
          ) : running > 0 ? (
            'Running'
          ) : jobs.length === 0 ? (
            'Nothing has run yet'
          ) : (
            `${jobs.length} ${jobs.length === 1 ? 'job' : 'jobs'} this session`
          )}
        </span>
        {notice && (
          <span className={`history-notice${notice.error ? ' error' : ''}`} role={notice.error ? 'alert' : 'status'} title={notice.text}>
            {notice.text}
          </span>
        )}
      </div>
      <div className="history-content" role="tabpanel" id={`activity-panel-${tab}`} aria-labelledby={`activity-tab-${tab}`}>
        {tab === 'history' ? <HistoryTable history={history} /> : <JobsTable jobs={jobs} onCancel={onCancel} />}
      </div>
    </section>
  );
}
