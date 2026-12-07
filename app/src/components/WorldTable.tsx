import { useEffect, useRef, type KeyboardEvent } from 'react';

import type { LibraryEntry } from '../shared/api';
import { baseName, formatBytes, formatCount, formatRelative } from '../lib/format';
import { entryName, type Sort, type SortKey } from '../lib/library';
import { Icon } from './Icon';
import { WorldIcon } from './WorldIcon';
import './WorldTable.css';

interface Props {
  entries: LibraryEntry[];
  selected: string | null;
  onSelect(folder: string): void;
  sort: Sort;
  onSort(key: SortKey): void;
}

const COLUMNS: { key: SortKey | null; label: string; className: string }[] = [
  { key: 'name', label: 'Name', className: 'col-name' },
  { key: 'version', label: 'Version', className: 'col-version' },
  { key: null, label: 'Mode', className: 'col-mode' },
  { key: 'lastPlayed', label: 'Last played', className: 'col-played' },
  { key: 'size', label: 'Size', className: 'col-size' },
  { key: 'chunks', label: 'Chunks', className: 'col-chunks' },
];

const rowId = (folder: string) => `world-${encodeURIComponent(folder)}`;

/**
 * The world list. It is one focus stop: arrow keys, Home and End move the
 * selection, and the selected row is announced through aria-activedescendant.
 */
export function WorldTable({ entries, selected, onSelect, sort, onSort }: Props) {
  const body = useRef<HTMLDivElement>(null);
  const index = entries.findIndex((e) => e.folder === selected);

  useEffect(() => {
    if (selected) document.getElementById(rowId(selected))?.scrollIntoView({ block: 'nearest' });
  }, [selected]);

  const onKeyDown = (event: KeyboardEvent) => {
    const last = entries.length - 1;
    const next = {
      ArrowDown: Math.min(index + 1, last),
      ArrowUp: Math.max(index - 1, 0),
      Home: 0,
      End: last,
      PageDown: Math.min(index + 10, last),
      PageUp: Math.max(index - 10, 0),
    }[event.key];
    if (next === undefined || last < 0) return;
    event.preventDefault();
    const entry = entries[next];
    if (entry) onSelect(entry.folder);
  };

  return (
    <div className="world-table" role="grid" aria-label="Worlds" aria-rowcount={entries.length + 1}>
      <div className="world-row world-head" role="row">
        <span className="col-icon" role="columnheader" aria-label="Icon" />
        {COLUMNS.map((c) => {
          const active = c.key !== null && sort.key === c.key;
          return (
            <span
              key={c.label}
              className={c.className}
              role="columnheader"
              aria-sort={active ? (sort.direction === 'asc' ? 'ascending' : 'descending') : 'none'}
            >
              {c.key ? (
                <button className={`world-sort ${active ? 'active' : ''}`} onClick={() => c.key && onSort(c.key)}>
                  {c.label}
                  {active && <Icon name={sort.direction === 'asc' ? 'arrowUp' : 'arrowDown'} size={12} />}
                </button>
              ) : (
                c.label
              )}
            </span>
          );
        })}
      </div>
      <div
        ref={body}
        className="world-body"
        tabIndex={0}
        role="rowgroup"
        aria-activedescendant={selected ? rowId(selected) : undefined}
        onKeyDown={onKeyDown}
      >
        {entries.map((e) => {
          const w = e.world;
          return (
            <div
              key={e.folder}
              id={rowId(e.folder)}
              className="world-row"
              role="row"
              aria-selected={e.folder === selected}
              onMouseDown={() => onSelect(e.folder)}
            >
              <span className="col-icon" role="gridcell">
                <WorldIcon folder={e.folder} hasIcon={Boolean(w?.icon)} size={24} />
              </span>
              <span className="col-name" role="gridcell">
                <span className="world-name">{entryName(e)}</span>
                {w?.hardcore && <span className="badge danger">Hardcore</span>}
                {e.error && <span className="badge warning">Can't be read</span>}
                {e.inUse && (
                  <span className="badge warning" title="Minecraft or a server has this world open">
                    Open in game
                  </span>
                )}
                {w && w.name !== baseName(e.folder) && <span className="world-folder">{baseName(e.folder)}</span>}
              </span>
              <span className="col-version mono" role="gridcell">{w?.version ?? ''}</span>
              <span className="col-mode" role="gridcell">{w?.gameMode ?? ''}</span>
              <span className="col-played" role="gridcell" title={w?.lastPlayed ? new Date(w.lastPlayed).toLocaleString() : undefined}>
                {w?.lastPlayed ? formatRelative(w.lastPlayed) : ''}
              </span>
              <span className="col-size mono" role="gridcell">{w ? formatBytes(w.sizeBytes) : ''}</span>
              <span className="col-chunks mono" role="gridcell">{w ? formatCount(w.chunks) : ''}</span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
