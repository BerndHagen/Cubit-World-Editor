import { useEffect, useMemo, useRef, useState } from 'react';

import { formatCount } from '../lib/format';
import type { PaletteEntry } from '../shared/api';
import type { IconSheet } from '../view/icons';
import './BlockPalette.css';

/** Icons show at this size, in CSS pixels. */
const ICON = 30;
const COLUMNS = 8;

interface Props {
  entries: PaletteEntry[];
  sheet: IconSheet | null;
  /** The game version the blocks are from. */
  version: string | null;
  recent: string[];
  /** The block the active pattern row holds, to mark in the grid. */
  current: string;
  onPick(id: string): void;
}

const short = (id: string) => id.replace(/^minecraft:/, '');

/** A block's icon from the sprite sheet at `size` CSS pixels, or a quiet tile where it has none. */
export function BlockIcon({ id, sheet, size = ICON }: { id: string; sheet: IconSheet | null; size?: number }) {
  const i = sheet?.index.get(id);
  if (!sheet || i === undefined) return <span className="block-icon empty" aria-hidden="true" />;
  return (
    <span
      className="block-icon"
      aria-hidden="true"
      style={{
        width: size,
        height: size,
        backgroundImage: `url(${sheet.url})`,
        backgroundSize: `${sheet.columns * size}px ${sheet.rows * size}px`,
        backgroundPosition: `${-(i % sheet.columns) * size}px ${-Math.floor(i / sheet.columns) * size}px`,
      }}
    />
  );
}

/**
 * Every block of the world's version, searchable, with the last ones used.
 * The grid is one tab stop: arrow keys move, Enter or Space picks.
 */
export function BlockPalette({ entries, sheet, version, recent, current, onPick }: Props) {
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const grid = useRef<HTMLDivElement>(null);
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase().replace(/^minecraft:/, '').replace(/\s+/g, '_');
    return q ? entries.filter((e) => short(e.id).includes(q)) : entries;
  }, [entries, query]);
  useEffect(() => setActive(0), [query]);
  useEffect(() => {
    grid.current?.querySelector(`[data-index="${active}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [active]);
  const currentId = current.includes(':') ? current.replace(/\[.*$/, '') : `minecraft:${current.replace(/\[.*$/, '')}`;
  const known = new Set(entries.map((e) => e.id));
  const recentShown = recent.filter((id) => known.has(id));

  const onKey = (e: React.KeyboardEvent) => {
    const last = shown.length - 1;
    const move: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: COLUMNS, ArrowUp: -COLUMNS };
    if (e.key in move) setActive((a) => Math.max(0, Math.min(last, a + move[e.key]!)));
    else if (e.key === 'Home') setActive(0);
    else if (e.key === 'End') setActive(last);
    else if ((e.key === 'Enter' || e.key === ' ') && shown[active]) onPick(shown[active].id);
    else return;
    e.preventDefault();
  };

  return (
    <section className="palette" aria-labelledby="palette-title">
      <div className="edit-section-head">
        <h3 id="palette-title">Blocks</h3>
        <span className="palette-count">
          {formatCount(entries.length)}
          {version && ` in ${version}`}
        </span>
      </div>
      <label className="field palette-search">
        <input value={query} placeholder="Search blocks" aria-label="Search blocks" spellCheck={false} onChange={(e) => setQuery(e.target.value)} />
      </label>
      {recentShown.length > 0 && !query && (
        <div className="palette-recent" role="group" aria-label="Recently used">
          {recentShown.map((id) => (
            <button key={id} className="palette-cell" title={short(id)} aria-label={short(id)} onClick={() => onPick(id)}>
              <BlockIcon id={id} sheet={sheet} />
            </button>
          ))}
        </div>
      )}
      <div
        ref={grid}
        className="palette-grid"
        role="listbox"
        aria-label="Blocks"
        tabIndex={0}
        aria-activedescendant={shown[active] ? `palette-${active}` : undefined}
        onKeyDown={onKey}
      >
        {shown.map((e, i) => (
          <div
            key={e.id}
            id={`palette-${i}`}
            data-index={i}
            role="option"
            aria-selected={e.id === currentId}
            title={short(e.id)}
            className={`palette-cell${i === active ? ' active' : ''}${e.id === currentId ? ' current' : ''}`}
            onClick={() => {
              setActive(i);
              onPick(e.id);
            }}
          >
            <BlockIcon id={e.id} sheet={sheet} />
            <span className="palette-name">{short(e.id)}</span>
          </div>
        ))}
        {shown.length === 0 && <p className="palette-empty">No block is called that.</p>}
      </div>
      <p className="palette-footer mono" aria-live="polite">
        {shown[active] ? short(shown[active].id) : ''}
      </p>
    </section>
  );
}
