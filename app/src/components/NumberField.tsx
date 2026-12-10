/** A whole-number field, the one of the app: typed, committed on Enter or on leaving it, clamped to its range; Escape puts the value back. */
import { useEffect, useState } from 'react';

import './NumberField.css';

export function NumberField({ value, label, onCommit, min = -30_000_000, max = 30_000_000 }: { value: number; label: string; onCommit(v: number): void; min?: number; max?: number }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const v = Number(text.trim());
    if (/^-?\d+$/.test(text.trim())) {
      const clamped = Math.max(min, Math.min(max, v));
      onCommit(clamped);
      setText(String(clamped));
    } else setText(String(value));
  };
  return (
    <input
      className="number-field mono"
      aria-label={label}
      value={text}
      inputMode="numeric"
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === 'Enter') commit();
        if (e.key === 'Escape') setText(String(value));
      }}
    />
  );
}
