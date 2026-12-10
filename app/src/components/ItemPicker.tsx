/**
 * Choosing an item for a slot: every item of the world's version, found by
 * name or id, each with its picture and how many a stack holds; then how
 * many. Up and down move through the list, Enter puts the item in, Escape
 * cancels; focus stays inside while it is open.
 */
import { useEffect, useMemo, useRef, useState } from 'react';

import type { ItemTableEntry } from '../shared/api';
import type { IconSheet } from '../view/icons';
import { BlockIcon } from './BlockPalette';
import { Icon } from './Icon';
import { NumberField } from './NumberField';
import './ItemPicker.css';

interface Props {
  /** Such as "Hotbar slot 3". */
  slot: string;
  items: readonly ItemTableEntry[];
  icons: IconSheet | null;
  /** The item and count to start from: the slot's, when replacing. */
  start?: { id: string; count: number } | undefined;
  onPick(id: string, count: number): void;
  onCancel(): void;
}

const short = (id: string) => id.replace(/^minecraft:/, '');

export function ItemPicker({ slot, items, icons, start, onPick, onCancel }: Props) {
  const [query, setQuery] = useState('');
  const [chosen, setChosen] = useState<string | null>(start?.id ?? null);
  const [count, setCount] = useState(start?.count ?? 1);
  const dialog = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const shown = useMemo(() => {
    const words = query.trim().toLowerCase();
    if (!words) return items;
    return items.filter((i) => `${i.name} ${short(i.id)}`.toLowerCase().includes(words));
  }, [items, query]);
  const item = items.find((i) => i.id === chosen) ?? null;
  const most = item?.maxStack ?? 64;
  const pick = (id: string) => {
    setChosen(id);
    const max = items.find((i) => i.id === id)?.maxStack ?? 64;
    setCount((c) => Math.min(Math.max(1, c), max));
  };

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    search.current?.focus();
    return () => before?.focus();
  }, []);

  // The chosen row in sight as the keys move it.
  useEffect(() => {
    if (!chosen) return;
    list.current?.querySelector<HTMLElement>(`[data-item="${CSS.escape(chosen)}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [chosen]);

  const move = (by: number) => {
    if (shown.length === 0) return;
    const at = shown.findIndex((i) => i.id === chosen);
    const next = at < 0 ? (by > 0 ? 0 : shown.length - 1) : Math.max(0, Math.min(shown.length - 1, at + by));
    pick(shown[next]!.id);
  };

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onCancel();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      move(e.key === 'ArrowDown' ? 1 : -1);
    } else if (e.key === 'Enter' && (e.target as HTMLElement).tagName === 'INPUT' && e.target === search.current) {
      e.preventDefault();
      const id = item && shown.some((i) => i.id === item.id) ? item.id : shown[0]?.id;
      if (id) onPick(id, Math.min(count, items.find((i) => i.id === id)?.maxStack ?? 1));
    } else if (e.key === 'Tab' && dialog.current) {
      // Focus stays in the dialog.
      const focusable = [...dialog.current.querySelectorAll<HTMLElement>('input, button:not(:disabled), [tabindex="0"]')];
      const i = focusable.indexOf(document.activeElement as HTMLElement);
      e.preventDefault();
      focusable[(i + (e.shiftKey ? focusable.length - 1 : 1)) % focusable.length]?.focus();
    }
  };

  return (
    <div className="item-picker-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onCancel()}>
      <div ref={dialog} className="item-picker" role="dialog" aria-modal="true" aria-labelledby="item-picker-title" onKeyDown={onKey}>
        <h2 id="item-picker-title">Put an item in {slot}</h2>
        <label className="field item-picker-search">
          <Icon name="search" />
          <input
            ref={search}
            value={query}
            placeholder="Find an item by name or id"
            aria-label="Find an item"
            aria-controls="item-picker-list"
            spellCheck={false}
            onChange={(e) => setQuery(e.target.value)}
          />
          <span className="item-picker-count">{shown.length === items.length ? `${items.length} items` : `${shown.length} of ${items.length}`}</span>
        </label>
        <div ref={list} id="item-picker-list" className="item-picker-list" role="listbox" aria-label="Items" tabIndex={0}>
          {shown.length === 0 ? (
            <p className="item-picker-none">No item's name or id has "{query.trim()}" in it.</p>
          ) : (
            shown.map((i) => (
              <div
                key={i.id}
                data-item={i.id}
                role="option"
                aria-selected={i.id === chosen}
                className={`item-picker-row${i.id === chosen ? ' chosen' : ''}`}
                onClick={() => pick(i.id)}
                onDoubleClick={() => onPick(i.id, Math.min(count, i.maxStack))}
              >
                <BlockIcon id={i.id} sheet={icons} size={24} />
                <span className="item-picker-name">{i.name || short(i.id)}</span>
                <span className="item-picker-id mono">{short(i.id)}</span>
                <span className="item-picker-stack">{i.maxStack === 1 ? 'does not stack' : `stacks to ${i.maxStack}`}</span>
              </div>
            ))
          )}
        </div>
        <div className="item-picker-foot">
          <span className="item-picker-chosen">{item ? item.name || short(item.id) : 'Choose an item'}</span>
          <label className="item-picker-amount">
            Count
            <NumberField label="Count" value={count} min={1} max={most} onCommit={setCount} />
            <span className="item-picker-of">of {most}</span>
          </label>
          <button className="button" onClick={onCancel}>
            Cancel
          </button>
          <button className="button primary" disabled={!item} onClick={() => item && onPick(item.id, Math.min(count, item.maxStack))}>
            Put in
          </button>
        </div>
      </div>
    </div>
  );
}
