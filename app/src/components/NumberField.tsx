/**
 * A number field, the one of the app: typed, committed on Enter or on
 * leaving it, clamped to its range; Escape puts the value back. The arrow
 * keys step it at once, with Shift or the page keys by ten, with Ctrl by a
 * fraction where it takes one. Whole numbers by default; with `decimals`, a
 * fraction to that many places. Leaving a field whose text was not changed
 * commits nothing, so a value shown rounded, such as a player's position, is
 * never rounded by looking.
 */
import { useEffect, useState } from 'react';

import type { Vec3 } from '../lib/edit';
import { numberText, pointIn, STEP_HINT, stepText } from '../lib/number';
import './NumberField.css';

export { numberText };

interface Props {
  value: number;
  label: string;
  onCommit(v: number): void;
  min?: number;
  max?: number;
  /** Places after the point; 0 for whole numbers. */
  decimals?: number;
  /** What Ctrl with an arrow key steps by, in a field with decimals. */
  fine?: number;
  /** One of three coordinates: pasting "12 64 -30" into any of them sets all three. */
  onPoint?: ((p: Vec3) => void) | undefined;
  /** Shown beside the field, such as "of 20". */
  title?: string;
  /** Shown only: the value can be read and copied, not changed. */
  readOnly?: boolean;
}

export function NumberField({ value, label, onCommit, min = -30_000_000, max = 30_000_000, decimals = 0, fine, onPoint, title, readOnly = false }: Props) {
  const shown = numberText(value, decimals);
  const [text, setText] = useState(shown);
  /** Counts what was committed: the field then shows what became of it, which may be another number or the old one. */
  const [commits, setCommits] = useState(0);
  useEffect(() => setText(shown), [shown, commits]);
  const pattern = decimals === 0 ? /^-?\d+$/ : /^-?\d+(\.\d+)?$/;
  const commit = (typed: string) => {
    const t = typed.trim();
    if (t === shown || !pattern.test(t)) return setText(shown);
    const clamped = Math.max(min, Math.min(max, Number(t)));
    const rounded = Number(clamped.toFixed(decimals));
    setText(numberText(rounded, decimals));
    setCommits((n) => n + 1);
    onCommit(rounded);
  };
  const hint = `${STEP_HINT}${decimals > 0 ? `, with Ctrl by ${fine ?? 0.1}` : ''}${onPoint ? '; pasting three coordinates sets all three' : ''}.`;
  return (
    <input
      className="number-field mono"
      // While it holds typing not committed yet, Ctrl+Z is the text's own.
      data-typing={text !== shown || undefined}
      aria-label={label}
      title={readOnly ? title : title ? `${title}\n${hint}` : hint}
      value={text}
      readOnly={readOnly}
      inputMode={decimals === 0 ? 'numeric' : 'decimal'}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => commit(text)}
      onPaste={(e) => {
        const p = onPoint && !readOnly ? pointIn(e.clipboardData.getData('text')) : null;
        if (!p) return;
        e.preventDefault();
        setText(shown);
        onPoint!(p.map((v) => (decimals === 0 ? Math.floor(v) : v)) as Vec3);
      }}
      onKeyDown={(e) => {
        if (readOnly) return;
        if (e.key === 'Enter') commit(text);
        else if (e.key === 'Escape' && text !== shown) {
          // The first Escape puts the value back; one more leaves the field.
          e.preventDefault();
          setText(shown);
        } else {
          const next = stepText(text, e, { min, max, decimals, fine });
          if (next === null) return;
          e.preventDefault();
          commit(next);
        }
      }}
    />
  );
}
