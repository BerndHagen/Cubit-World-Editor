// Reads a Bedrock `.brarchive`, the archive the Bedrock Dedicated Server's
// vanilla packs keep their definitions in: a 16-byte header (the count of
// files a 32-bit little-endian number at byte 8), then 256 bytes per file
// (its name's length, the name, and at bytes 248 and 252 its offset and
// size, from the end of the entries), then the files' bytes. Returns a Map
// of file name to text.
import { readFileSync } from 'node:fs';

export function brarchive(file) {
  const b = readFileSync(file);
  const count = b.readUInt32LE(8);
  const base = 16 + count * 256;
  const files = new Map();
  for (let i = 0; i < count; i++) {
    const at = 16 + i * 256;
    const name = b.subarray(at + 1, at + 1 + b[at]).toString('utf8');
    const offset = b.readUInt32LE(at + 248);
    const size = b.readUInt32LE(at + 252);
    if (base + offset + size > b.length) throw new Error(`${file}: ${name} runs past the end of the archive`);
    files.set(name, b.subarray(base + offset, base + offset + size).toString('utf8'));
  }
  return files;
}
