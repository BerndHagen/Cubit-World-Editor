import { useEffect, useRef, useState } from 'react';

import { api } from '../api';
import { Icon } from './Icon';
import './FileDrop.css';

/** True while the drag carries files or folders from outside, not text or a dragged element of the page. */
function carriesFiles(e: DragEvent): boolean {
  return Array.from(e.dataTransfer?.types ?? []).includes('Files');
}

/**
 * Drops of files and folders anywhere on the window: `dragging` is true
 * while such a drag is over the window, and `onDrop` hears the paths when
 * it lands. While `enabled` is false it does not listen: another part of
 * the app may take drops then, and the main process refuses the browser's
 * own handling (opening the file in place of the app).
 */
export function useFileDrop(enabled: boolean, onDrop: (paths: string[]) => void): boolean {
  const [dragging, setDragging] = useState(false);
  const depth = useRef(0);
  const onDropRef = useRef(onDrop);
  onDropRef.current = onDrop;

  useEffect(() => {
    depth.current = 0;
    setDragging(false);
    if (!enabled) return;
    const enter = (e: DragEvent) => {
      if (!carriesFiles(e)) return;
      e.preventDefault();
      depth.current += 1;
      setDragging(true);
    };
    const over = (e: DragEvent) => {
      if (!carriesFiles(e)) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
    };
    const leave = (e: DragEvent) => {
      if (!carriesFiles(e)) return;
      depth.current = Math.max(0, depth.current - 1);
      if (depth.current === 0) setDragging(false);
    };
    const drop = (e: DragEvent) => {
      if (!carriesFiles(e)) return;
      e.preventDefault();
      depth.current = 0;
      setDragging(false);
      const paths = Array.from(e.dataTransfer?.files ?? [])
        .map((f) => api.pathForFile(f))
        .filter((p) => p.length > 0);
      if (paths.length > 0) onDropRef.current(paths);
    };
    window.addEventListener('dragenter', enter);
    window.addEventListener('dragover', over);
    window.addEventListener('dragleave', leave);
    window.addEventListener('drop', drop);
    return () => {
      window.removeEventListener('dragenter', enter);
      window.removeEventListener('dragover', over);
      window.removeEventListener('dragleave', leave);
      window.removeEventListener('drop', drop);
    };
  }, [enabled]);

  return dragging;
}

/** What a drop will do, over the whole window while files are dragged over it. */
export function DropOverlay({ title, detail }: { title: string; detail: string }) {
  return (
    <div className="file-drop" role="status" aria-live="polite">
      <div className="file-drop-target">
        <Icon name="plus" size={20} />
        <strong>{title}</strong>
        <span>{detail}</span>
      </div>
    </div>
  );
}
