import { useCallback, useEffect, useRef, useState } from 'react';

import { api } from '../api';
import type { LibraryEntry } from '../shared/api';
import { WorldPainter } from '../view/worldPainter';

/** A world's picture as the library has it. */
export type WorldPicture = { kind: 'waiting' } | { kind: 'drawing' } | { kind: 'done'; url: string } | { kind: 'none'; reason: string };

/** Names a world as it is now: when the game saves it, its picture is asked for again. */
export function pictureKey(e: LibraryEntry): string {
  return `${e.folder}|${e.world?.lastPlayed ?? 0}|${e.world?.sizeBytes ?? 0}`;
}

/**
 * The library's pictures of worlds: `want` asks for an entry's picture (as
 * its card or row comes into view), `get` gives what there is. Pictures kept
 * from before come at once; the rest are drawn one at a time, the newest
 * wish first, and kept. While `active` is false (a world is open) nothing is
 * drawn and the painter's GPU is released.
 */
export function useWorldPictures(active: boolean) {
  const [pictures, setPictures] = useState<ReadonlyMap<string, WorldPicture>>(new Map());
  const known = useRef(new Map<string, WorldPicture>());
  const queue = useRef<{ key: string; folder: string }[]>([]);
  const working = useRef(false);
  const painter = useRef<WorldPainter | null>(null);
  const activeRef = useRef(active);
  activeRef.current = active;

  const set = useCallback((key: string, p: WorldPicture) => {
    known.current.set(key, p);
    setPictures(new Map(known.current));
  }, []);

  const pump = useCallback(async () => {
    if (working.current) return;
    working.current = true;
    try {
      while (activeRef.current && queue.current.length > 0) {
        const { key, folder } = queue.current.pop()!;
        if (known.current.get(key)?.kind !== 'waiting') continue;
        set(key, { kind: 'drawing' });
        try {
          const kept = await api.world.picture(folder);
          let png: Uint8Array | null = null;
          if ('picture' in kept) png = kept.picture;
          else if ('unavailable' in kept) {
            set(key, { kind: 'none', reason: kept.unavailable });
            continue;
          } else {
            painter.current ??= new WorldPainter();
            const drawn = await painter.current.paint(folder);
            if ('unavailable' in drawn) {
              set(key, { kind: 'none', reason: drawn.unavailable });
              continue;
            }
            png = drawn.png;
            await api.world.storePicture(folder, png).catch(() => undefined);
          }
          set(key, { kind: 'done', url: URL.createObjectURL(new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' })) });
        } catch (e) {
          set(key, { kind: 'none', reason: (e as Error).message });
        }
      }
    } finally {
      working.current = false;
    }
  }, [set]);

  const want = useCallback(
    (e: LibraryEntry) => {
      if (!e.world) return;
      const key = pictureKey(e);
      if (known.current.has(key)) return;
      known.current.set(key, { kind: 'waiting' });
      queue.current.push({ key, folder: e.folder });
      void pump();
    },
    [pump],
  );

  const get = useCallback((e: LibraryEntry): WorldPicture | undefined => pictures.get(pictureKey(e)), [pictures]);

  // Opening a world: the queue waits, and the painter's GPU goes.
  useEffect(() => {
    if (active) {
      // Pictures asked for before, still waiting, are drawn now.
      void pump();
      return;
    }
    painter.current?.destroy();
    painter.current = null;
  }, [active, pump]);

  useEffect(
    () => () => {
      painter.current?.destroy();
      for (const p of known.current.values()) if (p.kind === 'done') URL.revokeObjectURL(p.url);
    },
    [],
  );

  return { get, want };
}
