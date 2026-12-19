import { useEffect, useRef, useState } from 'react';

import { api } from '../api';
import { CubitMark } from './Icon';
import type { UpdateState } from '../shared/api';
import './AboutDialog.css';

type Info = Awaited<ReturnType<typeof api.about.info>>;

/**
 * About Cubit: its version and the versions it runs on, its licence, that
 * it is no product of Mojang's, where its log is, and the notices of the
 * work of others it is built from. Esc closes it; focus goes back.
 */
export function AboutDialog({ onClose, onUpdate }: { onClose(): void; onUpdate(state: UpdateState): void }) {
  const [info, setInfo] = useState<Info | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [update, setUpdate] = useState<UpdateState | null>(null);
  /** The question to GitHub: on its way, answered just now, or why there is no answer. */
  const [asked, setAsked] = useState<'asking' | 'answered' | { problem: string } | null>(null);
  const close = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDivElement>(null);

  useEffect(() => {
    api.about.info().then(setInfo, (e: Error) => setError(e.message));
    api.updates.state().then(setUpdate, () => undefined);
  }, []);
  const ask = () => {
    setAsked('asking');
    api.updates.ask().then(
      (u) => {
        setUpdate(u);
        setAsked('answered');
        onUpdate(u);
      },
      (e: Error) => setAsked({ problem: e.message }),
    );
  };

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    close.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      } else if (e.key === 'Tab' && dialog.current) {
        const stops = [...dialog.current.querySelectorAll<HTMLElement>('button:not(:disabled), input, summary, pre')];
        const i = stops.indexOf(document.activeElement as HTMLElement);
        e.preventDefault();
        stops[(i + (e.shiftKey ? stops.length - 1 : 1)) % stops.length]?.focus();
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      before?.focus();
    };
  }, [onClose]);

  return (
    <div className="confirm-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={dialog} className="about" role="dialog" aria-modal="true" aria-labelledby="about-title">
        <header className="about-head">
          <CubitMark size={44} />
          <div>
            <h2 id="about-title">Cubit</h2>
            <span>Version {api.version}</span>
          </div>
        </header>
        <p>A free, open-source world editor for Minecraft Java and Bedrock worlds.</p>
        <p className="about-muted">
          Free software under the GNU General Public License, version 3 or later: you may use, share and change it under its terms. It comes with no warranty. Cubit is not an official
          Minecraft product and is not approved by or associated with Mojang or Microsoft.
        </p>
        {update && (
          <div className="about-update">
            <span role="status">
              {asked === 'asking'
                ? 'Asking GitHub for the latest version...'
                : typeof asked === 'object' && asked
                  ? asked.problem
                  : update.available
                    ? `Cubit ${update.available} is available.`
                    : asked === 'answered' || update.checkedAt
                      ? 'This is the latest version.'
                      : 'Not yet checked for a newer version.'}
            </span>
            {update.available ? (
              <button className="button" onClick={() => void api.updates.open()}>
                Open its page
              </button>
            ) : (
              <button className="button" disabled={asked === 'asking'} onClick={ask}>
                Check for updates
              </button>
            )}
            <label>
              <input type="checkbox" checked={update.automatic} onChange={(e) => void api.updates.setAutomatic(e.target.checked).then(setUpdate)} />
              Check once a day when Cubit starts. It only asks GitHub for the latest version number.
            </label>
          </div>
        )}
        {info && (
          <dl className="about-facts">
            <dt>Runs on</dt>
            <dd className="selectable">
              Electron {info.electron}, Chromium {info.chrome}, Node.js {info.node}
            </dd>
            <dt>Log file</dt>
            <dd className="mono selectable" title={info.logFile}>
              {info.logFile}
            </dd>
          </dl>
        )}
        {error && <p className="about-error">{error}</p>}
        {info?.notices && (
          <details className="about-notices">
            <summary>Third-party notices</summary>
            <pre className="selectable" tabIndex={0}>
              {info.notices}
            </pre>
          </details>
        )}
        <div className="confirm-actions">
          <button className="button" onClick={() => void api.about.showLog()}>
            Show the log file
          </button>
          <button className="button" onClick={() => void api.about.openSource()}>
            Source code
          </button>
          <span className="about-gap" />
          <button ref={close} className="button primary" onClick={onClose}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
