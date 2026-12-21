/**
 * World data: everything in a world that is not blocks, as one page of its
 * own. Sections down the left, the section in the middle, and on the right
 * every edit waiting to be saved, each with Undo. Nothing is written until
 * Save, which backs the world up first and refuses while the game has the
 * world open.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { viewStartFor } from '../lib/players';
import { drawIcons, type IconSheet } from '../view/icons';

import { api } from '../api';
import { baseName, formatDate } from '../lib/format';
import {
  clockOf,
  DIFFICULTIES,
  editKey,
  facingOf,
  GAME_MODES,
  gameModeName,
  offDefault,
  ruleGroups,
  ruleName,
  ruleValue,
  detailsChange,
  detailsKey,
  detailsWords,
  dimensionOf,
  itemIn,
  itemName,
  lookoutFor,
  playerBlock,
  playerLabel,
  sameValue,
  settingValue,
  slotKey,
  slotName,
  spawnOf,
  stackText,
  respawnOf,
  respawnWords,
  saveOrder,
  slotState,
  ticksText,
  withEdit,
  withoutEdit,
  type Pending,
  type PendingEdit,
  type Spawn,
} from '../lib/worldData';
export type { Spawn };
import type { RawNode } from '../shared/api';
import type { DataRule, DataValue, EnchantmentTableEntry, ItemContainer, ItemDetails, ItemStack, ItemTableEntry, PlayerData, PlayerInfo, RespawnPoint, ViewStart, WorldData, WorldInfo } from '../shared/api';
import { ConfirmDialog } from './ConfirmDialog';
import { faceUrl } from './faceUrl';
import { PLAYER_LABEL, PlayerSection, playerShown } from './PlayerSection';
import { RawDataSection, type KnownTag, type RawSource } from './RawDataSection';
import { Icon } from './Icon';
import { NumberField } from './NumberField';
import './WorldDataPage.css';

/** general, rules, or player:<file>. */
type Section = string;

/** A place in the 3D view to mark: the world spawn or a player. */
export interface Marks {
  spawn: Spawn | null;
  players: Spawn[];
  /** The respawn points of the players read, with the changes waiting. */
  respawns: Spawn[];
}

interface Props {
  folder: string;
  world: WorldInfo;
  /** What Back returns to, such as "Library" or "World". */
  backLabel: string;
  onClose(): void;
  /** Shows the world spawn in the 3D view; absent when the page was opened from the library. */
  onShowSpawn?(spawn: Spawn): void;
  /**
   * Set when the page lives over the world view: Back only hides it and the
   * changes stay for later, the view's toolbar counting them. Hidden, it
   * takes no keys.
   */
  hidden?: boolean;
  /** The number of changes not saved, after each change. */
  onPendingChange?(count: number): void;
  /** The world's data changed on disk. */
  onSaved?(): void;
  /** The world's data as read, after each read: the world view marks the spawn from it. */
  onData?(data: WorldData): void;
  /** The spawn and the players where they will be with the changes waiting, after each change: the world view marks them. */
  onMarks?(marks: Marks): void;
  /** Shows a place in the 3D view (the world view): a player. */
  onShowPlace?(start: ViewStart): void;
  /** Opens the world in the 3D view at a place (the library). */
  onOpenAt?(start: ViewStart): void;
  /** Where the camera is (the world view), for "Where the camera is". */
  camera?(): { position: [number, number, number]; dimension: Spawn['dimension'] } | null;
}

const SETTING_LABEL: Record<string, string> = {
  name: 'Name',
  game_mode: 'Game mode',
  allow_commands: 'Commands',
  difficulty: 'Difficulty',
  hardcore: 'Hardcore',
  difficulty_locked: 'Difficulty locked',
  spawn_x: 'Spawn X',
  spawn_y: 'Spawn Y',
  spawn_z: 'Spawn Z',
  spawn_angle: 'Spawn facing',
  day_time: 'Time of day',
  raining: 'Raining',
  thundering: 'Thundering',
  rain_time: 'Rain starts in',
  thunder_time: 'Thunder starts in',
  clear_weather_time: 'Clear for',
  trader_chance: 'Wandering trader chance',
  trader_delay: 'Wandering trader next try',
  spawn_dimension: 'Spawn dimension',
  game_time: 'Time played',
  last_played: 'Last played',
  seed: 'Seed',
};

const title = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** A value as the list of changes names it. */
function shown(key: string, v: DataValue): string {
  if (key === 'game_mode') return GAME_MODES[Number(v.value)] ?? v.value;
  if (key === 'difficulty') return title(v.value);
  if (key === 'day_time') return `${clockOf(Number(v.value)).text} (${v.value})`;
  if (v.kind === 'bool') return v.value === 'true' ? 'On' : 'Off';
  return v.value;
}

type PlayerState = { data: PlayerData | null; error: string | null };

export function WorldDataPage({ folder, world, backLabel, onClose, onShowSpawn, onSaved, onData, hidden = false, onPendingChange, onMarks, onShowPlace, onOpenAt, camera }: Props) {
  const [data, setData] = useState<WorldData | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [section, setSection] = useState<Section>('general');
  const [pending, setPending] = useState<Pending>({});
  const [filter, setFilter] = useState('');
  const [changedOnly, setChangedOnly] = useState(false);
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  /** What leaving does once the changes are given up, and its button's words: go back, or open the world at a player. */
  const [confirmLeave, setConfirmLeave] = useState<null | { go: () => void; words: string }>(null);
  const [players, setPlayers] = useState<PlayerInfo[]>([]);
  const [faces, setFaces] = useState<Map<string, string>>(new Map());
  const [playerData, setPlayerData] = useState<Record<string, PlayerState>>({});

  /** The players read so far, read again after a save. */
  const readFiles = useRef(new Set<string>());
  const readPlayer = useCallback(
    (file: string) => {
      readFiles.current.add(file);
      setPlayerData((p) => ({ ...p, [file]: { data: p[file]?.data ?? null, error: null } }));
      api.world.playerData(folder, file).then(
        (d) => setPlayerData((p) => ({ ...p, [file]: { data: d, error: null } })),
        (e: Error) => setPlayerData((p) => ({ ...p, [file]: { data: null, error: e.message } })),
      );
    },
    [folder],
  );

  // Read again after a save: Raw data reads its files again when this changes.
  const [epoch, setEpoch] = useState(0);
  const load = useCallback(() => {
    setLoadError(null);
    setEpoch((n) => n + 1);
    api.world.data(folder).then(
      (d) => {
        setData(d);
        onData?.(d);
      },
      (e: Error) => setLoadError(e.message),
    );
    api.world.players(folder).then(
      (list) => {
        // The host first, then as the game last saw them.
        setPlayers([...list.players].sort((a, b) => Number(b.host) - Number(a.host)));
        const uuids = list.players.map((p) => p.uuid).filter((u): u is string => u !== null).slice(0, 1000);
        if (uuids.length > 0) {
          void api.world.faces(folder, uuids).then((drawn) => {
            const next = new Map<string, string>();
            drawn.forEach((f, i) => f.face && next.set(uuids[i]!, faceUrl(f.face)));
            setFaces(next);
          });
        }
      },
      () => setPlayers([]),
    );
    // Players read before are read again: a save changed them.
    for (const file of readFiles.current) readPlayer(file);
    // onData is the caller's; reading again when it changes would loop.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [folder, readPlayer]);
  useEffect(load, [load]);

  // Item icons for every item of the players read, drawn into one sheet;
  // drawn again when a player brings items the sheet lacks.
  const [itemSheet, setItemSheet] = useState<{ sheet: IconSheet; ids: Set<string> } | null>(null);
  // The items of the world's version, for the picker and stack sizes; with
  // the picker once opened, a picture of every one.
  const [itemTable, setItemTable] = useState<ItemTableEntry[] | null>(null);
  const [allIcons, setAllIcons] = useState(false);
  const dataVersion = data?.dataVersion;
  // A Bedrock world's items and enchantments are Bedrock's, named as Java's where Java has them.
  // Those of a world from before 1.13 are what its own Minecraft has.
  const tableOf = world.edition === 'bedrock' ? 'bedrock' : world.era ? (world.era as `1.${number}`) : dataVersion;
  useEffect(() => {
    if (tableOf === undefined) return;
    let stale = false;
    api.world.items(tableOf).then(
      (t) => !stale && setItemTable(t),
      () => !stale && setItemTable([]),
    );
    return () => {
      stale = true;
    };
  }, [tableOf]);
  const itemNames = useMemo(() => new Map((itemTable ?? []).map((i) => [i.id, i.name])), [itemTable]);
  // The enchantments of the world's version, for the slot's enchantments and the list's words.
  const [enchantmentTable, setEnchantmentTable] = useState<EnchantmentTableEntry[] | null>(null);
  useEffect(() => {
    if (tableOf === undefined) return;
    let stale = false;
    api.world.enchantments(tableOf).then(
      (t) => !stale && setEnchantmentTable(t),
      () => !stale && setEnchantmentTable([]),
    );
    return () => {
      stale = true;
    };
  }, [tableOf]);
  const enchantmentNames = useMemo(() => new Map((enchantmentTable ?? []).map((e) => [e.id, e])), [enchantmentTable]);
  const itemIds = useMemo(() => {
    const ids = new Set<string>();
    for (const p of Object.values(playerData)) for (const i of p.data?.items ?? []) ids.add(i.id);
    for (const e of Object.values(pending)) if (e.target === 'set_item') ids.add(e.value.value);
    if (allIcons) for (const i of itemTable ?? []) ids.add(i.id);
    return [...ids].sort();
  }, [playerData, pending, allIcons, itemTable]);
  useEffect(() => {
    if (itemIds.length === 0 || itemIds.every((id) => itemSheet?.ids.has(id))) return;
    let stale = false;
    api.world
      .itemIcons(folder, itemIds.slice(0, 2048))
      .then(async (drawn) => {
        if (stale || !drawn) return;
        const sheet = await drawIcons(drawn.icons, drawn.level0, drawn.size);
        if (stale) return URL.revokeObjectURL(sheet.url);
        setItemSheet({ sheet, ids: new Set(itemIds) });
      })
      // Without icons the slots name their items.
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [folder, itemIds, itemSheet]);
  // A sheet replaced, or the page gone: its picture is let go.
  useEffect(
    () => () => {
      if (itemSheet) URL.revokeObjectURL(itemSheet.sheet.url);
    },
    [itemSheet],
  );

  // A player's section reads them when first shown.
  const shownPlayer = section.startsWith('player:') ? section.slice('player:'.length) : null;
  useEffect(() => {
    if (shownPlayer && !playerData[shownPlayer]) readPlayer(shownPlayer);
  }, [shownPlayer, playerData, readPlayer]);

  const edits = Object.values(pending);
  const count = edits.length;
  useEffect(() => onPendingChange?.(count), [count, onPendingChange]);
  // Over the world view, Back keeps the changes; on its own, it asks first.
  const keeps = onPendingChange !== undefined;

  const setSetting = (key: string, value: DataValue) => {
    if (!data) return;
    const s = data.settings.find((x) => x.key === key);
    if (!s || !s.editable) return;
    setNotice(null);
    setPending((p) => withEdit(p, { target: 'setting', key, value, from: s.value, label: SETTING_LABEL[key] ?? key, section: 'general', where: 'General', writtenTo: s.file }));
  };
  const setRule = (rule: DataRule, value: DataValue) => {
    if (!data) return;
    setNotice(null);
    setPending((p) => withEdit(p, { target: 'rule', key: rule.id, value, from: rule.value, label: ruleName(rule), section: 'rules', where: 'Game rules', writtenTo: data.rulesFile }));
  };
  const playerNamed = (file: string) => {
    const info = players.find((p) => p.file === file);
    return info ? playerLabel(info) : file;
  };
  const setPlayerValue = (file: string, key: string, value: DataValue) => {
    const v = playerData[file]?.data?.values.find((x) => x.key === key);
    if (!v || !v.editable) return;
    setNotice(null);
    setPending((p) => withEdit(p, { target: 'player', key, file, value, from: v.value, label: PLAYER_LABEL[key] ?? key, section: `player:${file}`, where: playerNamed(file), writtenTo: file }));
  };
  // ----- Raw data: changes to tags as stored, named by their path in the file as read.
  const rawBase = (file: string, path: string[]) => ({ file, path, label: [file, ...path].join(' > '), section: 'raw', where: 'Raw data', writtenTo: file });
  /** New tags appended to a list each need a key of their own. */
  const appends = useRef(0);
  const rawHandlers = {
    onSet: (file: string, path: string[], node: RawNode, text: string, kind: string) => {
      setNotice(null);
      setPending((p) => withEdit(p, { ...rawBase(file, path), target: 'raw_set', key: JSON.stringify(path), value: { kind: 'text', value: text }, from: { kind: 'text', value: node.value ?? '' }, rawKind: kind }));
    },
    onRemove: (file: string, path: string[], node: RawNode) => {
      setNotice(null);
      setPending((p) => withEdit(p, { ...rawBase(file, path), target: 'raw_remove', key: JSON.stringify(path), value: { kind: 'text', value: '' }, from: { kind: 'text', value: node.value ?? node.kind } }));
    },
    onAdd: (file: string, path: string[], name: string | null, text: string, kind: string) => {
      setNotice(null);
      const key = JSON.stringify([...path, name ?? `#${++appends.current}`]);
      setPending((p) =>
        withEdit(p, {
          ...rawBase(file, [...path, name ?? 'new item']),
          path,
          target: 'raw_add',
          key,
          ...(name !== null ? { rawKey: name } : {}),
          value: { kind: 'text', value: text },
          from: { kind: 'text', value: '' },
          rawKind: kind,
        }),
      );
    },
    onUndo: (edit: PendingEdit) => setPending((p) => withoutEdit(p, edit)),
  };
  /** The player a data file holds, by the UUID it is named for; the host's copy the game does not read says so. */
  const rawPlayerOf = (f: string): string | null => {
    const uuid = /^(?:playerdata|players\/data)\/([0-9a-f-]{36})\.dat$/i.exec(f)?.[1]?.toLowerCase();
    const info = uuid ? players.find((p) => p.uuid?.toLowerCase() === uuid) : undefined;
    if (!info) return null;
    return info.file === f ? playerLabel(info) : `${playerLabel(info)}, older copy`;
  };
  /** The world's data files, for Raw data. */
  const rawSource = useMemo<RawSource>(() => ({ list: () => api.world.rawFiles(folder), read: (file) => api.world.rawRead(folder, file) }), [folder]);
  /** What Cubit's pages call a tag Raw data shows, its change waiting there, and the way there. */
  const knownTag = (code: string, file: string): KnownTag => {
    const [kind, key = ''] = code.split(/:(.*)/s) as [string, string?];
    const playerFile = file === 'level.dat' ? (players.find((p) => p.host && p.file === 'level.dat')?.file ?? 'level.dat') : file;
    const go = (s: Section) => () => setSection(s);
    if (kind === 'setting') {
      const waiting = pending[editKey('setting', key)];
      return { label: SETTING_LABEL[key] ?? key, waiting: waiting ? shown(key, waiting.value) : null, page: 'General', go: go('general') };
    }
    if (kind === 'rule') {
      const rule = data?.rules.find((r) => r.id === key);
      const waiting = pending[editKey('rule', key)];
      return { label: rule ? ruleName(rule) : key, waiting: waiting ? waiting.value.value : null, page: 'Game rules', go: go('rules') };
    }
    const page = players.some((p) => p.file === playerFile) ? `player:${playerFile}` : 'general';
    if (kind === 'player') {
      const waiting = pending[editKey('player', key, playerFile)];
      return { label: PLAYER_LABEL[key] ?? key, waiting: waiting ? playerShown(key, waiting.value) : null, page: 'the player', go: go(page) };
    }
    return { label: kind === 'items' ? 'Items' : 'Respawn point', waiting: null, page: 'the player', go: go(page) };
  };
  /** A player's respawn point set, or cleared with null; back to theirs, no change. */
  const setRespawn = (file: string, respawn: RespawnPoint | null) => {
    const player = playerData[file]?.data;
    if (!player) return;
    setNotice(null);
    setPending((p) =>
      withEdit(p, {
        target: 'respawn',
        key: 'respawn',
        file,
        respawn,
        value: { kind: 'text', value: JSON.stringify(respawn) },
        from: { kind: 'text', value: JSON.stringify(player.respawn) },
        label: 'Respawn point',
        section: `player:${file}`,
        where: playerNamed(file),
        writtenTo: file,
      }),
    );
  };
  /** A change to a slot, for the list: what it was, what it will be. */
  const slotEdit = (file: string, container: ItemContainer, slot: string, edit: Pick<PendingEdit, 'target' | 'value' | 'from' | 'count'>, words: string): PendingEdit => ({
    ...edit,
    key: slot,
    container,
    file,
    label: `${slotName(container, slot)}: ${words}`,
    section: `player:${file}`,
    where: playerNamed(file),
    writtenTo: file,
  });
  const stackWords = (s: ItemStack | null) => (s ? stackText(s.id, s.count, itemNames) : 'empty');
  /** The pending edits without a slot's change to its extra data: a stack replaced or taken out takes it along. */
  const dropDetails = (p: Pending, file: string, c: ItemContainer, s: string): Pending => {
    const { [detailsKey(file, c, s)]: _, ...rest } = p;
    return rest;
  };
  const slotHandlers = (file: string) => {
    const player = playerData[file]?.data;
    const was = (c: ItemContainer, s: string) => (player ? itemIn(player, c, s) : null);
    return {
      onDetails: (c: ItemContainer, s: string, next: ItemDetails) => {
        if (!player) return;
        setNotice(null);
        setPending((p) => {
          const state = slotState(player, p, c, s);
          if (!state.stack || !state.detailsBase) return p;
          const change = detailsChange(state.detailsBase, next);
          if (!change) return dropDetails(p, file, c, s);
          return {
            ...dropDetails(p, file, c, s),
            [detailsKey(file, c, s)]: {
              target: 'item_details',
              key: s,
              container: c,
              file,
              details: change,
              value: { kind: 'text', value: JSON.stringify(change) },
              from: { kind: 'text', value: '' },
              label: `${slotName(c, s)}: ${itemNames.get(state.stack.id) ?? itemName(state.stack.id)}`,
              section: `player:${file}`,
              where: playerNamed(file),
              writtenTo: file,
            },
          };
        });
      },
      onRemove: (c: ItemContainer, s: string) => {
        const before = was(c, s);
        setNotice(null);
        setPending((p) =>
          before
            ? withEdit(dropDetails(p, file, c, s), slotEdit(file, c, s, { target: 'remove_item', value: { kind: 'text', value: '' }, from: { kind: 'text', value: before.id } }, stackWords(before)))
            : // Only a stack put in by a change waiting: taking it out is taking the change back.
              withoutEdit(dropDetails(p, file, c, s), { target: 'remove_item', key: s, file, container: c, value: { kind: 'text', value: '' } }),
        );
      },
      onPut: (c: ItemContainer, s: string, id: string, count: number) => {
        const before = was(c, s);
        setNotice(null);
        // The same item and count the world has, with no extra data to lose: no change.
        if (before && before.id === id && before.count === count && before.extra.length === 0) {
          setPending((p) => withoutEdit(dropDetails(p, file, c, s), { target: 'set_item', key: s, file, container: c, value: { kind: 'text', value: id } }));
          return;
        }
        setPending((p) =>
          withEdit(
            dropDetails(p, file, c, s),
            slotEdit(file, c, s, { target: 'set_item', value: { kind: 'text', value: id }, from: { kind: 'text', value: stackWords(before) }, count }, stackText(id, count, itemNames)),
          ),
        );
      },
      onCount: (c: ItemContainer, s: string, count: number) => {
        if (!player) return;
        setNotice(null);
        const waiting = pending[slotKey(file, c, s)];
        const before = was(c, s);
        if (waiting?.target === 'set_item') {
          // A stack put in by a change waiting: that change gets the count.
          const id = waiting.value.value;
          setPending((p) => withEdit(p, { ...waiting, count, label: `${slotName(c, s)}: ${stackText(id, count, itemNames)}` }));
        } else if (before) {
          setPending((p) =>
            withEdit(p, slotEdit(file, c, s, { target: 'item_count', value: { kind: 'int', value: String(count) }, from: { kind: 'int', value: String(before.count) }, count }, itemNames.get(before.id) ?? itemName(before.id))),
          );
        }
      },
      onUndoSlot: (c: ItemContainer, s: string) => setPending((p) => withoutEdit(dropDetails(p, file, c, s), { target: 'item_count', key: s, file, container: c, value: { kind: 'int', value: '' } })),
    };
  };

  // The places the world view marks, as they will be with the changes waiting.
  const spawnNow = data ? spawnOf(data, pending) : null;
  const marks = useMemo<Marks>(() => {
    const at = players.flatMap((info): Spawn[] => {
      const loaded = playerData[info.file]?.data;
      if (loaded) {
        const b = playerBlock(loaded, pending);
        return b ? [b] : [];
      }
      const start = viewStartFor(info);
      return start && info.position ? [{ block: info.position.map(Math.floor) as [number, number, number], dimension: start.dimension }] : [];
    });
    const respawns = players.flatMap((info): Spawn[] => {
      const loaded = playerData[info.file]?.data;
      const r = loaded ? respawnOf(loaded, pending) : null;
      return r ? [{ block: r.pos, dimension: dimensionOf(r.dimension) }] : [];
    });
    return { spawn: spawnNow, players: at, respawns };
    // spawnNow follows data and pending.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [players, playerData, pending, data]);
  useEffect(() => onMarks?.(marks), [marks, onMarks]);

  const save = async () => {
    if (count === 0 || saving) return;
    setSaving(true);
    setNotice(null);
    try {
      const r = await api.world.saveData(
        folder,
        saveOrder(edits).map((e) => ({
          target: e.target,
          key: e.key,
          value: e.value,
          ...(e.file ? { file: e.file } : {}),
          ...(e.container ? { container: e.container } : {}),
          ...(e.count !== undefined ? { count: e.count } : {}),
          ...(e.details ? { details: e.details } : {}),
          ...(e.target === 'respawn' ? { respawn: e.respawn ?? null } : {}),
          ...(e.path ? { path: e.path } : {}),
          ...(e.rawKey !== undefined ? { rawKey: e.rawKey } : {}),
        })),
      );
      setPending({});
      load();
      onSaved?.();
      setNotice({ text: `Saved ${r.edits} ${r.edits === 1 ? 'change' : 'changes'} into the world. A backup was taken first.`, error: false });
    } catch (e) {
      setNotice({ text: `Not saved: ${(e as Error).message}`, error: true });
    } finally {
      setSaving(false);
    }
  };

  /** Leaves the page by `go`, asking first where changes would be lost. */
  const leaveBy = (go: () => void, words = 'Discard and go back') => (count > 0 && !keeps ? setConfirmLeave({ go, words }) : go());
  const leave = () => leaveBy(onClose);

  // Ctrl+S saves while the page is shown.
  useEffect(() => {
    if (hidden) return;
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        void save();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const changedIn = (s: Section) => edits.filter((e) => e.section === s).length;
  /** A world whose data Cubit reads only: every value shown, none offered to change. */
  const readOnly = data !== null && !data.editable;
  const bedrock = world.edition === 'bedrock';

  return (
    <div className="world-data" hidden={hidden}>
      <div className="world-data-toolbar">
        <button className="button quiet world-data-back" onClick={leave}>
          <Icon name="arrowLeft" />
          {backLabel}
        </button>
        <span className="world-data-name" title={world.name}>
          {world.name}
        </span>
        {world.version && <span className="badge">{world.version}</span>}
        <span className="world-data-spacer" />
        {readOnly ? (
          <span className="badge" title="Cubit reads this world's settings, game rules and players; it does not change them.">
            Read only
          </span>
        ) : (
          <>
            {count > 0 && <span className="badge warning">{count === 1 ? '1 change not saved' : `${count} changes not saved`}</span>}
            <button className="button" disabled={count === 0 || saving} onClick={() => setPending({})}>
              <Icon name="trash" />
              Discard
            </button>
            <button className="button primary" disabled={count === 0 || saving} onClick={() => void save()} title="Ctrl+S">
              <Icon name="save" />
              {saving ? 'Saving...' : 'Save'}
            </button>
          </>
        )}
      </div>
      <div className="world-data-body">
        <nav className="world-data-rail" aria-label="World data">
          <div className="world-data-group">World</div>
          {(['general', 'rules'] as const).map((s) => (
            <button key={s} className={`world-data-link${section === s ? ' active' : ''}`} aria-current={section === s ? 'page' : undefined} onClick={() => setSection(s)}>
              <span>{s === 'general' ? 'General' : 'Game rules'}</span>
              {changedIn(s) > 0 ? (
                <span className="world-data-changed">{changedIn(s) === 1 ? '1 change' : `${changedIn(s)} changes`}</span>
              ) : s === 'rules' && data ? (
                <span className="world-data-count">{data.rules.length}</span>
              ) : null}
            </button>
          ))}
          <div className="world-data-group">Players</div>
          {players.length === 0 ? (
            <span className="world-data-rail-none">No player has played here yet.</span>
          ) : (
            players.map((p) => {
              const s = `player:${p.file}`;
              const n = changedIn(s);
              return (
                <button key={s} className={`world-data-link${section === s ? ' active' : ''}`} aria-current={section === s ? 'page' : undefined} onClick={() => setSection(s)} title={p.uuid ?? undefined}>
                  <span className="world-data-link-player">
                    {p.uuid && faces.get(p.uuid) ? <img className="world-data-face small" src={faces.get(p.uuid)} alt="" /> : <span className="world-data-face small world-data-face-none" aria-hidden="true" />}
                    <span className="world-data-link-name">{playerLabel(p)}</span>
                  </span>
                  {n > 0 ? <span className="world-data-changed">{n === 1 ? '1 change' : `${n} changes`}</span> : p.host ? <span className="world-data-count">host</span> : null}
                </button>
              );
            })
          )}
          {/* Raw data shows a Java world's files; a Bedrock world keeps its data in its database. */}
          {data && !readOnly && !bedrock && (
            <>
              <div className="world-data-group">Everything</div>
              <button className={`world-data-link${section === 'raw' ? ' active' : ''}`} aria-current={section === 'raw' ? 'page' : undefined} onClick={() => setSection('raw')}>
                <span>Raw data</span>
                {changedIn('raw') > 0 ? <span className="world-data-changed">{changedIn('raw') === 1 ? '1 change' : `${changedIn('raw')} changes`}</span> : null}
              </button>
            </>
          )}
        </nav>
        <main className={`world-data-content${section === 'raw' ? ' raw' : ''}`}>
          {loadError ? (
            <p className="world-data-error" role="alert">
              The world's data could not be read: {loadError}
            </p>
          ) : !data ? (
            <p className="world-data-muted">Reading the world's data...</p>
          ) : section === 'general' ? (
            <General data={data} world={world} folder={folder} pending={pending} onSet={setSetting} onShowSpawn={onShowSpawn} readOnly={readOnly} />
          ) : section === 'raw' && !readOnly && !bedrock ? (
            <RawDataSection source={rawSource} epoch={epoch} pending={pending} known={knownTag} fileLabel={rawPlayerOf} {...rawHandlers} />
          ) : section === 'rules' ? (
            <Rules data={data} pending={pending} filter={filter} onFilter={setFilter} changedOnly={changedOnly} onChangedOnly={setChangedOnly} onSet={setRule} readOnly={readOnly} />
          ) : (
            (() => {
              const info = players.find((p) => `player:${p.file}` === section);
              if (!info) return <p className="world-data-muted">This player is no longer in the world.</p>;
              const state = playerData[info.file];
              const loaded = state?.data ?? null;
              const block = loaded ? playerBlock(loaded, pending) : null;
              const start = block ? { dimension: block.dimension, ...lookoutFor(block.block) } : null;
              const opening = viewStartFor(info);
              return (
                <PlayerSection
                  key={info.file}
                  info={info}
                  data={loaded}
                  error={state?.error ?? null}
                  face={info.uuid ? (faces.get(info.uuid) ?? null) : null}
                  icons={itemSheet?.sheet ?? null}
                  pending={pending}
                  spawn={spawnNow}
                  camera={camera}
                  onSet={(key, value) => setPlayerValue(info.file, key, value)}
                  onRespawn={(r) => setRespawn(info.file, r)}
                  items={itemTable}
                  enchantments={enchantmentTable}
                  dataVersion={data?.dataVersion ?? 0}
                  onWantAllIcons={() => setAllIcons(true)}
                  {...slotHandlers(info.file)}
                  showLabel={onShowPlace ? 'Show in view' : 'Open the view here'}
                  bedrock={world.edition === 'bedrock'}
                  onShow={
                    onShowPlace && start
                      ? () => onShowPlace(start)
                      : onOpenAt && opening
                        ? () => leaveBy(() => onOpenAt(opening), 'Discard and open the world')
                        : undefined
                  }
                />
              );
            })()
          )}
        </main>
        <aside className="world-data-changes" aria-label={readOnly ? 'Read only' : 'Changes not saved'}>
          <h2>{readOnly ? 'Read only' : 'Changes not saved'}</h2>
          <p className="world-data-muted">{readOnly ? "Cubit reads this world's settings, game rules and players, and does not change them." : bedrock ? "Written into the world's level.dat and database when you save, after a backup, while the game does not have it open." : 'Written into the world when you save, after a backup.'}</p>
          {readOnly ? null : count === 0 ? (
            <p className="world-data-none">Nothing changed yet.</p>
          ) : (
            <ul className="world-data-list">
              {edits.map((e) => (
                <li key={editKey(e.target, e.key, e.file, e.container)}>
                  <div>
                    <span className="world-data-what">{e.label}</span>
                    <span className="world-data-from">
                      {e.target === 'remove_item' ? (
                        <b>Taken out</b>
                      ) : e.target === 'set_item' ? (
                        <>
                          {e.from.value} to <b>{stackText(e.value.value, e.count ?? 1, itemNames)}</b>
                        </>
                      ) : e.target === 'item_count' ? (
                        <>
                          {e.from.value} to <b>{e.value.value}</b>
                        </>
                      ) : e.target === 'raw_remove' ? (
                        <b>Taken out</b>
                      ) : e.target === 'raw_add' ? (
                        <>
                          new {e.rawKind}: <b className="mono">{e.value.value.length > 60 ? `${e.value.value.slice(0, 60)}...` : e.value.value}</b>
                        </>
                      ) : e.target === 'raw_set' ? (
                        <>
                          <span className="mono">{e.from.value}</span> to <b className="mono">{e.value.value.length > 60 ? `${e.value.value.slice(0, 60)}...` : e.value.value}</b>
                        </>
                      ) : e.target === 'respawn' && e.file ? (
                        <>
                          {respawnWords(playerData[e.file]?.data?.respawn ?? null)} to <b>{respawnWords(e.respawn ?? null)}</b>
                        </>
                      ) : e.target === 'item_details' && e.details ? (
                        <b>{detailsWords(e.details, enchantmentNames)}</b>
                      ) : (
                        <>
                          {e.target === 'player' ? playerShown(e.key, e.from) : shown(e.key, e.from)} to <b>{e.target === 'player' ? playerShown(e.key, e.value) : shown(e.key, e.value)}</b>
                        </>
                      )}
                    </span>
                    <span className="world-data-file">
                      {e.where}, {e.writtenTo}
                    </span>
                  </div>
                  <button className="link-button" aria-label={`Undo ${e.label}`} onClick={() => setPending((p) => withoutEdit(e.target === 'set_item' && e.file && e.container ? dropDetails(p, e.file, e.container, e.key) : p, e))}>
                    Undo
                  </button>
                </li>
              ))}
            </ul>
          )}
          {notice && (
            <p className={notice.error ? 'world-data-error' : 'world-data-saved'} role={notice.error ? 'alert' : 'status'}>
              {notice.text}
            </p>
          )}
          {!readOnly && (
            <div className="world-data-foot">
              <span>Saving waits while the game has the world open.</span>
              <span>The backup keeps the world as it was; the world's backups in the library can put it back.</span>
            </div>
          )}
        </aside>
      </div>
      {confirmLeave && (
        <ConfirmDialog title="Discard the changes?" confirm={confirmLeave.words} danger onConfirm={confirmLeave.go} onCancel={() => setConfirmLeave(null)}>
          {count === 1 ? 'One change to the world data is' : `${count} changes to the world data are`} not saved. Leaving drops {count === 1 ? 'it' : 'them'}; the world stays as it is.
        </ConfirmDialog>
      )}
    </div>
  );
}

// ----- General -----------------------------------------------------------------

interface GeneralProps {
  data: WorldData;
  world: WorldInfo;
  folder: string;
  pending: Pending;
  onSet(key: string, value: DataValue): void;
  onShowSpawn?: ((spawn: Spawn) => void) | undefined;
  /** Every value shown, none offered to change. */
  readOnly: boolean;
}

function General({ data, world, folder, pending, onSet, onShowSpawn, readOnly }: GeneralProps) {
  const value = (key: string) => settingValue(data, pending, key);
  /** A setting shown but not offered to change: all of a read-only world's, and those the world keeps as they are (a Bedrock world's hardcore). */
  const locked = (key: string) => readOnly || !data.settings.find((s) => s.key === key)?.editable;
  const bedrock = world.edition === 'bedrock';
  /** The game modes a world can be given, by number: Java's 0 to 3, Bedrock's 0 to 2 and 6 (spectator). */
  const modes: [number, string][] = bedrock ? [[0, 'Survival'], [1, 'Creative'], [2, 'Adventure'], [6, 'Spectator']] : GAME_MODES.map((m, i) => [i, m]);
  const has = (key: string) => data.settings.some((s) => s.key === key);
  const changed = (key: string) => !!pending[editKey('setting', key)];
  const was = (key: string) => {
    const e: PendingEdit | undefined = pending[editKey('setting', key)];
    return e ? <span className="world-data-was">was {shown(key, e.from)}</span> : null;
  };
  const num = (key: string) => Number(value(key)?.value ?? 0);
  const int = (key: string, v: number) => onSet(key, { kind: value(key)?.kind === 'float' ? 'float' : 'int', value: String(v) });
  const bool = (key: string, on: boolean) => onSet(key, { kind: 'bool', value: on ? 'true' : 'false' });
  const check = (key: string, label: string) =>
    has(key) && (
      <>
        <span className="world-data-k">{SETTING_LABEL[key]}</span>
        <label className={`checkbox${changed(key) ? ' world-data-changed-field' : ''}`}>
          <input type="checkbox" checked={value(key)?.value === 'true'} disabled={locked(key)} onChange={(e) => bool(key, e.target.checked)} />
          {label}
          {was(key)}
        </label>
      </>
    );
  const field = (key: string, unit: string, min = 0, max = 2_000_000_000) =>
    has(key) && (
      <>
        <span className="world-data-k">{SETTING_LABEL[key]}</span>
        <div className="world-data-inline">
          <span className={changed(key) ? 'world-data-changed-field' : ''}>
            <NumberField label={SETTING_LABEL[key] ?? key} value={num(key)} min={min} max={max} readOnly={locked(key)} onCommit={(v) => int(key, v)} />
          </span>
          <span className="world-data-muted">{unit}</span>
          {was(key)}
        </div>
      </>
    );

  const raining = value('raining')?.value === 'true';
  const thundering = value('thundering')?.value === 'true';
  const weather = thundering && raining ? 'thunder' : raining ? 'rain' : 'clear';
  const setWeather = (w: 'clear' | 'rain' | 'thunder') => {
    bool('raining', w !== 'clear');
    if (has('thundering')) bool('thundering', w === 'thunder');
  };
  const advance = data.rules.find((r) => r.id === 'doDaylightCycle' || r.id === 'doDayLightCycle' || r.id === 'minecraft:advance_time');
  const seed = data.settings.find((s) => s.key === 'seed');
  const lastPlayed = Number(data.settings.find((s) => s.key === 'last_played')?.value.value ?? 0);
  const gameTime = data.settings.find((s) => s.key === 'game_time');
  const spawn = spawnOf(data, pending);

  const playing = (
    <section className="world-data-card" aria-labelledby="wd-play">
      <h2 id="wd-play">Playing</h2>
      <div className="world-data-rows">
        {has('game_mode') && (
          <>
            <span className="world-data-k">Game mode</span>
            {locked('game_mode') ? (
              <span>{gameModeName(num('game_mode'))}</span>
            ) : (
              <div className="world-data-inline">
                <div className={`segmented${changed('game_mode') ? ' world-data-changed-field' : ''}`} role="radiogroup" aria-label="Game mode">
                  {modes.map(([n, m]) => (
                    <button key={m} role="radio" aria-checked={num('game_mode') === n} className={num('game_mode') === n ? 'active' : ''} onClick={() => onSet('game_mode', { kind: 'int', value: String(n) })}>
                      {m}
                    </button>
                  ))}
                </div>
                {was('game_mode')}
              </div>
            )}
          </>
        )}
        {has('difficulty') && (
          <>
            <span className="world-data-k">Difficulty</span>
            {locked('difficulty') ? (
              <span>{title(value('difficulty')?.value ?? '')}</span>
            ) : (
              <div className="world-data-inline">
                <div className={`segmented${changed('difficulty') ? ' world-data-changed-field' : ''}`} role="radiogroup" aria-label="Difficulty">
                  {DIFFICULTIES.map((d) => (
                    <button key={d} role="radio" aria-checked={value('difficulty')?.value === d} className={value('difficulty')?.value === d ? 'active' : ''} onClick={() => onSet('difficulty', { kind: 'text', value: d })}>
                      {title(d)}
                    </button>
                  ))}
                </div>
                {was('difficulty')}
              </div>
            )}
          </>
        )}
        {check('hardcore', 'Players have one life')}
        {check('difficulty_locked', 'Players cannot change it')}
        {check('allow_commands', 'Allowed (cheats)')}
      </div>
      {has('difficulty') && <p className="world-data-note">A server takes its game mode and difficulty from server.properties instead.</p>}
    </section>
  );

  const trader = (has('trader_chance') || has('trader_delay')) && (
    <section className="world-data-card" aria-labelledby="wd-trader">
      <h2 id="wd-trader">Wandering trader</h2>
      <div className="world-data-rows">
        {field('trader_delay', `ticks, ${ticksText(num('trader_delay'))} of play`)}
        {field('trader_chance', 'percent, up by 25 after each miss, to 75', 0, 100)}
      </div>
    </section>
  );

  const theWorld = (
    <section className="world-data-card" aria-labelledby="wd-world">
      <h2 id="wd-world">The world</h2>
      <div className="world-data-rows">
        {has('name') && (
          <>
            <label className="world-data-k" htmlFor="wd-name">
              Name
            </label>
            <div className="world-data-inline">
              <div className={`field world-data-name-field${changed('name') ? ' world-data-changed-field' : ''}`}>
                <input id="wd-name" value={value('name')?.value ?? ''} maxLength={100} readOnly={locked('name')} onChange={(e) => onSet('name', { kind: 'text', value: e.target.value })} />
              </div>
              {was('name')}
            </div>
          </>
        )}
        <span className="world-data-k">Folder</span>
        <span className="mono world-data-soft" title={folder}>
          {baseName(folder)}
        </span>
        <span className="world-data-k">Saved by</span>
        <span>
          {world.edition === 'bedrock' ? `Minecraft Bedrock ${world.version ?? '(version unknown)'}` : `${world.version ? `Minecraft ${world.version}` : 'Unknown version'}${data.dataVersion ? `, data version ${data.dataVersion}` : ''}`}
        </span>
        {lastPlayed > 0 && (
          <>
            <span className="world-data-k">Last played</span>
            <span>{formatDate(lastPlayed)}</span>
          </>
        )}
        {gameTime && (
          <>
            <span className="world-data-k">Played for</span>
            <span>
              {ticksText(Number(gameTime.value.value))} <span className="world-data-muted">({gameTime.value.value} ticks)</span>
            </span>
          </>
        )}
        {seed && (
          <>
            <span className="world-data-k">Seed</span>
            <div className="world-data-stack">
              <span className="mono world-data-soft">{seed.value.value}</span>
              <span className="world-data-note">Shown only: a new seed would make new chunks that meet the old ones at a seam.</span>
            </div>
          </>
        )}
      </div>
    </section>
  );

  const spawnCard = has('spawn_x') && (
    <section className="world-data-card" aria-labelledby="wd-spawn">
      <h2 id="wd-spawn">
        World spawn
        {onShowSpawn && spawn && (
          <button className="link-button" onClick={() => onShowSpawn(spawn)} title="Closes this page and marks the spawn in the view; the changes stay">
            Show in view
          </button>
        )}
      </h2>
      <div className="world-data-rows">
        <span className="world-data-k">Position</span>
        <div className="world-data-inline">
          {(['spawn_x', 'spawn_y', 'spawn_z'] as const).map((k, i) => (
            <span key={k} className="world-data-inline">
              <span className="world-data-muted">{'XYZ'[i]}</span>
              <span className={changed(k) ? 'world-data-changed-field' : ''}>
                <NumberField label={SETTING_LABEL[k]!} value={num(k)} min={-30_000_000} max={30_000_000} readOnly={locked(k)} onCommit={(v) => int(k, v)} />
              </span>
            </span>
          ))}
        </div>
        {has('spawn_angle') && (
          <>
            <span className="world-data-k">Facing</span>
            <div className="world-data-inline">
              <span className={changed('spawn_angle') ? 'world-data-changed-field' : ''}>
                <NumberField label="Spawn facing" value={Math.round(num('spawn_angle'))} min={-360} max={360} readOnly={locked('spawn_angle')} onCommit={(v) => onSet('spawn_angle', { kind: 'float', value: String(v) })} />
              </span>
              <span className="world-data-muted">degrees, {facingOf(num('spawn_angle'))}</span>
            </div>
          </>
        )}
        {has('spawn_dimension') && (
          <>
            <span className="world-data-k">Dimension</span>
            <span>{(value('spawn_dimension')?.value ?? '').replace(/^minecraft:/, '').replace(/_/g, ' ')}</span>
          </>
        )}
      </div>
    </section>
  );

  const clock = clockOf(num('day_time'));
  const time = (has('day_time') || has('raining')) && (
    <section className="world-data-card" aria-labelledby="wd-time">
      <h2 id="wd-time">Time and weather</h2>
      <div className="world-data-rows world-data-rows-two">
        {has('day_time') && (
          <>
            <span className="world-data-k">Time of day</span>
            <div className="world-data-inline">
              <span className={changed('day_time') ? 'world-data-changed-field' : ''}>
                <NumberField label="Time of day" value={num('day_time')} min={0} max={Number.MAX_SAFE_INTEGER} readOnly={locked('day_time')} onCommit={(v) => int('day_time', v)} />
              </span>
              <span className="world-data-muted">
                {clock.text} on day {clock.day}; noon is 6000
              </span>
            </div>
          </>
        )}
        {has('raining') && (
          <>
            <span className="world-data-k">Weather</span>
            {locked('raining') ? (
              <span>{title(weather)}</span>
            ) : (
              <div className={`segmented${changed('raining') || changed('thundering') ? ' world-data-changed-field' : ''}`} role="radiogroup" aria-label="Weather">
                {(['clear', 'rain', 'thunder'] as const).map((w) => (
                  <button key={w} role="radio" aria-checked={weather === w} className={weather === w ? 'active' : ''} onClick={() => setWeather(w)}>
                    {title(w)}
                  </button>
                ))}
              </div>
            )}
          </>
        )}
        {advance && (
          <>
            <span className="world-data-k">Time runs</span>
            <span className="world-data-muted">{ruleValue(advance, pending).value === 'true' ? 'Yes' : 'No'}: the game rule {ruleName(advance)} is {ruleValue(advance, pending).value === 'true' ? 'on' : 'off'}</span>
          </>
        )}
        {field('rain_time', `ticks, ${ticksText(num('rain_time'))} of play`)}
        {field('thunder_time', `ticks, ${ticksText(num('thunder_time'))} of play`)}
      </div>
    </section>
  );

  return (
    <>
      <div className="world-data-head">
        <h1>General</h1>
        <p className="world-data-muted">How the world is played, the world itself, its spawn, its time and weather.</p>
      </div>
      {/* Two columns that stack on their own, their bottoms level: no hole under a shorter card. */}
      <div className="world-data-columns">
        <div className="world-data-stack-col">
          {playing}
          {trader}
        </div>
        <div className="world-data-stack-col">
          {theWorld}
          {spawnCard}
        </div>
      </div>
      {time}
    </>
  );
}

// ----- Game rules --------------------------------------------------------------

interface RulesProps {
  data: WorldData;
  pending: Pending;
  filter: string;
  onFilter(text: string): void;
  changedOnly: boolean;
  onChangedOnly(on: boolean): void;
  onSet(rule: DataRule, value: DataValue): void;
  /** Every rule shown, none offered to change. */
  readOnly: boolean;
}

function Rules({ data, pending, filter, onFilter, changedOnly, onChangedOnly, onSet, readOnly }: RulesProps) {
  const groups = useMemo(() => ruleGroups(data, pending, filter, changedOnly), [data, pending, filter, changedOnly]);
  const offCount = data.rules.filter((r) => offDefault(r, ruleValue(r, pending))).length;
  return (
    <>
      <div className="world-data-head">
        <h1>Game rules</h1>
        <p className="world-data-muted">
          {data.groups.length > 0 ? `The ${data.rules.length} rules of this version, in the game's own groups.` : `The ${data.rules.length} rules of this version.`} Kept in {data.rulesFile}.
        </p>
      </div>
      <div className="world-data-inline world-data-filters">
        <label className="field world-data-filter">
          <Icon name="search" />
          <input value={filter} placeholder="Filter rules: name, id or what they do" aria-label="Filter rules" onChange={(e) => onFilter(e.target.value)} />
        </label>
        <div className="segmented" role="radiogroup" aria-label="Show rules">
          <button role="radio" aria-checked={!changedOnly} className={!changedOnly ? 'active' : ''} onClick={() => onChangedOnly(false)}>
            All {data.rules.length}
          </button>
          <button role="radio" aria-checked={changedOnly} className={changedOnly ? 'active' : ''} onClick={() => onChangedOnly(true)}>
            Changed from default {offCount}
          </button>
        </div>
      </div>
      <div className="world-data-table-wrap">
        <table className="world-data-table">
          <thead>
            <tr>
              <th>Rule</th>
              <th>Id</th>
              <th>Value</th>
              <th>Default</th>
            </tr>
          </thead>
          {groups.length === 0 ? (
            <tbody>
              <tr>
                <td colSpan={4} className="world-data-muted">
                  {changedOnly ? 'Every rule has its default.' : 'No rule matches.'}
                </td>
              </tr>
            </tbody>
          ) : (
            groups.map((g) => (
              <tbody key={g.key}>
                <tr className="world-data-grouprow">
                  <td colSpan={4}>{g.name}</td>
                </tr>
                {g.rules.map((r) => {
                  const v = ruleValue(r, pending);
                  const edit = pending[editKey('rule', r.id)];
                  return (
                    <tr key={r.id} className={edit ? 'changed' : undefined}>
                      <td title={r.description || undefined}>{ruleName(r)}</td>
                      <td className="mono world-data-id">{r.id}</td>
                      <td>
                        <div className="world-data-inline">
                          {v.kind === 'bool' ? (
                            <label className="checkbox">
                              <input type="checkbox" aria-label={ruleName(r)} checked={v.value === 'true'} disabled={readOnly || !r.editable} onChange={(e) => onSet(r, { kind: 'bool', value: e.target.checked ? 'true' : 'false' })} />
                              {v.value === 'true' ? 'On' : 'Off'}
                            </label>
                          ) : v.kind === 'int' ? (
                            <NumberField label={ruleName(r)} value={Number(v.value)} min={-2_147_483_648} max={2_147_483_647} readOnly={readOnly || !r.editable} onCommit={(n) => onSet(r, { kind: 'int', value: String(n) })} />
                          ) : (
                            <span className="mono">{v.value}</span>
                          )}
                          {edit && !sameValue(edit.from, v) && <span className="world-data-was">was {shown('', edit.from)}</span>}
                          {!r.stored && !edit && <span className="world-data-muted">not in the file yet</span>}
                        </div>
                      </td>
                      <td className="world-data-muted">{r.defaultValue === null ? '' : r.defaultValue === 'true' ? 'On' : r.defaultValue === 'false' ? 'Off' : r.defaultValue}</td>
                    </tr>
                  );
                })}
              </tbody>
            ))
          )}
        </table>
      </div>
    </>
  );
}
