import { useEffect, useRef, useState } from 'react';

import { api } from '../api';
import { lineSpan } from '../lib/scripts';
import type { ScriptInfo } from '../shared/api';

export interface ScriptDraft {
  name: string;
  source: string;
  /** The user's file it is, saved over; null for a new one. */
  file: string | null;
  /** A line to start on. */
  line: number | null;
}

interface Props {
  draft: ScriptDraft;
  onSave(name: string, source: string, replace: boolean): Promise<string | null>;
  onClose(): void;
}

/**
 * Edits a script's text: line numbers, and as it is typed whether it reads
 * as a script, with the line where it does not. Tab indents; Shift+Tab goes
 * on to the next control.
 */
export function ScriptEditor({ draft, onSave, onClose }: Props) {
  const [name, setName] = useState(draft.name);
  const [source, setSource] = useState(draft.source);
  const [file, setFile] = useState(draft.file);
  const [saved, setSaved] = useState(draft.file === null ? null : draft.source);
  const [problem, setProblem] = useState<ScriptInfo['problem']>(null);
  const [failure, setFailure] = useState<string | null>(null);
  /** Esc or Close once with changes not saved asks; a second time drops them. */
  const [asked, setAsked] = useState(false);
  const text = useRef<HTMLTextAreaElement>(null);
  const lines = useRef<HTMLPreElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const changed = source !== (saved ?? draft.source) || (file !== null && name !== file);

  const goTo = (line: number) => {
    const t = text.current;
    if (!t) return;
    const [start, end] = lineSpan(t.value, line);
    t.focus();
    t.setSelectionRange(start, end);
    t.scrollTop = Math.max(0, (line - 8) * 18);
  };
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    if (draft.line) goTo(draft.line);
    else text.current?.focus();
    if (!draft.line) text.current?.setSelectionRange(0, 0);
    return () => before?.focus();
    // Once, as it opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => {
      api.scripts.info(source).then((i) => live && setProblem(i.problem), () => {});
    }, 200);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [source]);
  const save = async (): Promise<boolean> => {
    const wanted = name.trim();
    const why = await onSave(wanted, source, file !== null && wanted.toLowerCase() === file.toLowerCase());
    setFailure(why);
    if (why) return false;
    setFile(wanted);
    setName(wanted);
    setSaved(source);
    setAsked(false);
    return true;
  };
  const close = () => {
    if (changed && !asked) setAsked(true);
    else onClose();
  };
  const onKey = (e: React.KeyboardEvent) => {
    // Nothing typed here reaches the world view's shortcuts.
    e.stopPropagation();
    if (e.key === 'Escape') {
      e.preventDefault();
      close();
    } else if (e.ctrlKey && e.key.toLowerCase() === 's') {
      e.preventDefault();
      void save();
    } else if (e.key === 'Tab' && e.target === text.current && !e.shiftKey) {
      e.preventDefault();
      // As typed, so that Ctrl+Z takes it back.
      document.execCommand('insertText', false, '  ');
    } else if (e.key === 'Tab' && dialog.current) {
      const all = [...dialog.current.querySelectorAll<HTMLElement>('input, textarea, button:not(:disabled)')];
      const i = all.indexOf(document.activeElement as HTMLElement);
      e.preventDefault();
      all[(i + (e.shiftKey ? all.length - 1 : 1)) % all.length]?.focus();
    }
  };
  // The view listens on the window: keys are kept from it there too.
  useEffect(() => {
    const d = dialog.current;
    const stop = (e: Event) => e.stopPropagation();
    d?.addEventListener('keydown', stop);
    return () => d?.removeEventListener('keydown', stop);
  }, []);
  const count = source.split('\n').length;

  return (
    <div className="confirm-backdrop">
      <div ref={dialog} className="script-editor" role="dialog" aria-modal="true" aria-labelledby="script-editor-title" onKeyDownCapture={onKey}>
        <div className="script-editor-head">
          <h2 id="script-editor-title">Script</h2>
          <input className="edit-block" aria-label="The script's file name" value={name} maxLength={80} spellCheck={false} onChange={(e) => setName(e.target.value)} />
        </div>
        <div className="script-editor-text mono">
          <pre ref={lines} className="script-editor-lines mono" aria-hidden="true">
            {Array.from({ length: count }, (_, i) => i + 1).join('\n')}
          </pre>
          <textarea
            ref={text}
            className="mono"
            aria-label="The script"
            value={source}
            spellCheck={false}
            autoCapitalize="off"
            onChange={(e) => {
              setSource(e.target.value);
              setAsked(false);
            }}
            onScroll={(e) => {
              if (lines.current) lines.current.scrollTop = e.currentTarget.scrollTop;
            }}
          />
        </div>
        <div className="script-editor-foot">
          <span className="script-editor-state" aria-live="polite">
            {failure ? (
              <span className="edit-error">{failure}</span>
            ) : asked ? (
              <span className="edit-warning">Not saved yet. Close once more to drop the changes.</span>
            ) : problem ? (
              <>
                <span className="edit-error">
                  {problem.line > 0 && `Line ${problem.line}: `}
                  {problem.message}
                </span>{' '}
                {problem.line > 0 && (
                  <button className="link-button" onClick={() => goTo(problem.line)}>
                    Go there
                  </button>
                )}
              </>
            ) : (
              'It reads as a script.'
            )}
          </span>
          <button className="button" onClick={() => void api.scripts.help()} title="What a script can ask of the world, in the browser">
            Guide
          </button>
          <button className="button" onClick={close}>
            Close
          </button>
          <button className="button primary" disabled={!name.trim()} onClick={() => void save().then((ok) => ok && onClose())} title="Ctrl+S saves and stays here">
            Save and close
          </button>
        </div>
      </div>
    </div>
  );
}
