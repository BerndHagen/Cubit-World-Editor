import { useEffect, useRef, type KeyboardEvent } from 'react';

import type { LibraryEntry } from '../shared/api';
import { baseName, formatBytes, formatCount, formatRelative } from '../lib/format';
import { entryName, versionLabel, type Sort, type SortKey } from '../lib/library';
import { Icon } from './Icon';
import type { WorldPicture } from './useWorldPictures';
import { WorldIcon } from './WorldIcon';
import './WorldTable.css';

interface Props {
  entries: LibraryEntry[];
  selected: string | null;
  onSelect(folder: string): void;
  sort: Sort;
  onSort(key: SortKey): void;
  /** Opens a world, as a double-click or Enter on its row does. */
  onOpen(folder: string): void;
  picture(e: LibraryEntry): WorldPicture | undefined;
  want(e: LibraryEntry): void;
  /** A world's context menu. */
  onMenu(event: React.MouseEvent, e: LibraryEntry): void;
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
export function WorldTable({ entries, selected, onSelect, sort, onSort, onOpen, picture, want, onMenu }: Props) {
  const body = useRef<HTMLDivElement>(null);
  const index = entries.findIndex((e) => e.folder === selected);

  // Rows ask for their pictures as they come near the view.
  useEffect(() => {
    const box = body.current;
    if (!box) return;
    const byFolder = new Map(entries.map((e) => [e.folder, e]));
    const observer = new IntersectionObserver(
      (seen) => {
        for (const s of seen) {
          const e = s.isIntersecting ? byFolder.get((s.target as HTMLElement).dataset['world'] ?? '') : undefined;
          if (e) want(e);
        }
      },
      { root: box, rootMargin: '300px 0px' },
    );
    for (const row of box.querySelectorAll<HTMLElement>('[data-world]')) observer.observe(row);
    return () => observer.disconnect();
  }, [entries, want]);

  useEffect(() => {
    if (selected) document.getElementById(rowId(selected))?.scrollIntoView({ block: 'nearest' });
  }, [selected]);

  const onKeyDown = (event: KeyboardEvent) => {
    const last = entries.length - 1;
    if (event.key === 'Enter' && index >= 0) {
      event.preventDefault();
      if (entries[index]?.world) onOpen(entries[index].folder);
      return;
    }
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
        <span className="col-icon" role="columnheader" aria-label="Picture" />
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
        onContextMenu={(event) => {
          // The menu key on the list itself: the chosen world's commands.
          const e = entries.find((x) => x.folder === selected);
          if (event.target === event.currentTarget && e) onMenu(event, e);
        }}
      >
        {entries.map((e) => {
          const w = e.world;
          return (
            <div
              key={e.folder}
              id={rowId(e.folder)}
              data-world={e.folder}
              className="world-row"
              role="row"
              aria-selected={e.folder === selected}
              onMouseDown={() => onSelect(e.folder)}
              onContextMenu={(event) => {
                onSelect(e.folder);
                onMenu(event, e);
              }}
              onDoubleClick={() => w && onOpen(e.folder)}
            >
              <span className="col-icon" role="gridcell">
                {(() => {
                  const p = picture(e);
                  return p?.kind === 'done' ? <img className="world-row-picture" src={p.url} alt="" draggable={false} /> : <WorldIcon folder={e.folder} hasIcon={Boolean(w?.icon)} size={24} />;
                })()}
              </span>
              <span className="col-name" role="gridcell">
                <span className="world-name">{entryName(e)}</span>
                {w?.hardcore && <span className="badge danger">Hardcore</span>}
                {e.error && <span className="badge warning">Can't be read</span>}
                {(e.staged?.names.length ?? 0) > 0 && (
                  <span className="badge accent" title={`Edited in Cubit and not saved: ${e.staged!.names.join(', ')}`}>
                    {e.staged!.names.length} not saved
                  </span>
                )}
                {e.inUse && (
                  <span className="badge warning" title="Minecraft or a server has this world open">
                    Open in game
                  </span>
                )}
                {w && w.name !== baseName(e.folder) && <span className="world-folder">{baseName(e.folder)}</span>}
              </span>
              <span className="col-version" role="gridcell">{w ? (versionLabel(w) ?? '') : ''}</span>
              <span className="col-mode" role="gridcell">{w?.gameMode ?? ''}</span>
              <span className="col-played" role="gridcell" title={w?.lastPlayed ? new Date(w.lastPlayed).toLocaleString() : undefined}>
                {w?.lastPlayed ? formatRelative(w.lastPlayed) : ''}
              </span>
              <span className="col-size" role="gridcell">{w ? formatBytes(w.sizeBytes) : ''}</span>
              <span className="col-chunks" role="gridcell">{w ? formatCount(w.chunks) : ''}</span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
