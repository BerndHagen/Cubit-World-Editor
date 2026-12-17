import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';

import './Splitter.css';

/** A panel's size in CSS pixels, kept between sessions under `key`. */
export function usePanelSize(key: string, initial: number, min: number, max: number) {
  const storageKey = `cubit.layout.${key}`;
  const clamp = useCallback((v: number) => Math.round(Math.min(max, Math.max(min, v))), [min, max]);
  const [size, setSize] = useState(() => {
    const kept = Number(localStorage.getItem(storageKey));
    return Number.isFinite(kept) && kept > 0 ? clamp(kept) : initial;
  });
  const set = useCallback(
    (v: number) => {
      const next = clamp(v);
      setSize(next);
      localStorage.setItem(storageKey, String(next));
    },
    [clamp, storageKey],
  );
  const reset = useCallback(() => {
    setSize(initial);
    localStorage.removeItem(storageKey);
  }, [initial, storageKey]);
  return { size, set, reset, min, max, initial };
}

interface Props {
  /** `vertical`: a line between panels side by side, dragged left and right; `horizontal`: between panels one above the other. */
  orientation: 'vertical' | 'horizontal';
  /** What the splitter sizes, for screen readers: "Inspector width". */
  label: string;
  panel: ReturnType<typeof usePanelSize>;
  /** +1 when dragging right or down grows the panel, -1 when it shrinks it (a panel on the right or at the bottom). */
  grows: 1 | -1;
}

/**
 * The line between two panels, dragged to give one of them more room. Arrow
 * keys move it by 16 px (Shift by 64), Home and End to the ends, and a
 * double-click or Enter puts it back where it started. The panel's CSS
 * clamps what it is given, so a narrow window never loses the view to it.
 */
export function Splitter({ orientation, label, panel, grows }: Props) {
  const drag = useRef<{ start: number; size: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  const along = (e: { clientX: number; clientY: number }) => (orientation === 'vertical' ? e.clientX : e.clientY);

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { start: along(e), size: panel.size };
    setDragging(true);
  };
  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (d) panel.set(d.size + grows * (along(e) - d.start));
  };
  const end = () => {
    drag.current = null;
    setDragging(false);
  };

  // While dragging, the whole window shows the resize cursor and selects no text.
  useEffect(() => {
    if (!dragging) return;
    document.body.dataset.resizing = orientation;
    return () => {
      delete document.body.dataset.resizing;
    };
  }, [dragging, orientation]);

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = e.shiftKey ? 64 : 16;
    const back = orientation === 'vertical' ? 'ArrowLeft' : 'ArrowUp';
    const forth = orientation === 'vertical' ? 'ArrowRight' : 'ArrowDown';
    if (e.key === back) panel.set(panel.size - grows * step);
    else if (e.key === forth) panel.set(panel.size + grows * step);
    else if (e.key === 'Home') panel.set(panel.min);
    else if (e.key === 'End') panel.set(panel.max);
    else if (e.key === 'Enter') panel.reset();
    else return;
    e.preventDefault();
  };

  return (
    <div
      className={`splitter ${orientation}${dragging ? ' dragging' : ''}`}
      role="separator"
      aria-orientation={orientation}
      aria-label={label}
      aria-valuenow={panel.size}
      aria-valuemin={panel.min}
      aria-valuemax={panel.max}
      tabIndex={0}
      title={`${label}: drag to resize, double-click to reset`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={end}
      onPointerCancel={end}
      onLostPointerCapture={end}
      onDoubleClick={panel.reset}
      onKeyDown={onKeyDown}
    />
  );
}
