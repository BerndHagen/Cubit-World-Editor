// Reads Bedrock's little-endian NBT for the gates and tools, independent of
// Cubit's own reader (crates/cubit-nbt), so a gate does not judge Cubit by
// Cubit: `level.dat` (an eight-byte header, then NBT) and single values.
//
// Each tag comes back as `{ type, value }`: numbers as JS numbers (longs as
// BigInt), strings, lists as arrays of tags, compounds as plain objects of
// tags by name.
import { readFileSync } from 'node:fs';

const TYPES = ['end', 'byte', 'short', 'int', 'long', 'float', 'double', 'byteArray', 'string', 'list', 'compound', 'intArray', 'longArray'];

export function readNbt(bytes, at = 0) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let p = at;
  const str = () => {
    const n = view.getUint16(p, true);
    p += 2;
    const s = new TextDecoder().decode(bytes.subarray(p, p + n));
    p += n;
    return s;
  };
  const payload = (t) => {
    switch (TYPES[t]) {
      case 'byte': return view.getInt8(p++);
      case 'short': { const v = view.getInt16(p, true); p += 2; return v; }
      case 'int': { const v = view.getInt32(p, true); p += 4; return v; }
      case 'long': { const v = view.getBigInt64(p, true); p += 8; return v; }
      case 'float': { const v = view.getFloat32(p, true); p += 4; return v; }
      case 'double': { const v = view.getFloat64(p, true); p += 8; return v; }
      case 'string': return str();
      case 'byteArray': case 'intArray': case 'longArray': {
        const n = view.getInt32(p, true);
        p += 4;
        const each = { byteArray: 1, intArray: 4, longArray: 8 }[TYPES[t]];
        const out = [];
        for (let i = 0; i < n; i++) out.push(each === 1 ? view.getInt8(p + i) : each === 4 ? view.getInt32(p + i * 4, true) : view.getBigInt64(p + i * 8, true));
        p += n * each;
        return out;
      }
      case 'list': {
        const k = view.getUint8(p++);
        const n = view.getInt32(p, true);
        p += 4;
        const out = [];
        for (let i = 0; i < n; i++) out.push({ type: TYPES[k], value: payload(k) });
        return out;
      }
      case 'compound': {
        const out = {};
        for (;;) {
          const k = view.getUint8(p++);
          if (k === 0) return out;
          const name = str();
          out[name] = { type: TYPES[k], value: payload(k) };
        }
      }
      default: throw new Error(`unknown tag type ${t} at byte ${p}`);
    }
  };
  const t = view.getUint8(p++);
  const name = str();
  return { name, type: TYPES[t], value: payload(t), end: p };
}

/** A Bedrock world's level.dat, its root compound's tags by name. */
export function readLevelDat(file) {
  const bytes = readFileSync(file);
  return readNbt(bytes, 8).value;
}
