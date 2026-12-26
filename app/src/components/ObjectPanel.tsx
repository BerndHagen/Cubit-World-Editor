import { Fragment, useState } from 'react';

import type { BlockStateView, EnchantmentTableEntry, GearSlot, ItemTableEntry, MobTableEntry, ObjectEdit, ObjectSlot, ObjectView, RawNode, SpawnerKey, TextLine } from '../shared/api';
import type { IconSheet } from '../view/icons';
import { formatCount } from '../lib/format';
import { DYES, draftSlots, draftValue, kindName, plainLine } from '../lib/objects';
import { detailsChange } from '../lib/worldData';
import { BlockIcon } from './BlockPalette';
import { Choice } from './Choice';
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
  /** The block picked, with or without data of its own, and its properties; null for an entity. */
  state: BlockStateView | null;
  /** Sets one of them, at once. */
  onState(name: string, value: string): void;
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
  /** The mobs a spawner may make in this world; null until read. */
  mobs: readonly MobTableEntry[] | null;
  onWantAllIcons(): void;
  /** Removing entities from the selection. */
  hasSelection: boolean;
  remove: RemoveChoice;
  onRemoveChoice(c: RemoveChoice): void;
  counts: { id: string; count: number }[] | null;
  onCount(): void;
  onRemove(): void;
  busy: boolean;
  /** Asks for a click in the view, and stands the entity there. */
  onPickPlace(): void;
  note: string | null;
  error: string | null;
}

const short = (id: string) => id.replace(/^minecraft:/, '');

/** The slots of what an entity wears and holds, as the editor names them. */
const GEAR_NAMES: Record<GearSlot, string> = { head: 'Head', chest: 'Chest', legs: 'Legs', feet: 'Feet', body: 'Body', mainhand: 'Main hand', offhand: 'Off hand' };

/** A spawner's numbers: the key, its label, its unit, and what it does. */
const SPAWNER_FIELDS: readonly (readonly [SpawnerKey, string, string, string])[] = [
  ['Delay', 'Next spawn', 'ticks', 'Ticks until it next spawns; 20 ticks are a second.'],
  ['MinSpawnDelay', 'Least delay', 'ticks', 'After each spawn the next delay is drawn between the least and the most.'],
  ['MaxSpawnDelay', 'Most delay', 'ticks', 'After each spawn the next delay is drawn between the least and the most.'],
  ['SpawnCount', 'Each spawn', 'mobs', 'How many mobs it tries to place each time.'],
  ['MaxNearbyEntities', 'Most near', 'mobs', 'With this many of its mob nearby it waits.'],
  ['RequiredPlayerRange', 'Player within', 'blocks', 'It spawns only with a player this near.'],
  ['SpawnRange', 'Spawn range', 'blocks', 'How far from it mobs are placed.'],
];

/** The inspector of the Inspect tool: the picked block entity's or entity's editor, or removing entities. */
export function ObjectPanel(props: Props) {
  const { view, draft, onEdit } = props;
  const [tab, setTab] = useState<'edit' | 'raw'>('edit');
  const [back, setBack] = useState(false);
  const [slot, setSlot] = useState<ObjectSlot | null>(null);
  const [picking, setPicking] = useState(false);
  const [notation, setNotation] = useState<string | null>(null);

  const head = (
    <div className="edit-head">
      <h2 className="edit-title">{view ? (view.name?.text ? `${kindName(view.id)} "${view.name.text}"` : kindName(view.id)) : props.state ? kindName(props.state.id) : 'Inspect'}</h2>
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

  // Each property's value among those it takes; a choice is a step of its own, undone by itself.
  const state = props.state;
  const stateSection = state && (
    <section className="edit-section" aria-labelledby="object-state">
      <div className="edit-section-head">
        <h3 id="object-state">State</h3>
      </div>
      {state.properties.length === 0 ? (
        <p className="edit-meta">This block has one state only.</p>
      ) : (
        <>
          {state.properties.map((p) => (
            <div key={p.name} className="edit-field-row object-field object-state-row">
              <span className="mono">{p.name}</span>
              <select className="select mono" aria-label={p.name} value={p.value} disabled={props.busy || p.values.length < 2} onChange={(e) => props.onState(p.name, e.target.value)}>
                {p.values.map((v) => (
                  <option key={v} value={v}>
                    {v}
                  </option>
                ))}
              </select>
            </div>
          ))}
          <p className="edit-meta">Each choice changes this block alone, at once, and is a step in the history.</p>
        </>
      )}
    </section>
  );

  if (!view && state) {
    return (
      <aside className="edit-panel object-panel" aria-label="Inspect">
        {head}
        <section className="edit-section object-where">
          <span className="mono edit-muted">{short(state.id)}</span>
          <span className="mono edit-muted">{props.position?.join(' ')}</span>
          <button className="link-button" onClick={props.onClose}>
            Close
          </button>
        </section>
        {stateSection}
        {status}
      </aside>
    );
  }

  if (!view) {
    const c = props.remove;
    const set = (patch: Partial<RemoveChoice>) => props.onRemoveChoice({ ...c, ...patch });
    const total = props.counts?.reduce((n, k) => n + k.count, 0) ?? null;
    return (
      <aside className="edit-panel object-panel" aria-label="Inspect">
        {head}
        <section className="edit-section">
          <p className="edit-meta">{props.loading ? 'Reading it...' : 'Click a block to change its state and what it holds, such as a chest, sign or spawner, or a mob to edit it. Entities show as outlined boxes while Inspect is chosen; the Objects tab under the view lists what the selection holds.'}</p>
        </section>
        <section className="edit-section" aria-labelledby="object-remove">
          <div className="edit-section-head">
            <h3 id="object-remove">Remove entities</h3>
          </div>
          {!props.hasSelection ? (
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

  // What each slot holds with the draft, the container's and the equipment's alike.
  const { stacks, changed: slotChanges } = draftSlots(view, draft);
  const table = new Map((props.items ?? []).map((i) => [i.id, i]));
  const picked = slot !== null ? stacks.get(slot) ?? null : null;
  const original = slot !== null ? view.items.find((i) => i.slot === slot) ?? null : null;
  const max = picked ? (table.get(picked.id)?.maxStack ?? 64) : 64;
  const slotName = (s: ObjectSlot) => (typeof s === 'number' ? `Slot ${s}` : GEAR_NAMES[s]);
  const openPicker = (s: ObjectSlot) => {
    setSlot(s);
    props.onWantAllIcons();
    setPicking(true);
  };
  /** One slot's button: its item's picture (its name until the picture comes) and count. */
  const slotButton = (s: ObjectSlot, label?: string) => {
    const st = stacks.get(s);
    const look = slotChanges.get(s);
    return (
      <button
        key={String(s)}
        className={`world-data-slot${st ? ' filled' : ''}${look ? ` ${look}` : ''}${slot === s ? ' selected' : ''}`}
        aria-label={`${slotName(s)}: ${st ? `${st.details.name?.text || kindName(st.id)}${st.count > 1 ? `, ${st.count}` : ''}` : 'empty'}`}
        aria-pressed={slot === s}
        title={label}
        onClick={() => setSlot(slot === s ? null : s)}
        onDoubleClick={() => openPicker(s)}
      >
        {st && (props.icons?.index.has(st.id) ? <BlockIcon id={st.id} sheet={props.icons} size={24} /> : <span className="world-data-slot-name">{kindName(st.id)}</span>)}
        {st && st.count > 1 && <span className="world-data-slot-count">{st.count}</span>}
      </button>
    );
  };

  const sections: React.ReactNode[] = [];
  if (view.slots !== null) {
    const used = [...stacks.keys()].filter((k) => typeof k === 'number').length;
    sections.push(
      <section key="contents" className="edit-section" aria-labelledby="object-contents">
        <div className="edit-section-head">
          <h3 id="object-contents">Contents</h3>
          <span className="edit-head-note">
            {view.slots} slots, {used} used
          </span>
        </div>
        {view.lootTable && <p className="edit-meta">Filled from the loot table {short(view.lootTable)} when it is first opened; until then it holds what is shown.</p>}
        <div className="object-slots" role="group" aria-label="Contents" style={{ gridTemplateColumns: `repeat(${Math.min(view.slots, 9)}, minmax(0, 1fr))` }}>
          {Array.from({ length: view.slots }, (_, i) => slotButton(i))}
        </div>
      </section>,
    );
  }
  if (view.signFront) {
    const side = back && view.signBack ? view.signBack : view.signFront;
    const linesNow = draftValue(draft, 'sign_lines', (e) => e.back === back)?.lines ?? side.lines;
    const colour = draftValue(draft, 'sign_color', (e) => e.back === back)?.color ?? side.color;
    const glowing = draftValue(draft, 'sign_glowing', (e) => e.back === back)?.on ?? side.glowing;
    const waxed = draftValue(draft, 'sign_waxed')?.on ?? view.signWaxed;
    const setLine = (i: number, text: string) => onEdit({ kind: 'sign_lines', back, lines: linesNow.map((l, j): TextLine => (j === i ? { ...l, text } : l)) });
    sections.push(
      <section key="sign" className="edit-section" aria-labelledby="object-sign">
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
      </section>,
    );
  }
  if (view.spawner) {
    const mob = draftValue(draft, 'spawner_mob')?.id ?? view.spawner.mob ?? '';
    const valueOf = (k: SpawnerKey) => draftValue(draft, 'spawner_value', (e) => e.key === k)?.value ?? view.spawner?.values[k];
    const known = (props.mobs ?? []).some((m) => m.id === mob);
    const mobs = [...(props.mobs ?? [])].sort((a, b) => Number(b.living) - Number(a.living) || a.name.localeCompare(b.name));
    sections.push(
      <section key="spawner" className="edit-section" aria-labelledby="object-spawner">
        <div className="edit-section-head">
          <h3 id="object-spawner">Spawner</h3>
        </div>
        <div className="edit-field-row object-field">
          <span>Mob</span>
          <select className="select" aria-label="Mob" value={mob} disabled={!props.mobs} onChange={(e) => onEdit({ kind: 'spawner_mob', id: e.target.value })}>
            {!known && <option value={mob}>{mob ? kindName(mob) : 'None'}</option>}
            <optgroup label="Mobs">
              {mobs.filter((m) => m.living).map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name || kindName(m.id)}
                </option>
              ))}
            </optgroup>
            <optgroup label="Other entities">
              {mobs.filter((m) => !m.living).map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name || kindName(m.id)}
                </option>
              ))}
            </optgroup>
          </select>
        </div>
        {SPAWNER_FIELDS.map(([k, label, unit, about]) => {
          const v = valueOf(k);
          return v === undefined ? null : (
            <div key={k} className="edit-field-row object-number-row" title={about}>
              <span>{label}</span>
              <NumberField label={label} value={v} min={k === 'SpawnCount' ? 1 : 0} max={32767} onCommit={(n) => onEdit({ kind: 'spawner_value', key: k, value: n })} />
              <span className="edit-muted">{unit}</span>
            </div>
          );
        })}
        {(valueOf('MinSpawnDelay') ?? 0) > (valueOf('MaxSpawnDelay') ?? Infinity) && <p className="edit-error">The least delay is above the most.</p>}
      </section>,
    );
  }
  if (view.entity) {
    const pos = draftValue(draft, 'position')?.numbers ?? view.entity.position;
    const rot = draftValue(draft, 'rotation')?.numbers ?? view.entity.rotation;
    sections.push(
      <section key="where" className="edit-section" aria-labelledby="object-where">
        <div className="edit-section-head">
          <h3 id="object-where">Where</h3>
          <button className="link-button edit-link" title="Click a block in the view for it to stand on; or drag it by its box, or use the arrow keys" onClick={props.onPickPlace}>
            Pick in the view
          </button>
        </div>
        <div className="object-coords" role="group" aria-label="Position">
          {(['X', 'Y', 'Z'] as const).map((axis, i) => (
            <NumberField key={axis} label={`Position ${axis}`} value={pos[i]!} decimals={2} onPoint={(p) => onEdit({ kind: 'position', numbers: p })} onCommit={(v) => onEdit({ kind: 'position', numbers: pos.map((p, j) => (j === i ? v : p)) as [number, number, number] })} />
          ))}
        </div>
        <div className="edit-field-row object-field">
          <span>Facing</span>
          <span className="world-data-inline">
            <NumberField label="Facing, degrees" value={Math.round(rot[0] * 10) / 10} min={-180} max={180} decimals={1} onCommit={(v) => onEdit({ kind: 'rotation', numbers: [v, rot[1]] })} />
            <NumberField label="Looking up or down, degrees" value={Math.round(rot[1] * 10) / 10} min={-90} max={90} decimals={1} onCommit={(v) => onEdit({ kind: 'rotation', numbers: [rot[0], v] })} />
          </span>
        </div>
      </section>,
    );
  }
  if (view.health) {
    const h = draftValue(draft, 'health')?.value ?? view.health.value;
    sections.push(
      <section key="health" className="edit-section" aria-labelledby="object-health">
        <div className="edit-section-head">
          <h3 id="object-health">Health</h3>
        </div>
        <div className="edit-field-row object-number-row" title="Half a heart is 1. More than its most, the game would lower it to that when it loads the entity.">
          <span>Now</span>
          <NumberField label="Health" value={Math.round(h * 10) / 10} min={0.5} max={view.health.max} decimals={1} onCommit={(v) => onEdit({ kind: 'health', value: v })} />
          <span className="edit-muted">of {formatCount(view.health.max)}</span>
        </div>
      </section>,
    );
  }
  if (view.equipment) {
    sections.push(
      <section key="equipment" className="edit-section" aria-labelledby="object-equipment">
        <div className="edit-section-head">
          <h3 id="object-equipment">Wears and holds</h3>
        </div>
        <div className="object-gear" role="group" aria-label="Wears and holds">
          {view.equipment.map((g) => (
            <Fragment key={g}>
              <span className="object-gear-label">{GEAR_NAMES[g]}</span>
              {slotButton(g, GEAR_NAMES[g])}
            </Fragment>
          ))}
        </div>
      </section>,
    );
  }
  const hasSlot = (s: ObjectSlot) => (typeof s === 'number' ? view.slots !== null && s < view.slots : !!view.equipment?.includes(s));
  if (slot !== null && hasSlot(slot)) {
    sections.push(
      <section key="slot" className="edit-section" aria-labelledby="object-slot">
        <div className="edit-section-head">
          <h3 id="object-slot">
            {slotName(slot)}
            {picked ? `: ${kindName(picked.id)}` : ''}
          </h3>
          <span className="object-slot-buttons">
            <button className="link-button" disabled={!props.items} onClick={() => openPicker(slot)}>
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
                hex={!view.bedrock && view.dataVersion >= 2566}
                bedrock={view.bedrock}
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
      </section>,
    );
  }
  if (picking && slot !== null && hasSlot(slot) && props.items) {
    sections.push(
      <ItemPicker
        key="picker"
        slot={slotName(slot)}
        items={props.items}
        icons={props.icons}
        start={picked ? { id: picked.id, count: picked.count } : undefined}
        onCancel={() => setPicking(false)}
        onPick={(id, count) => {
          setPicking(false);
          onEdit({ kind: 'set_item', slot, id, count });
        }}
      />,
    );
  }
  const body: React.ReactNode =
    sections.length > 0 ? (
      <>
        {sections}
        {view.entity && <p className="edit-meta edit-section">The rest of it is under Raw data.</p>}
      </>
    ) : (
      <p className="edit-meta edit-section">Cubit has no fields for this kind yet: its tags are under Raw data.</p>
    );

  const raw = (
    <section className="edit-section" aria-labelledby="object-raw">
      <div className="edit-section-head">
        <h3 id="object-raw">Every tag</h3>
        <button className="link-button" onClick={() => setNotation(notation === null ? view.snbt : null)}>
          {notation === null ? 'Edit as notation' : 'Back to the tree'}
        </button>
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
      {tab === 'edit' ? (
        <>
          {nameRow && <section className="edit-section">{nameRow}</section>}
          {body}
          {stateSection}
        </>
      ) : (
        raw
      )}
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
