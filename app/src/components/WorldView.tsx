import { useEffect, useRef, useState } from 'react';

import { api } from '../api';
import { formatBytes, formatCount } from '../lib/format';
import type { Dimension, PickHit, ViewerInfo, ViewerProgress, WorldInfo } from '../shared/api';
import { forward, rayThrough } from '../view/math';
import { parseBatch, WorldRenderer, type Camera, type FrameStats } from '../view/renderer';
import { Icon } from './Icon';
import './WorldView.css';

const VIEW_DISTANCES = [8, 12, 16, 24, 32];
const BATCH = 48;
const IN_FLIGHT = 2;
const FOV = (70 * Math.PI) / 180;
const DIMENSIONS: { id: Dimension; label: string; chunks: (w: WorldInfo) => number }[] = [
  { id: 'overworld', label: 'Overworld', chunks: (w) => w.overworldChunks },
  { id: 'nether', label: 'Nether', chunks: (w) => w.netherChunks },
  { id: 'end', label: 'End', chunks: (w) => w.endChunks },
];

type Phase =
  | { kind: 'loading'; message: string; progress?: ViewerProgress }
  | { kind: 'ready'; info: ViewerInfo }
  | { kind: 'error'; message: string }
  | { kind: 'empty' };

interface Props {
  folder: string;
  world: WorldInfo;
  onClose(): void;
}

/** The 3D view of a world, read-only: fly through it with the keyboard and mouse. */
export function WorldView({ folder, world, onClose }: Props) {
  const name = world.name;
  const canvas = useRef<HTMLCanvasElement>(null);
  // The first dimension with chunks; a world without any shows its empty state.
  const [dimension, setDimension] = useState<Dimension | null>(() => DIMENSIONS.find((d) => d.chunks(world) > 0)?.id ?? null);
  const [distance, setDistance] = useState(16);
  const distanceRef = useRef(distance);
  const [phase, setPhase] = useState<Phase>({ kind: 'loading', message: 'Opening the world...' });
  const [stats, setStats] = useState<FrameStats & { fps: number; camera: Camera; speed: number; pending: number } | null>(null);
  const [locked, setLocked] = useState(false);
  const [hover, setHover] = useState<PickHit | null>(null);

  useEffect(() => {
    distanceRef.current = distance;
  }, [distance]);

  useEffect(() => {
    const element = canvas.current;
    setStats(null);
    setHover(null);
    if (!dimension) {
      setPhase({ kind: 'empty' });
      return;
    }
    if (!element) return;
    let disposed = false;
    let renderer: WorldRenderer | null = null;
    let frame = 0;
    const keys = new Set<string>();
    const camera: Camera = { x: 0, y: 100, z: 0, yaw: 0, pitch: -0.3 };
    let speed = 24;
    // The cursor over the canvas in normalised device coordinates, while the pointer is free.
    let cursor: [number, number] | null = null;

    const stopProgress = api.viewer.onProgress((progress) => {
      if (!disposed) setPhase({ kind: 'loading', message: `Getting the game files for ${progress.version}`, progress });
    });

    const start = async () => {
      setPhase({ kind: 'loading', message: 'Opening the world...' });
      const info = await api.viewer.open(folder, dimension);
      if (disposed) return;
      setPhase({ kind: 'loading', message: 'Loading textures...' });
      const levels = await api.viewer.textures();
      renderer = new WorldRenderer(element, (message) => !disposed && setPhase({ kind: 'error', message: `Graphics error: ${message}` }));
      await renderer.init(info.textureSize, info.textureLayers, levels);
      renderer.setSky(dimension);
      if (disposed) {
        renderer.destroy();
        return;
      }
      [camera.x, camera.y, camera.z] = info.start;
      setPhase({ kind: 'ready', info });

      // Streaming: keep the columns within the view distance meshed, nearest first.
      // It runs only when something it depends on changed: the camera entered
      // another chunk, the view distance changed, or a batch came back and
      // freed a request. Standing still, it does nothing.
      let inFlight = 0;
      // Columns asked for and not answered yet, and those not asked for yet.
      let inFlightColumns = 0;
      let pending = 0;
      let streamed: { cx: number; cz: number; radius: number } | null = null;
      let runAgain = false;
      // Chunk positions as numbers, not strings, so the sets cost no garbage.
      const OFFSET = 2 ** 21;
      const columnKey = (x: number, z: number) => (x + OFFSET) * 2 ** 22 + (z + OFFSET);
      const keyX = (key: number) => Math.floor(key / 2 ** 22) - OFFSET;
      const keyZ = (key: number) => (key % 2 ** 22) - OFFSET;
      const requested = new Set<number>();
      const stream = () => {
        if (!renderer || disposed) return;
        const radius = distanceRef.current;
        const cx = Math.floor(camera.x / 16);
        const cz = Math.floor(camera.z / 16);
        if (!runAgain && streamed && streamed.cx === cx && streamed.cz === cz && streamed.radius === radius) return;
        runAgain = false;
        streamed = { cx, cz, radius };
        renderer.setViewDistance(radius);
        const keep = (radius + 3) ** 2;
        for (const c of [...renderer.keys()]) {
          if ((c.x - cx) ** 2 + (c.z - cz) ** 2 > keep) renderer.remove(c.x, c.z);
        }
        for (const key of requested) {
          if ((keyX(key) - cx) ** 2 + (keyZ(key) - cz) ** 2 > keep) requested.delete(key);
        }
        const wanted: [number, number, number][] = [];
        for (let dz = -radius; dz <= radius; dz++) {
          for (let dx = -radius; dx <= radius; dx++) {
            const d = dx * dx + dz * dz;
            if (d > radius * radius) continue;
            if (!requested.has(columnKey(cx + dx, cz + dz))) wanted.push([cx + dx, cz + dz, d]);
          }
        }
        pending = wanted.length + inFlightColumns;
        // Exact, for automated runs; the status bar shows it twice a second.
        const el = canvas.current;
        if (el) {
          el.dataset.streamRadius = String(radius);
          el.dataset.pending = String(pending);
        }
        if (wanted.length === 0 || inFlight >= IN_FLIGHT) return;
        wanted.sort((a, b) => a[2] - b[2]);
        const batch = wanted.slice(0, BATCH);
        for (const [x, z] of batch) requested.add(columnKey(x, z));
        inFlight += 1;
        inFlightColumns += batch.length;
        // Room for another batch at once, while this one is meshed.
        if (inFlight < IN_FLIGHT) runAgain = true;
        api.viewer
          .mesh(batch.flatMap(([x, z]) => [x, z]))
          .then((bytes) => {
            if (disposed || !renderer) return;
            for (const column of parseBatch(bytes)) {
              if (requested.has(columnKey(column.x, column.z))) renderer.upload(column);
            }
          })
          .catch((e: Error) => !disposed && setPhase({ kind: 'error', message: e.message }))
          .finally(() => {
            inFlight -= 1;
            inFlightColumns -= batch.length;
            runAgain = true;
          });
      };

      // Picking: along the crosshair while looking around, else through the cursor.
      // A new pick goes out only when the ray changed, one at a time.
      let picking = false;
      let pickedRay = '';
      let hovered = '';
      const pick = () => {
        if (!renderer || picking) return;
        const isLocked = document.pointerLockElement === element;
        const aspect = element.width / Math.max(1, element.height);
        const direction = isLocked
          ? forward(camera.yaw, camera.pitch)
          : cursor && rayThrough(camera.yaw, camera.pitch, FOV, aspect, cursor[0], cursor[1]);
        const ray = direction ? [camera.x, camera.y, camera.z, ...direction].map((v) => v.toFixed(4)).join(',') : '';
        if (ray === pickedRay) return;
        pickedRay = ray;
        if (!direction) {
          renderer.setOutline(null);
          hovered = '';
          setHover(null);
          return;
        }
        picking = true;
        api.viewer
          .pick([camera.x, camera.y, camera.z], direction, distanceRef.current * 16, false)
          .then((hit) => {
            if (disposed || !renderer) return;
            renderer.setOutline(hit);
            // React hears of a new block or face only, not of every move along one.
            const key = hit ? `${hit.block.join(',')},${hit.face},${hit.state}` : '';
            if (key !== hovered) {
              hovered = key;
              setHover(hit);
            }
          })
          .catch((e: Error) => !disposed && setPhase({ kind: 'error', message: e.message }))
          .finally(() => {
            picking = false;
          });
      };

      let last = performance.now();
      let fpsFrames = 0;
      let fpsTime = last;
      let fps = 0;
      const tick = (now: number) => {
        if (disposed || !renderer) return;
        const dt = Math.min(0.1, (now - last) / 1000);
        last = now;
        const boost = keys.has('ControlLeft') || keys.has('ControlRight') ? 4 : 1;
        const step = speed * boost * dt;
        const [fx, , fz] = forward(camera.yaw, 0);
        const move = (ax: number, az: number) => {
          camera.x += ax * step;
          camera.z += az * step;
        };
        if (keys.has('KeyW')) move(fx, fz);
        if (keys.has('KeyS')) move(-fx, -fz);
        if (keys.has('KeyA')) move(fz, -fx);
        if (keys.has('KeyD')) move(-fz, fx);
        if (keys.has('Space')) camera.y += step;
        if (keys.has('ShiftLeft') || keys.has('ShiftRight')) camera.y -= step;

        const rect = element.getBoundingClientRect();
        const ratio = window.devicePixelRatio || 1;
        const w = Math.max(1, Math.round(rect.width * ratio));
        const h = Math.max(1, Math.round(rect.height * ratio));
        if (element.width !== w || element.height !== h) {
          element.width = w;
          element.height = h;
        }
        stream();
        pick();
        const frameStats = renderer.render(camera, FOV);
        fpsFrames += 1;
        if (now - fpsTime >= 500) {
          fps = (fpsFrames * 1000) / (now - fpsTime);
          fpsFrames = 0;
          fpsTime = now;
          setStats({ ...frameStats, fps, camera: { ...camera }, speed, pending });
        }
        frame = requestAnimationFrame(tick);
      };
      frame = requestAnimationFrame(tick);
    };

    const onKey = (down: boolean) => (e: KeyboardEvent) => {
      if (document.pointerLockElement !== element) return;
      // The hint promises Esc lets go; do not depend on the host doing it.
      if (down && e.code === 'Escape') {
        e.preventDefault();
        document.exitPointerLock();
        return;
      }
      if (down) keys.add(e.code);
      else keys.delete(e.code);
      e.preventDefault();
    };
    const keyDown = onKey(true);
    const keyUp = onKey(false);
    const onMouse = (e: MouseEvent) => {
      if (document.pointerLockElement !== element) {
        const rect = element.getBoundingClientRect();
        const inside = e.clientX >= rect.left && e.clientX < rect.right && e.clientY >= rect.top && e.clientY < rect.bottom;
        cursor = inside ? [((e.clientX - rect.left) / rect.width) * 2 - 1, 1 - ((e.clientY - rect.top) / rect.height) * 2] : null;
        return;
      }
      camera.yaw -= e.movementX * 0.0025;
      camera.pitch = Math.max(-1.55, Math.min(1.55, camera.pitch - e.movementY * 0.0025));
    };
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      speed = Math.max(2, Math.min(400, speed * (e.deltaY < 0 ? 1.25 : 0.8)));
    };
    const onLeave = () => {
      cursor = null;
    };
    const onLock = () => {
      const isLocked = document.pointerLockElement === element;
      setLocked(isLocked);
      if (!isLocked) keys.clear();
    };
    const onClick = () => {
      // Chromium refuses a lock right after one was let go; the hint stays and a later click works.
      if (document.pointerLockElement !== element) element.requestPointerLock().catch(() => {});
    };
    window.addEventListener('keydown', keyDown);
    window.addEventListener('keyup', keyUp);
    window.addEventListener('mousemove', onMouse);
    element.addEventListener('wheel', onWheel, { passive: false });
    element.addEventListener('click', onClick);
    element.addEventListener('mouseleave', onLeave);
    document.addEventListener('pointerlockchange', onLock);

    start().catch((e: Error) => !disposed && setPhase({ kind: 'error', message: e.message }));
    return () => {
      disposed = true;
      cancelAnimationFrame(frame);
      stopProgress();
      window.removeEventListener('keydown', keyDown);
      window.removeEventListener('keyup', keyUp);
      window.removeEventListener('mousemove', onMouse);
      element.removeEventListener('wheel', onWheel);
      element.removeEventListener('click', onClick);
      element.removeEventListener('mouseleave', onLeave);
      document.removeEventListener('pointerlockchange', onLock);
      if (document.pointerLockElement === element) document.exitPointerLock();
      renderer?.destroy();
      void api.viewer.close();
    };
  }, [folder, dimension]);

  const ready = phase.kind === 'ready' ? phase.info : null;
  return (
    <div className="world-view">
      <div className="world-view-toolbar">
        <button className="button quiet" onClick={onClose}>
          <Icon name="arrowLeft" />
          Library
        </button>
        <span className="world-view-name">{name}</span>
        <div className="segmented" role="radiogroup" aria-label="Dimension">
          {DIMENSIONS.map((d) => {
            // aria-disabled rather than disabled, so the tooltip still shows.
            const empty = d.chunks(world) === 0;
            return (
              <button
                key={d.id}
                role="radio"
                aria-checked={dimension === d.id}
                aria-disabled={empty}
                className={dimension === d.id ? 'active' : ''}
                title={empty ? `${name} has no chunks in the ${d.label} yet` : `${formatCount(d.chunks(world))} chunks`}
                onClick={() => !empty && setDimension(d.id)}
              >
                {d.label}
              </button>
            );
          })}
        </div>
        <label className="world-view-distance">
          View distance
          <select value={distance} onChange={(e) => setDistance(Number(e.target.value))}>
            {VIEW_DISTANCES.map((d) => (
              <option key={d} value={d}>
                {d} chunks
              </option>
            ))}
          </select>
        </label>
        <span className="world-view-readonly">Read-only</span>
      </div>
      <div className="world-view-stage">
        <canvas ref={canvas} className="world-view-canvas" aria-label={`3D view of ${name}`} />
        {phase.kind === 'loading' && (
          <div className="world-view-overlay" role="status">
            <strong>{phase.message}</strong>
            {phase.progress && (
              <>
                <div className="check-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((100 * phase.progress.received) / Math.max(1, phase.progress.total))}>
                  <span style={{ width: `${(100 * phase.progress.received) / Math.max(1, phase.progress.total)}%` }} />
                </div>
                <span>
                  {formatBytes(phase.progress.received)} of {formatBytes(phase.progress.total)}, from Mojang, once
                </span>
              </>
            )}
          </div>
        )}
        {phase.kind === 'empty' && (
          <div className="world-view-overlay" role="status">
            <strong>{name} has no chunks yet.</strong>
            <span>The game creates them when a player first enters the world.</span>
          </div>
        )}
        {phase.kind === 'error' && (
          <div className="world-view-overlay error" role="alert">
            <strong>The world can't be shown.</strong>
            <span className="selectable">{phase.message}</span>
          </div>
        )}
        {ready && locked && <div className="world-view-crosshair" aria-hidden="true" />}
        {ready && !locked && (
          <div className="world-view-hint">Click to look around. W A S D to move, Space and Shift to rise and sink, Ctrl to hurry, scroll to change speed, Esc to let go.</div>
        )}
      </div>
      <footer className="world-view-status">
        {stats ? (
          <>
            <span className="mono">
              {stats.camera.x.toFixed(1)} {stats.camera.y.toFixed(1)} {stats.camera.z.toFixed(1)}
            </span>
            <span className="mono">
              chunk {Math.floor(stats.camera.x / 16)} {Math.floor(stats.camera.z / 16)}
            </span>
            {hover && (
              <span className="world-view-hover" title={hover.state}>
                <span className="mono">{hover.state}</span> at <span className="mono">{hover.block.join(' ')}</span>, {hover.face} side
              </span>
            )}
            <span>
              {formatCount(stats.visible)} of {formatCount(stats.columns)} columns drawn
            </span>
            {stats.pending > 0 && <span className="world-view-loading">{formatCount(stats.pending)} chunks to load</span>}
            <span>{formatCount(stats.faces + stats.quads)} faces</span>
            <span>{formatBytes(stats.bytes)} on the GPU</span>
            <span>{Math.round(stats.fps)} fps</span>
            <span>{Math.round(stats.speed)} blocks/s</span>
          </>
        ) : (
          <span>{ready ? `${formatCount(ready.chunks)} chunks` : ''}</span>
        )}
        <span className="statusbar-spacer" />
        {ready && <span>Drawn with the {ready.assets.join(' and ')} game files</span>}
      </footer>
    </div>
  );
}
