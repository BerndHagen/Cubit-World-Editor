/**
 * Players' own skins and names, looked up as the game looks them up: the
 * profile from Mojang's session server, the skin image from Mojang's texture
 * server. Only real accounts have one (UUID version 4; offline servers make
 * version 3 UUIDs from names). What was found is kept for a day in the user
 * data folder, so a world's players are asked for at most once a day.
 */
import fs from 'node:fs/promises';
import path from 'node:path';
import { app } from 'electron';

import { isAccount, skinHash } from '../src/lib/accounts';
import { logError } from './log';
import type { Native } from './native';

const PROFILE_URL = 'https://sessionserver.mojang.com/session/minecraft/profile/';
const TEXTURE_HOST = 'textures.minecraft.net';
const KEEP_MS = 24 * 3600 * 1000;
const TIMEOUT_MS = 6000;
const MAX_SKIN_BYTES = 128 * 1024;
const PARALLEL = 3;
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

interface Profile {
  name: string | null;
  /** The skin texture's hash, or null for an account that uses a default skin. */
  skin: string | null;
  fetched: number;
}

export interface OwnSkin {
  name: string | null;
  /** 8 x 8 RGBA of the face, or null where the account has no skin of its own. */
  face: Buffer | null;
}

export class Skins {
  private readonly folder = path.join(app.getPath('userData'), 'skins');
  private profiles: Map<string, Profile> | null = null;
  private readonly pending = new Map<string, Promise<OwnSkin | null>>();
  private running = 0;
  private readonly queue: (() => void)[] = [];

  constructor(private readonly native: Native) {}

  /** The account's own name and face; null where it is no account, or nothing could be found out. */
  lookup(uuid: string): Promise<OwnSkin | null> {
    if (!isAccount(uuid)) return Promise.resolve(null);
    let p = this.pending.get(uuid);
    if (!p) {
      p = this.limited(() => this.find(uuid)).finally(() => this.pending.delete(uuid));
      this.pending.set(uuid, p);
    }
    return p;
  }

  private async limited<T>(job: () => Promise<T>): Promise<T> {
    if (this.running >= PARALLEL) await new Promise<void>((resolve) => this.queue.push(resolve));
    this.running += 1;
    try {
      return await job();
    } finally {
      this.running -= 1;
      this.queue.shift()?.();
    }
  }

  private async load(): Promise<Map<string, Profile>> {
    if (!this.profiles) {
      try {
        const saved = JSON.parse(await fs.readFile(path.join(this.folder, 'profiles.json'), 'utf8')) as Record<string, Profile>;
        this.profiles = new Map(Object.entries(saved));
      } catch {
        this.profiles = new Map();
      }
    }
    return this.profiles;
  }

  private async save(): Promise<void> {
    const profiles = await this.load();
    await fs.mkdir(this.folder, { recursive: true });
    const file = path.join(this.folder, 'profiles.json');
    await fs.writeFile(`${file}.part`, JSON.stringify(Object.fromEntries(profiles)));
    await fs.rename(`${file}.part`, file);
  }

  private async find(uuid: string): Promise<OwnSkin | null> {
    const profiles = await this.load();
    let profile = profiles.get(uuid);
    if (!profile || Date.now() - profile.fetched > KEEP_MS) {
      const fresh = await this.fetchProfile(uuid);
      // Offline or refused: what was known before still serves.
      if (fresh) {
        profile = fresh;
        profiles.set(uuid, fresh);
        await this.save().catch((e: Error) => logError('skins', `could not keep profiles: ${e.message}`));
      }
    }
    if (!profile) return null;
    const png = profile.skin ? await this.skinImage(profile.skin) : null;
    return { name: profile.name, face: png ? this.native.skinFace(png) : null };
  }

  private async fetchProfile(uuid: string): Promise<Profile | null> {
    try {
      const response = await fetch(PROFILE_URL + uuid.replace(/-/g, ''), { signal: AbortSignal.timeout(TIMEOUT_MS) });
      // No such account: remembered, so it is not asked for again today.
      if (response.status === 204 || response.status === 404) return { name: null, skin: null, fetched: Date.now() };
      if (!response.ok) return null;
      const body = (await response.json()) as { name?: unknown; properties?: { name?: unknown; value?: unknown }[] };
      const textures = body.properties?.find((p) => p.name === 'textures')?.value;
      return {
        name: typeof body.name === 'string' && /^[A-Za-z0-9_]{1,16}$/.test(body.name) ? body.name : null,
        skin: typeof textures === 'string' ? skinHash(textures) : null,
        fetched: Date.now(),
      };
    } catch {
      return null;
    }
  }

  /** The skin image by its hash: kept on disk once downloaded, as textures never change under a hash. */
  private async skinImage(hash: string): Promise<Buffer | null> {
    const file = path.join(this.folder, `${hash}.png`);
    try {
      return await fs.readFile(file);
    } catch {
      // Not kept yet.
    }
    try {
      const response = await fetch(`https://${TEXTURE_HOST}/texture/${hash}`, { signal: AbortSignal.timeout(TIMEOUT_MS) });
      if (!response.ok) return null;
      const bytes = Buffer.from(await response.arrayBuffer());
      if (bytes.length > MAX_SKIN_BYTES || !bytes.subarray(0, 8).equals(PNG_SIGNATURE)) return null;
      await fs.mkdir(this.folder, { recursive: true });
      await fs.writeFile(file, bytes);
      return bytes;
    } catch {
      return null;
    }
  }
}
