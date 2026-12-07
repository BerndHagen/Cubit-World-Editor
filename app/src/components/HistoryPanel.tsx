import { formatCount } from '../lib/format';
import type { HistoryEntry } from '../shared/api';
import './HistoryPanel.css';

interface Props {
  history: HistoryEntry[];
  /** What saving or discarding did, or why it failed. */
  notice: { text: string; error: boolean } | null;
}

/** The staged operations, oldest first; undone ones wait, dimmed, to be redone. */
export function HistoryPanel({ history, notice }: Props) {
  const applied = history.filter((h) => h.applied).length;
  return (
    <section className="history-panel" aria-label="History">
      <div className="history-tabs">
        <span className="history-tab">History</span>
        <span className="history-count">
          {applied === 0 ? 'Nothing staged' : `${applied} staged`}
          {history.length > applied && `, ${history.length - applied} undone`}
        </span>
        {notice && (
          <span className={`history-notice${notice.error ? ' error' : ''}`} role={notice.error ? 'alert' : 'status'} title={notice.text}>
            {notice.text}
          </span>
        )}
      </div>
      <div className="history-table" role="table" aria-label="Staged operations">
        <div className="history-row history-header" role="row">
          <span role="columnheader">#</span>
          <span role="columnheader">Operation</span>
          <span role="columnheader" className="num">
            Blocks
          </span>
          <span role="columnheader" className="num">
            Chunks
          </span>
          <span role="columnheader" className="num">
            Time
          </span>
        </div>
        <div className="history-body">
          {history.length === 0 ? (
            <p className="history-empty">Operations you apply appear here. They stay staged until you save, and each can be undone.</p>
          ) : (
            [...history.entries()].reverse().map(([i, h]) => (
              <div key={i} className={`history-row${h.applied ? '' : ' undone'}`} role="row" aria-label={h.applied ? undefined : `${h.name}, undone`}>
                <span role="cell" className="mono">
                  {i + 1}
                </span>
                <span role="cell" className="history-name" title={h.name}>
                  {h.name}
                  {!h.applied && <span className="history-undone">undone</span>}
                </span>
                <span role="cell" className="mono num">
                  {formatCount(h.blocks)}
                </span>
                <span role="cell" className="mono num">
                  {formatCount(h.chunks)}
                </span>
                <span role="cell" className="mono num">
                  {formatCount(h.millis)} ms
                </span>
              </div>
            ))
          )}
        </div>
      </div>
    </section>
  );
}
