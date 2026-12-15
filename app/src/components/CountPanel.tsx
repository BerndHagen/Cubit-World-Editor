import { useMemo } from 'react';

import { byBlock, share } from '../lib/count';
import { formatCount } from '../lib/format';
import type { CountResult, Dimension } from '../shared/api';
import './PlacesPanel.css';
import './FindPanel.css';
import './CountPanel.css';

/** What a count counts: the selection in the world, or the copy. */
export type CountSource = 'selection' | 'copy';

/** What the tab holds: what to count, how to group it, and the last count. */
export interface CountState {
  source: CountSource;
  /** Each block once whatever its state (WorldEdit's `//distr` without `-d`), else each state. */
  byBlock: boolean;
  /** The last count, with what it counted (in words, such as "the selection, 31 x 32 x 31") and in which dimension. */
  result: (CountResult & { source: CountSource; what: string; dimension: Dimension | null }) | null;
}

interface Props {
  state: CountState;
  onSource(source: CountSource): void;
  onByBlock(byBlock: boolean): void;
  onCount(): void;
  onClear(): void;
  /** Looks for a block of the count in the Find tab. */
  onFind(block: string): void;
  /** What keeps the count from running that the user can mend (no selection, no copy); null when nothing. */
  problem: string | null;
  /** A copy is held, so it can be counted. */
  hasCopy: boolean;
  /** The editor is open and no job runs. */
  ready: boolean;
}

/** The Count tab: how many of each block the selection or the copy holds (WorldEdit's `//count`, `//distr`). */
export function CountPanel({ state, onSource, onByBlock, onCount, onClear, onFind, problem, hasCopy, ready }: Props) {
  const r = state.result;
  const rows = useMemo(() => (r ? (state.byBlock ? byBlock(r.counts) : r.counts) : []), [r, state.byBlock]);
  const blocks = r ? r.total - r.empty : 0;
  return (
    <div className="find">
      <div className="find-query count-query" role="search" aria-label="Count blocks">
        <span className="places-label">Count</span>
        <select className="select" aria-label="What to count" value={state.source} onChange={(e) => onSource(e.target.value as CountSource)}>
          <option value="selection">The selection</option>
          <option value="copy" disabled={!hasCopy}>
            The copy
          </option>
        </select>
        <select className="select" aria-label="Group by" value={state.byBlock ? 'block' : 'state'} onChange={(e) => onByBlock(e.target.value === 'block')}>
          <option value="block">By block</option>
          <option value="state">By state</option>
        </select>
        <button className="button" disabled={!ready || problem !== null} title={problem ?? undefined} onClick={onCount}>
          Count
        </button>
      </div>
      <p className={`find-status${problem || !r ? ' places-muted' : ''}`} role="status">
        {problem && !r
          ? problem
          : r
            ? r.cancelled
              ? 'Cancelled.'
              : `${formatCount(blocks)} blocks of ${formatCount(rows.length)} ${rows.length === 1 ? 'kind' : 'kinds'} in ${r.what}${r.empty > 0 ? `; ${formatCount(r.empty)} positions hold no block (outside the world's heights, in chunks not generated, or left out of the copy)` : ''}.`
            : 'Counts every block of the selection, unsaved edits included, or of the copy.'}
        {r && !r.cancelled && (
          <button className="link-button find-clear" onClick={onClear}>
            Clear
          </button>
        )}
      </p>
      {r && !r.cancelled && rows.length > 0 && (
        <div className="places-list find-list" role="table" aria-label="Block counts">
          <div className="places-row count-row places-header" role="row">
            <span role="columnheader">{state.byBlock ? 'Block' : 'State'}</span>
            <span role="columnheader" className="count-number">
              Count
            </span>
            <span role="columnheader" className="count-number">
              Share
            </span>
            <span role="columnheader" />
          </div>
          <div className="places-body">
            {rows.map((c) => (
              <div key={c.block} className="places-row count-row" role="row">
                <span role="cell" className="places-name mono" title={c.block}>
                  {c.block.replace(/^minecraft:/, '')}
                </span>
                <span role="cell" className="count-number mono">
                  {formatCount(c.count)}
                </span>
                <span role="cell" className="count-number mono">
                  {share(c.count, blocks)}
                </span>
                <span role="cell" className="places-actions">
                  {r.source === 'selection' && (
                    <button className="link-button" onClick={() => onFind(c.block)} aria-label={`Find ${c.block.replace(/^minecraft:/, '')}`}>
                      Find
                    </button>
                  )}
                </span>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
