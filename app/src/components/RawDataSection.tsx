/**
 * Raw data: every tag of a set of stored files, as stored: the world's data
 * files on World data, the parts of one chunk on Chunk data. On the left the
 * files and, in the file chosen, its compounds and lists, as a tree; on the
 * right the tags of the one chosen, in a table, or in the game's notation.
 * Values are changed in place (Enter or F2 on a row, or a click on its
 * value), tags added and taken out; each change waits in the page's list.
 * Tags known to the page are named there: changed on another page, or fixed.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';

import { rowKeys } from '../lib/keys';
import { stepNotation } from '../lib/number';
import { nodeAt, rowsOf, toSnbt, type RawRow } from '../lib/rawData';
import type { Pending, PendingEdit } from '../lib/worldData';
import { api } from '../api';
import type { RawFileEntry, RawNode, SnbtValue } from '../shared/api';
import { Choice } from './Choice';
import { Icon } from './Icon';
import './RawDataSection.css';

/** Where the files come from. Keep it the same object while the files are the same. */
export interface RawSource {
  list(): Promise<RawFileEntry[]>;
  read(file: string): Promise<RawNode>;
}

/**
 * What the page calls a known tag. With a `page`, it is changed there and
 * `go` goes there; without one it is fixed: shown, never changed.
 */
export interface KnownTag {
  label: string;
  waiting: string | null;
  page: string | null;
  go?(): void;
  /** Why it is fixed, for its tooltip. */
  why?: string;
}

interface Props {
  source: RawSource;
  /** Changes when the files were read again, after a save or an undo: they are read again too. */
  epoch: number;
  pending: Pending;
  /** Sets a tag's value; `text` is in the game's notation and was checked. */
  onSet(file: string, path: string[], node: RawNode, text: string, kind: string): void;
  onRemove(file: string, path: string[], node: RawNode): void;
  /** Adds a tag to the compound (`name`) or list (none) at `path`. */
  onAdd(file: string, path: string[], name: string | null, text: string, kind: string): void;
  /** Takes back a change waiting. */
  onUndo(edit: PendingEdit): void;
  /** A file's name in words, such as the player it holds; null to show the file's own name. */
  fileLabel(file: string): string | null;
  /** What the page calls a known tag, the change waiting for it there, and how to go there. */
  known(code: string, file: string): KnownTag;
  /** What a tag is, in plain words, where the page knows; shown when it is not a known tag. */
  describe?(file: string, path: readonly string[], node: RawNode | null): string | null;
  /** Known tags whose inner tags are not changed one by one, such as a chunk's packed blocks. */
  locks?(code: string): boolean;
  /** The file chosen at first. */
  initialFile?: string;
  /** What the second column is headed. */
  labelHeading?: string;
  /** What is shown before a file is chosen. */
  intro?: ReactNode;
  /** Says what the files are, in the tree's label. */
  treeLabel?: string;
  /** Shown only: no value typed, no tag added or taken out. */
  readOnly?: boolean;
}

/** At most this many rows are drawn at once; more come with a button. */
const PAGE = 500;

const CONTAINERS = new Set(['Compound', 'List']);
const ARRAYS = new Set(['Byte array', 'Int array', 'Long array']);

const fileGroup = (file: string) => (file.includes('/') ? file.slice(0, file.lastIndexOf('/')) : '');
const fileName = (file: string) => file.slice(file.lastIndexOf('/') + 1);
const sizeText = (bytes: number) => (bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(1)} KB`);

export function RawDataSection({ source, epoch, pending, onSet, onRemove, onAdd, onUndo, fileLabel, known, describe, locks, initialFile, labelHeading = 'Name in Cubit', intro, treeLabel = 'Data files', readOnly = false }: Props) {
  const [files, setFiles] = useState<RawFileEntry[] | null>(null);
  const [filesError, setFilesError] = useState<string | null>(null);
  const [trees, setTrees] = useState<Record<string, { root: RawNode | null; error: string | null; reading: object }>>({});
  const [file, setFile] = useState<string | null>(initialFile ?? null);
  const [path, setPath] = useState<string[]>([]);
  const [open, setOpen] = useState<Set<string>>(() => new Set(initialFile ? [initialFile] : []));
  const [filter, setFilter] = useState('');
  const [mode, setMode] = useState<'table' | 'notation'>('table');
  const [shown, setShown] = useState(PAGE);
  const [editing, setEditing] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [copied, setCopied] = useState(false);

  // The files, and each file's tags once chosen; read again after a save. The tags shown stay until
  // the new ones are there: emptying the table would take a value being typed with it.
  const reading = useMemo(() => ({ source, epoch }), [source, epoch]);
  useEffect(() => {
    let stale = false;
    source.list().then(
      (f) => !stale && (setFiles(f), setFilesError(null)),
      (e: Error) => !stale && setFilesError(e.message),
    );
    return () => {
      stale = true;
    };
  }, [source, epoch]);
  useEffect(() => {
    if (!file || trees[file]?.reading === reading) return;
    let stale = false;
    const done = (root: RawNode | null, error: string | null) => {
      if (stale) return;
      // Other files' tags of an earlier reading go; they are read again once chosen.
      setTrees((t) => ({ ...Object.fromEntries(Object.entries(t).filter(([, x]) => x.reading === reading)), [file]: { root, error, reading } }));
      if (root) return;
      setEditing(null);
      setAdding(false);
    };
    source.read(file).then(
      (root) => done(root, null),
      (e: Error) => done(null, e.message),
    );
    return () => {
      stale = true;
    };
  }, [source, file, trees, reading]);

  const choose = useCallback((f: string, p: string[]) => {
    setFile(f);
    setPath(p);
    setShown(PAGE);
    setEditing(null);
    setAdding(false);
    // The way there is open in the tree.
    setOpen((o) => {
      const next = new Set(o);
      next.add(f);
      for (let i = 1; i <= p.length; i++) next.add(`${f}\u0000${p.slice(0, i).join('\u0000')}`);
      return next;
    });
  }, []);

  const changesIn = (f: string) => Object.values(pending).filter((e) => e.file === f && e.target.startsWith('raw_')).length;
  const root = file ? (trees[file]?.root ?? null) : null;
  // Where the files were read again (another chunk, an undo) and the tag is gone: its nearest container that is there.
  const shownPath = useMemo(() => {
    if (!root) return path;
    let n = path.length;
    while (n > 0 && !nodeAt(root, path.slice(0, n))) n--;
    return path.slice(0, n);
  }, [root, path]);
  const container = root ? nodeAt(root, shownPath) : null;
  const rows = useMemo(() => (file && root ? rowsOf(file, root, shownPath, pending) : []), [file, root, shownPath, pending]);
  /** The known tag on the way here whose inner tags are not changed one by one. */
  const lockedBy = useMemo(() => {
    if (!root || !locks) return null;
    for (let i = 0; i <= shownPath.length; i++) {
      const code = nodeAt(root, shownPath.slice(0, i))?.known;
      if (code && locks(code)) return code;
    }
    return null;
  }, [root, shownPath, locks]);
  /** A row's known tag: its own, or the one that locks the tags it is in. */
  const knownOf = (r: RawRow) => {
    const code = r.node?.known ?? lockedBy;
    return code && file ? known(code, file) : null;
  };
  const labelOf = (r: RawRow) => (file ? describe?.(file, r.path, r.node) : null) ?? knownOf(r)?.label ?? '';
  const words = filter.trim().toLowerCase();
  const filtered = words ? rows.filter((r) => `${r.name} ${labelOf(r)} ${r.value ?? ''}`.toLowerCase().includes(words)) : rows;
  // A fixed list keeps its items as they are, and nothing is added inside a locked tag.
  const containerKnown = container?.known && file ? known(container.known, file) : null;
  const canAdd = !lockedBy && !(container?.kind === 'List' && containerKnown?.page === null);
  // A list holds one kind: what its items are, or any while it is empty.
  const listKind = container?.kind === 'List' ? (container.children[0]?.kind ?? rows.find((r) => r.state === 'added')?.kind ?? null) : null;

  /** The visible tree: files, and in open files their compounds and lists. */
  const treeItems = useMemo(() => {
    const items: { key: string; file: string; path: string[]; label: string; depth: number; container: boolean; expandable: boolean; group?: string }[] = [];
    let lastGroup: string | null = null;
    for (const f of files ?? []) {
      const group = fileGroup(f.file);
      if (group !== lastGroup) {
        lastGroup = group;
        if (group) items.push({ key: `group:${group}`, file: '', path: [], label: group, depth: 0, container: false, expandable: false, group });
      }
      const fileOpen = open.has(f.file);
      items.push({ key: f.file, file: f.file, path: [], label: fileName(f.file), depth: group ? 1 : 0, container: true, expandable: true });
      const tree = trees[f.file]?.root;
      if (!fileOpen || !tree) continue;
      const walk = (node: RawNode, p: string[], depth: number) => {
        for (const c of node.children) {
          if (!CONTAINERS.has(c.kind)) continue;
          const cp = [...p, c.name];
          const k = `${f.file}\u0000${cp.join('\u0000')}`;
          const hasInner = c.children.some((x) => CONTAINERS.has(x.kind));
          items.push({ key: k, file: f.file, path: cp, label: c.name, depth, container: true, expandable: hasInner });
          if (hasInner && open.has(k)) walk(c, cp, depth + 1);
        }
      };
      walk(tree, [], (group ? 1 : 0) + 1);
    }
    return items;
  }, [files, open, trees]);
  const selectedKey = file ? (shownPath.length ? `${file}\u0000${shownPath.join('\u0000')}` : file) : null;
  const treeRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (selectedKey) treeRef.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(selectedKey)}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [selectedKey]);
  const toggle = (key: string, on?: boolean) =>
    setOpen((o) => {
      const next = new Set(o);
      if (on ?? !next.has(key)) next.add(key);
      else next.delete(key);
      return next;
    });
  const onTreeKey = (e: React.KeyboardEvent) => {
    const navigable = treeItems.filter((i) => !i.group);
    const at = navigable.findIndex((i) => i.key === selectedKey);
    const item = navigable[at];
    const go = (i: (typeof navigable)[number] | undefined) => i && choose(i.file, i.path);
    const child = navigable[at + 1];
    if (e.key === 'ArrowDown') go(child);
    else if (e.key === 'Home') go(navigable[0]);
    else if (e.key === 'End') go(navigable[navigable.length - 1]);
    // Right opens a branch, and from an open one goes into it, as in Explorer.
    else if (e.key === 'ArrowRight' && item?.expandable && open.has(item.key)) go(child);
    else if (e.key === 'ArrowUp') go(navigable[Math.max(0, at - 1)]);
    else if (e.key === 'ArrowRight' && item?.expandable) toggle(item.key, true);
    else if (e.key === 'ArrowLeft' && item) {
      if (open.has(item.key) && item.expandable) toggle(item.key, false);
      else if (item.path.length > 0) choose(item.file, item.path.slice(0, -1));
    } else return;
    e.preventDefault();
  };

  if (filesError) return <p className="world-data-error">The files could not be listed: {filesError}</p>;

  const breadcrumb = file && (
    <nav className="raw-path" aria-label="Where in the file">
      <button className="link-button" onClick={() => choose(file, [])}>
        {fileLabel(file) ?? file}
      </button>
      {shownPath.map((part, i) => (
        <span key={i} className="raw-path-part">
          <Icon name="chevron" size={10} />
          <button className="link-button" onClick={() => choose(file, shownPath.slice(0, i + 1))}>
            {part}
          </button>
        </span>
      ))}
    </nav>
  );

  return (
    <div className="raw-data">
      <div ref={treeRef} className="raw-tree" role="tree" aria-label={treeLabel} tabIndex={0} onKeyDown={onTreeKey}>
        {!files ? (
          <p className="world-data-muted raw-tree-note">Listing the files...</p>
        ) : (
          treeItems.map((i) =>
            i.group ? (
              <div key={i.key} className="raw-tree-group" style={{ paddingLeft: 8 }}>
                {i.label}
              </div>
            ) : (
              <div
                key={i.key}
                data-key={i.key}
                role="treeitem"
                aria-selected={i.key === selectedKey}
                aria-expanded={i.expandable ? open.has(i.key) : undefined}
                aria-level={i.depth + 1}
                className={`raw-tree-item${i.key === selectedKey ? ' selected' : ''}${i.path.length === 0 ? ' file' : ''}`}
                style={{ paddingLeft: 8 + i.depth * 14 }}
                title={i.path.length === 0 ? `${i.file}${fileLabel(i.file) ? `: ${fileLabel(i.file)}` : ''}` : [i.file, ...i.path].join(' > ')}
                onClick={() => choose(i.file, i.path)}
              >
                <span
                  className={`raw-tree-twist${i.expandable ? '' : ' none'}${open.has(i.key) ? ' open' : ''}`}
                  aria-hidden="true"
                  onClick={(e) => {
                    e.stopPropagation();
                    if (i.expandable) toggle(i.key);
                    if (i.path.length === 0) setFile((f) => f ?? i.file);
                  }}
                >
                  {i.expandable && <Icon name="chevron" size={10} />}
                </span>
                <span className={i.path.length === 0 ? 'raw-tree-file' : 'raw-tree-tag mono'}>{i.path.length === 0 ? (fileLabel(i.file) ?? i.label) : i.label}</span>
                {i.path.length === 0 && (changesIn(i.file) > 0 ? <span className="world-data-changed">{changesIn(i.file)}</span> : <span className="world-data-count">{sizeText(files.find((f) => f.file === i.file)?.bytes ?? 0)}</span>)}
              </div>
            ),
          )
        )}
      </div>
      <section className="raw-main" aria-label="Tags">
        {!file ? (
          <div className="raw-empty">
            {intro ?? (
              <>
                <p>Every tag of the world's data files, as the game stores it: level.dat, each player's file, and the saved data of the world and its dimensions.</p>
                <p className="world-data-muted">Choose a file on the left. Tags the other pages change are named here and changed there.</p>
              </>
            )}
          </div>
        ) : trees[file]?.error ? (
          <p className="world-data-error">{file} could not be read: {trees[file]!.error}</p>
        ) : !root || !container ? (
          <p className="world-data-muted">{root ? 'That tag is no longer in the file.' : `Reading ${file}...`}</p>
        ) : (
          <>
            <div className="raw-head">
              {breadcrumb}
              <span className="world-data-muted raw-head-count">
                {container.kind === 'List' ? `List of ${container.len}${listKind ? ` ${listKind}` : ''}` : `${container.len} ${container.len === 1 ? 'tag' : 'tags'}`}
              </span>
            </div>
            <div className="raw-tools">
              <label className="field raw-filter">
                <Icon name="search" />
                <input value={filter} placeholder="Filter by name or value" aria-label="Filter tags" spellCheck={false} onChange={(e) => (setFilter(e.target.value), setShown(PAGE))} />
              </label>
              <Choice
                label="Show"
                value={mode}
                onChange={setMode}
                options={[
                  ['table', 'Table'],
                  ['notation', 'Notation', "As the game's commands write it"],
                ]}
              />
              <span className="world-data-spacer" />
              {mode === 'table' && !readOnly && (
                <button className="button small" onClick={() => setAdding(true)} disabled={adding || !canAdd} title={canAdd ? undefined : lockedBy ? known(lockedBy, file).why : 'This list keeps its items as they are'}>
                  <Icon name="plus" size={12} />
                  {container.kind === 'List' ? 'Add an item' : 'Add a tag'}
                </button>
              )}
              {mode === 'notation' && (
                <button className="button small" onClick={() => void api.copyText(toSnbt(container)).then(() => setCopied(true))} onBlur={() => setCopied(false)}>
                  <Icon name={copied ? 'check' : 'copy'} size={12} />
                  {copied ? 'Copied' : 'Copy'}
                </button>
              )}
            </div>
            {mode === 'notation' ? (
              <pre className="raw-notation mono selectable" aria-label="The tags in the game's notation">
                {toSnbt(container)}
              </pre>
            ) : (
              <div className="raw-table-pane">
                <table className="world-data-table raw-table">
                  <thead>
                    <tr>
                      <th>Tag</th>
                      <th>{labelHeading}</th>
                      <th>Value</th>
                      <th>Type</th>
                      <th aria-label="Actions" />
                    </tr>
                  </thead>
                  <tbody onKeyDown={rowKeys}>
                    {filtered.slice(0, shown).map((r) => (
                      <Row
                        key={r.path.join('\u0000') + r.state}
                        row={r}
                        file={file}
                        listKind={listKind}
                        editing={editing === r.path.join('\u0000')}
                        onEdit={(on) => setEditing(on ? r.path.join('\u0000') : null)}
                        onOpen={() => choose(file, r.path)}
                        label={labelOf(r)}
                        readOnly={readOnly}
                        onSet={(text, kind) => r.node && onSet(file, r.path, r.node, text, kind)}
                        onRemove={() => r.node && onRemove(file, r.path, r.node)}
                        onUndo={() => r.edit && onUndo(r.edit)}
                        known={knownOf(r)}
                      />
                    ))}
                    {adding && (
                      <AddRow
                        compound={container.kind === 'Compound'}
                        listKind={listKind}
                        taken={new Set(rows.filter((r) => r.state !== 'removed').map((r) => r.name))}
                        onCancel={() => setAdding(false)}
                        onAdd={(name, text, kind) => {
                          setAdding(false);
                          onAdd(file, shownPath, name, text, kind);
                        }}
                      />
                    )}
                    {filtered.length === 0 && !adding && (
                      <tr>
                        <td colSpan={5} className="world-data-muted">
                          {rows.length === 0 ? 'Empty.' : `No tag's name or value has "${filter.trim()}" in it.`}
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
                {filtered.length > shown && (
                  <button className="button small raw-more" onClick={() => setShown((n) => n + PAGE)}>
                    Show {Math.min(PAGE, filtered.length - shown)} more of {filtered.length - shown}
                  </button>
                )}
              </div>
            )}
          </>
        )}
      </section>
    </div>
  );
}

interface RowProps {
  row: RawRow;
  file: string;
  listKind: string | null;
  editing: boolean;
  onEdit(on: boolean): void;
  onOpen(): void;
  onSet(text: string, kind: string): void;
  onRemove(): void;
  onUndo(): void;
  /** The second column: what the tag is, or the known tag's name. */
  label: string;
  known: KnownTag | null;
  readOnly: boolean;
}

/** Checks a value typed in the game's notation; for a list's item, its kind too. */
async function checked(text: string, mustBe: string | null): Promise<SnbtValue> {
  const v = await api.world.parseSnbt(text);
  if (!v.error && mustBe && v.kind !== mustBe) return { kind: null, text: null, error: `This list holds ${mustBe}, not ${v.kind}` };
  return v;
}

function Row({ row, listKind, editing, onEdit, onOpen, onSet, onRemove, onUndo, label, known, readOnly }: RowProps) {
  const [text, setText] = useState('');
  const [error, setError] = useState<string | null>(null);
  const container = CONTAINERS.has(row.kind);
  // A value one of Cubit's pages changes is changed there; the items and respawn point are opened here.
  // A fixed tag is not changed at all, but may be opened; one inside a locked tag is changed where that one is.
  const fixed = !!known && known.page === null;
  const onPage = !!known && !['items', 'respawn'].includes(row.node?.known ?? '');
  const value = (onPage && known?.waiting) || row.value;
  // Numbers, text and arrays short enough to show are typed; compounds and lists are opened.
  const editable = !readOnly && (row.state === 'same' || row.state === 'set') && !onPage && !container && row.value !== null;
  const start = () => {
    if (!editable) return;
    setText(row.value ?? '');
    setError(null);
    onEdit(true);
  };
  const commit = async () => {
    const t = text.trim();
    if (t === (row.value ?? '')) return onEdit(false);
    // An item of a list keeps the list's kind; a compound's tag may take another.
    const v = await checked(t, listKind && row.node ? row.node.kind : null);
    if (v.error || !v.text || !v.kind) return setError(v.error ?? 'Not a value');
    onEdit(false);
    onSet(v.text, v.kind);
  };
  const shownValue = container && row.state !== 'added' && row.state !== 'set' ? (
    <button className="link-button raw-open" onClick={onOpen} title="Open">
      {row.node!.len} {row.kind === 'List' ? (row.node!.len === 1 ? 'item' : 'items') : row.node!.len === 1 ? 'tag' : 'tags'}
      <Icon name="chevron" size={10} />
    </button>
  ) : value === null ? (
    <span className="world-data-muted">{ARRAYS.has(row.kind) ? `${row.node?.len ?? 0} items, too many to change here` : ''}</span>
  ) : (
    <span className="mono raw-value" title={value}>
      {value}
    </span>
  );
  // Done with the value, the row has the keyboard again: the arrow keys go on from it.
  const line = useRef<HTMLTableRowElement | null>(null);
  const wasEditing = useRef(false);
  useEffect(() => {
    if (wasEditing.current && !editing && (document.activeElement === document.body || !document.activeElement)) line.current?.focus({ focusVisible: true } as FocusOptions);
    wasEditing.current = editing;
  }, [editing]);
  return (
    <tr
      ref={line}
      className={`raw-row ${row.state}`}
      data-row
      tabIndex={0}
      onKeyDown={(e) => {
        if (editing || e.target !== e.currentTarget) return;
        if ((e.key === 'Enter' || e.key === 'F2') && editable) start();
        else if (e.key === 'Enter' && container && row.node) onOpen();
        else if (e.key === 'Delete' && row.state === 'same' && !onPage && !readOnly) onRemove();
        else return;
        e.preventDefault();
      }}
      onDoubleClick={() => (container && row.state === 'same' ? onOpen() : start())}
    >
      <td className="mono raw-name" title={row.name}>
        {row.name}
      </td>
      <td className="raw-known" title={label}>
        {label}
      </td>
      <td className={editing ? 'raw-editing' : ''}>
        {editing ? (
          <span className="raw-edit">
            <input
              className="raw-input mono"
              aria-label={`${row.name}: value in the game's notation`}
              autoFocus
              value={text}
              spellCheck={false}
              aria-invalid={!!error}
              onChange={(e) => (setText(e.target.value), setError(null))}
              onBlur={() => void commit()}
              onKeyDown={(e) => {
                const next = stepNotation(text, e);
                if (next !== null) {
                  e.preventDefault();
                  setText(next);
                  setError(null);
                }
                if (e.key === 'Enter') void commit();
                if (e.key === 'Escape') {
                  e.stopPropagation();
                  onEdit(false);
                }
              }}
            />
            {error && (
              <span className="raw-error" role="alert">
                {error}
              </span>
            )}
          </span>
        ) : (
          <span className="raw-cell" onClick={start}>
            {shownValue}
            {row.state === 'set' && row.was !== null && <span className="world-data-was">was {row.was}</span>}
            {onPage && known?.waiting && known.page && <span className="world-data-was">changes on {known.page}</span>}
          </span>
        )}
      </td>
      <td className="world-data-muted">{row.kind}</td>
      <td className="raw-actions">
        {fixed ? (
          <span className="raw-fixed" title={known?.why}>
            Fixed
          </span>
        ) : onPage && known?.page ? (
          <button className="link-button" onClick={known.go} title={`Change it on ${known.page}`}>
            {known.page}
          </button>
        ) : readOnly ? null : row.state === 'removed' ? (
          <button className="link-button" onClick={onUndo}>
            Keep it
          </button>
        ) : row.state === 'set' || row.state === 'added' ? (
          <button className="link-button" onClick={onUndo}>
            Undo
          </button>
        ) : (
          <button className="icon-button item-row-remove" aria-label={`Take ${row.name} out`} title="Take it out (Delete)" onClick={onRemove}>
            <Icon name="close" size={12} />
          </button>
        )}
      </td>
    </tr>
  );
}

interface AddProps {
  compound: boolean;
  listKind: string | null;
  taken: Set<string>;
  onAdd(name: string | null, text: string, kind: string): void;
  onCancel(): void;
}

/** A new tag: its name in a compound, and its value in the game's notation. */
function AddRow({ compound, listKind, taken, onAdd, onCancel }: AddProps) {
  const [name, setName] = useState('');
  const [text, setText] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [kind, setKind] = useState<string | null>(null);
  useEffect(() => {
    if (!text.trim()) return setKind(null);
    let stale = false;
    void checked(text.trim(), listKind).then((v) => !stale && setKind(v.kind));
    return () => {
      stale = true;
    };
  }, [text, listKind]);
  const add = async () => {
    if (compound && !name) return setError('A new tag has a name');
    if (compound && taken.has(name)) return setError(`${name} is there already`);
    const v = await checked(text.trim(), listKind);
    if (v.error || !v.text || !v.kind) return setError(v.error ?? 'Give a value, such as 5, 1.5f, "text" or {a: 1b}');
    onAdd(compound ? name : null, v.text, v.kind);
  };
  const keys = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter') void add();
    if (e.key === 'Escape') {
      e.stopPropagation();
      onCancel();
    }
  };
  return (
    <tr className="raw-row added raw-add">
      <td colSpan={2}>
        {compound ? (
          <input className="raw-input mono" aria-label="New tag's name" placeholder="Name" autoFocus value={name} spellCheck={false} onChange={(e) => (setName(e.target.value), setError(null))} onKeyDown={keys} />
        ) : (
          <span className="world-data-muted">At the end</span>
        )}
      </td>
      <td>
        <span className="raw-edit">
          <input
            className="raw-input mono"
            aria-label="New tag's value in the game's notation"
            placeholder={listKind ? `A ${listKind}` : 'Such as 5, 1.5f, "text", {a: 1b}'}
            autoFocus={!compound}
            value={text}
            spellCheck={false}
            aria-invalid={!!error}
            onChange={(e) => (setText(e.target.value), setError(null))}
            onKeyDown={keys}
          />
          {error && (
            <span className="raw-error" role="alert">
              {error}
            </span>
          )}
        </span>
      </td>
      <td className="world-data-muted">{kind ?? ''}</td>
      <td className="raw-actions">
        <button className="link-button" onClick={() => void add()}>
          Add
        </button>
        <button className="link-button" onClick={onCancel}>
          Cancel
        </button>
      </td>
    </tr>
  );
}
