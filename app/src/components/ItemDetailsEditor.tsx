/**
 * The extra data of the stack in a slot, to change: its name and lore,
 * each line with one colour and style, its enchantments (an enchanted
 * book's, the ones it gives), its durability and whether it breaks.
 * Rows of the slot card's grid. Each change goes to the page as the whole
 * new extra data; the page keeps only what differs from the world.
 */
import { useEffect, useId, useState, type CSSProperties } from 'react';

import { enchantmentText } from '../lib/worldData';
import type { EnchantmentTableEntry, ItemDetails, TextLine } from '../shared/api';
import { EnchantmentPicker } from './EnchantmentPicker';
import { Icon } from './Icon';
import { NumberField } from './NumberField';
import './ItemDetailsEditor.css';

/** The game's colours by name, with the colour it draws each in. */
export const TEXT_COLOURS: readonly [string, string, string][] = [
  ['black', 'Black', '#000000'],
  ['dark_blue', 'Dark blue', '#0000aa'],
  ['dark_green', 'Dark green', '#00aa00'],
  ['dark_aqua', 'Dark aqua', '#00aaaa'],
  ['dark_red', 'Dark red', '#aa0000'],
  ['dark_purple', 'Dark purple', '#aa00aa'],
  ['gold', 'Gold', '#ffaa00'],
  ['gray', 'Gray', '#aaaaaa'],
  ['dark_gray', 'Dark gray', '#555555'],
  ['blue', 'Blue', '#5555ff'],
  ['green', 'Green', '#55ff55'],
  ['aqua', 'Aqua', '#55ffff'],
  ['red', 'Red', '#ff5555'],
  ['light_purple', 'Light purple', '#ff55ff'],
  ['yellow', 'Yellow', '#ffff55'],
  ['white', 'White', '#ffffff'],
];

const colourOf = (c: string | null) => (c?.startsWith('#') ? c : (TEXT_COLOURS.find(([k]) => k === c)?.[2] ?? null));

const BOOK = 'minecraft:enchanted_book';

interface ColourProps {
  label: string;
  colour: string | null;
  /** The colour the game draws in when none is given. */
  ownColour: string;
  hex: boolean;
  onChoose(colour: string | null): void;
}

/**
 * A colour for a line: a swatch that opens the game's sixteen colours, its
 * own, and from 1.16 any colour by the system's chooser. The palette is a
 * popover: in the top layer, closed by Escape or a click elsewhere, placed
 * under its swatch by anchor positioning.
 */
function ColourButton({ label, colour, ownColour, hex, onChoose }: ColourProps) {
  const id = `colour-${useId().replace(/[^a-zA-Z0-9-]/g, '')}`;
  const named = TEXT_COLOURS.find(([k]) => k === colour)?.[1] ?? (colour ? colour : "game's own");
  const close = () => (document.getElementById(id) as (HTMLElement & { hidePopover?: () => void }) | null)?.hidePopover?.();
  const choose = (c: string | null) => {
    close();
    onChoose(c);
  };
  return (
    <>
      <button
        className="item-text-colour"
        aria-label={`${label}: colour, ${named}`}
        title={`Colour: ${named}`}
        popoverTarget={id}
        style={{ anchorName: `--${id}` } as CSSProperties}
      >
        <span className="item-text-swatch" style={{ background: colourOf(colour) ?? ownColour }} />
      </button>
      <div id={id} popover="auto" className="item-colours" role="dialog" aria-label={`${label}: colour`} style={{ positionAnchor: `--${id}` } as CSSProperties}>
        <button className={`item-colour own${colour === null ? ' on' : ''}`} aria-pressed={colour === null} onClick={() => choose(null)}>
          <span className="item-text-swatch" style={{ background: ownColour }} />
          Game's own
        </button>
        <div className="item-colour-grid">
          {TEXT_COLOURS.map(([k, name, c]) => (
            <button key={k} className={`item-colour${colour === k ? ' on' : ''}`} aria-label={name} aria-pressed={colour === k} title={name} onClick={() => choose(k)}>
              <span className="item-text-swatch" style={{ background: c }} />
            </button>
          ))}
        </div>
        {hex && (
          <label className="item-colour-any">
            <input type="color" aria-label={`${label}: any colour`} value={colourOf(colour) ?? '#ffffff'} onChange={(e) => choose(e.target.value.toLowerCase())} />
            Any colour{colour?.startsWith('#') ? `: ${colour}` : ''}
          </label>
        )}
      </div>
    </>
  );
}

interface LineProps {
  line: TextLine;
  label: string;
  placeholder: string;
  /** Colours by #rrggbb, which came with 1.16. */
  hex: boolean;
  /** The colour the game draws the line in when none is given, for the swatch. */
  ownColour: string;
  changed: boolean;
  /** Takes the keyboard when shown: a line just added. */
  autoFocus?: boolean;
  /** Text only, as Bedrock keeps it: no colour, bold or italic to choose. */
  plain: boolean;
  onCommit(line: TextLine): void;
}

/** A line of text with one colour, bold and italic: typed, committed on Enter or on leaving it; Escape puts it back. */
function TextLineField({ line, label, placeholder, hex, ownColour, changed, autoFocus, plain, onCommit }: LineProps) {
  const [text, setText] = useState(line.text);
  useEffect(() => setText(line.text), [line.text]);
  const commit = () => text !== line.text && onCommit({ ...line, text });
  return (
    <div className="item-text-line">
      <label className={`field item-text-input${changed ? ' world-data-changed-field' : ''}`}>
        <input
          aria-label={label}
          autoFocus={autoFocus}
          value={text}
          placeholder={placeholder}
          spellCheck={false}
          maxLength={1024}
          style={{ fontWeight: line.bold ? 700 : undefined, fontStyle: line.italic ? 'italic' : undefined }}
          onChange={(e) => setText(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === 'Enter') commit();
            if (e.key === 'Escape') setText(line.text);
          }}
        />
      </label>
      {!plain && <ColourButton label={label} colour={line.color} ownColour={ownColour} hex={hex} onChoose={(color) => onCommit({ ...line, text, color })} />}
      {!plain && <button className={`item-text-style${line.bold ? ' on' : ''}`} aria-pressed={line.bold} aria-label={`${label}: bold`} title="Bold" onClick={() => onCommit({ ...line, text, bold: !line.bold })}>
        B
      </button>}
      {!plain && <button className={`item-text-style italic${line.italic ? ' on' : ''}`} aria-pressed={line.italic} aria-label={`${label}: italic`} title="Italic: the game draws names and lore in italics unless told not to" onClick={() => onCommit({ ...line, text, italic: !line.italic })}>
        I
      </button>}
    </div>
  );
}

interface Props {
  id: string;
  /** As it will be, with the change waiting. */
  details: ItemDetails;
  /** As it was before the change waiting, to mark what changed. */
  base: ItemDetails;
  /** The item's own durability from the version's table; 0 when it does not wear. */
  maxDamage: number;
  itemName: string;
  enchantments: readonly EnchantmentTableEntry[] | null;
  hex: boolean;
  /**
   * A Bedrock stack: names and lore are plain text (the game keeps no style
   * with them and draws them upright), and it has no unbreakable flag.
   */
  bedrock?: boolean;
  onChange(next: ItemDetails): void;
}

export function ItemDetailsEditor({ id, details, base, maxDamage, itemName, enchantments, hex, bedrock = false, onChange }: Props) {
  const blank = (): TextLine => ({ text: '', color: null, bold: false, italic: !bedrock });
  const [picking, setPicking] = useState(false);
  // A lore line just added takes the keyboard.
  const [added, setAdded] = useState(false);
  const table = new Map((enchantments ?? []).map((e) => [e.id, e]));
  const book = id === BOOK;
  const set = (part: Partial<ItemDetails>) => onChange({ ...details, ...part });
  const most = details.maxDamage ?? maxDamage;
  const damage = details.damage ?? 0;
  const sameLine = (a: TextLine | null | undefined, b: TextLine | null | undefined) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

  // The name: a line the game draws over the item's own name; empty for none.
  const name = details.name ?? blank();
  const nameRow = (
    <>
      <span className="world-data-k">Name</span>
      <div className="world-data-stack">
        <div className="world-data-inline">
          <TextLineField
            line={name}
            label="Name"
            placeholder={itemName}
            hex={hex}
            plain={bedrock}
            ownColour="#ffffff"
            changed={!sameLine(details.name, base.name)}
            onCommit={(line) => set({ name: line.text ? line : null, nameRich: false })}
          />
          {details.name && (
            <button className="icon-button item-row-remove" aria-label="Take the name away" title="Take the name away: the item shows its own" onClick={() => set({ name: null, nameRich: false })}>
              <Icon name="close" size={12} />
            </button>
          )}
        </div>
        {details.nameRich && <span className="world-data-muted item-note">This name has more than one style or text that is not plain; its text is shown. A change writes one style for all of it.</span>}
      </div>
    </>
  );

  const loreRow = (
    <>
      <span className="world-data-k item-row-top">Lore</span>
      <div className="world-data-stack item-lines">
        {details.lore.map((line, i) => (
          <div key={i} className="world-data-inline">
            <TextLineField
              line={line}
              label={`Lore line ${i + 1}`}
              placeholder="A line under the name"
              hex={hex}
              plain={bedrock}
              ownColour="#aa00aa"
              changed={!sameLine(line, base.lore[i])}
              autoFocus={added && i === details.lore.length - 1}
              onCommit={(l) => set({ lore: details.lore.map((x, j) => (j === i ? l : x)), loreRich: false })}
            />
            <button className="icon-button item-row-remove" aria-label={`Take lore line ${i + 1} away`} title="Take this line away" onClick={() => set({ lore: details.lore.filter((_, j) => j !== i), loreRich: false })}>
              <Icon name="close" size={12} />
            </button>
          </div>
        ))}
        <div className="world-data-inline">
          <button className="button small" disabled={details.lore.length >= 256} onClick={() => {
              setAdded(true);
              set({ lore: [...details.lore, blank()], loreRich: false });
            }}>
            <Icon name="plus" size={12} />
            Add a line
          </button>
          {details.lore.length === 0 && <span className="world-data-muted">None</span>}
          {details.loreRich && <span className="world-data-muted item-note">Some lines have more than one style; their text is shown, and a change writes one style for each.</span>}
        </div>
      </div>
    </>
  );

  const ids = details.enchantments.map((e) => e.id);
  const changedEnchantments = JSON.stringify(details.enchantments) !== JSON.stringify(base.enchantments);
  const enchantmentRow = (
    <>
      <span className="world-data-k item-row-top">{book ? 'Gives' : 'Enchantments'}</span>
      <div className={`world-data-stack item-enchantments${changedEnchantments ? ' changed' : ''}`}>
        {details.enchantments.map((e, i) => {
          const info = table.get(e.id);
          const clash = info?.exclusive.filter((x) => ids.includes(x)) ?? [];
          // What the game would not give: not for this item, or with one it excludes. Commands can; the game keeps them.
          const notes = [
            !info ? 'not an enchantment of this version' : null,
            info && !book && !info.items.includes(id) ? `not for ${itemName}` : null,
            clash.length ? `excludes ${clash.map((x) => table.get(x)?.name ?? x).join(', ')}` : null,
            info && e.level > info.maxLevel ? `above the game's ${enchantmentText(e.id, info.maxLevel, table)}` : null,
          ].filter(Boolean);
          return (
            <div key={e.id} className="item-enchantment" data-enchantment={e.id}>
              <span className="item-enchantment-name" title={e.id}>
                {info?.name ?? e.id}
              </span>
              <NumberField
                label={`${info?.name ?? e.id} level`}
                value={e.level}
                min={1}
                max={255}
                onCommit={(level) => set({ enchantments: details.enchantments.map((x, j) => (j === i ? { ...x, level } : x)) })}
              />
              <span className="world-data-muted item-enchantment-max">{info ? `of ${info.maxLevel}` : ''}</span>
              <button className="icon-button item-row-remove" aria-label={`Take ${info?.name ?? e.id} away`} title="Take this enchantment away" onClick={() => set({ enchantments: details.enchantments.filter((_, j) => j !== i) })}>
                <Icon name="close" size={12} />
              </button>
              {notes.length > 0 && <span className="item-enchantment-note">{notes.join('; ')}</span>}
            </div>
          );
        })}
        <div className="world-data-inline">
          <button className="button small" disabled={!enchantments} onClick={() => setPicking(true)} title={enchantments ? 'Add an enchantment' : 'Reading the enchantments of this version'}>
            <Icon name="plus" size={12} />
            Add an enchantment
          </button>
          {details.enchantments.length === 0 && <span className="world-data-muted">None</span>}
          {details.enchantments.length > 0 && (
            <button className="link-button" onClick={() => set({ enchantments: [] })}>
              Take all away
            </button>
          )}
        </div>
      </div>
      {picking && enchantments && (
        <EnchantmentPicker
          item={id}
          itemName={itemName}
          book={book}
          enchantments={enchantments}
          present={ids}
          onCancel={() => setPicking(false)}
          onPick={(eid, level) => {
            setPicking(false);
            set({ enchantments: [...details.enchantments, { id: eid, level }] });
          }}
        />
      )}
    </>
  );

  const left = Math.max(0, most - damage);
  const durabilityRow =
    most > 0 ? (
      <>
        <span className="world-data-k">Durability</span>
        <div className="world-data-inline">
          <span className={(details.damage ?? 0) !== (base.damage ?? 0) ? 'world-data-changed-field' : ''}>
            <NumberField label="Durability left" value={left} min={0} max={most} onCommit={(n) => set({ damage: most - n })} />
          </span>
          <span className="world-data-muted">of {most}</span>
          <span className="world-data-bar item-durability" aria-hidden="true">
            <span style={{ width: `${(left / most) * 100}%` }} />
          </span>
          <span className="world-data-muted">{damage === 0 ? 'unworn' : `damage ${damage}`}</span>
          {damage > 0 && (
            <button className="link-button" onClick={() => set({ damage: 0 })}>
              Repair
            </button>
          )}
        </div>
        {!bedrock && (
          <>
            <span className="world-data-k" />
            <label className={`checkbox${details.unbreakable !== base.unbreakable ? ' world-data-changed-field' : ''}`}>
              <input type="checkbox" checked={details.unbreakable} onChange={(e) => set({ unbreakable: e.target.checked })} />
              Unbreakable: it takes no damage
            </label>
          </>
        )}
      </>
    ) : details.damage !== null || details.unbreakable ? (
      <>
        <span className="world-data-k">Durability</span>
        <div className="world-data-inline">
          <span className="world-data-muted">{itemName} does not wear{details.damage ? `; it keeps a damage of ${details.damage}` : ''}.</span>
          {details.unbreakable && (
            <button className="link-button" onClick={() => set({ unbreakable: false })}>
              Take Unbreakable away
            </button>
          )}
        </div>
      </>
    ) : null;

  return (
    <>
      {nameRow}
      {loreRow}
      {enchantmentRow}
      {durabilityRow}
      <span className="world-data-k">Also keeps</span>
      <span className={details.other.length ? 'mono world-data-soft item-other' : 'world-data-muted'} title={details.other.join('\n')}>
        {details.other.length ? details.other.join(', ') : 'Nothing else'}
      </span>
    </>
  );
}
