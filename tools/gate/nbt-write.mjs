// Writes NBT and region files from plain JavaScript, so a gate can make
// data no server of today would: tags as the caller says, nothing added.
// A number needs its kind (byte, short, int, long, float, double); a string
// is a string tag, an object a compound, a Buffer a byte array, and a list
// is made with `list` (its kind is its first item's, compounds when empty).
import { deflateSync } from 'node:zlib';

const numeric = (tag, size, write) => (v) => ({ tag, bytes: () => {
  const b = Buffer.alloc(size);
  b[write](v);
  return b;
} });
export const byte = numeric(1, 1, 'writeInt8');
export const short = numeric(2, 2, 'writeInt16BE');
export const int = numeric(3, 4, 'writeInt32BE');
export const long = (v) => numeric(4, 8, 'writeBigInt64BE')(BigInt(v));
export const float = numeric(5, 4, 'writeFloatBE');
export const double = numeric(6, 8, 'writeDoubleBE');
export const ints = (values) => ({ tag: 11, bytes: () => Buffer.concat([int(values.length).bytes(), ...values.map((v) => int(v).bytes())]) });
export const list = (...items) => ({ tag: 9, items, bytes: () => {
  const kind = items.length ? tagOf(items[0]) : 10;
  return Buffer.concat([byte(kind).bytes(), int(items.length).bytes(), ...items.map(bytesOf)]);
} });

const text = (s) => {
  const b = Buffer.from(s, 'utf8');
  const n = Buffer.alloc(2);
  n.writeUInt16BE(b.length);
  return Buffer.concat([n, b]);
};

const tagOf = (v) => (typeof v === 'string' ? 8 : Buffer.isBuffer(v) ? 7 : typeof v.bytes === 'function' ? v.tag : 10);

const bytesOf = (v) => {
  if (typeof v === 'string') return text(v);
  if (Buffer.isBuffer(v)) return Buffer.concat([int(v.length).bytes(), v]);
  if (typeof v.bytes === 'function') return v.bytes();
  return Buffer.concat([...Object.entries(v).flatMap(([k, x]) => [Buffer.from([tagOf(x)]), text(k), bytesOf(x)]), Buffer.from([0])]);
};

/** A document: a compound under an empty name. */
export const nbt = (compound) => Buffer.concat([Buffer.from([10, 0, 0]), bytesOf(compound)]);

/** A region file of chunks, `[[x, z, compound], ...]` with x and z in 0 to 31. */
export function region(chunks) {
  const header = Buffer.alloc(8192);
  const parts = [header];
  let sector = 2;
  for (const [x, z, chunk] of chunks) {
    const data = deflateSync(nbt(chunk));
    const sectors = Math.ceil((data.length + 5) / 4096);
    const stored = Buffer.alloc(sectors * 4096);
    stored.writeUInt32BE(data.length + 1, 0);
    stored[4] = 2;
    data.copy(stored, 5);
    header.writeUInt32BE((sector << 8) | sectors, 4 * (x + 32 * z));
    header.writeUInt32BE(1, 4096 + 4 * (x + 32 * z));
    parts.push(stored);
    sector += sectors;
  }
  return Buffer.concat(parts);
}
