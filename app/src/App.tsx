import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { api } from './api';
import { Icon } from './components/Icon';
import { Sidebar } from './components/Sidebar';
import { TitleBar } from './components/TitleBar';
import { WorldDetails } from './components/WorldDetails';
import { clearIconCache } from './components/WorldIcon';
import { WorldTable } from './components/WorldTable';
import { DropOverlay, useFileDrop } from './components/FileDrop';
import { WorldStage } from './components/WorldStage';
import { WorldView } from './components/WorldView';
import type { CheckState } from './lib/check';
import { formatCount, formatQuantity } from './lib/format';
import { DEFAULT_DIRECTION, visibleEntries, type Sort, type SortKey } from './lib/library';
import type { AddResult, Library, ViewStart, WorldInfo } from './shared/api';
import './App.css';

export function App() {
  const [library, setLibrary] = useState<Library | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [source, setSource] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<Sort>({ key: 'lastPlayed', direction: 'desc' });
  const [selected, setSelected] = useState<string | null>(null);
  const [checks, setChecks] = useState<Record<string, CheckState>>({});
  const [viewing, setViewing] = useState<{ folder: string; world: WorldInfo; start?: ViewStart } | null>(null);
  /** What the last add did, said over the list: worlds added, or why a folder added nothing. */
  const [addNote, setAddNote] = useState<{ text: string; error: boolean } | null>(null);
  const filterInput = useRef<HTMLInputElement>(null);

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

  useEffect(
    () =>
      api.world.onVerifyProgress(({ folder, done, total }) =>
        setChecks((c) => (c[folder]?.status === 'running' ? { ...c, [folder]: { status: 'running', done, total } } : c)),
      ),
    [],
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        filterInput.current?.focus();
        filterInput.current?.select();
      } else if (e.key === 'F5') {
        e.preventDefault();
        reload();
      }
    };
    window.addEventListener('keydown', onKey);
    // Coming back to Cubit, often after playing: whether the game holds a world may have changed.
    window.addEventListener('focus', reload);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('focus', reload);
    };
  }, [reload]);

  const entries = useMemo(
    () => (library ? visibleEntries(library.entries, source, query, sort) : []),
    [library, source, query, sort],
  );

  // Keep a valid selection: the first visible world when the current one is filtered out.
  useEffect(() => {
    if (entries.length > 0 && !entries.some((e) => e.folder === selected)) setSelected(entries[0]?.folder ?? null);
  }, [entries, selected]);

  const entry = library?.entries.find((e) => e.folder === selected) ?? null;
  const running = Object.entries(checks).find(([, c]) => c.status === 'running')?.[0] ?? null;

  const onSort = (key: SortKey) =>
    setSort((s) => (s.key === key ? { key, direction: s.direction === 'asc' ? 'desc' : 'asc' } : { key, direction: DEFAULT_DIRECTION[key] }));

  const runCheck = (folder: string) => {
    setChecks((c) => ({ ...c, [folder]: { status: 'running', done: 0, total: 0 } }));
    api.world.verify(folder).then(
      (result) => setChecks((c) => ({ ...c, [folder]: { status: 'done', result } })),
      (e: Error) => setChecks((c) => ({ ...c, [folder]: { status: 'error', message: e.message } })),
    );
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
      const names = r.added.map((f) => r.library.entries.find((e) => e.folder === f)?.world?.name ?? f.split(/[\\/]/).pop() ?? f);
      const said = names.length === 0 ? '' : names.length === 1 ? `${names[0]} is in the library.` : `${formatCount(names.length)} worlds are in the library.`;
      const text = [said, ...r.problems].filter(Boolean).join(' ');
      setAddNote(text ? { text, error: r.problems.length > 0 && r.added.length === 0 } : null);
    },
    [applyLibrary],
  );
  const addSource = () => {
    void api.library.addSource().then((r) => r && added(r), (e: Error) => setAddNote({ text: e.message, error: true }));
  };
  const dragging = useFileDrop(viewing === null && library !== null, (paths) => {
    void api.library.addPaths(paths).then(added, (e: Error) => setAddNote({ text: e.message, error: true }));
  });
  const removeSource = (path: string) => {
    void api.library.removeSource(path).then(applyLibrary);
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
  return (
    <div className="app" data-ready={library !== null}>
      <TitleBar platform={api.platform} section="Library" />
      <div className="app-body">
        {library && (
          <Sidebar
            library={library}
            source={source}
            onSource={setSource}
            onAddSource={addSource}
            onRemoveSource={removeSource}
            onReload={reload}
          />
        )}
        <main className="app-main">
          {library && library.entries.length > 0 && <WorldStage entry={entry} />}
          <section className="app-shelf" aria-label="Worlds">
            <div className="app-toolbar">
              <label className="field app-filter">
                <Icon name="search" />
                <input
                  ref={filterInput}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder="Filter by name, folder or version"
                  aria-label="Filter worlds"
                  spellCheck={false}
                />
                <span className="kbd">Ctrl F</span>
              </label>
              <span className="app-count">
                {library ? `${formatCount(entries.length)} of ${formatQuantity(library.entries.length, 'world')}` : 'Loading worlds...'}
              </span>
              <button className="button app-add" onClick={addSource} title="Add a world folder, a folder of worlds or a server folder; or drop one on the window">
                <Icon name="plus" />
                Add world
              </button>
            </div>
            {addNote && (
              <div className={`app-note${addNote.error ? ' error' : ''}`} role={addNote.error ? 'alert' : 'status'}>
                <span>{addNote.text}</span>
                <button className="icon-button" onClick={() => setAddNote(null)} aria-label="Dismiss">
                  <Icon name="close" size={14} />
                </button>
              </div>
            )}
            {loadError && (
              <p className="app-message" role="alert">
                The library could not be loaded: {loadError}
              </p>
            )}
            {library && library.entries.length === 0 ? (
              <div className="app-empty">
                <h2>No worlds yet</h2>
                <p>Cubit lists the worlds in your Minecraft saves folder. Add a world from anywhere else: a world folder, a folder of worlds such as a backup, or a server's folder. You can also drop one on this window.</p>
                <button className="button primary" onClick={addSource}>
                  <Icon name="plus" />
                  Add world
                </button>
              </div>
            ) : (
              <WorldTable entries={entries} selected={selected} onSelect={setSelected} sort={sort} onSort={onSort} />
            )}
          </section>
        </main>
        <WorldDetails
          entry={entry}
          check={selected ? checks[selected] : undefined}
          busy={running !== null && running !== selected}
          onOpen={() => entry?.world && setViewing({ folder: entry.folder, world: entry.world })}
          onOpenAt={(start) => entry?.world && setViewing({ folder: entry.folder, world: entry.world, start })}
          onCheck={() => selected && runCheck(selected)}
          onCancelCheck={() => void api.world.cancelVerify()}
          onShowInFolder={() => selected && void api.world.showInFolder(selected)}
        />
      </div>
      {dragging && <DropOverlay title="Drop to add to the library" detail="A world folder, a folder of worlds such as a backup, or a server's folder. Nothing is copied or moved." />}
      <footer className="statusbar">
        <span>
          {library
            ? `${formatQuantity(library.entries.length, 'world')} in ${formatQuantity(sourceCount, 'folder')}`
            : ''}
        </span>
        {running && <span>Checking a world...</span>}
        <span className="statusbar-spacer" />
        <span>Cubit {api.version}</span>
      </footer>
    </div>
  );
}
