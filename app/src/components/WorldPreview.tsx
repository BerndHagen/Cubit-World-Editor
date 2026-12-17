import { useEffect, useRef, useState } from 'react';

import { api } from '../api';
import type { WorldPreview as Preview } from '../shared/api';
import { parseBatch, WorldRenderer } from '../view/renderer';
import { Icon } from './Icon';
import { WorldIcon } from './WorldIcon';
import './WorldPreview.css';

/** The game's own default field of view, 70 degrees. */
const FOV = (70 * Math.PI) / 180;
/** Looking a little below the horizon, as the game's title screen does. */
const PITCH = -0.1;
/** One turn takes this long: slow enough to look at, as the title screen turns. */
const TURN_MS = 90_000;
/** The turning view redraws at most this often. */
const FRAME_MS = 1000 / 30;
const TURNING_KEY = 'cubit.previewTurning';

type State = { kind: 'loading' } | { kind: 'ready' } | { kind: 'unavailable'; reason: string };

function reducedMotion(): boolean {
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

/** One renderer for every preview while the library shows: the textures stay on the GPU between worlds of one version. */
interface Gpu {
  renderer: WorldRenderer;
  key: string;
  canvas: HTMLCanvasElement;
}

/**
 * The selected world as a player standing at its spawn sees it, turning
 * slowly as the game's title screen does: the chunks around the spawn,
 * drawn by the 3D view's renderer. Drag to look around by hand; the button
 * stops and starts the turning, and with reduced motion it stands still.
 * Until it is drawn, and where it cannot be, it shows the world's picture
 * from the library (`poster`), so a world looks the same on its card and
 * here; without one, the place it will fill, or the world's icon and why.
 */
export function WorldPreview({
  folder,
  hasIcon,
  hasSpawn = true,
  poster = null,
}: {
  folder: string;
  hasIcon: boolean;
  /** False where the world names no spawn on land it has: the preview stands over the middle of its land. */
  hasSpawn?: boolean;
  /** The world's picture as its library card shows it, when drawn. */
  poster?: string | null;
}) {
  const holder = useRef<HTMLDivElement>(null);
  const gpu = useRef<Gpu | null>(null);
  const scene = useRef<Preview | null>(null);
  /** Which way the camera looks; each world starts the way its preview says. */
  const yaw = useRef(0);
  const drag = useRef<{ x: number; yaw: number } | null>(null);
  const [state, setState] = useState<State>({ kind: 'loading' });
  const [turning, setTurning] = useState(() => localStorage.getItem(TURNING_KEY) !== 'false');
  const [still] = useState(reducedMotion);
  const moving = turning && !still;
  const movingRef = useRef(moving);
  movingRef.current = moving;

  const draw = () => {
    const g = gpu.current;
    const s = scene.current;
    if (!g || !s) return;
    g.renderer.render({ x: s.eye[0], y: s.eye[1], z: s.eye[2], yaw: yaw.current, pitch: PITCH }, FOV);
  };

  // The canvas follows its box, in device pixels.
  useEffect(() => {
    const box = holder.current;
    if (!box) return;
    const observer = new ResizeObserver(() => {
      const g = gpu.current;
      if (!g) return;
      const ratio = window.devicePixelRatio || 1;
      g.canvas.width = Math.max(1, Math.round(box.clientWidth * ratio));
      g.canvas.height = Math.max(1, Math.round(box.clientHeight * ratio));
      draw();
    });
    observer.observe(box);
    return () => observer.disconnect();
  }, []);

  // The world around the spawn: textures only when the version changed.
  useEffect(() => {
    let stale = false;
    setState({ kind: 'loading' });
    scene.current = null;
    gpu.current?.renderer.removeAll();
    void (async () => {
      try {
        const result = await api.world.preview(folder, gpu.current?.key ?? null);
        if (stale) return;
        if ('unavailable' in result) {
          setState({ kind: 'unavailable', reason: result.unavailable });
          return;
        }
        const p = result.preview;
        let g = gpu.current;
        if (!g || g.key !== p.texturesKey) {
          if (!p.textures) throw new Error('The game files changed; select the world again.');
          g?.renderer.destroy();
          g?.canvas.remove();
          gpu.current = null;
          const canvas = document.createElement('canvas');
          canvas.className = 'world-preview-canvas';
          const box = holder.current!;
          const ratio = window.devicePixelRatio || 1;
          canvas.width = Math.max(1, Math.round(box.clientWidth * ratio));
          canvas.height = Math.max(1, Math.round(box.clientHeight * ratio));
          const renderer = new WorldRenderer(canvas, (message) => !stale && setState({ kind: 'unavailable', reason: `Graphics error: ${message}` }));
          await renderer.init(p.textureSize, p.textureLayers, p.textures);
          if (stale) {
            renderer.destroy();
            return;
          }
          renderer.setSky('overworld');
          box.prepend(canvas);
          g = { renderer, key: p.texturesKey, canvas };
          gpu.current = g;
        }
        g.renderer.removeAll();
        for (const column of parseBatch(p.mesh)) g.renderer.upload(column);
        g.renderer.setViewDistance(p.radius);
        scene.current = p;
        if (!drag.current) yaw.current = p.yaw;
        draw();
        setState({ kind: 'ready' });
      } catch (e) {
        if (!stale) setState({ kind: 'unavailable', reason: (e as Error).message });
      }
    })();
    return () => {
      stale = true;
    };
  }, [folder]);

  // The GPU goes when the library does.
  useEffect(
    () => () => {
      gpu.current?.renderer.destroy();
      gpu.current?.canvas.remove();
      gpu.current = null;
    },
    [],
  );

  // Turning: about 30 frames a second, only while the window shows.
  useEffect(() => {
    if (!moving || state.kind !== 'ready') return;
    let frame = 0;
    let last = performance.now();
    let drawn = 0;
    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      const dt = Math.min(now - last, 100);
      last = now;
      if (!drag.current) yaw.current += (dt / TURN_MS) * Math.PI * 2;
      if (now - drawn >= FRAME_MS) {
        drawn = now;
        draw();
      }
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [moving, state.kind]);

  const toggle = () => {
    setTurning((t) => {
      localStorage.setItem(TURNING_KEY, String(!t));
      return !t;
    });
  };

  const onPointerDown = (e: React.PointerEvent) => {
    if (state.kind !== 'ready' || e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, yaw: yaw.current };
  };
  const onPointerMove = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d || !holder.current) return;
    // Dragging across the view turns it as far as the view is wide, as looking around does.
    yaw.current = d.yaw + ((e.clientX - d.x) / holder.current.clientWidth) * FOV * (holder.current.clientWidth / holder.current.clientHeight);
    if (!movingRef.current) draw();
  };
  const onPointerUp = () => {
    drag.current = null;
  };

  return (
    <div
      ref={holder}
      className={`world-preview ${state.kind}`}
      aria-busy={state.kind === 'loading'}
      role="img"
      aria-label={state.kind === 'ready' ? 'The world seen from its spawn' : state.kind === 'unavailable' ? state.reason : 'Loading the world around its spawn'}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
    >
      {state.kind !== 'ready' && poster && <img className="world-preview-poster" src={poster} alt="" draggable={false} />}
      {state.kind === 'loading' && !poster && <div className="picture-loading">Loading the land around the spawn…</div>}
      {state.kind === 'unavailable' &&
        (poster ? (
          <span className="world-preview-caption" title={state.reason}>
            The world's picture. {state.reason}
          </span>
        ) : (
          <div className="world-preview-fallback">
            <WorldIcon folder={folder} hasIcon={hasIcon} size={64} />
            <p>{state.reason}</p>
          </div>
        ))}
      {state.kind === 'ready' && (
        <>
          <span className="world-preview-caption">{hasSpawn ? 'From the spawn.' : 'From the middle of its land.'} Drag to look around.</span>
          {!still && (
            <button
              className="world-preview-toggle"
              onClick={toggle}
              onPointerDown={(e) => e.stopPropagation()}
              aria-pressed={turning}
              aria-label={turning ? 'Stop turning' : 'Turn the world'}
              title={turning ? 'Stop turning' : 'Turn the world'}
            >
              <Icon name={turning ? 'pause' : 'play'} size={12} />
            </button>
          )}
        </>
      )}
    </div>
  );
}
