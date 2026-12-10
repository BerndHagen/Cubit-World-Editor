/**
 * Choosing an enchantment to add: those of the world's version that go on
 * the item first, then the rest, which commands can give and the game
 * keeps; each says its highest level and what it excludes of those the
 * stack has. Found by name or id; up and down move, Enter adds, Escape
 * cancels; focus stays inside while it is open. The item picker's dialog.
 */
import { useEffect, useMemo, useRef, useState } from 'react';

import { enchantmentText } from '../lib/worldData';
import type { EnchantmentTableEntry } from '../shared/api';
import { Icon } from './Icon';
import { NumberField } from './NumberField';
import './ItemPicker.css';
import './ItemDetailsEditor.css';

interface Props {
  item: string;
  itemName: string;
  /** An enchanted book holds any enchantment, to give. */
  book: boolean;
  enchantments: readonly EnchantmentTableEntry[];
  /** The ids the stack has: not offered again. */
  present: readonly string[];
  onPick(id: string, level: number): void;
  onCancel(): void;
}

const short = (id: string) => id.replace(/^minecraft:/, '');

export function EnchantmentPicker({ item, itemName, book, enchantments, present, onPick, onCancel }: Props) {
  const [query, setQuery] = useState('');
  const [chosen, setChosen] = useState<string | null>(null);
  const [level, setLevel] = useState(1);
  const dialog = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const table = useMemo(() => new Map(enchantments.map((e) => [e.id, e])), [enchantments]);

  // Those for the item first, by name; the stack's own left out.
  const groups = useMemo(() => {
    const words = query.trim().toLowerCase();
    const open = enchantments
      .filter((e) => !present.includes(e.id))
      .filter((e) => !words || `${e.name} ${short(e.id)}`.toLowerCase().includes(words))
      .sort((a, b) => a.name.localeCompare(b.name));
    const fits = (e: EnchantmentTableEntry) => book || e.items.includes(item);
    return { fitting: open.filter(fits), others: open.filter((e) => !fits(e)) };
  }, [enchantments, present, query, book, item]);
  const shown = [...groups.fitting, ...groups.others];
  const entry = chosen ? (table.get(chosen) ?? null) : null;
  const pick = (id: string) => {
    setChosen(id);
    // The game's highest level, as an enchanting table gives it.
    setLevel(table.get(id)?.maxLevel ?? 1);
  };

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    search.current?.focus();
    return () => before?.focus();
  }, []);

  useEffect(() => {
    if (!chosen) return;
    list.current?.querySelector<HTMLElement>(`[data-enchantment="${CSS.escape(chosen)}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [chosen]);

  const move = (by: number) => {
    if (shown.length === 0) return;
    const at = shown.findIndex((e) => e.id === chosen);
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
    } else if (e.key === 'Enter' && e.target === search.current) {
      e.preventDefault();
      const id = entry && shown.some((x) => x.id === entry.id) ? entry.id : shown[0]?.id;
      if (id) onPick(id, id === chosen ? level : (table.get(id)?.maxLevel ?? 1));
    } else if (e.key === 'Tab' && dialog.current) {
      const focusable = [...dialog.current.querySelectorAll<HTMLElement>('input, button:not(:disabled), [tabindex="0"]')];
      const i = focusable.indexOf(document.activeElement as HTMLElement);
      e.preventDefault();
      focusable[(i + (e.shiftKey ? focusable.length - 1 : 1)) % focusable.length]?.focus();
    }
  };

  const row = (e: EnchantmentTableEntry) => {
    const clash = e.exclusive.filter((x) => present.includes(x));
    return (
      <div
        key={e.id}
        data-enchantment={e.id}
        role="option"
        aria-selected={e.id === chosen}
        className={`item-picker-row enchantment-picker-row${e.id === chosen ? ' chosen' : ''}`}
        onClick={() => pick(e.id)}
        onDoubleClick={() => onPick(e.id, e.maxLevel)}
      >
        <span className="item-picker-name">{e.name}</span>
        <span className="item-picker-id mono">{short(e.id)}</span>
        <span className="item-picker-stack">{e.maxLevel === 1 ? 'one level' : `up to ${enchantmentText(e.id, e.maxLevel, table).replace(`${e.name} `, '')}`}</span>
        <span className="enchantment-picker-note">{clash.length ? `excludes ${clash.map((x) => table.get(x)?.name ?? x).join(', ')}` : ''}</span>
      </div>
    );
  };

  return (
    <div className="item-picker-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onCancel()}>
      <div ref={dialog} className="item-picker" role="dialog" aria-modal="true" aria-labelledby="enchantment-picker-title" onKeyDown={onKey}>
        <h2 id="enchantment-picker-title">{book ? `An enchantment for the book to give` : `Enchant ${itemName}`}</h2>
        <label className="field item-picker-search">
          <Icon name="search" />
          <input
            ref={search}
            value={query}
            placeholder="Find an enchantment by name or id"
            aria-label="Find an enchantment"
            aria-controls="enchantment-picker-list"
            spellCheck={false}
            onChange={(e) => setQuery(e.target.value)}
          />
          <span className="item-picker-count">{shown.length} to add</span>
        </label>
        <div ref={list} id="enchantment-picker-list" className="item-picker-list" role="listbox" aria-label="Enchantments" tabIndex={0}>
          {shown.length === 0 ? (
            <p className="item-picker-none">{query.trim() ? `No enchantment's name or id has "${query.trim()}" in it.` : 'The stack has every enchantment there is.'}</p>
          ) : (
            <>
              {groups.fitting.length > 0 && (
                <div role="group" aria-label={book ? 'Every enchantment' : `For ${itemName}`}>
                  <div className="enchantment-picker-group">{book ? 'Every enchantment' : `For ${itemName}`}</div>
                  {groups.fitting.map(row)}
                </div>
              )}
              {groups.others.length > 0 && (
                <div role="group" aria-label="Others, as commands give them">
                  <div className="enchantment-picker-group">Others: the game does not put them on {itemName}, but commands can, and it keeps them</div>
                  {groups.others.map(row)}
                </div>
              )}
            </>
          )}
        </div>
        <div className="item-picker-foot">
          <span className="item-picker-chosen">{entry ? entry.name : 'Choose an enchantment'}</span>
          <label className="item-picker-amount">
            Level
            <NumberField label="Level" value={level} min={1} max={255} onCommit={setLevel} />
            <span className="item-picker-of">{entry ? `the game gives up to ${entry.maxLevel}` : '1 to 255'}</span>
          </label>
          <button className="button" onClick={onCancel}>
            Cancel
          </button>
          <button className="button primary" disabled={!entry} onClick={() => entry && onPick(entry.id, level)}>
            Add
          </button>
        </div>
      </div>
    </div>
  );
}
