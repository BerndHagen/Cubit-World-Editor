/**
 * One player on the World data page: where they are, their state and
 * abilities, and what they carry, as the game keeps it. Changes wait in the
 * page's list like every other; items can be taken out of their slots.
 */
import { useMemo, useState } from 'react';

import { formatRelative } from '../lib/format';
import {
  ARMOUR_SLOTS,
  DIMENSION_NAMES,
  RESPAWN_DIMENSION_FORM,
  RESPAWN_PITCH_FORM,
  respawnOf,
  respawnWords,
  ENDER_SLOTS,
  enchantmentText,
  facingOf,
  GAME_MODES,
  gameModeName,
  HOTBAR_SLOTS,
  itemName,
  MAIN_SLOTS,
  playerLabel,
  playerValue,
  slotName,
  slotState,
  dimensionId,
  type Pending,
  type Spawn,
} from '../lib/worldData';
import type { DataValue, EnchantmentTableEntry, ItemContainer, ItemDetails, ItemStack, ItemTableEntry, PlayerData, PlayerInfo, RespawnPoint } from '../shared/api';
import type { IconSheet } from '../view/icons';
import { BlockIcon } from './BlockPalette';
import { Icon } from './Icon';
import { ItemDetailsEditor } from './ItemDetailsEditor';
import { ItemPicker } from './ItemPicker';
import type { PickedPlace, PickPlace } from './WorldDataPage';
import { Choice } from './Choice';
import { NumberField } from './NumberField';

export const PLAYER_LABEL: Record<string, string> = {
  pos_x: 'Position X',
  pos_y: 'Position Y',
  pos_z: 'Position Z',
  yaw: 'Facing',
  pitch: 'Looking up or down',
  game_mode: 'Game mode',
  health: 'Health',
  food: 'Food',
  saturation: 'Saturation',
  xp_level: 'Experience level',
  xp_progress: 'Experience to the next level',
  air: 'Air',
  selected_slot: 'Selected hotbar slot',
  may_fly: 'May fly',
  flying: 'Flying now',
  instabuild: 'Builds instantly',
  invulnerable: 'Invulnerable',
  may_build: 'May build',
  walk_speed: 'Walk speed',
  fly_speed: 'Fly speed',
};

/** How a player's value reads in the list of changes. */
export function playerShown(key: string, v: DataValue): string {
  if (key === 'game_mode') return gameModeName(Number(v.value));
  if (v.kind === 'bool') return v.value === 'true' ? 'On' : 'Off';
  if (key === 'xp_progress') return `${Math.round(Number(v.value) * 100)}%`;
  if (key === 'selected_slot') return `Slot ${Number(v.value) + 1}`;
  if (v.kind === 'float') return String(Number(Number(v.value).toFixed(2)));
  return v.value;
}

interface Props {
  info: PlayerInfo;
  data: PlayerData | null;
  error: string | null;
  face: string | null;
  /** Item icons from the game's files; null where there are none, and the slots name their items. */
  icons: IconSheet | null;
  pending: Pending;
  /** The world spawn, for "To the world spawn". */
  spawn: Spawn | null;
  onSet(key: string, value: DataValue): void;
  /** Sets the player's respawn point; null clears it, so they come back at the world spawn. */
  onRespawn(respawn: RespawnPoint | null): void;
  /** The items of the world's version, with stack sizes and names; null until read. */
  items: readonly ItemTableEntry[] | null;
  /** The enchantments of the world's version; null until read. */
  enchantments: readonly EnchantmentTableEntry[] | null;
  /** The world's data version: colours by #rrggbb came with 1.16. */
  dataVersion: number;
  onRemove(container: ItemContainer, slot: string): void;
  /** Puts a new stack in a slot, empty or not. */
  onPut(container: ItemContainer, slot: string, id: string, count: number): void;
  onCount(container: ItemContainer, slot: string, count: number): void;
  /** The stack's extra data as it should be: name, lore, enchantments, damage, unbreakable. */
  onDetails(container: ItemContainer, slot: string, next: ItemDetails): void;
  /** Takes back the change waiting for a slot. */
  onUndoSlot(container: ItemContainer, slot: string): void;
  /** The item picker opened: it wants a picture of every item. */
  onWantAllIcons(): void;
  /** Where the camera is, in the world view; absent in the library. */
  camera?: (() => { position: [number, number, number]; dimension: Spawn['dimension'] } | null) | undefined;
  /** Lets a place be clicked in the 3D view; absent in the library. */
  onPickPlace?: PickPlace | undefined;
  /** Stands the player in a block; returns why not where they cannot go there. */
  onStandAt(place: PickedPlace): string | null;
  /** Shows the player in the 3D view (the world view), or opens the world there (the library). */
  onShow?: (() => void) | undefined;
  showLabel: string;
  /** A player of a Bedrock world: kept in its database, without a name. */
  bedrock?: boolean;
}

export function PlayerSection({ info, data, error, face, icons, pending, spawn, onSet, onRespawn, items, enchantments, dataVersion, onRemove, onPut, onCount, onDetails, onUndoSlot, onWantAllIcons, camera, onPickPlace, onStandAt, onShow, showLabel, bedrock = false }: Props) {
  /** Why a place chosen in the view was not taken. */
  const [placeProblem, setPlaceProblem] = useState<string | null>(null);
  const [container, setContainer] = useState<ItemContainer>('inventory');
  const [selected, setSelected] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const table = useMemo(() => new Map((items ?? []).map((i) => [i.id, i])), [items]);
  const named = (id: string) => table.get(id)?.name || itemName(id);
  const enchantmentNames = new Map((enchantments ?? []).map((e) => [e.id, e]));
  /** A slot's tooltip, as the game's: the name, the enchantments, the lore; then the id and count. */
  const slotTitle = (stack: ItemStack) => {
    const d = stack.details;
    return [
      d.name?.text || named(stack.id),
      ...d.enchantments.map((e) => enchantmentText(e.id, e.level, enchantmentNames)),
      ...d.lore.map((l) => l.text),
      ...(d.unbreakable ? ['Unbreakable'] : []),
      `${stack.id}${stack.count > 1 ? ` x${stack.count}` : ''}`,
    ].join('\n');
  };
  const name = playerLabel(info);
  const where = bedrock
    ? info.host
      ? `The player of this world played alone, kept in its database as ${info.file}.`
      : `A player of a server, kept in the world's database as ${info.file}. Bedrock keeps no player's name.`
    : info.file === 'level.dat'
      ? 'The player of this singleplayer world, kept in level.dat, which is the copy the game loads.'
      : `Kept in ${info.file}${info.host ? ', the host of this singleplayer world' : ''}.`;

  const head = (
    <div className="world-data-player-head">
      {face ? <img className="world-data-face" src={face} alt="" /> : <span className="world-data-face world-data-face-none" aria-hidden="true" />}
      <div className="world-data-head-text">
        <h1>{name}</h1>
        <p className="world-data-muted">
          {where}
          {info.lastSeen ? ` Last seen ${formatRelative(info.lastSeen)}.` : ''}
          {info.uuid ? <span className="mono"> {info.uuid}</span> : null}
        </p>
      </div>
      {onShow && (
        <button className="button" onClick={onShow}>
          <Icon name="look" />
          {showLabel}
        </button>
      )}
    </div>
  );
  if (error) {
    return (
      <>
        {head}
        <p className="world-data-error" role="alert">
          This player could not be read: {error}
        </p>
      </>
    );
  }
  if (!data) {
    return (
      <>
        {head}
        <p className="world-data-muted">Reading the player...</p>
      </>
    );
  }

  /** A player Cubit reads only: every value shown, none offered to change. */
  const readOnly = !data.editable;
  // Since 1.9 (data version 100 and later).
  const offHand = bedrock || dataVersion >= 100;
  /** A value shown but not offered to change: all of a read-only player's, and those the game sets itself (a Bedrock player's abilities). */
  const locked = (key: string) => readOnly || !data.values.find((v) => v.key === key)?.editable;
  /** The game modes a player can be given, by number: Java's 0 to 3; Bedrock's 0 to 2, 5 (the world's) and 6 (spectator). */
  const modes: [number, string][] = bedrock ? [[0, 'Survival'], [1, 'Creative'], [2, 'Adventure'], [5, 'Default'], [6, 'Spectator']] : GAME_MODES.map((m, i) => [i, m]);
  const value = (key: string) => playerValue(data, pending, key);
  const has = (key: string) => data.values.some((v) => v.key === key);
  const num = (key: string) => Number(value(key)?.value ?? 0);
  const changed = (key: string) => {
    const v = value(key);
    const was = data.values.find((x) => x.key === key)?.value;
    return !!v && !!was && v.value !== was.value;
  };
  const was = (key: string) => {
    const before = data.values.find((x) => x.key === key)?.value;
    return changed(key) && before ? <span className="world-data-was">was {playerShown(key, before)}</span> : null;
  };
  const kindOf = (key: string): DataValue['kind'] => data.values.find((v) => v.key === key)?.value.kind ?? 'int';
  const setNumber = (key: string, n: number) => onSet(key, { kind: kindOf(key) === 'float' ? 'float' : 'int', value: String(n) });
  const numberField = (key: string, opts: { min: number; max: number; decimals?: number; label?: string }) => (
    <span className={changed(key) ? 'world-data-changed-field' : ''}>
      <NumberField label={opts.label ?? PLAYER_LABEL[key] ?? key} value={num(key)} min={opts.min} max={opts.max} decimals={opts.decimals ?? 0} readOnly={locked(key)} onPoint={key.startsWith('pos_') ? (p) => moveTo(...p) : undefined} onCommit={(n) => setNumber(key, n)} />
    </span>
  );
  const flag = (key: string) =>
    has(key) && (
      <label className={`checkbox${changed(key) ? ' world-data-changed-field' : ''}`}>
        <input type="checkbox" checked={value(key)?.value === 'true'} disabled={locked(key)} onChange={(e) => onSet(key, { kind: 'bool', value: e.target.checked ? 'true' : 'false' })} />
        {PLAYER_LABEL[key]}
      </label>
    );
  const dimension = (value('dimension')?.value ?? 'minecraft:overworld').replace(/^minecraft:/, '').replace(/_/g, ' ');
  const yaw = num('yaw');
  const pitch = num('pitch');
  const health = num('health');
  const cam = camera?.() ?? null;
  const playerDimension = value('dimension')?.value ?? 'minecraft:overworld';
  const sameDimension = (d: Spawn['dimension']) => (d === 'nether' ? 'minecraft:the_nether' : d === 'end' ? 'minecraft:the_end' : 'minecraft:overworld') === playerDimension || (d === 'overworld' && !/the_(nether|end)$/.test(playerDimension));
  const moveTo = (x: number, y: number, z: number) => {
    setNumber('pos_x', x);
    setNumber('pos_y', y);
    setNumber('pos_z', z);
  };

  // The respawn point: as it will be, and what changed of it.
  const respawn = respawnOf(data, pending);
  const respawnChanged = JSON.stringify(respawn) !== JSON.stringify(data.respawn);
  const keepsDimension = bedrock || dataVersion >= RESPAWN_DIMENSION_FORM;
  // Bedrock keeps a respawn point's block and dimension only: no facing, and Cubit sets it as /spawnpoint does.
  const keepsFacing = !bedrock && keepsDimension;
  const withPitch = !bedrock && dataVersion >= RESPAWN_PITCH_FORM;
  const setRespawn = (part: Partial<RespawnPoint>) => respawn && onRespawn({ ...respawn, ...part });
  /** A respawn point at a place: where the player stands, or where the camera is. */
  const respawnAt = (pos: [number, number, number], dimension: string, yaw: number, pitch: number) =>
    onRespawn({ pos: pos.map(Math.floor) as [number, number, number], dimension: keepsDimension ? dimension : 'minecraft:overworld', yaw: keepsFacing ? yaw : 0, pitch: withPitch ? pitch : 0, forced: bedrock || (respawn?.forced ?? true) });
  const dimensions = Object.keys(DIMENSION_NAMES);
  // Shown only: the block and its dimension (Bedrock keeps no facing for it).
  const respawnShown = (
    <>
      <span className="world-data-k">Respawn point</span>
      {respawn ? (
        <span className="mono">
          {respawn.pos.join(' ')} <span className="world-data-muted">in the {DIMENSION_NAMES[respawn.dimension] ?? respawn.dimension}</span>
        </span>
      ) : (
        <span className="world-data-muted">None: they come back at the world spawn.</span>
      )}
    </>
  );
  const respawnRows = readOnly ? respawnShown : (
    <>
      <span className="world-data-k">Respawn point</span>
      {respawn ? (
        <div className="world-data-inline world-data-wrap">
          {(['X', 'Y', 'Z'] as const).map((axis, i) => (
            <span key={axis} className="world-data-inline">
              <span className="world-data-muted">{axis}</span>
              <span className={respawnChanged && respawn.pos[i] !== data.respawn?.pos[i] ? 'world-data-changed-field' : ''}>
                <NumberField
                  label={`Respawn point ${axis}`}
                  value={respawn.pos[i]!}
                  min={i === 1 ? -2048 : -30_000_000}
                  max={i === 1 ? 2047 : 30_000_000}
                  onPoint={(p) => setRespawn({ pos: p })}
                  onCommit={(n) => setRespawn({ pos: respawn.pos.map((v, j) => (j === i ? n : v)) as [number, number, number] })}
                />
              </span>
            </span>
          ))}
        </div>
      ) : (
        <span className="world-data-muted">None: they come back at the world spawn.</span>
      )}
      {respawn && (
        <>
          <span className="world-data-k" />
          <div className="world-data-inline world-data-wrap">
            {keepsDimension ? (
              <select
                className={`select${respawnChanged && respawn.dimension !== data.respawn?.dimension ? ' world-data-changed-field' : ''}`}
                aria-label="Respawn point dimension"
                value={respawn.dimension}
                onChange={(e) => setRespawn({ dimension: e.target.value })}
              >
                {[...dimensions, ...(dimensions.includes(respawn.dimension) ? [] : [respawn.dimension])].map((d) => (
                  <option key={d} value={d}>
                    {DIMENSION_NAMES[d] ?? d}
                  </option>
                ))}
              </select>
            ) : (
              <span title="Before 1.16 a respawn point is always in the overworld">Overworld</span>
            )}
          </div>
          {keepsFacing && (
            <>
              <span className="world-data-k" />
              <div className="world-data-inline world-data-wrap">
                <span className={respawnChanged && respawn.yaw !== data.respawn?.yaw ? 'world-data-changed-field' : ''}>
                  <NumberField label="Respawn point facing" value={respawn.yaw} min={-360} max={360} decimals={1} onCommit={(n) => setRespawn({ yaw: n })} />
                </span>
                <span className="world-data-muted">degrees, {facingOf(respawn.yaw)}{withPitch ? ';' : ''}</span>
                {withPitch && (
                  <>
                    <span className={respawnChanged && respawn.pitch !== data.respawn?.pitch ? 'world-data-changed-field' : ''}>
                      <NumberField label="Respawn point looking up or down" value={respawn.pitch} min={-90} max={90} decimals={1} onCommit={(n) => setRespawn({ pitch: n })} />
                    </span>
                    <span className="world-data-muted">{Math.abs(respawn.pitch) < 1 ? 'looking ahead' : `looking ${Math.round(Math.abs(respawn.pitch))} degrees ${respawn.pitch < 0 ? 'up' : 'down'}`}</span>
                  </>
                )}
              </div>
            </>
          )}
          {!bedrock && (
            <>
              <span className="world-data-k" />
              <label
                className={`checkbox${respawnChanged && respawn.forced !== data.respawn?.forced ? ' world-data-changed-field' : ''}`}
                title="Without this, the game uses the point only while a bed or a charged respawn anchor is there, as when the player slept in a bed or used an anchor; /spawnpoint sets points that hold anywhere."
              >
                <input type="checkbox" checked={respawn.forced} onChange={(e) => setRespawn({ forced: e.target.checked })} />
                Holds without a bed or respawn anchor there
              </label>
            </>
          )}
        </>
      )}
      <span className="world-data-k" />
      <div className="world-data-inline world-data-wrap">
        <button
          className="button small"
          disabled={!has('pos_x')}
          title={keepsFacing ? 'The block the player stands on, the way they face' : keepsDimension ? 'The block the player stands on' : 'The block the player stands on; before 1.16 only in the overworld'}
          onClick={() => respawnAt([num('pos_x'), num('pos_y'), num('pos_z')], playerDimension, yaw, pitch)}
        >
          Where they stand
        </button>
        {camera && (
          <button
            className="button small"
            disabled={!cam || (!keepsDimension && cam.dimension !== 'overworld')}
            title={cam && !keepsDimension && cam.dimension !== 'overworld' ? 'Before 1.16 a respawn point is always in the overworld.' : 'The block the camera is in'}
            onClick={() => cam && respawnAt(cam.position, dimensionId(cam.dimension), yaw, 0)}
          >
            Where the camera is
          </button>
        )}
        {onPickPlace && (
          <button
            className="button small"
            title="Opens the view: click the block to come back on, in any dimension this version keeps"
            onClick={() =>
              onPickPlace(`Click the block ${name} should come back on.`, (place) => {
                const wrong = !keepsDimension && place.dimension !== 'overworld';
                setPlaceProblem(wrong ? 'Before 1.16 a respawn point is always in the overworld.' : null);
                if (!wrong) respawnAt(place.block, dimensionId(place.dimension), yaw, 0);
              })
            }
          >
            Pick in the view
          </button>
        )}
        {respawn && (
          <button className="button small" onClick={() => onRespawn(null)} title="They come back at the world spawn">
            Clear
          </button>
        )}
        {respawnChanged && <span className="world-data-was">was {respawnWords(data.respawn)}</span>}
      </div>
    </>
  );

  const whereCard = (
    <section className="world-data-card" aria-labelledby="wd-p-where">
      <h2 id="wd-p-where">Where</h2>
      <div className="world-data-rows">
        <span className="world-data-k">Position</span>
        <div className="world-data-inline world-data-wrap">
          {(['pos_x', 'pos_y', 'pos_z'] as const).map((k, i) => (
            <span key={k} className="world-data-inline">
              <span className="world-data-muted">{'XYZ'[i]}</span>
              {numberField(k, { min: i === 1 ? -20_000_000 : -30_000_000, max: i === 1 ? 20_000_000 : 30_000_000, decimals: 2 })}
            </span>
          ))}
        </div>
        <span className="world-data-k">Facing</span>
        <div className="world-data-inline world-data-wrap">
          {numberField('yaw', { min: -360, max: 360, decimals: 1 })}
          <span className="world-data-muted">degrees, {facingOf(yaw)};</span>
          {numberField('pitch', { min: -90, max: 90, decimals: 1 })}
          <span className="world-data-muted">{Math.abs(pitch) < 1 ? 'looking ahead' : `looking ${Math.round(Math.abs(pitch))} degrees ${pitch < 0 ? 'up' : 'down'}`}</span>
        </div>
        <span className="world-data-k">Dimension</span>
        <span>{dimension.charAt(0).toUpperCase() + dimension.slice(1)}</span>
        {!readOnly && <span className="world-data-k" />}
        {!readOnly && (
        <div className="world-data-inline world-data-wrap">
          <button
            className="button small"
            disabled={!spawn || !sameDimension(spawn.dimension)}
            title={spawn && !sameDimension(spawn.dimension) ? 'The world spawn is in another dimension; Cubit does not move players between dimensions.' : 'Stand on the world spawn'}
            onClick={() => spawn && moveTo(spawn.block[0] + 0.5, spawn.block[1], spawn.block[2] + 0.5)}
          >
            To the world spawn
          </button>
          {camera && (
            <button
              className="button small"
              disabled={!cam || !sameDimension(cam.dimension)}
              title={cam && !sameDimension(cam.dimension) ? 'The camera is in another dimension.' : 'Stand where the camera is'}
              onClick={() => cam && moveTo(Number(cam.position[0].toFixed(2)), Number(cam.position[1].toFixed(2)), Number(cam.position[2].toFixed(2)))}
            >
              Where the camera is
            </button>
          )}
          {onPickPlace && (
            <button className="button small" title="Opens the view: click the block to stand on, and come back here" onClick={() => onPickPlace(`Click the block ${name} should stand on.`, (place) => setPlaceProblem(onStandAt(place)))}>
              Pick in the view
            </button>
          )}
        </div>
        )}
        {placeProblem && <span className="world-data-k" />}
        {placeProblem && (
          <span className="world-data-error" role="alert">
            {placeProblem}
          </span>
        )}
        {respawnRows}
      </div>
    </section>
  );

  const stateCard = (
    <section className="world-data-card" aria-labelledby="wd-p-state">
      <h2 id="wd-p-state">State and abilities</h2>
      <div className="world-data-rows">
        {has('game_mode') && (
          <>
            <span className="world-data-k">Game mode</span>
            {readOnly ? (
              <span>{gameModeName(num('game_mode'))}</span>
            ) : (
            <div className="world-data-inline">
              <Choice
                label="Player game mode"
                className={changed('game_mode') ? 'world-data-changed-field' : undefined}
                value={num('game_mode')}
                onChange={(n) => onSet('game_mode', { kind: 'int', value: String(n) })}
                options={modes.map(([n, m]) => [n, m, n === 5 ? "Plays in the world's game mode" : undefined] as const)}
              />
              {was('game_mode')}
            </div>
            )}
          </>
        )}
        {has('health') && (
          <>
            <span className="world-data-k">Health</span>
            <div className="world-data-inline">
              {numberField('health', { min: 0, max: bedrock ? 20 : 1024, decimals: 1 })}
              <span className="world-data-muted">of 20</span>
              <span className="world-data-bar" aria-hidden="true">
                <span style={{ width: `${Math.min(100, (health / 20) * 100)}%` }} />
              </span>
              {was('health')}
            </div>
          </>
        )}
        {has('food') && (
          <>
            <span className="world-data-k">Food, saturation</span>
            <div className="world-data-inline">
              {numberField('food', { min: 0, max: 20 })}
              {has('saturation') && numberField('saturation', { min: 0, max: 20, decimals: 1 })}
              <span className="world-data-muted">each 0 to 20</span>
            </div>
          </>
        )}
        {has('xp_level') && (
          <>
            <span className="world-data-k">Experience</span>
            <div className="world-data-inline world-data-wrap">
              <span className="world-data-muted">Level</span>
              {numberField('xp_level', { min: 0, max: bedrock ? 24_791 : 21_863 })}
              {has('xp_progress') && (
                <>
                  <span className="world-data-muted">and</span>
                  <span className={changed('xp_progress') ? 'world-data-changed-field' : ''}>
                    <NumberField label={PLAYER_LABEL.xp_progress!} value={Math.round(num('xp_progress') * 100)} min={0} max={99} readOnly={locked('xp_progress')} onCommit={(n) => onSet('xp_progress', { kind: 'float', value: String(n / 100) })} />
                  </span>
                  <span className="world-data-muted">
                    % to the next level{has('xp_total') ? `, ${value('xp_total')?.value} points in all` : ''}
                  </span>
                </>
              )}
            </div>
          </>
        )}
        {has('air') && (
          <>
            <span className="world-data-k">Air</span>
            <div className="world-data-inline">
              {numberField('air', { min: -20, max: 300 })}
              <span className="world-data-muted">ticks{num('air') >= 300 ? ', full' : ''}</span>
            </div>
          </>
        )}
        {has('may_fly') && (
          <>
            <span className="world-data-k">Abilities</span>
            <div className="world-data-abilities">
              {flag('may_fly')}
              {flag('flying')}
              {flag('instabuild')}
              {flag('invulnerable')}
              {flag('may_build')}
            </div>
            {bedrock && !readOnly && (
              <>
                <span className="world-data-k" />
                <span className="world-data-note">Shown only: Cubit does not change a Bedrock player's abilities and speeds, as the game cannot be asked whether it keeps them.</span>
              </>
            )}
          </>
        )}
        {has('walk_speed') && (
          <>
            <span className="world-data-k">Speeds</span>
            <div className="world-data-inline">
              <span className="world-data-muted">Walk</span>
              {numberField('walk_speed', { min: 0, max: 1, decimals: 3 })}
              <span className="world-data-muted">Fly</span>
              {numberField('fly_speed', { min: 0, max: 1, decimals: 3 })}
              <span className="world-data-muted">the game's are 0.1 and 0.05</span>
            </div>
          </>
        )}
      </div>
    </section>
  );

  // Counted as they will be with the changes waiting.
  const filled = (c: ItemContainer, slots: readonly string[]) => slots.filter((s) => slotState(data, pending, c, s).stack).length;
  const inventoryCount = filled('inventory', [...MAIN_SLOTS, ...HOTBAR_SLOTS, ...ARMOUR_SLOTS, 'offhand']);
  const enderCount = filled('ender_chest', ENDER_SLOTS);
  const chosenSlot = num('selected_slot');
  const changeWords = { removed: ', taken out when saved', set: ', put in when saved', count: ', count changed when saved' } as const;
  /** A slot's look: its change of item or count, else a change to its extra data. */
  const look = (state: ReturnType<typeof slotState>) => state.change ?? (state.detailsChanged ? 'changed' : null);
  const slot = (c: ItemContainer, s: string) => {
    const state = slotState(data, pending, c, s);
    // A slot taken out still shows what goes, struck through.
    const shown = state.stack ?? (state.change === 'removed' ? state.was : null);
    const hotbarSelected = c === 'inventory' && has('selected_slot') && s === String(chosenSlot);
    const isSelected = selected === `${c}:${s}`;
    return (
      <button
        key={`${c}:${s}`}
        className={`world-data-slot${state.stack ? ' filled' : ''}${look(state) ? ` ${look(state)}` : ''}${shown?.details.enchantments.length ? ' enchanted' : ''}${hotbarSelected ? ' hotbar-selected' : ''}${isSelected ? ' selected' : ''}`}
        aria-label={`${slotName(c, s)}: ${shown ? `${shown.details.name?.text || named(shown.id)}${shown.count > 1 ? `, ${shown.count}` : ''}` : 'empty'}${state.change ? changeWords[state.change] : state.detailsChanged ? ', changed when saved' : ''}`}
        aria-pressed={isSelected}
        title={shown ? slotTitle(shown) : slotName(c, s)}
        onClick={() => setSelected(isSelected ? null : `${c}:${s}`)}
        onDoubleClick={() => {
          setSelected(`${c}:${s}`);
          if (!readOnly) openPicker();
        }}
      >
        {shown && (icons?.index.has(shown.id) ? <BlockIcon id={shown.id} sheet={icons} size={28} /> : <span className="world-data-slot-name">{named(shown.id)}</span>)}
        {shown && shown.count > 1 && <span className="world-data-slot-count">{shown.count}</span>}
      </button>
    );
  };
  const picked = selected
    ? (() => {
        const [c, s] = selected.split(':') as [ItemContainer, string];
        return { container: c, slot: s, ...slotState(data, pending, c, s) };
      })()
    : null;
  const openPicker = () => {
    onWantAllIcons();
    setPicking(true);
  };
  const pickedMax = picked?.stack ? (table.get(picked.stack.id)?.maxStack ?? 64) : 64;

  const inventoryCard = (
    <section className="world-data-card" aria-labelledby="wd-p-inv">
      <h2 id="wd-p-inv">
        Items
        <Choice
          label="Container"
          value={container}
          onChange={setContainer}
          options={[
            ['inventory', `Inventory ${inventoryCount}`],
            ['ender_chest', `Ender chest ${enderCount}`],
          ]}
        />
      </h2>
      <div className="world-data-items">
        {container === 'inventory' ? (
          <>
            <div className="world-data-inv-top">
              <div className="world-data-armour" role="group" aria-label="Armour">
                {ARMOUR_SLOTS.map((s) => slot('inventory', s))}
              </div>
              <div className="world-data-grid" role="group" aria-label="Inventory">
                {MAIN_SLOTS.map((s) => slot('inventory', s))}
              </div>
            </div>
            <div className="world-data-inv-bottom">
              {offHand && (
                <div className="world-data-slot-group">
                  <span className="world-data-muted">Off hand</span>
                  {slot('inventory', 'offhand')}
                </div>
              )}
              <div className="world-data-slot-group">
                <span className="world-data-muted">Hotbar{has('selected_slot') ? `, slot ${chosenSlot + 1} selected` : ''}</span>
                <div className="world-data-grid" role="group" aria-label="Hotbar">
                  {HOTBAR_SLOTS.map((s) => slot('inventory', s))}
                </div>
              </div>
            </div>
          </>
        ) : (
          <div className="world-data-grid" role="group" aria-label="Ender chest">
            {ENDER_SLOTS.map((s) => slot('ender_chest', s))}
          </div>
        )}
      </div>
    </section>
  );

  const slotCard = (
    <section className="world-data-card world-data-slot-card" aria-labelledby="wd-p-slot">
      <h2 id="wd-p-slot">
        <span className="world-data-slot-title" title={picked ? `${slotName(picked.container, picked.slot)}${picked.stack ? `: ${named(picked.stack.id)}` : ''}` : undefined}>
          {picked ? `${slotName(picked.container, picked.slot)}${picked.stack ? `: ${named(picked.stack.id)}` : ''}` : 'Slot'}
        </span>
        {picked && !readOnly && (
          <span className="world-data-inline">
            {(picked.change || picked.detailsChanged) && (
              <button className="button small" onClick={() => onUndoSlot(picked.container, picked.slot)}>
                <Icon name="undo" size={12} />
                {picked.change === 'removed' ? 'Keep it' : 'Undo'}
              </button>
            )}
            <button className="button small" disabled={!items} onClick={openPicker} title={items ? 'Choose an item for this slot (double-click a slot)' : 'Reading the items of this version'}>
              <Icon name="replace" size={12} />
              {picked.stack ? 'Replace' : 'Put an item'}
            </button>
            {picked.stack && (
              <button className="button small" onClick={() => onRemove(picked.container, picked.slot)}>
                <Icon name="trash" size={12} />
                Take out
              </button>
            )}
          </span>
        )}
      </h2>
      <div className="world-data-rows">
        {!picked ? (
          <span className="world-data-muted world-data-span">{readOnly ? 'Choose a slot to see its item.' : 'Choose a slot to see its item; double-click one to put an item in.'}</span>
        ) : !picked.stack ? (
          <span className="world-data-muted world-data-span">{picked.change === 'removed' ? 'Taken out when you save.' : 'Empty.'}</span>
        ) : (
          <>
            <span className="world-data-k">Item</span>
            <span className="world-data-inline">
              {icons?.index.has(picked.stack.id) && <BlockIcon id={picked.stack.id} sheet={icons} size={32} />}
              <span className="mono world-data-soft">{picked.stack.id}</span>
            </span>
            <span className="world-data-k">Count</span>
            <span className="world-data-inline">
              <span className={picked.change === 'count' || picked.change === 'set' ? 'world-data-changed-field' : ''}>
                <NumberField label="Count" value={picked.stack.count} min={1} max={pickedMax} readOnly={readOnly} onCommit={(n) => onCount(picked.container, picked.slot, n)} />
              </span>
              <span className="world-data-muted">{pickedMax === 1 ? 'does not stack' : `stacks to ${pickedMax}`}</span>
              {picked.change === 'count' && picked.was && <span className="world-data-was">was {picked.was.count}</span>}
            </span>
            {readOnly ? (
              <>
                {picked.stack.details.name && (
                  <>
                    <span className="world-data-k">Name</span>
                    <span>{picked.stack.details.name.text}</span>
                  </>
                )}
                {picked.stack.details.lore.length > 0 && (
                  <>
                    <span className="world-data-k">Lore</span>
                    <div className="world-data-stack">
                      {picked.stack.details.lore.map((l, i) => (
                        <span key={i}>{l.text}</span>
                      ))}
                    </div>
                  </>
                )}
                {picked.stack.details.enchantments.length > 0 && (
                  <>
                    <span className="world-data-k">Enchantments</span>
                    <div className="world-data-stack">
                      {picked.stack.details.enchantments.map((e) => (
                        <span key={e.id}>{enchantmentText(e.id, e.level, enchantmentNames)}</span>
                      ))}
                    </div>
                  </>
                )}
                {picked.stack.details.damage !== null && (
                  <>
                    <span className="world-data-k">Damage</span>
                    <span>{picked.stack.details.damage}</span>
                  </>
                )}
              </>
            ) : (
            <ItemDetailsEditor
              key={`${picked.container}:${picked.slot}:${picked.stack.id}`}
              id={picked.stack.id}
              details={picked.stack.details}
              base={picked.detailsBase ?? picked.stack.details}
              maxDamage={table.get(picked.stack.id)?.maxDamage ?? 0}
              itemName={named(picked.stack.id)}
              enchantments={enchantments}
              hex={dataVersion >= 2566}
              bedrock={bedrock}
              onChange={(next) => onDetails(picked.container, picked.slot, next)}
            />
            )}
            {picked.change === 'set' && picked.was && (
              <span className="world-data-note world-data-span">
                Replaces {picked.was.count > 1 ? `${picked.was.count} ` : ''}
                {named(picked.was.id)}
                {picked.was.extra.length ? ' and its extra data' : ''} when you save.
              </span>
            )}
          </>
        )}
      </div>
      {picking && picked && items && !readOnly && (
        <ItemPicker
          slot={slotName(picked.container, picked.slot)}
          items={items}
          icons={icons}
          start={picked.stack ? { id: picked.stack.id, count: picked.stack.count } : undefined}
          onCancel={() => setPicking(false)}
          onPick={(id, count) => {
            setPicking(false);
            onPut(picked.container, picked.slot, id, count);
          }}
        />
      )}
    </section>
  );

  return (
    <>
      {head}
      <div className="world-data-columns world-data-player-columns">
        <div className="world-data-stack-col">
          {whereCard}
          {stateCard}
        </div>
        <div className="world-data-stack-col">
          {inventoryCard}
          {slotCard}
        </div>
      </div>
    </>
  );
}
