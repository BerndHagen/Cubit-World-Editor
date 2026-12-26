/**
 * World data: the page's view of a world's settings and game rules, and
 * the edits waiting to be saved. Pure, so it can be tested without the app.
 */
import type { DataEdit, DataRule, DataValue, DetailsChange, EnchantmentLevel, ItemContainer, ItemDetails, ItemStack, PlayerData, PlayerInfo, RespawnPoint, TextLine, WorldData, WorldInfo } from '../shared/api';

/** The groups of the game's Edit Game Rules screen, in its order. */
export const GROUP_ORDER = ['player', 'mobs', 'spawning', 'drops', 'updates', 'chat', 'misc'];

export const GAME_MODES = ['Survival', 'Creative', 'Adventure', 'Spectator'];

/** A game mode's name by its number: Java's 0 to 3, and Bedrock's 5 (a player who follows the world's) and 6 (spectator). */
export function gameModeName(n: number): string {
  if (n === 5) return "The world's default";
  if (n === 6) return 'Spectator';
  return GAME_MODES[n] ?? String(n);
}
export const DIFFICULTIES = ['peaceful', 'easy', 'normal', 'hard'];

/** An edit waiting to be saved, with the value it replaces and a name for the list. */
export interface PendingEdit extends DataEdit {
  from: DataValue;
  /** Such as "Game mode" or "Keep inventory after death". */
  label: string;
  /** The section it belongs to: general, rules, or player:<file>. */
  section: string;
  /** The section's name for the list, such as "General" or a player's name. */
  where: string;
  /** The file it is written into, relative to the world. */
  writtenTo: string;
  /** For a raw change that sets or adds a tag: the kind of its new value, as the page shows kinds. */
  rawKind?: string;
}

export type Pending = Record<string, PendingEdit>;

/** An edit's place in the list: one per value, per player and per slot. */
export const editKey = (target: DataEdit['target'] | 'item' | 'raw', key: string, file = '', container = '') =>
  file || container ? `${target}:${file}:${container}:${key}` : `${target}:${key}`;

/** The edits of a slot: taking out, putting in and counting are one change per slot, the last one made. */
const ITEM_TARGETS: readonly DataEdit['target'][] = ['remove_item', 'set_item', 'item_count'];

/** Setting a tag and taking it out are one change per tag, the last one made. */
const keyOf = (e: DataEdit) =>
  editKey(ITEM_TARGETS.includes(e.target) ? 'item' : e.target === 'raw_set' || e.target === 'raw_remove' ? 'raw' : e.target, e.key, e.file, e.container);

/** The key of a slot's change in the list. */
export const slotKey = (file: string, container: ItemContainer, slot: string) => editKey('item', slot, file, container);

/**
 * The key of a change to a slot's extra data: one per slot, beside its
 * change of item or count, and saved after it, so a stack put in can be
 * named in the same save.
 */
export const detailsKey = (file: string, container: ItemContainer, slot: string) => editKey('item_details', slot, file, container);

export const sameValue = (a: DataValue, b: DataValue) => a.kind === b.kind && a.value === b.value;

/** The edits with one more; one that brings a value back to what the world has is dropped. */
export function withEdit(pending: Pending, edit: PendingEdit): Pending {
  const id = keyOf(edit);
  const { [id]: _, ...rest } = pending;
  return sameValue(edit.value, edit.from) ? rest : { ...rest, [id]: edit };
}

/** The edits without one: `edit` as it is in the list. */
export function withoutEdit(pending: Pending, edit: DataEdit): Pending {
  const { [keyOf(edit)]: _, ...rest } = pending;
  return rest;
}

/** A player's value as it will be: the edit waiting, else the player's. */
export function playerValue(player: PlayerData, pending: Pending, key: string): DataValue | null {
  return pending[editKey('player', key, player.file)]?.value ?? player.values.find((v) => v.key === key)?.value ?? null;
}

/** True when taking the item out of the slot is waiting to be saved. */
export const removing = (pending: Pending, file: string, container: ItemContainer, slot: string) => pending[slotKey(file, container, slot)]?.target === 'remove_item';

/** What a slot will hold once the changes waiting are saved, and how it changed. */
export interface SlotState {
  /** With the changes waiting, its extra data's included. */
  stack: ItemStack | null;
  /** The stack the world has there now. */
  was: ItemStack | null;
  change: null | 'removed' | 'set' | 'count';
  /** The stack's extra data before its change waiting: what the world has, or nothing for a stack put in. */
  detailsBase: ItemDetails | null;
  /** A change to its extra data is waiting. */
  detailsChanged: boolean;
}

export function slotState(player: PlayerData, pending: Pending, container: ItemContainer, slot: string): SlotState {
  const was = itemIn(player, container, slot);
  const edit = pending[slotKey(player.file, container, slot)];
  const base: ItemStack | null =
    !edit ? was
    : edit.target === 'remove_item' ? null
    : edit.target === 'set_item' ? { container, slot, id: edit.value.value, count: edit.count ?? 1, extra: [], details: NO_DETAILS }
    : was ? { ...was, count: edit.count ?? was.count } : null;
  const change = !edit ? null : edit.target === 'remove_item' ? 'removed' : edit.target === 'set_item' ? 'set' : 'count';
  const details = base ? pending[detailsKey(player.file, container, slot)]?.details : undefined;
  const stack = base && details ? { ...base, details: withDetails(base.details, details) } : base;
  return { stack, was, change, detailsBase: base?.details ?? null, detailsChanged: !!details };
}

/** A stack as the game makes it: no name, lore, enchantments or damage. */
export const NO_DETAILS: ItemDetails = { name: null, nameRich: false, lore: [], loreRich: false, enchantments: [], damage: null, maxDamage: null, unbreakable: false, other: [] };

/** Extra data with a change applied. */
export function withDetails(d: ItemDetails, c: DetailsChange): ItemDetails {
  return {
    ...d,
    ...('name' in c ? { name: c.name ?? null, nameRich: false } : {}),
    ...(c.lore ? { lore: c.lore, loreRich: false } : {}),
    ...(c.enchantments ? { enchantments: c.enchantments } : {}),
    ...(c.damage !== undefined ? { damage: c.damage } : {}),
    ...(c.unbreakable !== undefined ? { unbreakable: c.unbreakable } : {}),
  };
}

const sameLine = (a: TextLine | null, b: TextLine | null) =>
  a === b || (!!a && !!b && a.text === b.text && a.color === b.color && a.bold === b.bold && a.italic === b.italic);
const sameLines = (a: readonly TextLine[], b: readonly TextLine[]) => a.length === b.length && a.every((l, i) => sameLine(l, b[i]!));
const sameLevels = (a: readonly EnchantmentLevel[], b: readonly EnchantmentLevel[]) => a.length === b.length && a.every((e, i) => e.id === b[i]!.id && e.level === b[i]!.level);

/**
 * What `next` changes of `base`, only the parts that differ; null when
 * nothing does. A name or lore line made empty is taken away, as the game
 * keeps no empty name. A damage of 0 is what an unworn stack keeps.
 */
export function detailsChange(base: ItemDetails, next: ItemDetails): DetailsChange | null {
  const c: DetailsChange = {};
  const name = next.name && next.name.text !== '' ? next.name : null;
  if (!sameLine(base.name, name)) c.name = name;
  if (!sameLines(base.lore, next.lore)) c.lore = next.lore;
  if (!sameLevels(base.enchantments, next.enchantments)) c.enchantments = next.enchantments;
  if ((base.damage ?? 0) !== (next.damage ?? 0)) c.damage = next.damage ?? 0;
  if (base.unbreakable !== next.unbreakable) c.unbreakable = next.unbreakable;
  return Object.keys(c).length ? c : null;
}

const ROMAN = ['', 'I', 'II', 'III', 'IV', 'V', 'VI', 'VII', 'VIII', 'IX', 'X'];

/** An enchantment as the game's tooltip names it: "Sharpness V"; past X the number. Curses of one level have no number. */
export function enchantmentText(id: string, level: number, names?: ReadonlyMap<string, { name: string; maxLevel: number }>): string {
  const e = names?.get(id);
  const name = e?.name || itemName(id);
  if (level === 1 && e?.maxLevel === 1) return name;
  return `${name} ${ROMAN[level] ?? level}`;
}

/** A change to a stack's extra data as the list of changes words it. */
export function detailsWords(c: DetailsChange, names?: ReadonlyMap<string, { name: string; maxLevel: number }>): string {
  const parts: string[] = [];
  if ('name' in c) parts.push(c.name ? `named "${c.name.text}"` : 'name taken away');
  if (c.lore) parts.push(c.lore.length ? `lore of ${c.lore.length} ${c.lore.length === 1 ? 'line' : 'lines'}` : 'lore taken away');
  if (c.enchantments) parts.push(c.enchantments.length ? c.enchantments.map((e) => enchantmentText(e.id, e.level, names)).join(', ') : 'enchantments taken away');
  if (c.damage !== undefined) parts.push(c.damage === 0 ? 'unworn' : `damage ${c.damage}`);
  if (c.unbreakable !== undefined) parts.push(c.unbreakable ? 'unbreakable' : 'breakable');
  return parts.join('; ');
}

/** The edits in the order they are saved: changes to extra data after the item changes they may follow. */
export function saveOrder<T extends DataEdit>(edits: readonly T[]): T[] {
  return [...edits.filter((e) => e.target !== 'item_details'), ...edits.filter((e) => e.target === 'item_details')];
}

/** A stack as the list of changes words it: "16 Ender Pearl" or "Ender Pearl". */
export function stackText(id: string, count: number, names?: ReadonlyMap<string, string>): string {
  const name = names?.get(id) ?? itemName(id);
  return count > 1 ? `${count} ${name}` : name;
}

/** The slots of a container as the page lays them out: armour top to bottom, the 27 above the hotbar, the hotbar, the off hand. */
export const ARMOUR_SLOTS = ['head', 'chest', 'legs', 'feet'] as const;
export const MAIN_SLOTS = Array.from({ length: 27 }, (_, i) => String(9 + i));
export const HOTBAR_SLOTS = Array.from({ length: 9 }, (_, i) => String(i));
export const ENDER_SLOTS = Array.from({ length: 27 }, (_, i) => String(i));

/** The stack in a slot, or null. */
export const itemIn = (player: PlayerData, container: ItemContainer, slot: string): ItemStack | null =>
  player.items.find((i) => i.container === container && i.slot === slot) ?? null;

/** An item's name from its id, as a fallback for the game's: minecraft:iron_nautilus_armor is "Iron Nautilus Armor". */
export function itemName(id: string): string {
  return id
    .replace(/^minecraft:/, '')
    .split('_')
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
    .join(' ');
}

/** What a slot is called on the page. */
export function slotName(container: ItemContainer, slot: string): string {
  if (container === 'ender_chest') return `Ender chest slot ${Number(slot) + 1}`;
  if (slot === 'offhand') return 'Off hand';
  // Bedrock's fifth armour slot: a mount's.
  if (slot === 'body') return 'Body';
  if ((ARMOUR_SLOTS as readonly string[]).includes(slot)) return slot === 'head' ? 'Head' : slot === 'chest' ? 'Chest' : slot === 'legs' ? 'Legs' : 'Feet';
  const n = Number(slot);
  return n < 9 ? `Hotbar slot ${n + 1}` : `Inventory slot ${n - 8}`;
}

/** How the page names a player: their name, else "Host player" or the start of their UUID. */
export function playerLabel(p: Pick<PlayerInfo, 'name' | 'host' | 'uuid'> & { file?: string }): string {
  if (p.name) return p.name;
  if (p.host) return 'Host player';
  if (p.uuid) return `${p.uuid.slice(0, 8)}...`;
  // A Bedrock server's player, whose world keeps no name: by the start of their record's id.
  const server = p.file?.startsWith('player_server_') ? p.file.slice('player_server_'.length, 'player_server_'.length + 8) : null;
  return server ? `Player ${server}` : 'Player';
}

/**
 * How a paste names a player to give tamed animals to: a Java player by
 * their UUID, a Bedrock player by their record (the world keeps no UUID);
 * null for a Java host whose saved data carries no UUID.
 */
export function petOwnerKey(p: Pick<PlayerInfo, 'uuid' | 'file'>, edition: 'java' | 'bedrock'): string | null {
  return edition === 'bedrock' ? p.file : p.uuid;
}

/** The block a player stands in and their dimension, with the edits waiting; null without a position. */
export function playerBlock(player: PlayerData, pending: Pending): Spawn | null {
  const n = (key: string) => {
    const v = playerValue(player, pending, key);
    return v === null ? null : Math.floor(Number(v.value));
  };
  const [x, y, z] = [n('pos_x'), n('pos_y'), n('pos_z')];
  if (x === null || y === null || z === null || ![x, y, z].every(Number.isFinite)) return null;
  return { block: [x, y, z], dimension: dimensionOf(playerValue(player, pending, 'dimension')?.value) };
}

/** The key of a player's respawn change: one per player. */
export const respawnKey = (file: string) => editKey('respawn', 'respawn', file);

/** A player's respawn point as it will be: the change waiting (null: cleared), else theirs. */
export function respawnOf(player: PlayerData, pending: Pending): RespawnPoint | null {
  const edit = pending[respawnKey(player.file)];
  return edit ? (edit.respawn ?? null) : player.respawn;
}

/** The dimensions a respawn point can be in, as the game names them. */
export const DIMENSION_NAMES: Record<string, string> = {
  'minecraft:overworld': 'Overworld',
  'minecraft:the_nether': 'The Nether',
  'minecraft:the_end': 'The End',
};

/** The first data versions keeping a respawn point's dimension and angle (1.16), and its pitch (1.21.9). */
export const RESPAWN_DIMENSION_FORM = 2566;
export const RESPAWN_PITCH_FORM = 4554;

/** A respawn point as the list of changes words it: "10 70 -20, The Nether, facing west, anywhere". */
export function respawnWords(r: RespawnPoint | null): string {
  if (!r) return 'the world spawn';
  const where = DIMENSION_NAMES[r.dimension] ?? r.dimension;
  return `${r.pos.join(' ')}, ${where}, facing ${facingOf(r.yaw)}, ${r.forced ? 'anywhere' : 'with a bed or anchor'}`;
}

/** The view's dimension for a dimension's id; a dimension of a data pack or server is shown as the folder's own. */
/** A dimension in a sentence: "in the Nether". */
export const DIMENSION_WORDS: Record<Spawn['dimension'], string> = { overworld: 'the Overworld', nether: 'the Nether', end: 'the End' };

/** The dimension's id in the world's data. */
export const dimensionId = (d: Spawn['dimension']) => (d === 'nether' ? 'minecraft:the_nether' : d === 'end' ? 'minecraft:the_end' : 'minecraft:overworld');

export function dimensionOf(id: string | undefined): Spawn['dimension'] {
  return id === 'minecraft:the_nether' ? 'nether' : id === 'minecraft:the_end' ? 'end' : 'overworld';
}

/** A setting's value as it will be: the edit waiting, else the world's. */
export function settingValue(data: WorldData, pending: Pending, key: string): DataValue | null {
  return pending[editKey('setting', key)]?.value ?? data.settings.find((s) => s.key === key)?.value ?? null;
}

export function ruleValue(rule: DataRule, pending: Pending): DataValue {
  return pending[editKey('rule', rule.id)]?.value ?? rule.value;
}

/** True when the rule's value differs from the version's default. */
export function offDefault(rule: DataRule, value: DataValue): boolean {
  return rule.defaultValue !== null && value.value !== rule.defaultValue;
}

/** A clock face for a time of day in ticks: 0 is 06:00 of day 1, 6000 is noon. */
export function clockOf(dayTime: number): { day: number; text: string } {
  const t = ((dayTime % 24000) + 24000) % 24000;
  const day = Math.floor(dayTime / 24000) + 1;
  const minutes = Math.floor(((t / 1000 + 6) % 24) * 60);
  const text = `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`;
  return { day, text };
}

/** Ticks as time of play: "1 h 45 min", "15 min", "40 s". */
export function ticksText(ticks: number): string {
  const seconds = Math.round(Math.max(0, ticks) / 20);
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return seconds % 60 && minutes < 10 ? `${minutes} min ${seconds % 60} s` : `${minutes} min`;
  // An hour or more: to the nearest minute.
  const rounded = Math.round(seconds / 60);
  const hours = Math.floor(rounded / 60);
  return rounded % 60 ? `${hours} h ${rounded % 60} min` : `${hours} h`;
}

/** Which way a yaw in degrees faces, as the game counts: 0 south, 90 west, 180 north, 270 east. */
export function facingOf(yaw: number): string {
  const names = ['south', 'west', 'north', 'east'];
  return names[(((Math.round(yaw / 90) % 4) + 4) % 4)]!;
}

export interface RuleGroup {
  key: string;
  name: string;
  rules: DataRule[];
}

/**
 * The rules in the game's groups, in its order; rules of no group (before
 * 1.16, and those of data packs and mods) come last under Other. `filter`
 * matches name, id or description; `changedOnly` keeps rules off their
 * default, as they will be with the edits waiting.
 */
export function ruleGroups(data: WorldData, pending: Pending, filter: string, changedOnly: boolean): RuleGroup[] {
  const words = filter.trim().toLowerCase();
  const shown = data.rules.filter((r) => {
    if (changedOnly && !offDefault(r, ruleValue(r, pending)) && !pending[editKey('rule', r.id)]) return false;
    if (!words) return true;
    return `${r.name} ${r.id} ${r.description}`.toLowerCase().includes(words);
  });
  const named = new Map(data.groups.map((g) => [g.key, g.name]));
  const keys = [...new Set(shown.map((r) => r.group))].sort((a, b) => order(a) - order(b) || a.localeCompare(b));
  return keys.map((key) => ({
    key: key || 'other',
    name: key ? (named.get(key) ?? key) : data.groups.length > 0 ? 'Other' : 'Rules',
    rules: shown.filter((r) => r.group === key).sort((a, b) => (a.name || a.id).localeCompare(b.name || b.id)),
  }));
}

function order(group: string): number {
  const i = GROUP_ORDER.indexOf(group);
  return group === '' ? 1000 : i < 0 ? 500 : i;
}

type Vec3 = [number, number, number];

/** How far a marker's line rises above its block. */
export const MARKER_RISE = 24;

/**
 * A place marked in the 3D view, such as the world spawn: its block
 * outlined, and a line rising above it so it is found from far away.
 * Pairs of points in block coordinates.
 */
export function markerLines([x, y, z]: Vec3): Vec3[] {
  const c: Vec3[] = [
    [x, y, z], [x + 1, y, z], [x + 1, y, z + 1], [x, y, z + 1],
    [x, y + 1, z], [x + 1, y + 1, z], [x + 1, y + 1, z + 1], [x, y + 1, z + 1],
  ];
  const edges = [[0, 1], [1, 2], [2, 3], [3, 0], [4, 5], [5, 6], [6, 7], [7, 4], [0, 4], [1, 5], [2, 6], [3, 7]];
  const lines = edges.flatMap(([a, b]) => [c[a!]!, c[b!]!]);
  return [...lines, [x + 0.5, y + 1, z + 0.5], [x + 0.5, y + 1 + MARKER_RISE, z + 0.5]];
}

/** The rule's name to show: the game's, else its id without the namespace. */
export const ruleName = (rule: DataRule) => rule.name || rule.id.replace(/^minecraft:/, '');

/** The world spawn as read: its block and its dimension (since 1.21.11 the spawn names one; before, it is the Overworld). */
export interface Spawn {
  block: Vec3;
  dimension: 'overworld' | 'nether' | 'end';
}

export function spawnOf(data: WorldData, pending: Pending = {}): Spawn | null {
  const n = (key: string) => {
    const v = settingValue(data, pending, key);
    return v === null ? null : Math.floor(Number(v.value));
  };
  const x = n('spawn_x');
  const y = n('spawn_y');
  const z = n('spawn_z');
  if (x === null || y === null || z === null || ![x, y, z].every(Number.isFinite)) return null;
  return { block: [x, y, z], dimension: dimensionOf(settingValue(data, pending, 'spawn_dimension')?.value) };
}

/** How far back and up the camera stands to show a marked block. */
export const LOOKOUT_BACK = 10;
export const LOOKOUT_UP = 6;

/**
 * Where the camera stands to show a marked block: north of it and above,
 * looking south and down at it (the view's yaw pi looks south; pitch up is
 * positive), so the block and its rising line are both in sight.
 */
export function lookoutFor([x, y, z]: Vec3): { position: Vec3; yaw: number; pitch: number } {
  return {
    position: [x + 0.5, y + 0.5 + LOOKOUT_UP, z + 0.5 - LOOKOUT_BACK],
    yaw: Math.PI,
    pitch: -Math.atan2(LOOKOUT_UP, LOOKOUT_BACK),
  };
}

/** The data version of the flattening (1.13's snapshots): worlds older than it keep numeric block ids. */
export const FLATTENING = 1451;

/** A Java world of before the flattening (1.12 and older), shown and edited as 1.13.2 upgrades it and saved in its own form. */
export const ofOldForm = (w: Pick<WorldInfo, 'edition' | 'dataVersion'>) => w.edition === 'java' && w.dataVersion !== undefined && w.dataVersion < FLATTENING;

/** The last release of each Minecraft before 1.13 whose server makes land, oldest first. */
const OLD_SERVERS = ['1.2.5', '1.3.2', '1.4.7', '1.5.2', '1.6.4', '1.7.10', '1.8.9', '1.9.4', '1.10.2', '1.11.2', '1.12.2'];
const minor = (version: string) => Number(/^1\.(\d+)/.exec(version)?.[1] ?? NaN);

/**
 * The versions whose server can make a world's land from its seed, the
 * world's own first. A world from before 1.13 may hold land of any
 * Minecraft before its own (1.7 made other biomes than 1.6), so those come
 * after it, newest first; one of before 1.9 does not say which release of
 * its Minecraft saved it, and gets the last.
 */
export const seedVersions = (w: Pick<WorldInfo, 'edition' | 'dataVersion' | 'era' | 'version'>): string[] => {
  if (w.edition !== 'java') return [];
  if (!ofOldForm(w)) return w.version ? [w.version] : [];
  if (!w.era) return [];
  const named = w.version && /^1\.\d+(\.\d+)?$/.test(w.version) ? w.version : OLD_SERVERS.find((v) => minor(v) === minor(w.era!));
  return named ? [named, ...OLD_SERVERS.filter((v) => minor(v) < minor(named)).reverse()] : [];
};

/** Whether a version's server makes land only around its spawn, in the overworld: before 1.14 it has no `forceload`. */
export const onlyAroundSpawn = (version: string) => minor(version) < 14;

/** Whether Cubit only reads a world: one from before 1.2, whose files no later game writes. */
export const readsOnly = (w: Pick<WorldInfo, 'edition' | 'dataVersion' | 'era'>) => ofOldForm(w) && !w.era;
