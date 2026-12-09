import { useEffect, useRef, useState } from 'react';

import { biomeId, biomeLabel, filterBiomes } from '../lib/biomes';
import './BiomePicker.css';

interface Props {
  /** The biomes of the world's version. */
  biomes: readonly string[];
  value: string;
  onChange(biome: string): void;
  /** Labels the search field and the list. */
  label: string;
}

/**
 * Chooses a biome: a search field over the version's biomes. Arrow keys
 * move through the matches, Enter takes one; a data pack's biome can be
 * typed as its id.
 */
export function BiomePicker({ biomes, value, onChange, label }: Props) {
  const [query, setQuery] = useState('');
  const matches = filterBiomes(biomes, query);
  const [active, setActive] = useState(0);
  const list = useRef<HTMLDivElement | null>(null);
  useEffect(() => setActive(0), [query]);
  useEffect(() => {
    const row = list.current?.querySelector<HTMLElement>(`[data-index="${active}"]`);
    row?.scrollIntoView({ block: 'nearest' });
  }, [active]);
  const choose = (b: string) => {
    onChange(b);
    setQuery('');
  };
  return (
    <div className="biome-picker">
      <input
        className="biome-search"
        aria-label={`Search ${label.toLowerCase()}`}
        placeholder={`Search, or type a data pack's id`}
        value={query}
        spellCheck={false}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'ArrowDown') {
            e.preventDefault();
            setActive((a) => Math.min(a + 1, matches.length - 1));
          } else if (e.key === 'ArrowUp') {
            e.preventDefault();
            setActive((a) => Math.max(a - 1, 0));
          } else if (e.key === 'Enter') {
            e.preventDefault();
            const pick = matches[active] ?? (query.includes(':') ? biomeId(query) : null);
            if (pick) choose(pick);
          }
        }}
      />
      <div ref={list} className="biome-list" role="listbox" aria-label={label}>
        {matches.length === 0 ? (
          <p className="biome-none">{query.includes(':') ? `Enter takes ${biomeId(query)}.` : 'No biome of this version matches.'}</p>
        ) : (
          matches.map((b, i) => (
            <div
              key={b}
              data-index={i}
              role="option"
              aria-selected={b === value}
              className={`biome-row${b === value ? ' selected' : ''}${i === active && query ? ' active' : ''}`}
              title={b}
              onClick={() => choose(b)}
            >
              {biomeLabel(b)}
            </div>
          ))
        )}
      </div>
    </div>
  );
}
