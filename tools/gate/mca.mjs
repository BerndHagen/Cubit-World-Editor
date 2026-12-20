// Reads the blocks of a Java world of 1.18 on without Cubit: region files,
// their chunks and the palettes in them, as far as a gate that compares
// what Cubit makes with what the game made needs it.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { gunzipSync, inflateSync } from 'node:zlib';

/** An NBT document as plain objects, long arrays as a BigInt64Array. */
export function readNbt(b) {
  let p = 0;
  const text = () => {
    const n = b.readUInt16BE(p);
    p += 2 + n;
    return b.toString('utf8', p - n, p);
  };
  const value = (t) => {
    switch (t) {
      case 1: return b.readInt8(p++);
      case 2: return b.readInt16BE((p += 2) - 2);
      case 3: return b.readInt32BE((p += 4) - 4);
      case 4: return b.readBigInt64BE((p += 8) - 8);
      case 5: return b.readFloatBE((p += 4) - 4);
      case 6: return b.readDoubleBE((p += 8) - 8);
      case 8: return text();
      case 9: {
        const kind = b.readInt8(p++);
        const n = b.readInt32BE((p += 4) - 4);
        return Array.from({ length: n }, () => value(kind));
      }
      case 10: {
        const o = {};
        for (let kind = b.readInt8(p++); kind !== 0; kind = b.readInt8(p++)) {
          const name = text();
          o[name] = value(kind);
        }
        return o;
      }
      case 12: {
        const n = b.readInt32BE((p += 4) - 4);
        const longs = new BigInt64Array(n);
        for (let i = 0; i < n; i++) longs[i] = b.readBigInt64BE((p += 8) - 8);
        return longs;
      }
      case 7: case 11: {
        const n = b.readInt32BE((p += 4) - 4);
        return Array.from({ length: n }, () => value(t === 7 ? 1 : 3));
      }
      default: throw new Error(`NBT tag ${t}`);
    }
  };
  const root = b.readInt8(p++);
  text();
  return value(root);
}

/** The `Level` of chunk `i` of a region file's bytes, from before 1.13; null where it has none. */
function oldChunk(b, i) {
  const at = b.length >= 8192 ? b.readUIntBE(4 * i, 3) * 4096 : 0;
  if (!at) return null;
  const raw = b.subarray(at + 5, at + 4 + b.readUInt32BE(at));
  return readNbt(b[at + 4] === 1 ? gunzipSync(raw) : inflateSync(raw)).Level;
}

/**
 * What differs outside the box between a region folder of before 1.13 as it
 * was and after a save, light and height maps apart: those of the whole chunk and
 * of its neighbours may change.
 */
export function untouched(before, after, [x1, y1, z1, x2, y2, z2]) {
  const out = [];
  const inside = (x, y, z) => x >= x1 && x <= x2 && y >= y1 && y <= y2 && z >= z1 && z <= z2;
  const text = (v) => JSON.stringify(v, (_, x) => (typeof x === 'bigint' ? `${x}` : x));
  const things = (l, key, at) => (l[key] ?? []).filter((t) => !inside(...at(t))).map(text).sort().join();
  const names = [...new Set([...readdirSync(before), ...readdirSync(after)])].filter((f) => f.endsWith('.mca'));
  const files = (folder, name) => (existsSync(path.join(folder, name)) ? readFileSync(path.join(folder, name)) : Buffer.alloc(0));
  const pairs = names.map((n) => [n, files(before, n), files(after, n)]).filter(([, a, b]) => !a.equals(b));
  for (const [name, was, now] of pairs) for (let n = 0; n < 1024; n++) {
    const [a, b] = [oldChunk(was, n), oldChunk(now, n)];
    const key = a ? `${a.xPos},${a.zPos}` : `${n} of ${name}`;
    if (!a && !b) continue;
    if (!a || !b) {
      out.push(`chunk ${key} is ${a ? 'gone' : 'new'}`);
      continue;
    }
    const sections = new Map([a, b].flatMap((l, i) => l.Sections.map((s) => [`${i}:${s.Y}`, s])));
    for (let y = 0; y < 16; y++) {
      const [s, t] = [sections.get(`0:${y}`), sections.get(`1:${y}`)];
      if (!s && !t) continue;
      const block = (c, i) => (c ? ((c.Blocks[i] & 255) << 4) | ((c.Data[i >> 1] >> (4 * (i & 1))) & 15) | (c.Add ? ((c.Add[i >> 1] >> (4 * (i & 1))) & 15) << 12 : 0) : 0);
      for (let i = 0; i < 4096; i++)
        if (block(s, i) !== block(t, i) && !inside(a.xPos * 16 + (i & 15), y * 16 + (i >> 8), a.zPos * 16 + ((i >> 4) & 15))) {
          out.push(`a block of section ${y} of chunk ${key}: ${block(s, i)} is ${block(t, i)}`);
          break;
        }
    }
    if (things(a, 'TileEntities', (t) => [t.x, t.y, t.z]) !== things(b, 'TileEntities', (t) => [t.x, t.y, t.z])) out.push(`block entities of chunk ${key}`);
    if (things(a, 'Entities', (t) => t.Pos.map(Math.floor)) !== things(b, 'Entities', (t) => t.Pos.map(Math.floor))) out.push(`entities of chunk ${key}`);
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)]))
      if (!['Sections', 'TileEntities', 'Entities', 'HeightMap'].includes(k) && text(a[k]) !== text(b[k])) out.push(`${k} of chunk ${key}: ${text(a[k])?.slice(0, 60)} is ${text(b[k])?.slice(0, 60)}`);
  }
  return out;
}

/** A state in the commands' notation, properties in order; 26.3 names its parts in lower case. */
const stateText = (entry) => {
  // 26.3 keeps a block without properties as its name alone, wrapped in a compound where the list holds both.
  const bare = typeof entry === 'string' ? entry : entry[''];
  if (bare !== undefined) return bare;
  const { Name, Properties, id = Name, properties = Properties } = entry;
  const props = Object.entries(properties ?? {}).sort(([a], [c]) => (a < c ? -1 : 1));
  return id + (props.length ? `[${props.map(([k, v]) => `${k}=${v}`).join(',')}]` : '');
};

/** The overworld of a saved world: `block(x, y, z)` gives its state, or null where there is no chunk or section. */
export function openWorld(world) {
  const folder = [path.join(world, 'dimensions', 'minecraft', 'overworld', 'region'), path.join(world, 'region')].find((d) => existsSync(d));
  const regions = new Map();
  const chunks = new Map();
  const chunk = (cx, cz) => {
    const key = `${cx},${cz}`;
    if (chunks.has(key)) return chunks.get(key);
    const file = path.join(folder, `r.${cx >> 5}.${cz >> 5}.mca`);
    if (!regions.has(file)) regions.set(file, existsSync(file) ? readFileSync(file) : null);
    const b = regions.get(file);
    const entry = b?.readUInt32BE(4 * ((cx & 31) + 32 * (cz & 31))) ?? 0;
    let sections = null;
    if (entry) {
      const at = (entry >>> 8) * 4096;
      const raw = b.subarray(at + 5, at + 4 + b.readUInt32BE(at));
      const nbt = readNbt(b[at + 4] === 1 ? gunzipSync(raw) : inflateSync(raw));
      sections = new Map();
      for (const s of nbt.sections) {
        if (!s.block_states) continue;
        const palette = s.block_states.palette.map(stateText);
        const bits = BigInt(Math.max(4, Math.ceil(Math.log2(palette.length))));
        sections.set(s.Y, { palette, data: s.block_states.data, bits, per: Number(64n / bits) });
      }
    }
    // A few hundred at a time: a caller reads neighbouring blocks together.
    if (chunks.size >= 256) chunks.clear();
    chunks.set(key, sections);
    return sections;
  };
  return {
    block(x, y, z) {
      const s = chunk(x >> 4, z >> 4)?.get(y >> 4);
      if (!s) return null;
      if (!s.data) return s.palette[0];
      const i = ((y & 15) << 8) | ((z & 15) << 4) | (x & 15);
      return s.palette[Number((BigInt.asUintN(64, s.data[Math.floor(i / s.per)]) >> (BigInt(i % s.per) * s.bits)) & ((1n << s.bits) - 1n))];
    },
  };
}
