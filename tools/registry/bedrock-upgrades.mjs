// How a block state or an item an older Bedrock saved reads today: the data
// of crates/cubit-bedrock/src/upgrade.rs and old_items.rs.
//
// The sources are the PocketMine team's BedrockBlockUpgradeSchema and
// BedrockItemUpgradeSchema (CC0 1.0, public domain): what each Bedrock
// version renamed, as they had the game's own server tell it. Read at one
// commit each and checked by their hashes; tools/gate/bedrock-upgrade.mjs
// and bedrock-old-items.mjs have the Bedrock server judge the result.
//
//   node tools/registry/bedrock-upgrades.mjs [<folder of a checkout of each>]
//
// Writes crates/cubit-bedrock/data/
//   upgrades.json     the schemas in order, one a line
//   numbers.txt       block numbers (before 1.2.13) and their names
//   metadata.txt      the states of 1.12 by name and metadata (before 1.13
//                     a palette held these): name, then for each metadata a
//                     tab and its state, or the metadata it is the same as
//   item-upgrades.json, item-numbers.txt
//                     the same for items: the schemas, and the numbers of
//                     before 1.6
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const BLOCKS = { repo: 'BedrockBlockUpgradeSchema', commit: '0686edd229b93e9318579ce819d031eb8319a33b', local: process.argv[2] };
const ITEMS = { repo: 'BedrockItemUpgradeSchema', commit: '146507e04e03c75751ffb14eaa8b8ac832b9a754', local: process.argv[3] };
const out = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..', 'crates', 'cubit-bedrock', 'data');
const hash = createHash('sha256');

async function file(name, { repo, commit, local } = BLOCKS) {
  const bytes = local
    ? readFileSync(path.join(local, name))
    : await fetch(`https://raw.githubusercontent.com/pmmp/${repo}/${commit}/${name}`).then(async (r) => {
        if (!r.ok) throw new Error(`${name}: ${r.status}`);
        return Buffer.from(await r.arrayBuffer());
      });
  hash.update(name).update(bytes);
  return bytes;
}

const SCHEMAS = `0001_1.9.0_to_1.10.0 0011_1.10.0_to_1.12.0 0021_1.12.0_to_1.13.0 0031_1.13.0_to_1.14.0 0041_1.14.0_to_1.16.0.57_beta
0051_1.16.0.57_beta_to_1.16.0.59_beta 0061_1.16.0.59_beta_to_1.16.0.68_beta 0071_1.16.0_to_1.16.100 0081_1.16.200_to_1.16.210
0091_1.17.10_to_1.17.30 0101_1.17.30_to_1.17.40 0111_1.18.0_to_1.18.10 0121_1.18.10_to_1.18.20.27_beta 0131_1.18.20.27_beta_to_1.18.30
0141_1.18.30_to_1.19.0.34_beta 0151_1.19.0.34_beta_to_1.19.20 0161_1.19.50_to_1.19.60.26_beta 0171_1.19.60_to_1.19.70.26_beta
0181_1.19.70_to_1.19.80.24_beta 0191_1.19.80.24_beta_to_1.20.0.23_beta 0201_1.20.0.23_beta_to_1.20.10.24_beta
0211_1.20.10.24_beta_to_1.20.20.23_beta 0221_1.20.20.23_beta_to_1.20.30.22_beta 0231_1.20.30.22_beta_to_1.20.40.24_beta
0241_1.20.40.24_beta_to_1.20.50.23_beta 0251_1.20.50.23_beta_to_1.20.60.26_beta 0261_1.20.60.26_beta_to_1.20.70.24_beta
0271_1.20.70.24_beta_to_1.20.80.24_beta 0281_1.20.80.24_beta_to_1.21.0.25_beta 0291_1.21.0.25_beta_to_1.21.20.24_beta
0301_1.21.20.24_beta_to_1.21.30.24_beta 0311_1.21.30.24_beta_to_1.21.40.25_beta 0321_1.21.50.29_beta_to_1.21.60.28_beta
0331_1.21.100.23_beta_to_1.21.110.26_beta 0341_1.26.20_to_1.26.30 0351_1.26.40_to_1.26.50 0361_1.26.50_to_1.26.60
0371_1.26.60_to_1.26.70`.split(/\s+/);

const lines = [];
for (const s of SCHEMAS) {
  const schema = JSON.parse(await file(`nbt_upgrade_schema/${s}.json`));
  // An active creaking heart is awake to today's game, not uprooted (tools/gate/bedrock-upgrade.mjs).
  for (const pair of schema.remappedPropertyValuesIndex?.active_00 ?? []) if (pair.old.byte === 1) pair.new.string = 'awake';
  lines.push(JSON.stringify(schema));
}
const numbers = Object.entries(JSON.parse(await file('block_legacy_id_map.json'))).sort(([, a], [, b]) => a - b);

const b = await file('id_meta_to_nbt/1.12.0.bin');
let at = 0;
const varint = () => {
  let v = 0;
  for (let shift = 0; ; shift += 7) {
    const x = b[at++];
    v |= (x & 127) << shift;
    if (x < 128) return v >>> 0;
  }
};
const text = () => {
  const n = b.readUInt16LE(at);
  at += 2 + n;
  return b.toString('utf8', at - n, at);
};
/** One little-endian NBT compound: the values it holds with their kinds. */
const compound = () => {
  const o = {};
  for (let t = b[at++]; t !== 0; t = b[at++]) {
    const name = text();
    if (t === 10) o[name] = compound();
    else if (t === 8) o[name] = `s:${text()}`;
    else if (t === 3) o[name] = `i:${b.readInt32LE((at += 4) - 4)}`;
    else if (t === 1) o[name] = `b:${b.readInt8(at++)}`;
    else throw new Error(`tag ${t}`);
  }
  return o;
};
const states = [];
for (let n = varint(); n > 0; n--) {
  const len = varint();
  const id = b.toString('utf8', at, at + len);
  at += len;
  const seen = new Map();
  const cells = [];
  for (let m = varint(); m > 0; m--) {
    const meta = varint();
    if (b[at++] !== 10) throw new Error('no compound');
    text();
    const { name, states: props, version } = compound();
    if (name !== `s:${id}` || version !== 'i:17563649') throw new Error(`${id} ${meta}: ${name} ${version}`);
    // Today's game points a skull with the bit for 'drops nothing' up, whichever way it faced (tools/gate/bedrock-upgrade.mjs).
    if (id === 'minecraft:skull' && meta > 8) props.facing_direction = 'i:0';
    const state = Object.entries(props).map(([k, v]) => `${k}=${v}`).join(',');
    cells.push(`${meta}${seen.has(state) ? `=${seen.get(state)}` : `:${state}`}`);
    if (!seen.has(state)) seen.set(state, meta);
  }
  states.push(`${id}\t${cells.join('\t')}`);
}
if (at !== b.length) throw new Error('bytes left over');
const ITEM_SCHEMAS = `0001_1.6_beta_to_1.6.0 0011_1.11.4_to_1.12.0 0021_1.16.0_to_1.16.100 0031_1.16.100_to_1.16.200 0041_1.16.200_to_1.17.30
0051_1.17.40_to_1.18.0 0061_1.18.0_to_1.18.10 0071_1.18.10_to_1.18.30 0081_1.18.30_to_1.19.30.34_beta 0091_1.19.60_to_1.19.70.26_beta
0101_1.19.70_to_1.19.80.24_beta 0111_1.19.80_to_1.20.0.23_beta 0121_1.20.0.23_beta_to_1.20.10.24_beta 0131_1.20.10.24_beta_to_1.20.20.23_beta
0141_1.20.20.23_beta_to_1.20.30.22_beta 0151_1.20.30.22_beta_to_1.20.50.23_beta 0161_1.20.50.23_beta_to_1.20.60.26_beta
0171_1.20.60.26_beta_to_1.20.70.24_beta 0181_1.20.70.24_beta_to_1.20.80.24_beta 0191_1.20.80.24_beta_to_1.21.0.25_beta
0201_1.21.0.25_beta_to_1.21.20.24_beta 0211_1.21.20.24_beta_to_1.21.30.24_beta 0221_1.21.30.24_beta_to_1.21.40.25
0231_1.21.40.25_to_1.21.50.29_beta 0241_1.21.50.29_beta_to_1.21.100.23_beta 0251_1.21.100.23_beta_to_1.21.110.26_beta
0261_1.26.10_to_1.26.20 0271_1.26.20_to_1.26.40.31_beta 0281_1.26.40_to_1.26.50 0291_1.26.50_to_1.26.60 0301_1.26.60_to_1.26.70`.split(/\s+/);
const itemLines = [];
for (const s of ITEM_SCHEMAS) itemLines.push(JSON.stringify(JSON.parse(await file(`id_meta_upgrade_schema/${s}.json`, ITEMS))));
const itemNumbers = Object.entries(JSON.parse(await file('item_legacy_id_map.json', ITEMS))).sort(([, a], [, b]) => a - b);
const sha = hash.digest('hex');
if (sha !== '9cc034a9b62eecec363b2286d84541af583cf8c15015fd2dfc2dfa8ec0c50eba') throw new Error(`The files hash to ${sha}`);
writeFileSync(path.join(out, 'upgrades.json'), `${lines.join('\n')}\n`);
writeFileSync(path.join(out, 'numbers.txt'), `${numbers.map(([name, id]) => `${id}\t${name}`).join('\n')}\n`);
writeFileSync(path.join(out, 'metadata.txt'), `${states.join('\n')}\n`);
writeFileSync(path.join(out, 'item-upgrades.json'), `${itemLines.join('\n')}\n`);
writeFileSync(path.join(out, 'item-numbers.txt'), `${itemNumbers.map(([name, id]) => `${id}\t${name}`).join('\n')}\n`);
console.log(`${lines.length} schemas, ${numbers.length} numbers, ${states.length} blocks with their metadata`);
