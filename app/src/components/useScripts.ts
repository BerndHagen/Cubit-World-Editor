import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { api } from '../api';
import { freeName, scriptOperation, scriptProblem, type ScriptChoice, type ScriptValues } from '../lib/scripts';
import type { Dimension, EditResult, RegionSpec, ScriptFolder, ScriptInfo } from '../shared/api';

/** The scripts that come with Cubit, by file name: read as text, never loaded as code of the app. */
const SAMPLES = Object.entries(import.meta.glob('../scripts/*.js', { query: '?raw', import: 'default', eager: true }) as Record<string, string>).map(
  ([file, source]) => ({ file: file.replace(/^.*\/|\.js$/g, ''), source: source.replace(/\r\n/g, '\n') }),
);

/** The same each time, so that nothing chosen is no change. */
const NOTHING_CHOSEN: ScriptValues = {};

const KEPT_KEY = 'cubit.scripts';

interface Kept {
  chosen: string | null;
  values: Record<string, ScriptValues>;
}

const kept = (): Kept => {
  try {
    const k = JSON.parse(localStorage.getItem(KEPT_KEY) ?? '') as Partial<Kept>;
    return { chosen: typeof k.chosen === 'string' ? k.chosen : null, values: k.values && typeof k.values === 'object' ? k.values : {} };
  } catch {
    return { chosen: null, values: {} };
  }
};

export interface Scripts {
  /** Cubit's own, then the user's; null while they are read. */
  samples: ScriptChoice[];
  own: ScriptChoice[];
  chosen: ScriptChoice | null;
  choose(id: string): void;
  values: ScriptValues;
  setValue(key: string, value: string): void;
  /** The setting the palette fills, when the script has one for blocks. */
  active: string | null;
  setActive(key: string): void;
  pick(id: string): void;
  /** Gives the script other random numbers. */
  seed: number;
  drawAgain(): void;
  /** What the last run printed; null before one. */
  printed: string[] | null;
  /** Why the last run stopped, with its line in the script. */
  failedLine: number | null;
  /** Why the chosen script cannot run, or null. */
  problem: string | null;
  steps(dimension: Dimension, region: RegionSpec): { name: string; preview(): Promise<EditResult>; apply(): Promise<EditResult> } | null;
  refresh(): void;
  /** Saves a script's text: over its own file, or as a new one. Returns the problem, or null. */
  save(name: string, source: string, replace: boolean): Promise<string | null>;
  freeName(wanted: string): string;
  folderProblem: string | null;
}

/** The scripts to choose from and what is chosen for them, read while `wanted`. */
export function useScripts(wanted: boolean): Scripts {
  const [infos, setInfos] = useState<ScriptInfo[] | null>(null);
  const [folder, setFolder] = useState<ScriptFolder | null>(null);
  const [folderProblem, setFolderProblem] = useState<string | null>(null);
  const [state, setState] = useState(kept);
  const [active, setActive] = useState<string | null>(null);
  const [seed, setSeed] = useState(1);
  const [printed, setPrinted] = useState<string[] | null>(null);
  const [failedLine, setFailedLine] = useState<number | null>(null);

  useEffect(() => localStorage.setItem(KEPT_KEY, JSON.stringify(state)), [state]);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  const refresh = useCallback(() => {
    api.scripts.list().then(
      (f) => {
        if (!live.current) return;
        setFolder((was) => (JSON.stringify(was) === JSON.stringify(f) ? was : f));
        setFolderProblem(null);
      },
      (e) => live.current && setFolderProblem(`Your scripts could not be read: ${(e as Error).message}`),
    );
  }, []);
  // Read anew whenever the window is come back to: scripts are written in other programs too.
  useEffect(() => {
    if (!wanted) return;
    refresh();
    void Promise.all(SAMPLES.map((s) => api.scripts.info(s.source))).then((all) => live.current && setInfos(all), () => {});
    window.addEventListener('focus', refresh);
    return () => window.removeEventListener('focus', refresh);
  }, [wanted, refresh]);

  const samples = useMemo<ScriptChoice[]>(() => {
    const all = (infos ?? []).map((info, i) => ({ id: `sample:${SAMPLES[i]!.file}`, ...SAMPLES[i]!, info, own: false }));
    return all.sort((a, b) => (a.info.name ?? a.file).localeCompare(b.info.name ?? b.file));
  }, [infos]);
  const own = useMemo<ScriptChoice[]>(() => (folder?.files ?? []).map((f) => ({ id: `own:${f.file}`, ...f, own: true })), [folder]);
  const chosen = [...samples, ...own].find((s) => s.id === state.chosen) ?? samples[0] ?? null;
  const values = chosen ? (state.values[chosen.id] ?? NOTHING_CHOSEN) : NOTHING_CHOSEN;
  const forget = () => {
    setPrinted(null);
    setFailedLine(null);
  };
  const blocks = chosen?.info.settings.filter((s) => s.kind === 'block' || s.kind === 'blocks') ?? [];
  const activeKey = blocks.find((s) => s.key === active)?.key ?? blocks[0]?.key ?? null;
  const setValue = (key: string, value: string) => {
    if (chosen) setState((s) => ({ ...s, values: { ...s.values, [chosen.id]: { ...s.values[chosen.id], [key]: value } } }));
  };

  return {
    samples,
    own,
    chosen,
    choose: (id) => {
      setState((s) => ({ ...s, chosen: id }));
      forget();
    },
    values,
    setValue,
    active: activeKey,
    setActive,
    pick: (id) => {
      const s = blocks.find((b) => b.key === activeKey);
      if (!s) return;
      const block = id.replace(/^minecraft:/, '');
      const now = (values[s.key] ?? s.first).trim();
      // A list of blocks gets one more; a single block is replaced.
      setValue(s.key, s.kind === 'blocks' && now ? `${now.replace(/,$/, '')}, ${block}` : block);
    },
    seed,
    drawAgain: () => setSeed((n) => (n + 1) >>> 0),
    printed,
    failedLine,
    problem: scriptProblem(chosen, values),
    steps: (dimension, region) => {
      if (!chosen) return null;
      const op = scriptOperation(dimension, region, chosen, values, seed);
      const told = (step: () => Promise<EditResult>) => async () => {
        forget();
        const r = await step();
        if (!r.cancelled) setPrinted(r.notes);
        if (r.failed === null) return r;
        const line = /^line (\d+): /.exec(r.failed)?.[1];
        setFailedLine(line ? Number(line) : null);
        throw new Error(`The script stopped, and nothing changed. ${r.failed[0]!.toUpperCase()}${r.failed.slice(1)}`);
      };
      return { name: op.name, preview: told(() => api.editor.previewScript(op)), apply: told(() => api.editor.script(op)) };
    },
    refresh,
    save: async (name, source, replace) => {
      try {
        setFolder(await api.scripts.save(name, source, replace));
        setState((s) => ({ ...s, chosen: `own:${name}` }));
        forget();
        return null;
      } catch (e) {
        return (e as Error).message;
      }
    },
    freeName: (wanted) => freeName(wanted, (folder?.files ?? []).map((f) => f.file)),
    folderProblem,
  };
}
