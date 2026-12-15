import { useState } from 'react';

import type { EnchantmentTableEntry, ItemTableEntry, ObjectEdit, ObjectView, RawNode, TextLine } from '../shared/api';
import type { IconSheet } from '../view/icons';
import { formatCount } from '../lib/format';
import { DYES, draftSlots, draftValue, kindName, plainLine } from '../lib/objects';
import { detailsChange } from '../lib/worldData';
import { BlockIcon } from './BlockPalette';
import { Choice } from './EditPanel';
import { Icon } from './Icon';
import { ItemDetailsEditor } from './ItemDetailsEditor';
import { ItemPicker } from './ItemPicker';
import { NumberField } from './NumberField';
import './EditPanel.css';
import './WorldDataPage.css';
import './ObjectPanel.css';

/** What removing entities takes; the defaults spare named mobs, pets and villagers, as WorldEdit's butcher does. */
export interface RemoveChoice {
  mobs: boolean;
  drops: boolean;
  things: boolean;
  keepNamed: boolean;
  keepTamed: boolean;
  keepVillagers: boolean;
}

export const DEFAULT_REMOVE: RemoveChoice = { mobs: true, drops: false, things: false, keepNamed: true, keepTamed: true, keepVillagers: true };

interface Props {
  /** The object picked, as read; null with none picked (or while reading, with `loading`). */
  view: ObjectView | null;
  loading: boolean;
  /** Where it is, to name it. */
  position: [number, number, number] | null;
  draft: ObjectEdit[];
  onEdit(e: ObjectEdit): void;
  /** Drops the changes waiting. */
  onDiscard(): void;
  onApply(): void;
  onClose(): void;
  items: readonly ItemTableEntry[] | null;
  icons: IconSheet | null;
  enchantments: readonly EnchantmentTableEntry[] | null;
  onWantAllIcons(): void;
  /** Removing entities from the selection; `removeRefused` says why it cannot be done in this world. */
  hasSelection: boolean;
  removeRefused: string | null;
  remove: RemoveChoice;
  onRemoveChoice(c: RemoveChoice): void;
  counts: { id: string; count: number }[] | null;
  onCount(): void;
  onRemove(): void;
  busy: boolean;
  note: string | null;
  error: string | null;
}

const short = (id: string) => id.replace(/^minecraft:/, '');

/** The inspector of the Inspect tool: the picked block entity's or entity's editor, or removing entities. */
export function ObjectPanel(props: Props) {
  const { view, draft, onEdit } = props;
  const [tab, setTab] = useState<'edit' | 'raw'>('edit');
  const [back, setBack] = useState(false);
  const [slot, setSlot] = useState<number | null>(null);
  const [picking, setPicking] = useState(false);
  const [notation, setNotation] = useState<string | null>(null);

  const head = (
    <div className="edit-head">
      <h2 className="edit-title">{view ? (view.name?.text ? `${kindName(view.id)} "${view.name.text}"` : kindName(view.id)) : 'Inspect'}</h2>
      <span className="kbd">I</span>
    </div>
  );

  const status = (
    <div className="edit-status" aria-live="polite">
      {props.error ? (
        <span className="edit-error" role="alert">
          {props.error}
        </span>
      ) : props.note ? (
        <span>{props.note}</span>
      ) : (
        <span className="edit-muted">Nothing is written until you save.</span>
      )}
    </div>
  );

  if (!view) {
    const c = props.remove;
    const set = (patch: Partial<RemoveChoice>) => props.onRemoveChoice({ ...c, ...patch });
    const total = props.counts?.reduce((n, k) => n + k.count, 0) ?? null;
    return (
      <aside className="edit-panel object-panel" aria-label="Inspect">
        {head}
        <section className="edit-section">
          <p className="edit-meta">{props.loading ? 'Reading it...' : 'Click a chest, sign, spawner or other block with data of its own, or a mob, to edit it. Entities show as outlined boxes while Inspect is chosen; the Objects tab under the view lists what the selection holds.'}</p>
        </section>
        <section className="edit-section" aria-labelledby="object-remove">
          <div className="edit-section-head">
            <h3 id="object-remove">Remove entities</h3>
          </div>
          {props.removeRefused ? (
            <p className="edit-meta">{props.removeRefused}</p>
          ) : !props.hasSelection ? (
            <p className="edit-meta">Select a box or a lasso to remove the entities in it.</p>
          ) : (
            <>
              <label className="checkbox edit-option"><input type="checkbox" checked={c.mobs} onChange={(e) => set({ mobs: e.target.checked })} /> Mobs</label>
              <label className="checkbox edit-option"><input type="checkbox" checked={c.drops} onChange={(e) => set({ drops: e.target.checked })} /> Items, experience and arrows on the ground</label>
              <label className="checkbox edit-option"><input type="checkbox" checked={c.things} onChange={(e) => set({ things: e.target.checked })} /> Armor stands, frames, paintings, minecarts, boats</label>
              <p className="edit-meta">Spared unless unticked:</p>
              <label className="checkbox edit-option"><input type="checkbox" checked={c.keepNamed} onChange={(e) => set({ keepNamed: e.target.checked })} /> Named ones</label>
              <label className="checkbox edit-option"><input type="checkbox" checked={c.keepTamed} onChange={(e) => set({ keepTamed: e.target.checked })} /> Pets and tamed mounts</label>
              <label className="checkbox edit-option"><input type="checkbox" checked={c.keepVillagers} onChange={(e) => set({ keepVillagers: e.target.checked })} /> Villagers and traders</label>
              {props.counts && (
                <div className="object-counts" role="table" aria-label="Would remove">
                  {props.counts.length === 0 ? (
                    <span className="edit-muted">None of these in the selection.</span>
                  ) : (
                    props.counts.map((k) => (
                      <div key={k.id} role="row" className="object-count-row">
                        <span role="cell">{kindName(k.id)}</span>
                        <span role="cell" className="mono">{formatCount(k.count)}</span>
                      </div>
                    ))
                  )}
                </div>
              )}
              <div className="edit-actions">
                <button className="button" disabled={props.busy} onClick={props.onCount}>
                  Count
                </button>
                <button className="button primary" disabled={props.busy || total === 0} onClick={props.onRemove} title={total === null ? 'Counts first, then removes' : undefined}>
                  Remove{total ? ` ${formatCount(total)}` : ''}
                </button>
              </div>
            </>
          )}
        </section>
        {status}
      </aside>
    );
  }

  // ----- The editor of one object

  const changed = draft.length > 0;
  const readOnly = view.readOnly;
  const nameNow = draftValue(draft, 'name');
  const name = nameNow ? nameNow.text : view.name;
  const nameable = view.slots !== null || view.entity !== null || view.name !== null;

  const nameRow = nameable && (
    <div className="edit-field-row object-field">
      <span>Name</span>
      <input
        className="object-input"
        aria-label={`Name of the ${kindName(view.id).toLowerCase()}`}
        value={name?.text ?? ''}
        placeholder={view.nameRich ? 'Styled: edit under Raw data' : 'None'}
        onChange={(e) => onEdit({ kind: 'name', text: e.target.value ? { ...(view.name ?? plainLine('')), text: e.target.value } : null })}
      />
    </div>
  );

  let body: React.ReactNode = null;
  if (view.slots !== null) {
    const { stacks, changed: slotChanges } = draftSlots(view, draft);
    const used = stacks.size;
    const picked = slot !== null ? stacks.get(slot) ?? null : null;
    const original = slot !== null ? view.items.find((i) => i.slot === slot) ?? null : null;
    const table = new Map((props.items ?? []).map((i) => [i.id, i]));
    const max = picked ? (table.get(picked.id)?.maxStack ?? 64) : 64;
    body = (
      <>
        <section className="edit-section" aria-labelledby="object-contents">
          <div className="edit-section-head">
            <h3 id="object-contents">Contents</h3>
            <span className="edit-head-note">
              {view.slots} slots, {used} used
            </span>
          </div>
          {view.lootTable && <p className="edit-meta">Filled from the loot table {short(view.lootTable)} when it is first opened; until then it holds what is shown.</p>}
          <div className="object-slots" role="group" aria-label="Contents" style={{ gridTemplateColumns: `repeat(${Math.min(view.slots, 9)}, minmax(0, 1fr))` }}>
            {Array.from({ length: view.slots }, (_, i) => {
              const s = stacks.get(i);
              const look = slotChanges.get(i);
              return (
                <button
                  key={i}
                  className={`world-data-slot${s ? ' filled' : ''}${look ? ` ${look}` : ''}${slot === i ? ' selected' : ''}`}
                  aria-label={`Slot ${i}: ${s ? `${s.details.name?.text || kindName(s.id)}${s.count > 1 ? `, ${s.count}` : ''}` : 'empty'}`}
                  aria-pressed={slot === i}
                  onClick={() => setSlot(slot === i ? null : i)}
                  onDoubleClick={() => {
                    setSlot(i);
                    props.onWantAllIcons();
                    setPicking(true);
                  }}
                >
                  {s && (props.icons?.index.has(s.id) ? <BlockIcon id={s.id} sheet={props.icons} size={24} /> : <span className="world-data-slot-name">{kindName(s.id)}</span>)}
                  {s && s.count > 1 && <span className="world-data-slot-count">{s.count}</span>}
                </button>
              );
            })}
          </div>
        </section>
        {slot !== null && (
          <section className="edit-section" aria-labelledby="object-slot">
            <div className="edit-section-head">
              <h3 id="object-slot">Slot {slot}{picked ? `: ${kindName(picked.id)}` : ''}</h3>
              <span className="object-slot-buttons">
                <button
                  className="link-button"
                  disabled={!props.items}
                  onClick={() => {
                    props.onWantAllIcons();
                    setPicking(true);
                  }}
                >
                  {picked ? 'Replace' : 'Put an item'}
                </button>
                {picked && (
                  <button className="link-button" onClick={() => onEdit({ kind: 'remove_item', slot })}>
                    Take out
                  </button>
                )}
              </span>
            </div>
            {picked ? (
              <div className="world-data-rows object-slot-rows">
                <span className="world-data-k">Count</span>
                <span className="world-data-inline">
                  <NumberField label="Count" value={picked.count} min={1} max={max} onCommit={(n) => onEdit({ kind: 'item_count', slot, count: n })} />
                  <span className="world-data-muted">{max === 1 ? 'does not stack' : `stacks to ${max}`}</span>
                </span>
                {original && original.id === picked.id ? (
                  <ItemDetailsEditor
                    key={`${slot}:${picked.id}`}
                    id={picked.id}
                    details={picked.details}
                    base={original.details}
                    maxDamage={table.get(picked.id)?.maxDamage ?? 0}
                    itemName={kindName(picked.id)}
                    enchantments={props.enchantments}
                    hex={view.dataVersion >= 2566}
                    onChange={(next) => {
                      const c = detailsChange(original.details, next);
                      if (c) onEdit({ kind: 'item_details', slot, details: c });
                    }}
                  />
                ) : (
                  <span className="world-data-muted world-data-span">A new stack: apply it to give it a name, lore or enchantments.</span>
                )}
              </div>
            ) : (
              <p className="edit-meta">Empty. Double-click a slot to put an item in.</p>
            )}
          </section>
        )}
        {picking && slot !== null && props.items && (
          <ItemPicker
            slot={`Slot ${slot}`}
            items={props.items}
            icons={props.icons}
            start={picked ? { id: picked.id, count: picked.count } : undefined}
            onCancel={() => setPicking(false)}
            onPick={(id, count) => {
              setPicking(false);
              onEdit({ kind: 'set_item', slot, id, count });
            }}
          />
        )}
      </>
    );
  } else if (view.signFront) {
    const side = back && view.signBack ? view.signBack : view.signFront;
    const linesNow = draftValue(draft, 'sign_lines', (e) => e.back === back)?.lines ?? side.lines;
    const colour = draftValue(draft, 'sign_color', (e) => e.back === back)?.color ?? side.color;
    const glowing = draftValue(draft, 'sign_glowing', (e) => e.back === back)?.on ?? side.glowing;
    const waxed = draftValue(draft, 'sign_waxed')?.on ?? view.signWaxed;
    const setLine = (i: number, text: string) => onEdit({ kind: 'sign_lines', back, lines: linesNow.map((l, j): TextLine => (j === i ? { ...l, text } : l)) });
    body = (
      <section className="edit-section" aria-labelledby="object-sign">
        <div className="edit-section-head">
          <h3 id="object-sign">Text</h3>
        </div>
        {view.signBack && <Choice label="Side" value={back ? 'back' : 'front'} onChange={(v) => setBack(v === 'back')} options={[['front', 'Front'], ['back', 'Back']]} />}
        {linesNow.map((l, i) => (
          <input key={i} className="object-input mono object-sign-line" aria-label={`Line ${i + 1}`} value={l.text} maxLength={384} onChange={(e) => setLine(i, e.target.value)} />
        ))}
        <div className="edit-field-row object-field">
          <span>Colour</span>
          <select className="select" aria-label="Colour" value={colour} onChange={(e) => onEdit({ kind: 'sign_color', back, color: e.target.value })}>
            {DYES.map((d) => (
              <option key={d} value={d}>
                {d === 'black' ? 'Black (undyed)' : short(d).replace(/_/g, ' ').replace(/^./, (c) => c.toUpperCase())}
              </option>
            ))}
          </select>
        </div>
        {view.dataVersion >= 2724 && (
          <label className="checkbox edit-option">
            <input type="checkbox" checked={glowing} onChange={(e) => onEdit({ kind: 'sign_glowing', back, on: e.target.checked })} /> Glowing text
          </label>
        )}
        {waxed !== null && (
          <label className="checkbox edit-option">
            <input type="checkbox" checked={waxed} onChange={(e) => onEdit({ kind: 'sign_waxed', on: e.target.checked })} /> Waxed: players cannot change it
          </label>
        )}
        {side.lines.some((l) => l.color || l.bold) && <p className="edit-meta">A styled line is kept until it is changed; a line typed here is plain.</p>}
      </section>
    );
  } else if (view.entity) {
    const pos = draftValue(draft, 'position')?.numbers ?? view.entity.position;
    const rot = draftValue(draft, 'rotation')?.numbers ?? view.entity.rotation;
    body = (
      <section className="edit-section" aria-labelledby="object-where">
        <div className="edit-section-head">
          <h3 id="object-where">Where</h3>
        </div>
        <div className="object-coords" role="group" aria-label="Position">
          {(['X', 'Y', 'Z'] as const).map((axis, i) => (
            <NumberField key={axis} label={`Position ${axis}`} value={pos[i]!} decimals={2} onCommit={(v) => onEdit({ kind: 'position', numbers: pos.map((p, j) => (j === i ? v : p)) as [number, number, number] })} />
          ))}
        </div>
        <div className="edit-field-row object-field">
          <span>Facing</span>
          <span className="world-data-inline">
            <NumberField label="Facing, degrees" value={Math.round(rot[0] * 10) / 10} min={-180} max={180} decimals={1} onCommit={(v) => onEdit({ kind: 'rotation', numbers: [v, rot[1]] })} />
            <NumberField label="Looking up or down, degrees" value={Math.round(rot[1] * 10) / 10} min={-90} max={90} decimals={1} onCommit={(v) => onEdit({ kind: 'rotation', numbers: [rot[0], v] })} />
          </span>
        </div>
        <p className="edit-meta">Its health, equipment and the rest are under Raw data for now.</p>
      </section>
    );
  } else if (!readOnly) {
    body = <p className="edit-meta edit-section">Cubit has no fields for this kind yet: its tags are under Raw data.</p>;
  }

  const raw = (
    <section className="edit-section" aria-labelledby="object-raw">
      <div className="edit-section-head">
        <h3 id="object-raw">Every tag</h3>
        {!readOnly && (
          <button className="link-button" onClick={() => setNotation(notation === null ? view.snbt : null)}>
            {notation === null ? 'Edit as notation' : 'Back to the tree'}
          </button>
        )}
      </div>
      {notation === null ? (
        <div className="object-tree mono" role="tree" aria-label="Tags">
          {view.raw.children.map((n) => (
            <TreeNode key={n.name} node={n} depth={0} />
          ))}
        </div>
      ) : (
        <>
          <textarea className="object-input mono object-notation" aria-label="Notation" spellCheck={false} value={notation} onChange={(e) => setNotation(e.target.value)} />
          <button className="button" disabled={notation === view.snbt} onClick={() => onEdit({ kind: 'raw_set', path: [], value: notation })}>
            Use this notation
          </button>
          <p className="edit-meta">Replaces every tag with what is written here when applied; its kind and place cannot change.</p>
        </>
      )}
    </section>
  );

  return (
    <aside className="edit-panel object-panel" aria-label="Inspect">
      {head}
      <section className="edit-section object-where">
        <span className="mono edit-muted">{short(view.id)}</span>
        <span className="mono edit-muted">{view.key.block ? view.key.block.join(' ') : props.position?.map((v) => v.toFixed(1)).join(' ')}</span>
        <button className="link-button" onClick={props.onClose}>
          Close
        </button>
      </section>
      <Choice label="View" className="object-tabs" value={tab} onChange={(v) => setTab(v)} options={[['edit', 'Edit'], ['raw', 'Raw data']] as const} />
      {readOnly && <p className="edit-meta object-read-only">{readOnly}</p>}
      {tab === 'edit' ? (
        // A read-only object shows its fields as they are, none of them editable.
        <fieldset className="object-fields" disabled={!!readOnly}>
          {nameRow && <section className="edit-section">{nameRow}</section>}
          {body}
        </fieldset>
      ) : (
        raw
      )}
      {!readOnly && (
      <div className="edit-actions">
        <button className="button" disabled={!changed || props.busy} onClick={props.onDiscard}>
          <Icon name="undo" size={12} />
          Undo changes
        </button>
        <button className="button primary" disabled={!changed || props.busy} onClick={props.onApply} title="Ctrl+Enter">
          Apply
          <span className="edit-shortcut">Ctrl Enter</span>
        </button>
      </div>
      )}
      {status}
    </aside>
  );
}

/** One tag of the tree, open on a click. */
function TreeNode({ node, depth }: { node: RawNode; depth: number }) {
  const [open, setOpen] = useState(depth === 0 && node.children.length > 0 && node.children.length <= 8);
  const holds = node.children.length > 0;
  return (
    <div role="treeitem" aria-expanded={holds ? open : undefined} aria-selected={false}>
      <button className="object-tree-row" style={{ paddingLeft: depth * 12 }} onClick={() => holds && setOpen(!open)} disabled={!holds}>
        <span className="object-tree-arrow" aria-hidden="true">{holds ? (open ? '▾' : '▸') : ''}</span>
        <span>{node.name}</span>
        <span className="edit-muted">{node.value ?? `${node.kind}, ${formatCount(node.len)}`}</span>
      </button>
      {open && node.children.map((c) => <TreeNode key={c.name} node={c} depth={depth + 1} />)}
    </div>
  );
}
