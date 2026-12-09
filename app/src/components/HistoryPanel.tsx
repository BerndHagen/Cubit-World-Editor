import { formatCount } from '../lib/format';
import type { HistoryEntry } from '../shared/api';
import './HistoryPanel.css';

/** The staged operations, newest first; undone ones wait, dimmed, to be redone. */
export function HistoryTable({ history }: { history: HistoryEntry[] }) {
  return (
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
          <p className="history-empty">No operations yet.</p>
        ) : (
          [...history.entries()].reverse().map(([i, h]) => (
            <div key={i} className={`history-row${h.applied ? '' : ' undone'}`} role="row" aria-label={h.applied ? undefined : `${h.name}, undone`}>
              <span role="cell">
                {i + 1}
              </span>
              <span role="cell" className="history-name" title={h.name}>
                {h.name}
                {!h.applied && <span className="history-undone">undone</span>}
              </span>
              <span role="cell" className="num" title={h.biomes > 0 ? `${formatCount(h.biomes)} biome cells or columns` : undefined}>
                {h.blocks === 0 && h.biomes > 0 ? `${formatCount(h.biomes)} biome` : formatCount(h.blocks)}
              </span>
              <span role="cell" className="num">
                {formatCount(h.chunks)}
              </span>
              <span role="cell" className="num">
                {formatCount(h.millis)} ms
              </span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
