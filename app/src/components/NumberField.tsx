/**
 * A number field, the one of the app: typed, committed on Enter or on
 * leaving it, clamped to its range; Escape puts the value back. Whole
 * numbers by default; with `decimals`, a fraction to that many places.
 * Leaving a field whose text was not changed commits nothing, so a value
 * shown rounded, such as a player's position, is never rounded by looking.
 */
import { useEffect, useState } from 'react';

import './NumberField.css';

interface Props {
  value: number;
  label: string;
  onCommit(v: number): void;
  min?: number;
  max?: number;
  /** Places after the point; 0 for whole numbers. */
  decimals?: number;
  /** Shown beside the field, such as "of 20". */
  title?: string;
  /** Shown only: the value can be read and copied, not changed. */
  readOnly?: boolean;
}

/** The value as the field shows it: rounded to its places, without trailing zeros. */
export function numberText(value: number, decimals = 0): string {
  if (decimals === 0) return String(Math.round(value));
  return String(Number(value.toFixed(decimals)));
}

export function NumberField({ value, label, onCommit, min = -30_000_000, max = 30_000_000, decimals = 0, title, readOnly = false }: Props) {
  const shown = numberText(value, decimals);
  const [text, setText] = useState(shown);
  useEffect(() => setText(shown), [shown]);
  const pattern = decimals === 0 ? /^-?\d+$/ : /^-?\d+(\.\d+)?$/;
  const commit = () => {
    const t = text.trim();
    if (t === shown) return setText(shown);
    if (!pattern.test(t)) return setText(shown);
    const clamped = Math.max(min, Math.min(max, Number(t)));
    const rounded = Number(clamped.toFixed(decimals));
    onCommit(rounded);
    setText(numberText(rounded, decimals));
  };
  return (
    <input
      className="number-field mono"
      aria-label={label}
      title={title}
      value={text}
      readOnly={readOnly}
      inputMode={decimals === 0 ? 'numeric' : 'decimal'}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === 'Enter') commit();
        if (e.key === 'Escape') setText(shown);
      }}
    />
  );
}
