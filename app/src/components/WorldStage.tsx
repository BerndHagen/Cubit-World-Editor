import { useState } from 'react';

import { DIMENSIONS } from '../lib/dimensions';
import { formatCount, formatRelative } from '../lib/format';
import type { LibraryEntry } from '../shared/api';
import { BlockGlyph } from './BlockGlyph';
import { WorldIcon } from './WorldIcon';
import { WorldPreview } from './WorldPreview';
import './WorldStage.css';

/**
 * The library's stage: the selected world turning around its spawn, with
 * what tells worlds apart on top of it: its name, version, game mode, when
 * it was played and the dimensions that have chunks.
 */
export function WorldStage({ entry }: { entry: LibraryEntry | null }) {
  const [onSky, setOnSky] = useState(false);
  const w = entry?.world ?? null;
  const facts = w
    ? [`Java Edition ${w.version ?? '(version unknown)'}`, w.gameMode, w.lastPlayed ? `played ${formatRelative(w.lastPlayed)}` : null].filter(Boolean).join(', ')
    : '';

  return (
    <section className={`world-stage${w && onSky ? ' on-sky' : ''}`} aria-label="The selected world">
      {entry && w ? (
        <WorldPreview folder={entry.folder} hasIcon={Boolean(w.icon)} onReadyChange={setOnSky} />
      ) : (
        <div className="world-stage-empty">
          {entry ? (
            <>
              <WorldIcon folder={entry.folder} hasIcon={false} size={64} />
              <p>This world can't be read. The column on the right says why.</p>
            </>
          ) : (
            <p>Select a world to see it here.</p>
          )}
        </div>
      )}
      {w && (
        <>
          <div className="world-stage-title">
            <h2 title={w.name}>{w.name}</h2>
            <span>{facts}</span>
          </div>
          <ul className="world-stage-dims" aria-label="Dimensions">
            {DIMENSIONS.map((d) => {
              const chunks = d.chunks(w);
              return (
                <li key={d.id} className={chunks > 0 ? 'has' : 'none'} title={chunks > 0 ? `${formatCount(chunks)} chunks in the ${d.label}` : `No chunks in the ${d.label} yet`}>
                  <BlockGlyph faces={d.glyph} />
                  {d.label}
                </li>
              );
            })}
          </ul>
        </>
      )}
    </section>
  );
}
