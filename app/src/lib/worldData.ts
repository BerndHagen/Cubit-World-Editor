/**
 * World data: the page's view of a world's settings and game rules, and
 * the edits waiting to be saved. Pure, so it can be tested without the app.
 */
import type { DataEdit, DataRule, DataValue, WorldData } from '../shared/api';

/** The groups of the game's Edit Game Rules screen, in its order. */
export const GROUP_ORDER = ['player', 'mobs', 'spawning', 'drops', 'updates', 'chat', 'misc'];

export const GAME_MODES = ['Survival', 'Creative', 'Adventure', 'Spectator'];
export const DIFFICULTIES = ['peaceful', 'easy', 'normal', 'hard'];

/** An edit waiting to be saved, with the value it replaces and a name for the list. */
export interface PendingEdit extends DataEdit {
  from: DataValue;
  /** Such as "Game mode" or "Keep inventory after death". */
  label: string;
  /** The page it belongs to and the file it is written into. */
  section: 'general' | 'rules';
  file: string;
}

export type Pending = Record<string, PendingEdit>;

export const editKey = (target: DataEdit['target'], key: string) => `${target}:${key}`;

export const sameValue = (a: DataValue, b: DataValue) => a.kind === b.kind && a.value === b.value;

/** The edits with one more; one that brings a value back to what the world has is dropped. */
export function withEdit(pending: Pending, edit: PendingEdit): Pending {
  const id = editKey(edit.target, edit.key);
  const { [id]: _, ...rest } = pending;
  return sameValue(edit.value, edit.from) ? rest : { ...rest, [id]: edit };
}

export function withoutEdit(pending: Pending, target: DataEdit['target'], key: string): Pending {
  const { [editKey(target, key)]: _, ...rest } = pending;
  return rest;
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
  const named = settingValue(data, pending, 'spawn_dimension')?.value ?? 'minecraft:overworld';
  const dimension: Spawn['dimension'] = named === 'minecraft:the_nether' ? 'nether' : named === 'minecraft:the_end' ? 'end' : 'overworld';
  return { block: [x, y, z], dimension };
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
