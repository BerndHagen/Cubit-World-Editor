/**
 * Raw data: the tags of a data file as the page shows them, with the
 * changes waiting. Paths name tags as the file has them when read, so a
 * tag taken out stays in its place, struck through, and the indices of a
 * list's other items do not move; new tags come after the file's own.
 * Pure, so it can be tested without the app.
 */
import type { RawNode } from '../shared/api';
import { editKey, type Pending, type PendingEdit } from './worldData.ts';

/** The key of a change to the tag at `path` of `file`: setting it and taking it out are one change. */
export const rawKey = (file: string, path: readonly string[]) => editKey('raw', JSON.stringify(path), file);

/** The key of a new tag: under `name` in a compound, or the `n`th appended to a list. */
export const rawAddKey = (file: string, path: readonly string[], name: string) => editKey('raw_add', JSON.stringify([...path, name]), file);

/** One row of a compound or list as it will be. */
export interface RawRow {
  /** Its key, or its index in a list. */
  name: string;
  path: string[];
  /** The file's tag; null for one added by a change waiting. */
  node: RawNode | null;
  kind: string;
  /** In the game's notation, with the change waiting; null for compounds, lists and long arrays. */
  value: string | null;
  /** The file's value, when a change sets another. */
  was: string | null;
  state: 'same' | 'set' | 'removed' | 'added';
  /** The change waiting for it, if any. */
  edit: PendingEdit | null;
}

/** The tag at `path` of a file's tree, or null. */
export function nodeAt(root: RawNode, path: readonly string[]): RawNode | null {
  let node: RawNode | undefined = root;
  for (const part of path) {
    node = node?.children.find((c) => c.name === part);
    if (!node) return null;
  }
  return node;
}

/** The rows of the compound or list at `path`: the file's tags with their changes, then the tags added. */
export function rowsOf(file: string, root: RawNode, path: readonly string[], pending: Pending): RawRow[] {
  const container = nodeAt(root, path);
  if (!container) return [];
  const rows: RawRow[] = container.children.map((child) => {
    const childPath = [...path, child.name];
    const edit = pending[rawKey(file, childPath)] ?? null;
    const base = { name: child.name, path: childPath, node: child, kind: child.kind, value: child.value, was: null, state: 'same' as const, edit: null };
    if (edit?.target === 'raw_remove') return { ...base, state: 'removed', edit };
    if (edit?.target === 'raw_set') return { ...base, kind: edit.rawKind ?? child.kind, value: edit.value.value, was: child.value, state: 'set', edit };
    return base;
  });
  // New tags, in the order they were made; a list's go at its end.
  let appended = 0;
  const at = JSON.stringify(path);
  for (const edit of Object.values(pending)) {
    if (edit.target !== 'raw_add' || edit.file !== file || JSON.stringify(edit.path) !== at) continue;
    const name = edit.rawKey ?? String(container.len + appended++);
    rows.push({ name, path: [...path, name], node: null, kind: edit.rawKind ?? '', value: edit.value.value, was: null, state: 'added', edit });
  }
  return rows;
}

const BARE = /^[A-Za-z0-9._+-]+$/;

/** A key as the game's notation writes it: bare, or quoted. */
export const snbtKey = (key: string) => (BARE.test(key) ? key : JSON.stringify(key));

/**
 * The game's notation of a tag and all in it, as the file has it. Arrays
 * too long to show are written as a note, so the text is for reading and
 * copying, not for reading back.
 */
export function toSnbt(node: RawNode, indent = ''): string {
  if (node.value !== null) return node.value;
  if (node.kind === 'Byte array' || node.kind === 'Int array' || node.kind === 'Long array') return `[${node.kind[0]}; ... ${node.len} items]`;
  const inner = `${indent}  `;
  if (node.kind === 'List') {
    if (node.children.length === 0) return '[]';
    return `[\n${node.children.map((c) => `${inner}${toSnbt(c, inner)}`).join(',\n')}\n${indent}]`;
  }
  if (node.children.length === 0) return '{}';
  return `{\n${node.children.map((c) => `${inner}${snbtKey(c.name)}: ${toSnbt(c, inner)}`).join(',\n')}\n${indent}}`;
}
