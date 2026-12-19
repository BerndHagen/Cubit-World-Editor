/**
 * Whether a newer Cubit is out, asked of the project's releases on GitHub at
 * most once a day as the app starts, or when the user asks. Nothing is sent
 * but the request itself, nothing is downloaded or installed; the user can
 * turn the daily question off. A failed request is no error worth a word
 * unless the user asked.
 */
import type { UpdateState } from '../src/shared/api';
import { newerVersion } from '../src/lib/versions';
import { logError } from './log';
import type { Settings } from './settings';

const RELEASES_PAGE = 'https://github.com/BerndHagen/Cubit-World-Editor/releases';
const LATEST = 'https://api.github.com/repos/BerndHagen/Cubit-World-Editor/releases/latest';
const DAY_MS = 24 * 60 * 60 * 1000;
const TIMEOUT_MS = 10_000;

export class Updates {
  constructor(
    private readonly settings: Settings,
    private readonly version: string,
  ) {}

  state(): UpdateState {
    const { updateCheck, updateCheckedAt, updateLatest } = this.settings.data;
    return {
      automatic: updateCheck !== false,
      checkedAt: updateCheckedAt ?? null,
      // Told again only while it is newer than this Cubit: not once it is installed.
      available: updateLatest && newerVersion(updateLatest, this.version) ? updateLatest : null,
    };
  }

  /** The question of the day, when it is due and not turned off. */
  async daily(): Promise<UpdateState> {
    const { updateCheck, updateCheckedAt } = this.settings.data;
    const since = Date.now() - (updateCheckedAt ?? 0);
    // A clock set back does not stop the question for good.
    if (updateCheck === false || (since >= 0 && since < DAY_MS)) return this.state();
    return this.ask().catch((e: Error) => {
      logError('update check', e.message);
      return this.state();
    });
  }

  /** Asks now; fails with the reason when GitHub gives no answer. */
  async ask(): Promise<UpdateState> {
    // Automated checks give an address of their own, or none at all.
    const url = process.env['CUBIT_RELEASES_URL'] ?? LATEST;
    if (url === 'none') return this.state();
    const response = await fetch(url, { headers: { Accept: 'application/vnd.github+json' }, signal: AbortSignal.timeout(TIMEOUT_MS) }).catch(() => {
      throw new Error('GitHub could not be reached. Check your connection and try again.');
    });
    // No release yet is an answer: nothing is newer.
    if (!response.ok && response.status !== 404) throw new Error(`GitHub answered with error ${response.status}. Try again later.`);
    const release = response.ok ? ((await response.json()) as { tag_name?: unknown }) : {};
    const latest = typeof release.tag_name === 'string' ? release.tag_name.replace(/^v/, '') : undefined;
    this.settings.data = { ...this.settings.data, updateCheckedAt: Date.now() };
    if (latest && /^\d+\.\d+\.\d+/.test(latest)) this.settings.data.updateLatest = latest;
    await this.settings.save();
    return this.state();
  }

  async setAutomatic(on: boolean): Promise<UpdateState> {
    this.settings.data = { ...this.settings.data, updateCheck: on };
    await this.settings.save();
    return this.state();
  }

  /** The page of the newer version, or of all releases. */
  page(): string {
    const { available } = this.state();
    return available ? `${RELEASES_PAGE}/tag/v${available}` : RELEASES_PAGE;
  }
}
