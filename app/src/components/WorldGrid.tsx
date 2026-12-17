import { useEffect, useRef, type KeyboardEvent } from 'react';

import { baseName, formatBytes, formatRelative } from '../lib/format';
import { entryName, versionLabel } from '../lib/library';
import type { LibraryEntry } from '../shared/api';
import { Icon } from './Icon';
import type { WorldPicture } from './useWorldPictures';
import { WorldIcon } from './WorldIcon';
import './WorldGrid.css';

interface Props {
  entries: LibraryEntry[];
  selected: string | null;
  onSelect(folder: string): void;
  /** Opens a world, as a double-click or Enter on its card does. */
  onOpen(folder: string): void;
  onAdd(): void;
  picture(e: LibraryEntry): WorldPicture | undefined;
  want(e: LibraryEntry): void;
  /** The folder a world is in, as its tab names it. */
  sourceLabel(e: LibraryEntry): string;
  /** A world's context menu. */
  onMenu(event: React.MouseEvent, e: LibraryEntry): void;
}

const cardId = (folder: string) => `world-card-${encodeURIComponent(folder)}`;

/**
 * The worlds as pictures of themselves from their spawn, with what tells
 * them apart: name, version, game mode, when played, folder, size, and
 * edits not saved. One focus stop: arrow keys move the selection through
 * the grid, Enter opens the world. The grid ends with a tile to add worlds,
 * which also takes drops.
 */
export function WorldGrid({ entries, selected, onSelect, onOpen, onAdd, picture, want, sourceLabel, onMenu }: Props) {
  const grid = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (selected) document.getElementById(cardId(selected))?.scrollIntoView({ block: 'nearest' });
  }, [selected]);

  // Cards ask for their pictures as they come near the view.
  useEffect(() => {
    const box = grid.current;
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
    for (const card of box.querySelectorAll<HTMLElement>('[data-world]')) observer.observe(card);
    return () => observer.disconnect();
  }, [entries, want]);

  const onKeyDown = (event: KeyboardEvent) => {
    if (entries.length === 0) return;
    const i = Math.max(0, entries.findIndex((e) => e.folder === selected));
    if (event.key === 'Enter') {
      event.preventDefault();
      const e = entries[i];
      if (e?.world) onOpen(e.folder);
      return;
    }
    const columns = Math.max(1, getComputedStyle(grid.current!).gridTemplateColumns.split(' ').length);
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns, ArrowDown: columns, Home: -i, End: entries.length - 1 - i }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    const next = entries[Math.min(entries.length - 1, Math.max(0, i + step))];
    if (next) onSelect(next.folder);
  };

  return (
    <div
      ref={grid}
      className="world-grid"
      role="listbox"
      aria-label="Worlds"
      tabIndex={0}
      aria-activedescendant={selected ? cardId(selected) : undefined}
      onKeyDown={onKeyDown}
      onContextMenu={(event) => {
        // The menu key on the list itself: the chosen world's commands.
        const e = entries.find((x) => x.folder === selected);
        if (event.target === event.currentTarget && e) onMenu(event, e);
      }}
    >
      {entries.map((e) => {
        const w = e.world;
        const p = picture(e);
        const staged = e.staged?.names.length ?? 0;
        return (
          <div
            key={e.folder}
            id={cardId(e.folder)}
            data-world={e.folder}
            className={`world-card${e.folder === selected ? ' selected' : ''}`}
            role="option"
            aria-selected={e.folder === selected}
            onMouseDown={() => onSelect(e.folder)}
            onContextMenu={(event) => {
              onSelect(e.folder);
              onMenu(event, e);
            }}
            onDoubleClick={() => w && onOpen(e.folder)}
          >
            <div className="world-card-picture" aria-busy={p?.kind === 'drawing' || p?.kind === 'waiting'}>
              {p?.kind === 'done' ? (
                <img src={p.url} alt="" draggable={false} />
              ) : p?.kind === 'none' || !w ? (
                <div className="world-card-fallback" title={p?.kind === 'none' ? p.reason : undefined}>
                  <WorldIcon folder={e.folder} hasIcon={Boolean(w?.icon)} size={40} />
                  <span>{w ? 'No picture of this world' : 'This world cannot be read'}</span>
                </div>
              ) : (
                <div className="picture-loading">Drawing the view from the spawn…</div>
              )}
              <div className="world-card-badges">
                {staged > 0 && (
                  <span className="badge accent" title={`Edited in Cubit and not saved: ${e.staged!.names.join(', ')}`}>
                    {staged} not saved
                  </span>
                )}
                {e.inUse && (
                  <span className="badge warning" title="Minecraft or a server has this world open">
                    Open in game
                  </span>
                )}
                {w?.hardcore && <span className="badge danger">Hardcore</span>}
                {e.error && <span className="badge danger">Can't be read</span>}
              </div>
            </div>
            <div className="world-card-text">
              <div className="world-card-name" title={entryName(e)}>
                {entryName(e)}
              </div>
              <div className="world-card-line">
                <span>{w ? [versionLabel(w) ?? 'Unknown version', w.gameMode].filter(Boolean).join(' · ') : 'Unknown world'}</span>
                <span title={w?.lastPlayed ? new Date(w.lastPlayed).toLocaleString() : undefined}>{w?.lastPlayed ? formatRelative(w.lastPlayed) : ''}</span>
              </div>
              <div className="world-card-line">
                <span className="world-card-where" title={e.folder}>
                  {w && w.name !== baseName(e.folder) ? (
                    <>
                      <span className="mono">{baseName(e.folder)}</span> ·{' '}
                    </>
                  ) : null}
                  {sourceLabel(e)}
                </span>
                <span>{w ? formatBytes(w.sizeBytes) : ''}</span>
              </div>
            </div>
          </div>
        );
      })}
      <div className="world-add-tile">
        <span className="world-add-plus">
          <Icon name="plus" size={18} />
        </span>
        <strong>Add a world</strong>
        <span>Drop a world folder, a folder of worlds or a server folder anywhere on the window, or</span>
        <button className="button" onClick={onAdd}>
          Browse…
        </button>
      </div>
    </div>
  );
}
