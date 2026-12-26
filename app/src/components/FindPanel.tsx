import { openRow, rowKeys } from '../lib/keys';
import { useMemo, type RefObject } from 'react';

import { formatCount } from '../lib/format';
import type { Dimension, FindResult } from '../shared/api';
import './PlacesPanel.css';
import './FindPanel.css';

/** How many found blocks the list shows; the view marks fewer (see WorldView). */
export const FIND_LISTED = 1000;

/** Where a search looks. */
export type FindScope = 'dimension' | 'selection';

/** What the tab holds: what was asked, and what it found. */
export interface FindState {
  text: string;
  scope: FindScope;
  /** What the last search found, with the blocks it looked for as text, where, and in which dimension. */
  result: (FindResult & { blocks: string; scope: FindScope; dimension: Dimension }) | null;
}

interface Props {
  state: FindState;
  onText(text: string): void;
  onScope(scope: FindScope): void;
  onFind(): void;
  onClear(): void;
  /** Goes to look at a found block. */
  onGo(x: number, y: number, z: number): void;
  /** Where the camera is, for each block's distance. */
  here: [number, number, number] | null;
  /** What keeps the search from running that the user can mend (no block named, no selection to look in); null when nothing. */
  problem: string | null;
  /** The editor is open and no job runs. */
  ready: boolean;
  /** The field Ctrl+F focuses. */
  fieldRef: RefObject<HTMLInputElement | null>;
}

/** The Find tab: blocks of the world by name and state, nearest first, each to go to. */
export function FindPanel({ state, onText, onScope, onFind, onClear, onGo, here, problem, ready, fieldRef }: Props) {
  const r = state.result;
  const rows = useMemo(() => r?.found.slice(0, FIND_LISTED) ?? [], [r]);
  const distance = (x: number, y: number, z: number) => (here ? Math.round(Math.hypot(x + 0.5 - here[0], y + 0.5 - here[1], z + 0.5 - here[2])) : null);
  const where = r?.scope === 'selection' ? 'in the selection' : 'in this dimension';
  return (
    <div className="find">
      <div className="find-query" role="search" aria-label="Find blocks">
        <span className="places-label">Find</span>
        <input
          ref={fieldRef}
          className="mono"
          aria-label="Blocks to find"
          placeholder="diamond_ore, deepslate_diamond_ore"
          title="Blocks by name, each with the properties that must match, such as chest[type=left]; separated by commas"
          spellCheck={false}
          value={state.text}
          onChange={(e) => onText(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && ready && !problem && onFind()}
        />
        <select className="select" aria-label="Where to look" value={state.scope} onChange={(e) => onScope(e.target.value as FindScope)}>
          <option value="dimension">In this dimension</option>
          <option value="selection">In the selection</option>
        </select>
        <button className="button" disabled={!ready || problem !== null} title={problem ?? 'Enter'} onClick={onFind}>
          Find
        </button>
      </div>
      <p className={`find-status${problem || !r ? ' places-muted' : ''}`} role="status">
        {problem && (state.text.trim() || r)
          ? problem
          : r
          ? r.cancelled
            ? 'Cancelled.'
            : r.total === 0
              ? `No ${r.blocks} ${where}: ${formatCount(r.chunks)} chunks looked through.`
              : `${formatCount(r.total)} ${r.blocks} ${where}, in ${formatCount(r.chunks)} chunks looked through${r.total > rows.length ? `; the ${formatCount(rows.length)} nearest listed` : ''}, marked in the view.`
          : 'Looks through every chunk, unsaved edits included; the nearest are listed first.'}
        {r && !r.cancelled && !problem && (
          <button className="link-button find-clear" onClick={onClear}>
            Clear
          </button>
        )}
      </p>
      {rows.length > 0 && (
        <div className="places-list find-list" role="table" aria-label="Found blocks">
          <div className="places-row find-row places-header" role="row">
            <span role="columnheader">Block</span>
            <span role="columnheader">X Y Z</span>
            <span role="columnheader">Distance</span>
            <span role="columnheader" />
          </div>
          <div className="places-body" tabIndex={0} aria-label="Found blocks; the arrow keys choose one, Enter goes there" onKeyDown={rowKeys}>
            {rows.map((b) => {
              const d = distance(b.x, b.y, b.z);
              return (
                <div key={`${b.x} ${b.y} ${b.z}`} className="places-row find-row" role="row" data-row tabIndex={-1} onDoubleClick={openRow}>
                  <span role="cell" className="places-name mono" title={b.block}>
                    {b.block.replace(/^minecraft:/, '')}
                  </span>
                  <span role="cell" className="mono">
                    {b.x} {b.y} {b.z}
                  </span>
                  <span role="cell">{d === null ? '' : `${formatCount(d)} blocks`}</span>
                  <span role="cell" className="places-actions">
                    <button className="link-button" data-open tabIndex={-1} onClick={() => onGo(b.x, b.y, b.z)} aria-label={`Go to ${b.x} ${b.y} ${b.z}`}>
                      Go
                    </button>
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
