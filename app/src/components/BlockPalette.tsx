import { useEffect, useId, useMemo, useRef, useState } from 'react';

import { formatCount } from '../lib/format';
import { ALL, categories, search } from '../lib/palette';
import type { PaletteEntry, PaletteTab } from '../shared/api';
import type { IconSheet } from '../view/icons';
import './BlockPalette.css';

/** Icons show at this size, in CSS pixels. */
const ICON = 30;
const COLUMNS = 8;

interface Props {
  entries: PaletteEntry[];
  /** The game's creative inventory tabs, which order the blocks and are the categories. */
  tabs: PaletteTab[];
  sheet: IconSheet | null;
  /** The game version the blocks are from. */
  version: string | null;
  recent: string[];
  /** The block the active pattern row holds, to mark in the grid. */
  current: string;
  onPick(id: string): void;
}

const short = (id: string) => id.replace(/^minecraft:/, '');
const CATEGORY_KEY = 'cubit.paletteCategory';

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
 * Every block of the world's version in the order of the game's creative
 * inventory, by its tabs, searchable by name or #tag, with the last ones
 * used. The grid is one tab stop: arrow keys move, Enter or Space picks.
 */
export function BlockPalette({ entries, tabs, sheet, version, recent, current, onPick }: Props) {
  const [query, setQuery] = useState('');
  const [categoryId, setCategoryId] = useState(() => localStorage.getItem(CATEGORY_KEY) ?? ALL);
  const [active, setActive] = useState(0);
  const grid = useRef<HTMLDivElement>(null);
  // Ids of its own: the inspector's palette and Chunk data's may be on the page at once.
  const uid = useId();
  const all = useMemo(() => categories(entries, tabs), [entries, tabs]);
  // A tab the world's version lacks falls back to every block.
  const category = all.find((c) => c.id === categoryId) ?? all[0]!;
  const shown = useMemo(() => search(entries, category, query).map((i) => entries[i]!), [entries, category, query]);
  const elsewhere = shown.length === 0 && query.trim() !== '' && category.id !== ALL ? search(entries, all[0]!, query).length : 0;
  const choose = (id: string) => {
    setCategoryId(id);
    localStorage.setItem(CATEGORY_KEY, id);
  };
  useEffect(() => setActive(0), [query, category.id]);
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

  /** From the search: up and down choose among what it found, Enter takes it, Escape clears it. Left and right stay the text's. */
  const onSearchKey = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') onKey(e);
    else if (e.key === 'Enter' && query.trim()) onKey(e);
    else if (e.key === 'Escape' && query) {
      e.preventDefault();
      setQuery('');
    }
  };

  return (
    <section className="palette" aria-labelledby={`${uid}-palette-title`}>
      <div className="edit-section-head">
        <h3 id={`${uid}-palette-title`}>Blocks</h3>
        <span className="palette-count">
          {category.id !== ALL || query.trim() ? `${formatCount(shown.length)} of ` : ''}
          {formatCount(entries.length)}
          {version && ` in ${version}`}
        </span>
      </div>
      <div className="palette-filters">
        <label className="field palette-search">
          <input value={query} placeholder="Search, or #tag" aria-label="Search blocks" title="Part of a name, such as stone brick, or of a tag after #, such as #logs" spellCheck={false} onChange={(e) => setQuery(e.target.value)} onKeyDown={onSearchKey} />
        </label>
        <select className="select palette-category" aria-label="Category" title={`${category.name}: ${formatCount(category.blocks.length)} blocks`} value={category.id} onChange={(e) => choose(e.target.value)}>
          {all.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
      </div>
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
        aria-activedescendant={shown[active] ? `${uid}-palette-${active}` : undefined}
        onKeyDown={onKey}
      >
        {shown.map((e, i) => (
          <div
            key={e.id}
            id={`${uid}-palette-${i}`}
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
        {shown.length === 0 && (
          <p className="palette-empty">
            {query.trim().startsWith('#') ? 'No block here has such a tag.' : 'No block here is called that.'}
            {elsewhere > 0 && (
              <>
                {' '}
                <button className="link-button" onClick={() => choose(ALL)}>
                  {elsewhere === 1 ? 'One' : formatCount(elsewhere)} in All blocks
                </button>
              </>
            )}
          </p>
        )}
      </div>
      <p className="palette-footer mono" aria-live="polite">
        {shown[active] ? short(shown[active].id) : ''}
      </p>
    </section>
  );
}
