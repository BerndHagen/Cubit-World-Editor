import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { api } from '../api';
import { formatBytes, formatCount } from '../lib/format';
import type { StructureEntry, StructureFolder, StructurePictureInfo, StructurePreview } from '../shared/api';
import { Icon } from './Icon';
import { ProgressBar } from './ProgressBar';
import './StructureLibrary.css';

/** A picture's size in pixels: 16 by 10, sharp on a card at twice the scale. */
export const PICTURE_WIDTH = 480;
export const PICTURE_HEIGHT = 300;
/** The picture's ground, the same as `--bg` behind it on the card. */
export const PICTURE_BACKGROUND: [number, number, number] = [0x15 / 255, 0x17 / 255, 0x19 / 255];

const FORMAT_LABEL: Record<StructureEntry['format'], string> = {
  schem: 'Sponge schematic (WorldEdit)',
  nbt: 'Structure block file',
  litematic: 'Litematica schematic',
  mcstructure: 'Bedrock structure',
  schematic: 'MCEdit schematic (before 1.13)',
};

type Picture =
  | { kind: 'waiting' }
  | { kind: 'drawing' }
  | { kind: 'done'; info: StructurePictureInfo; url: string | null }
  | { kind: 'failed'; message: string };

interface Props {
  /** Draws a meshed structure as a PNG; null when the 3D view cannot. */
  draw(preview: StructurePreview): Promise<Blob | null>;
  /** Opens the file as the clipboard and starts pasting it. */
  onImport(path: string): void;
  /** Leaves the library for the system's own file dialog. */
  onBrowse(): void;
  onClose(): void;
}

/**
 * The schematic library: every structure file of one folder as a picture
 * drawn by the 3D view in the open world's version, with its size; pick
 * one to paste it. Pictures are drawn as cards come into view, and kept,
 * so a folder opens at once the next time.
 */
export function StructureLibrary({ draw, onImport, onBrowse, onClose }: Props) {
  const dialog = useRef<HTMLDivElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const [listing, setListing] = useState<StructureFolder | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [selected, setSelected] = useState<string | null>(null);
  const [pictures, setPictures] = useState<ReadonlyMap<string, Picture>>(new Map());
  const picturesRef = useRef(pictures);
  picturesRef.current = pictures;
  const urls = useRef<string[]>([]);
  const queue = useRef<string[]>([]);
  const working = useRef(false);
  const alive = useRef(true);
  const drawRef = useRef(draw);
  drawRef.current = draw;

  const setPicture = useCallback((path: string, picture: Picture) => {
    setPictures((m) => new Map(m).set(path, picture));
  }, []);

  // Pictures are made one at a time, newest wish first: what scrolled into view last.
  const pump = useCallback(async () => {
    if (working.current) return;
    working.current = true;
    try {
      while (alive.current && queue.current.length > 0) {
        const path = queue.current.pop()!;
        if (picturesRef.current.get(path)?.kind !== 'waiting') continue;
        setPicture(path, { kind: 'drawing' });
        try {
          const keep = (bytes: Uint8Array | null) => {
            if (!bytes) return null;
            const url = URL.createObjectURL(new Blob([bytes as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
            urls.current.push(url);
            return url;
          };
          const cached = await api.structures.cached(path);
          if (!alive.current) return;
          if (cached) {
            setPicture(path, { kind: 'done', info: cached.info, url: keep(cached.picture) });
            continue;
          }
          const preview = await api.structures.preview(path);
          if (!alive.current) return;
          const blob = preview.mesh ? await drawRef.current(preview) : null;
          if (!alive.current) return;
          const png = blob ? new Uint8Array(await blob.arrayBuffer()) : null;
          const info: StructurePictureInfo = {
            size: preview.size,
            blocks: preview.blocks,
            dataVersion: preview.dataVersion,
            unknown: preview.unknown,
            tooLarge: preview.tooLarge,
            drawn: png !== null,
            scale: preview.scale,
          };
          // A picture the view could not draw is not kept: the next time may draw it.
          if (png || !preview.mesh) await api.structures.store(path, info, png).catch(() => undefined);
          setPicture(path, { kind: 'done', info, url: keep(png) });
        } catch (e) {
          if (alive.current) setPicture(path, { kind: 'failed', message: sentence((e as Error).message) });
        }
      }
    } finally {
      working.current = false;
    }
  }, [setPicture]);

  const want = useCallback(
    (path: string) => {
      if (picturesRef.current.has(path)) return;
      setPictures((m) => (m.has(path) ? m : new Map(m).set(path, { kind: 'waiting' })));
      picturesRef.current = new Map(picturesRef.current).set(path, { kind: 'waiting' });
      queue.current.push(path);
      void pump();
    },
    [pump],
  );

  const show = useCallback((result: StructureFolder) => {
    queue.current = [];
    for (const url of urls.current) URL.revokeObjectURL(url);
    urls.current = [];
    picturesRef.current = new Map();
    setPictures(new Map());
    setListing(result);
    setSelected(result.files[0]?.path ?? null);
    setError(null);
  }, []);

  useEffect(() => {
    alive.current = true;
    api.structures
      .list(null)
      .then((r) => alive.current && show(r))
      .catch((e: Error) => alive.current && setError(e.message));
    return () => {
      alive.current = false;
      for (const url of urls.current) URL.revokeObjectURL(url);
    };
  }, [show]);

  const files = useMemo(() => {
    const all = listing?.files ?? [];
    const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (words.length === 0) return all;
    return all.filter((f) => {
      const text = `${f.folder} ${f.name}`.toLowerCase();
      return words.every((w) => text.includes(w));
    });
  }, [listing, query]);

  // The selection stays on a file that is shown.
  useEffect(() => {
    if (files.length > 0 && !files.some((f) => f.path === selected)) setSelected(files[0]!.path);
  }, [files, selected]);

  // Cards ask for their pictures when they come near the view.
  useEffect(() => {
    const box = grid.current;
    if (!box) return;
    const observer = new IntersectionObserver(
      (entries) => {
        for (const e of entries) if (e.isIntersecting) want((e.target as HTMLElement).dataset['path']!);
      },
      { root: box, rootMargin: '200px 0px' },
    );
    for (const card of box.querySelectorAll<HTMLElement>('[data-path]')) observer.observe(card);
    return () => observer.disconnect();
  }, [files, want]);

  const importSelected = useCallback(() => {
    if (selected && files.some((f) => f.path === selected)) onImport(selected);
  }, [selected, files, onImport]);

  const chooseFolder = async () => {
    try {
      const r = await api.structures.chooseFolder();
      if (r) show(r);
    } catch (e) {
      setError((e as Error).message);
    }
  };

  // Focus starts in the search field; Esc closes; Tab stays inside; focus goes back where it was.
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    search.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      } else if (e.key === 'Tab' && dialog.current) {
        const stops = [...dialog.current.querySelectorAll<HTMLElement>('button:not(:disabled), input, [tabindex="0"]')];
        const i = stops.indexOf(document.activeElement as HTMLElement);
        e.preventDefault();
        stops[(i + (e.shiftKey ? stops.length - 1 : 1)) % stops.length]?.focus();
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      before?.focus();
    };
  }, [onClose]);

  /** Arrow keys move the selection through the grid, a row at a time up and down; Enter pastes. */
  const onGridKey = (e: React.KeyboardEvent) => {
    if (files.length === 0) return;
    const i = Math.max(0, files.findIndex((f) => f.path === selected));
    const box = grid.current!;
    const columns = Math.max(1, getComputedStyle(box).gridTemplateColumns.split(' ').length);
    const move: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns, ArrowDown: columns, Home: -i, End: files.length - 1 - i };
    if (e.key === 'Enter') {
      e.preventDefault();
      importSelected();
      return;
    }
    const step = move[e.key];
    if (step === undefined) return;
    e.preventDefault();
    const next = files[Math.min(files.length - 1, Math.max(0, i + step))]!;
    setSelected(next.path);
    box.querySelector<HTMLElement>(`[data-path="${CSS.escape(next.path)}"]`)?.focus();
  };
  const onSearchKey = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      grid.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      importSelected();
    }
  };

  const folder = listing?.folder ?? null;
  const count = listing ? (files.length === listing.files.length ? formatCount(files.length) : `${formatCount(files.length)} of ${formatCount(listing.files.length)}`) : '';

  return (
    <div className="structures-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={dialog} className="structures" role="dialog" aria-modal="true" aria-labelledby="structures-title">
        <header className="structures-head">
          <h2 id="structures-title">Schematic library</h2>
          <button className="icon-button" onClick={onClose} aria-label="Close" title="Close (Esc)">
            <Icon name="close" size={14} />
          </button>
        </header>
        <div className="structures-bar">
          {/* While the folder is read, nothing: which folder it is comes with the listing. */}
          <span className="structures-folder" title={folder ?? undefined}>
            {listing ? (folder ?? 'No folder chosen') : ''}
          </span>
          {listing && listing.files.length > 0 && (
            <span className="structures-count">
              {count} {files.length === 1 ? 'file' : 'files'}
              {listing.truncated ? ', the first 5,000' : ''}
            </span>
          )}
          <label className="field structures-search">
            <Icon name="search" size={14} />
            <input ref={search} type="search" placeholder="Search by name" aria-label="Search the library by name" value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={onSearchKey} />
          </label>
        </div>
        {error ? (
          <div className="structures-empty" role="alert">
            <p>{error}</p>
            <button className="button" onClick={() => void chooseFolder()}>
              Choose folder
            </button>
          </div>
        ) : !listing ? (
          <div className="structures-empty structures-reading" aria-busy="true">
            <p>Reading the folder…</p>
            <ProgressBar value={null} label="Reading the folder" />
          </div>
        ) : !folder ? (
          <div className="structures-empty">
            <h3>No schematic folder yet</h3>
            <p>Litematica keeps schematics in the game folder’s “schematics” folder, WorldEdit in “config\worldedit\schematics”. Neither exists here; choose the folder that holds yours.</p>
            <button className="button primary" onClick={() => void chooseFolder()}>
              Choose folder
            </button>
          </div>
        ) : listing.files.length === 0 ? (
          <div className="structures-empty">
            <h3>No schematics in this folder</h3>
            <p>Cubit looks for .schem, .nbt, .litematic, .mcstructure and .schematic files here and in the folders inside it.</p>
          </div>
        ) : files.length === 0 ? (
          <div className="structures-empty">
            <p>No schematic’s name has “{query.trim()}” in it.</p>
          </div>
        ) : (
          <div ref={grid} className="structures-grid" role="listbox" aria-label="Schematics" onKeyDown={onGridKey}>
            {files.map((f) => (
              <Card
                key={f.path}
                file={f}
                picture={pictures.get(f.path)}
                selected={f.path === selected}
                onSelect={() => setSelected(f.path)}
                onOpen={() => onImport(f.path)}
              />
            ))}
          </div>
        )}
        <footer className="structures-foot">
          <button className="button" onClick={() => void api.structures.openFolder().catch((e: Error) => setError(e.message))} disabled={!folder}>
            Open folder
          </button>
          <button className="button" onClick={() => void chooseFolder()}>
            Change folder
          </button>
          <button className="button" onClick={onBrowse}>
            Browse other files…
          </button>
          <span className="structures-foot-gap" />
          <button className="button" onClick={onClose}>
            Cancel
          </button>
          <button className="button primary" onClick={importSelected} disabled={!selected || files.length === 0}>
            Import
          </button>
        </footer>
      </div>
    </div>
  );
}

/** The core's messages start in lower case, to follow other words; on their own they start a sentence. */
function sentence(message: string): string {
  return message.charAt(0).toUpperCase() + message.slice(1);
}

function Card({ file, picture, selected, onSelect, onOpen }: { file: StructureEntry; picture: Picture | undefined; selected: boolean; onSelect(): void; onOpen(): void }) {
  const info = picture?.kind === 'done' ? picture.info : null;
  const size = info ? info.size.join(' × ') : null;
  const facts = [file.folder || null, size, formatBytes(file.bytes)].filter(Boolean).join(' · ');
  const tip = [
    file.folder ? `${file.folder}\\${file.name}.${file.format}` : `${file.name}.${file.format}`,
    FORMAT_LABEL[file.format],
    info ? `${formatCount(info.blocks)} blocks, data version ${info.dataVersion}` : null,
    info && info.unknown > 0 ? `${info.unknown} kinds of block this world’s version does not have are left out` : null,
    info && info.scale > 1 ? `Too large to draw block for block: the picture shows it ${info.scale} times smaller, each block standing for ${info.scale} × ${info.scale} × ${info.scale}` : null,
  ]
    .filter(Boolean)
    .join('\n');
  let art: React.ReactNode;
  if (picture?.kind === 'done' && picture.url) art = <img src={picture.url} alt="" draggable={false} />;
  else if (picture?.kind === 'done') art = <span className="structure-note">{picture.info.tooLarge ? 'Too large to draw' : 'No blocks'}</span>;
  else if (picture?.kind === 'failed') art = <span className="structure-note error">{picture.message}</span>;
  // Until its picture is there, the shared placeholder: the sheen, and whether it is drawn now or waits its turn.
  else art = <div className="picture-loading">{picture?.kind === 'drawing' ? 'Drawing…' : 'Waiting to draw…'}</div>;
  return (
    <div
      className={`structure-card${selected ? ' selected' : ''}`}
      role="option"
      aria-selected={selected}
      tabIndex={selected ? 0 : -1}
      data-path={file.path}
      title={tip}
      onClick={onSelect}
      onDoubleClick={onOpen}
    >
      <div className="structure-art" aria-busy={picture === undefined || picture.kind === 'waiting' || picture.kind === 'drawing'}>
        {art}
        {info && info.scale > 1 && picture?.kind === 'done' && picture.url && <span className="structure-scale">Drawn 1:{info.scale}</span>}
      </div>
      <div className="structure-name">{file.name}</div>
      <div className="structure-facts">{facts}</div>
    </div>
  );
}
