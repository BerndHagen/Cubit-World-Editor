/**
 * One choice of a few, side by side: the one control of its kind. It is one
 * stop for Tab, and the arrow keys, Home and End choose, as radio buttons
 * and tabs do in Windows.
 */
import type { KeyboardEvent, ReactNode } from 'react';

export interface ChoiceOption<T> {
  value: T;
  text: ReactNode;
  title?: string | undefined;
  /** What it is called where its text is a picture. */
  label?: string;
  /** Shown, with its reason in the tooltip, but not to be chosen. */
  off?: boolean;
}

interface Props<T> {
  label: string;
  /** The one chosen; null for none. */
  value: T | null;
  options: readonly (ChoiceOption<NoInfer<T>> | readonly [NoInfer<T>, ReactNode, (string | undefined)?])[];
  onChange: (v: NoInfer<T>) => void;
  className?: string | undefined;
  /** Tabs that show one page of several, rather than a setting. */
  tabs?: boolean;
}

export function Choice<T extends string | number>({ label, value, options, onChange, className, tabs }: Props<T>) {
  const all = options.map((o): ChoiceOption<T> => ('value' in o ? o : { value: o[0], text: o[1], title: o[2] }));
  const stop = all.some((o) => o.value === value) ? value : all.find((o) => !o.off)?.value;
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
    const open = all.flatMap((o, i) => (o.off ? [] : [i]));
    const buttons = [...e.currentTarget.children] as HTMLElement[];
    const at = open.indexOf(buttons.indexOf(e.target as HTMLElement));
    if (at < 0) return;
    const n = open.length;
    const to = { ArrowRight: at + 1, ArrowDown: at + 1, ArrowLeft: at + n - 1, ArrowUp: at + n - 1, Home: 0, End: n - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    const next = open[to % n]!;
    buttons[next]!.focus();
    if (all[next]!.value !== value) onChange(all[next]!.value);
  };
  return (
    <div className={`segmented${className ? ` ${className}` : ''}`} role={tabs ? 'tablist' : 'radiogroup'} aria-label={label} onKeyDown={onKeyDown}>
      {all.map((o) => {
        const chosen = o.value === value;
        return (
          <button
            key={o.value}
            role={tabs ? 'tab' : 'radio'}
            {...(tabs ? { 'aria-selected': chosen } : { 'aria-checked': chosen })}
            // aria-disabled rather than disabled, so the tooltip still says why.
            aria-disabled={o.off || undefined}
            aria-label={o.label}
            tabIndex={o.value === stop ? 0 : -1}
            className={chosen ? 'active' : ''}
            title={o.title}
            onClick={() => !o.off && onChange(o.value)}
          >
            {o.text}
          </button>
        );
      })}
    </div>
  );
}
