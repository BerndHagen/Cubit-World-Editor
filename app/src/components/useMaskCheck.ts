import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { api } from '../api';
import type { MaskCheck } from '../lib/edit';

const askMask = (text: string) => api.editor.maskProblem(text);

/**
 * Checks mask texts with the open world's editor, which reads WorldEdit's
 * mask language for the world's game version (its blocks, tags and
 * biomes). `check` answers from what the editor said, null while it is
 * asked; `known` says whether it has answered for a text. Each text is
 * asked once; texts asked for while drawing are sent after it. `ask`, the
 * same function each time, asks another question of the kind, such as of
 * expressions; `names` stands for what the texts may name (a selection, a
 * copy): once it changes, they are asked again.
 */
export function useMaskCheck(ready: boolean, ask: (text: string) => Promise<string | null> = askMask, names = ''): { check: MaskCheck; known(text: string): boolean } {
  const [answers, setAnswers] = useState<ReadonlyMap<string, string | null>>(() => new Map());
  const asked = useRef(new Set<string>());
  const wanted = useRef(new Set<string>());
  // Another world's editor reads another version, and a mask may name what is selected: what it said does not hold.
  useEffect(() => {
    asked.current.clear();
    setAnswers(new Map());
  }, [ready, names]);
  const check = useCallback<MaskCheck>(
    (text) => {
      const t = text.trim();
      if (!t) return null;
      const answer = answers.get(t);
      if (answer !== undefined) return answer;
      wanted.current.add(t);
      return null;
    },
    [answers],
  );
  const known = useCallback((text: string) => answers.has(text.trim()), [answers]);
  useEffect(() => {
    if (!ready) return;
    for (const t of wanted.current) {
      if (asked.current.has(t)) continue;
      asked.current.add(t);
      ask(t)
        .then((problem) => setAnswers((m) => new Map(m).set(t, problem)))
        .catch((e: unknown) => setAnswers((m) => new Map(m).set(t, (e as Error).message)));
    }
    wanted.current.clear();
  });
  return useMemo(() => ({ check, known }), [check, known]);
}
