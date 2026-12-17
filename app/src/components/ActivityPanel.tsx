import { useRef, type ReactNode } from 'react';

import type { Job } from '../lib/jobs';
import type { HistoryEntry } from '../shared/api';
import { HistoryTable } from './HistoryPanel';
import { JobsTable } from './JobsPanel';
import './HistoryPanel.css';

export type ActivityTab = 'history' | 'jobs' | 'places' | 'find' | 'count' | 'objects';
const TABS: readonly ActivityTab[] = ['history', 'jobs', 'places', 'find', 'count', 'objects'];

interface Props {
  history: HistoryEntry[];
  jobs: Job[];
  /** What saving or discarding did, or why it failed. */
  notice: { text: string; error: boolean } | null;
  onCancel(): void;
  tab: ActivityTab;
  onTab(tab: ActivityTab): void;
  /** The Places tab's content, what its head says, and its action at the right of the tabs. */
  places: ReactNode;
  placesCount: string;
  placesAction: ReactNode;
  /** The Find tab's content, and what its head says. */
  find: ReactNode;
  findCount: string;
  /** The Count tab's content, and what its head says. */
  count: ReactNode;
  countSummary: string;
  /** The Objects tab's content, and what its head says. */
  objects: ReactNode;
  objectsCount: string;
}

/** The panel under the view: the staged operations, and the jobs that ran or run. */
export function ActivityPanel({ history, jobs, notice, onCancel, tab, onTab: setTab, places, placesCount, placesAction, find, findCount, count, countSummary, objects, objectsCount }: Props) {
  const tabs = useRef<Record<ActivityTab, HTMLButtonElement | null>>({ history: null, jobs: null, places: null, find: null, count: null, objects: null });
  const applied = history.filter((h) => h.applied).length;
  const running = jobs.filter((j) => j.outcome === null).length;
  const select = (next: ActivityTab) => {
    setTab(next);
    tabs.current[next]?.focus();
  };
  const tabProps = (id: ActivityTab) => ({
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
      const i = TABS.indexOf(id);
      const next = { ArrowLeft: TABS[(i + TABS.length - 1) % TABS.length], ArrowRight: TABS[(i + 1) % TABS.length], Home: TABS[0], End: TABS[TABS.length - 1] }[e.key];
      if (next) {
        e.preventDefault();
        select(next);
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
          <button {...tabProps('places')} title="Go to coordinates, the spawn, players and bookmarks; what the camera's chunk holds.  Ctrl+G">
            Places
          </button>
          <button {...tabProps('find')} title="Find blocks in the world by name and state, nearest first, each marked in the view.  Ctrl+F">
            Find
          </button>
          <button {...tabProps('count')} title="How many of each block the selection or the copy holds.">
            Count
          </button>
          <button {...tabProps('objects')} title="The block entities and entities of the selection: chests, signs, mobs. Click one to edit it with Inspect.">
            Objects
          </button>
        </div>
        <span className="history-count">
          {tab === 'places' ? (
            placesCount
          ) : tab === 'find' ? (
            findCount
          ) : tab === 'count' ? (
            countSummary
          ) : tab === 'objects' ? (
            objectsCount
          ) : tab === 'history' ? (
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
        {tab === 'places' && <span className="history-actions">{placesAction}</span>}
      </div>
      <div className="history-content" role="tabpanel" id={`activity-panel-${tab}`} aria-labelledby={`activity-tab-${tab}`}>
        {tab === 'history' ? <HistoryTable history={history} /> : tab === 'jobs' ? <JobsTable jobs={jobs} onCancel={onCancel} /> : tab === 'places' ? places : tab === 'find' ? find : tab === 'count' ? count : objects}
      </div>
    </section>
  );
}
