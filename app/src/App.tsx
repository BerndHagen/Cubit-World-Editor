import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { api } from './api';
import { AboutDialog } from './components/AboutDialog';
import { ConfirmDialog } from './components/ConfirmDialog';
import { useContextMenu } from './components/ContextMenu';
import { DropOverlay, useFileDrop } from './components/FileDrop';
import { Icon } from './components/Icon';
import { LibraryWelcome } from './components/LibraryWelcome';
import { SourceTabs, sourceLabel } from './components/SourceTabs';
import { ShortcutsDialog } from './components/ShortcutsDialog';
import { Choice } from './components/Choice';
import { Splitter, usePanelSize } from './components/Splitter';
import { LIBRARY_SHORTCUTS } from './lib/shortcuts';
import { TitleBar } from './components/TitleBar';
import { useWorldPictures } from './components/useWorldPictures';
import { WorldDataPage } from './components/WorldDataPage';
import { WorldDetails } from './components/WorldDetails';
import { WorldGrid } from './components/WorldGrid';
import { clearIconCache } from './components/WorldIcon';
import { WorldTable } from './components/WorldTable';
import { WorldView } from './components/WorldView';
import type { CheckState } from './lib/check';
import type { ConvertState } from './lib/convert';
import { baseName, formatCount, formatQuantity } from './lib/format';
import { DEFAULT_DIRECTION, entryName, visibleEntries, type Sort, type SortKey } from './lib/library';
import type { ConvertTarget, AddResult, Library, LibraryEntry, ViewStart, WorldInfo } from './shared/api';
import './App.css';

type LibraryView = 'grid' | 'list';
const VIEW_KEY = 'cubit.libraryView';
/** The orders the sort list offers, each way round, in words. */
const SORTS: { key: SortKey; direction: Sort['direction']; label: string }[] = [
  { key: 'lastPlayed', direction: 'desc', label: 'Last played, newest first' },
  { key: 'lastPlayed', direction: 'asc', label: 'Last played, oldest first' },
  { key: 'name', direction: 'asc', label: 'Name, A to Z' },
  { key: 'name', direction: 'desc', label: 'Name, Z to A' },
  { key: 'version', direction: 'desc', label: 'Version, newest first' },
  { key: 'version', direction: 'asc', label: 'Version, oldest first' },
  { key: 'size', direction: 'desc', label: 'Size, largest first' },
  { key: 'size', direction: 'asc', label: 'Size, smallest first' },
  { key: 'chunks', direction: 'desc', label: 'Chunks, most first' },
  { key: 'chunks', direction: 'asc', label: 'Chunks, fewest first' },
];

export function App() {
  const [library, setLibrary] = useState<Library | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [source, setSource] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<Sort>({ key: 'lastPlayed', direction: 'desc' });
  const [view, setView] = useState<LibraryView>(() => (localStorage.getItem(VIEW_KEY) === 'list' ? 'list' : 'grid'));
  const [selected, setSelected] = useState<string | null>(null);
  const [checks, setChecks] = useState<Record<string, CheckState>>({});
  const [converts, setConverts] = useState<Record<string, ConvertState>>({});
  /** The world whose Convert panel is open. */
  const [convertOpen, setConvertOpen] = useState<string | null>(null);
  const [viewing, setViewing] = useState<{ folder: string; world: WorldInfo; start?: ViewStart } | null>(null);
  /** The world whose settings and game rules are open, from the library. */
  const [dataOf, setDataOf] = useState<{ folder: string; world: WorldInfo } | null>(null);
  /** What the last add did, said over the worlds: worlds added, or why a folder added nothing. */
  const [note, setNote] = useState<{ text: string; error: boolean } | null>(null);
  /** The world whose unsaved edits are about to be discarded, while the user is asked. */
  const [discarding, setDiscarding] = useState<LibraryEntry | null>(null);
  const filterInput = useRef<HTMLInputElement>(null);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  /** The newer Cubit that is out, if one is. */
  const [newer, setNewer] = useState<string | null>(null);
  useEffect(() => {
    api.updates.daily().then((u) => setNewer(u.available), () => undefined);
  }, []);
  /** The details pane's width, as the user drags it; kept between sessions. */
  const detailsSize = usePanelSize('details', 384, 300, 640);
  const pictures = useWorldPictures(viewing === null && dataOf === null);

  const applyLibrary = useCallback((next: Library) => {
    setLibrary(next);
    setLoadError(null);
    setSource((s) => (s !== null && next.sources.some((x) => x.path === s) ? s : null));
  }, []);

  const reload = useCallback(() => {
    clearIconCache();
    api.library.load().then(applyLibrary, (e: Error) => setLoadError(e.message));
  }, [applyLibrary]);

  useEffect(reload, [reload]);
  // Back from a world: its edits may be saved, or new ones staged.
  useEffect(() => {
    if (viewing === null) reload();
  }, [viewing, reload]);

  useEffect(
    () =>
      api.world.onVerifyProgress(({ folder, done, total }) =>
        setChecks((c) => (c[folder]?.status === 'running' ? { ...c, [folder]: { status: 'running', done, total } } : c)),
      ),
    [],
  );

  useEffect(() => {
    if (viewing || dataOf) return;
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        filterInput.current?.focus();
        filterInput.current?.select();
      } else if (e.key === 'F5') {
        e.preventDefault();
        reload();
      } else if (e.key === 'F1') {
        e.preventDefault();
        setShortcutsOpen(true);
      }
    };
    window.addEventListener('keydown', onKey);
    // Coming back to Cubit, often after playing: whether the game holds a world may have changed.
    window.addEventListener('focus', reload);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('focus', reload);
    };
  }, [reload, viewing, dataOf]);

  const entries = useMemo(() => (library ? visibleEntries(library.entries, source, query, sort) : []), [library, source, query, sort]);

  // Keep a valid selection: the first visible world when the current one is filtered out.
  useEffect(() => {
    if (entries.length > 0 && !entries.some((e) => e.folder === selected)) setSelected(entries[0]?.folder ?? null);
  }, [entries, selected]);

  const entry = library?.entries.find((e) => e.folder === selected) ?? null;
  const running = Object.entries(checks).find(([, c]) => c.status === 'running')?.[0] ?? null;
  const sourceOf = useCallback(
    (e: LibraryEntry) => {
      const s = library?.sources.find((x) => x.path === e.source);
      return s ? sourceLabel(s) : baseName(e.source);
    },
    [library],
  );

  const onSort = (key: SortKey) =>
    setSort((s) => (s.key === key ? { key, direction: s.direction === 'asc' ? 'desc' : 'asc' } : { key, direction: DEFAULT_DIRECTION[key] }));
  const chooseView = (v: LibraryView) => {
    setView(v);
    localStorage.setItem(VIEW_KEY, v);
  };

  const runCheck = (folder: string) => {
    setChecks((c) => ({ ...c, [folder]: { status: 'running', done: 0, total: 0 } }));
    api.world.verify(folder).then(
      (result) => setChecks((c) => ({ ...c, [folder]: { status: 'done', result } })),
      (e: Error) => setChecks((c) => ({ ...c, [folder]: { status: 'error', message: e.message } })),
    );
  };

  useEffect(
    () =>
      api.world.onConvertProgress(({ folder, done, total }) =>
        setConverts((c) => {
          const now = c[folder];
          return now?.status === 'running' ? { ...c, [folder]: { ...now, done, total } } : c;
        }),
      ),
    [],
  );
  const runConvert = (folder: string, target: ConvertTarget, name: string, place: string, player: string | null) => {
    setConverts((c) => ({ ...c, [folder]: { status: 'running', done: 0, total: 0, target: target.name } }));
    api.world.convert(folder, target.id, name, place, player).then(
      (result) => {
        setConverts((c) => ({ ...c, [folder]: { status: 'done', result, target: target.name } }));
        if (result.library) applyLibrary(result.library);
      },
      (e: Error) => setConverts((c) => ({ ...c, [folder]: { status: 'error', message: e.message } })),
    );
  };

  const open = (folder: string, start?: ViewStart) => {
    const e = library?.entries.find((x) => x.folder === folder);
    if (e?.world) setViewing({ folder: e.folder, world: e.world, ...(start ? { start } : {}) });
  };

  /** After adding: the library, the first world added selected and shown, and what happened in words. */
  const added = useCallback(
    (r: AddResult) => {
      applyLibrary(r.library);
      const first = r.added[0];
      if (first) {
        setSource(null);
        setQuery('');
        setSelected(first);
      }
      const names = r.added.map((f) => {
        const e = r.library.entries.find((x) => x.folder === f);
        return e ? entryName(e) : baseName(f);
      });
      const said = names.length === 0 ? '' : names.length === 1 ? `${names[0]} is in the library.` : `${formatCount(names.length)} worlds are in the library.`;
      const text = [said, ...r.problems].filter(Boolean).join(' ');
      setNote(text ? { text, error: r.problems.length > 0 && r.added.length === 0 } : null);
    },
    [applyLibrary],
  );
  const addSource = () => {
    void api.library.addSource().then((r) => r && added(r), (e: Error) => setNote({ text: e.message, error: true }));
  };
  const removeSource = (path: string) => {
    void api.library.removeSource(path).then(applyLibrary);
  };
  const dragging = useFileDrop(viewing === null && dataOf === null && library !== null, (paths) => {
    void api.library.addPaths(paths).then(added, (e: Error) => setNote({ text: e.message, error: true }));
  });

  const discard = () => {
    const e = discarding;
    setDiscarding(null);
    if (!e) return;
    api.world.discardStaged(e.folder).then(
      (next) => {
        applyLibrary(next);
        setNote({ text: `The unsaved changes in ${entryName(e)} are discarded. The world is as it was.`, error: false });
      },
      (err: Error) => setNote({ text: err.message, error: true }),
    );
  };

  const openMenu = useContextMenu();
  /** A world's commands, on its card or row: the same as the details pane's buttons. */
  const worldMenu = (event: React.MouseEvent, e: LibraryEntry) => {
    event.preventDefault();
    const w = e.world;
    const staged = e.staged?.names.length ?? 0;
    openMenu(event, [
      { label: w ? `Open ${entryName(e)}` : 'Open', keys: 'Enter', disabled: !w, run: () => open(e.folder) },
      { label: 'World data', disabled: !w, run: () => w && setDataOf({ folder: e.folder, world: w }) },
      'separator',
      { label: 'Check world', disabled: !w || e.inUse || running !== null, run: () => runCheck(e.folder) },
      { label: 'Convert…', disabled: !w || e.inUse, run: () => setConvertOpen(e.folder) },
      'separator',
      { label: 'Show in folder', run: () => void api.world.showInFolder(e.folder) },
      { label: 'Copy folder path', run: () => void api.copyText(e.folder) },
      ...(staged > 0 ? (['separator', { label: `Discard ${staged} unsaved ${staged === 1 ? 'change' : 'changes'}…`, danger: true, run: () => setDiscarding(e) }] as const) : []),
    ]);
  };
  const sourceCount = library?.sources.length ?? 0;
  if (viewing) {
    return (
      <div className="app" data-ready={library !== null}>
        <TitleBar platform={api.platform} section="World" />
        <WorldView folder={viewing.folder} world={viewing.world} start={viewing.start} onClose={() => setViewing(null)} />
      </div>
    );
  }
  if (dataOf) {
    return (
      <div className="app" data-ready={library !== null}>
        <TitleBar platform={api.platform} section="World data" />
        <WorldDataPage
          folder={dataOf.folder}
          world={dataOf.world}
          backLabel="Library"
          onClose={() => setDataOf(null)}
          onSaved={reload}
          onOpenAt={(start) => {
            const { folder, world } = dataOf;
            setDataOf(null);
            setViewing({ folder, world, start });
          }}
        />
      </div>
    );
  }
  const empty = library !== null && library.entries.length === 0;
  return (
    <div className="app" data-ready={library !== null}>
      <TitleBar platform={api.platform} section="Library" />
      <div className="app-body" style={{ '--details-width': `${detailsSize.size}px` } as React.CSSProperties}>
        <main className="app-main">
          <div className="app-sources">
            {library && !empty ? (
              <SourceTabs library={library} source={source} onSource={setSource} onRemove={removeSource} />
            ) : (
              <span className="app-toolbar-spacer" />
            )}
            <button className="button app-add" onClick={addSource} title="Add a world folder, a folder of worlds or a server folder; or drop one on the window">
              <Icon name="plus" />
              Add world
            </button>
          </div>
          {!empty && library && (
            <div className="app-toolbar">
              <label className="field app-filter">
                <Icon name="search" />
                <input
                  ref={filterInput}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => {
                    // As in any filtered list: Down goes into it, Enter opens the world chosen, Escape shows every world again.
                    if (e.key === 'ArrowDown') document.querySelector<HTMLElement>('.world-grid, .world-table [tabindex="0"]')?.focus();
                    else if (e.key === 'Enter' && entry?.world) open(entry.folder);
                    else if (e.key === 'Escape' && query) setQuery('');
                    else return;
                    e.preventDefault();
                  }}
                  placeholder="Filter worlds"
                  aria-label="Filter worlds by name, folder or version"
                  spellCheck={false}
                />
                <span className="kbd">Ctrl F</span>
              </label>
              <label className="app-sort">
                <span className="visually-hidden">Sort by</span>
                <select
                  className="select"
                  value={`${sort.key}:${sort.direction}`}
                  onChange={(e) => {
                    const [key, direction] = e.target.value.split(':') as [SortKey, Sort['direction']];
                    setSort({ key, direction });
                  }}
                >
                  {SORTS.map((s) => (
                    <option key={`${s.key}:${s.direction}`} value={`${s.key}:${s.direction}`}>
                      {s.label}
                    </option>
                  ))}
                </select>
              </label>
              <Choice
                label="Show worlds as"
                className="app-view"
                value={view}
                onChange={chooseView}
                options={[
                  { value: 'grid', text: <Icon name="grid" size={14} />, title: 'Pictures', label: 'Pictures' },
                  { value: 'list', text: <Icon name="list" size={14} />, title: 'List', label: 'List' },
                ]}
              />
              <button className="icon-button" onClick={reload} title="Reload the library (F5)" aria-label="Reload the library">
                <Icon name="refresh" />
              </button>
              <span className="app-toolbar-spacer" />
              {/* The status bar counts every world; narrowed by a folder or the filter, this says how many show. */}
              <span className="app-count" role="status">
                {entries.length === library.entries.length ? '' : `${formatCount(entries.length)} of ${formatQuantity(library.entries.length, 'world')} shown`}
              </span>
              <button className="icon-button" onClick={() => setShortcutsOpen(true)} title="Keyboard and mouse  F1" aria-label="Keyboard and mouse">
                <Icon name="keyboard" />
              </button>
            </div>
          )}
          {note && (
            <div className={`app-note${note.error ? ' error' : ''}`} role={note.error ? 'alert' : 'status'}>
              <span>{note.text}</span>
              <button className="icon-button" onClick={() => setNote(null)} aria-label="Dismiss">
                <Icon name="close" size={14} />
              </button>
            </div>
          )}
          {loadError && (
            <p className="app-message" role="alert">
              The library could not be loaded: {loadError}
            </p>
          )}
          {!library ? (
            <p className="app-loading">Loading worlds…</p>
          ) : empty ? (
            <LibraryWelcome library={library} onAdd={addSource} />
          ) : entries.length === 0 ? (
            <div className="app-filtered">
              <p>{query.trim() ? `No world's name, folder or version has “${query.trim()}” in it.` : 'This folder has no worlds.'}</p>
            </div>
          ) : view === 'grid' ? (
            <WorldGrid entries={entries} selected={selected} onSelect={setSelected} onOpen={(f) => open(f)} onAdd={addSource} picture={pictures.get} want={pictures.want} sourceLabel={sourceOf} onMenu={worldMenu} />
          ) : (
            <div className="app-list">
              <WorldTable entries={entries} selected={selected} onSelect={setSelected} sort={sort} onSort={onSort} onOpen={(f) => open(f)} picture={pictures.get} want={pictures.want} onMenu={worldMenu} />
            </div>
          )}
        </main>
        {!empty && <Splitter orientation="vertical" label="Width of the world's details" panel={detailsSize} grows={-1} />}
        {!empty && (
          <WorldDetails
            entry={entry}
            poster={(() => {
              const p = entry ? pictures.get(entry) : undefined;
              return p?.kind === 'done' ? p.url : null;
            })()}
            check={selected ? checks[selected] : undefined}
            busy={running !== null && running !== selected}
            onOpen={() => entry && open(entry.folder)}
            onOpenAt={(start) => entry && open(entry.folder, start)}
            onCheck={() => selected && runCheck(selected)}
            onCancelCheck={() => void api.world.cancelVerify()}
            convert={selected ? converts[selected] : undefined}
            convertOpen={selected !== null && convertOpen === selected}
            onConvertOpen={(show) => {
              setConvertOpen(show ? selected : null);
              // A finished conversion read and closed: the panel starts anew.
              if (!show && selected && converts[selected]?.status !== 'running') setConverts(({ [selected]: _, ...rest }) => rest);
            }}
            onConvert={(target, name, place, player) => selected && runConvert(selected, target, name, place, player)}
            onCancelConvert={() => void api.world.cancelConvert()}
            onShowWorld={(folder) => {
              setSource(null);
              setQuery('');
              setSelected(folder);
            }}
            onShowInFolder={() => selected && void api.world.showInFolder(selected)}
            onWorldData={() => entry?.world && setDataOf({ folder: entry.folder, world: entry.world })}
            onDiscardStaged={() => entry && setDiscarding(entry)}
            onChanged={reload}
          />
        )}
      </div>
      {shortcutsOpen && <ShortcutsDialog groups={LIBRARY_SHORTCUTS} onClose={() => setShortcutsOpen(false)} />}
      {aboutOpen && <AboutDialog onClose={() => setAboutOpen(false)} onUpdate={(u) => setNewer(u.available)} />}
      {dragging && <DropOverlay title="Drop to add to the library" detail="A world folder, a folder of worlds such as a backup, or a server's folder. Nothing is copied or moved." />}
      {discarding && (
        <ConfirmDialog title={`Discard the unsaved changes in ${entryName(discarding)}?`} confirm="Discard" danger onConfirm={discard} onCancel={() => setDiscarding(null)}>
          {`${formatQuantity(discarding.staged?.names.length ?? 0, 'change')} made in Cubit will be dropped. The world on disk never had them, so it stays as it is.`}
        </ConfirmDialog>
      )}
      <footer className="statusbar">
        <span>{library ? (empty ? 'No worlds yet' : `${formatQuantity(library.entries.length, 'world')} in ${formatQuantity(sourceCount, 'folder')}`) : ''}</span>
        {running && <span>Checking a world…</span>}
        <span className="statusbar-spacer" />
        <span>Drop a world folder anywhere to add it</span>
        {newer && (
          <button className="statusbar-about statusbar-update" onClick={() => void api.updates.open()} title={`Cubit ${newer} is out and you have ${api.version}. Opens its page, with what is new and the download.`}>
            Cubit {newer} is available
          </button>
        )}
        <button className="statusbar-about" onClick={() => setAboutOpen(true)} title="About Cubit: version, licence, log file and notices">
          Cubit {api.version}
        </button>
      </footer>
    </div>
  );
}
