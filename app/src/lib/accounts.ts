/** Telling a Mojang account's UUID, and reading the skin out of its profile. */

const TEXTURE_HOST = 'textures.minecraft.net';

/** A Mojang account's UUID: version 4. Offline servers make version 3 UUIDs from names. */
export function isAccount(uuid: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(uuid);
}

/**
 * The skin texture's hash from a profile's base64 `textures` property; null
 * when it has none, or when its address is not Mojang's texture server.
 */
export function skinHash(texturesProperty: string): string | null {
  try {
    const textures = JSON.parse(atob(texturesProperty)) as { textures?: { SKIN?: { url?: unknown } } };
    const url = textures.textures?.SKIN?.url;
    if (typeof url !== 'string') return null;
    const parsed = new URL(url);
    if (parsed.hostname !== TEXTURE_HOST) return null;
    const hash = parsed.pathname.split('/').pop() ?? '';
    return /^[0-9a-f]{32,64}$/.test(hash) ? hash : null;
  } catch {
    return null;
  }
}
