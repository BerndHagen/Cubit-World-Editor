import { useCallback, useRef, useState } from 'react';

import type { Pending } from '../lib/worldData';

/** Steps kept to undo; each is a small table of changes. */
const STEPS = 200;

interface Steps {
  now: Pending;
  past: Pending[];
  future: Pending[];
}

const NOTHING: Steps = { now: {}, past: [], future: [] };

/**
 * The changes waiting on World data, each step of them undone and redone:
 * what one click or key changes is one step, however many values it sets.
 */
export function usePending() {
  const [steps, setSteps] = useState(NOTHING);
  const sameGesture = useRef(false);
  const setPending = useCallback((change: Pending | ((p: Pending) => Pending)) => {
    const joins = sameGesture.current;
    sameGesture.current = true;
    setTimeout(() => (sameGesture.current = false));
    setSteps((s) => {
      const now = typeof change === 'function' ? change(s.now) : change;
      if (now === s.now || JSON.stringify(now) === JSON.stringify(s.now)) return s;
      return { now, past: joins ? s.past : [...s.past, s.now].slice(-STEPS), future: [] };
    });
  }, []);
  const undo = useCallback(() => setSteps((s) => (s.past.length === 0 ? s : { now: s.past[s.past.length - 1]!, past: s.past.slice(0, -1), future: [s.now, ...s.future] })), []);
  const redo = useCallback(() => setSteps((s) => (s.future.length === 0 ? s : { now: s.future[0]!, past: [...s.past, s.now], future: s.future.slice(1) })), []);
  /** After a save: nothing waits, and nothing before it can be undone here. */
  const clear = useCallback(() => setSteps(NOTHING), []);
  return { pending: steps.now, setPending, undo, redo, clear };
}
