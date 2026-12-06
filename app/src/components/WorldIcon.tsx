import { useEffect, useState } from 'react';

import { api } from '../api';
import { CubitMark } from './Icon';
import './WorldIcon.css';

const cache = new Map<string, Promise<string | null>>();

function loadIcon(folder: string): Promise<string | null> {
  let pending = cache.get(folder);
  if (!pending) {
    pending = api.world.icon(folder).catch(() => null);
    cache.set(folder, pending);
  }
  return pending;
}

/** Forgets loaded icons, so a library reload picks up changed ones. */
export function clearIconCache(): void {
  cache.clear();
}

/** The world's own icon, drawn with crisp pixels, or the Cubit mark when it has none. */
export function WorldIcon({ folder, hasIcon, size }: { folder: string; hasIcon: boolean; size: number }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    setSrc(null);
    if (hasIcon) void loadIcon(folder).then((url) => alive && setSrc(url));
    return () => {
      alive = false;
    };
  }, [folder, hasIcon]);

  return (
    <span className="world-icon" style={{ width: size, height: size }}>
      {src ? <img src={src} alt="" width={size} height={size} /> : <CubitMark size={Math.round(size * 0.62)} />}
    </span>
  );
}
