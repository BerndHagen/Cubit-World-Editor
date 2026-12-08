import { useEffect, useRef, useState } from 'react';

import { api } from '../api';
import type { WorldPreview as Preview } from '../shared/api';
import { cameraAt, fit, type Framing } from '../view/orbit';
import { parseBatch, WorldRenderer } from '../view/renderer';
import { Icon } from './Icon';
import { WorldIcon } from './WorldIcon';
import './WorldPreview.css';

const FOV = (40 * Math.PI) / 180;
const PITCH = -0.42;
/** One turn takes this long. */
const TURN_MS = 48_000;
/** The turning view redraws at most this often. */
const FRAME_MS = 1000 / 30;
/** Where a still preview looks from: south-east, as an isometric view would. */
const STILL_YAW = Math.PI / 4;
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
 * The selected world turning slowly: its chunks around the spawn as a
 * cut-out, drawn by the 3D view's renderer. Drag to turn it by hand; the
 * button stops and starts the turning, and with reduced motion it stands
 * still. Without game files or chunks it shows the world's icon and why.
 */
export function WorldPreview({ folder, hasIcon, onReadyChange }: { folder: string; hasIcon: boolean; onReadyChange?(ready: boolean): void }) {
  const holder = useRef<HTMLDivElement>(null);
  const gpu = useRef<Gpu | null>(null);
  const scene = useRef<{ preview: Preview; framing: Framing } | null>(null);
  const yaw = useRef(STILL_YAW);
  const drag = useRef<{ x: number; yaw: number } | null>(null);
  const [state, setState] = useState<State>({ kind: 'loading' });
  const [turning, setTurning] = useState(() => localStorage.getItem(TURNING_KEY) !== 'false');
  const [still] = useState(reducedMotion);
  const moving = turning && !still;
  useEffect(() => onReadyChange?.(state.kind === 'ready'), [state.kind, onReadyChange]);
  const movingRef = useRef(moving);
  movingRef.current = moving;

  const draw = () => {
    const g = gpu.current;
    const s = scene.current;
    if (!g || !s) return;
    const camera = cameraAt(s.preview, s.framing, yaw.current, PITCH);
    g.renderer.render(camera, FOV);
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
      const s = scene.current;
      if (s) s.framing = fit(s.preview, PITCH, FOV, g.canvas.width / g.canvas.height);
      draw();
    });
    observer.observe(box);
    return () => observer.disconnect();
  }, []);

  // The world's cut-out: textures only when the version changed.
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
        scene.current = { preview: p, framing: fit(p, PITCH, FOV, g.canvas.width / g.canvas.height) };
        if (!movingRef.current && !drag.current) yaw.current = STILL_YAW;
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
    // Dragging the width of the view turns it half way round.
    yaw.current = d.yaw - ((e.clientX - d.x) / holder.current.clientWidth) * Math.PI;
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
      aria-label={state.kind === 'ready' ? 'The world around its spawn' : state.kind === 'unavailable' ? state.reason : 'Loading the world around its spawn'}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
    >
      {state.kind !== 'ready' && (
        <div className="world-preview-fallback">
          <WorldIcon folder={folder} hasIcon={hasIcon} size={64} />
          {state.kind === 'unavailable' && <p>{state.reason}</p>}
        </div>
      )}
      {state.kind === 'ready' && (
        <>
          <span className="world-preview-caption">Around the spawn. Drag to turn.</span>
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
