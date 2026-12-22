// A player that logs in to an offline-mode server and stays, so the server
// loads that player's saved data (and saves it when it stops). Nothing more:
// it answers what the server waits for (keep-alives, pings, the known packs
// of the configuration phase) and ignores everything else.
//
// The protocol number comes from the server jar's version.json (1.13.2 has
// none: 404). Login is the same from 1.13 to 26.x but for the hello packet.
// The configuration phase (1.20.2 on) and play keep-alives use the packet
// ids of the version's own report (`--reports`, packets.json, 1.21 on);
// 1.20.6 predates that report and is given here, as are the play
// keep-alives of 1.16.5, so the bot can stay longer than 30 seconds.
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { deflateSync, inflateRawSync, inflateSync } from 'node:zlib';

import { corpus } from './lib.mjs';

/** The UUID an offline-mode server gives a name: version 3 of "OfflinePlayer:<name>". */
export function offlineUuid(name) {
  const b = createHash('md5').update(`OfflinePlayer:${name}`).digest();
  b[6] = (b[6] & 0x0f) | 0x30;
  b[8] = (b[8] & 0x3f) | 0x80;
  const h = b.toString('hex');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}

/** One file of a zip, such as a jar's version.json, from its central directory; null if absent. */
function zipEntry(file, name) {
  const zip = readFileSync(file);
  const end = zip.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  if (end < 0) throw new Error(`${file} is not a zip`);
  let at = zip.readUInt32LE(end + 16);
  for (let i = zip.readUInt16LE(end + 10); i > 0; i -= 1) {
    const method = zip.readUInt16LE(at + 10);
    const size = zip.readUInt32LE(at + 20);
    const nameLength = zip.readUInt16LE(at + 28);
    const skip = nameLength + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32);
    const local = zip.readUInt32LE(at + 42);
    if (zip.toString('utf8', at + 46, at + 46 + nameLength) === name) {
      const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
      const data = zip.subarray(start, start + size);
      return method === 8 ? inflateRawSync(data) : data;
    }
    at += 46 + skip;
  }
  return null;
}

/** The server's protocol number: version.json in its jar, 404 for 1.13.2, which has none. */
export function protocolOf(version) {
  const json = zipEntry(path.join(corpus, 'servers', version, 'server.jar'), 'version.json');
  if (!json) {
    if (version === '1.13.2') return 404;
    throw new Error(`the ${version} server names no protocol`);
  }
  return JSON.parse(json.toString('utf8')).protocol_version;
}

/** 1.20.5 and 1.20.6: no packets report; ids from the protocol of 766. */
const IDS_766 = {
  configuration: { clientbound: { finish_configuration: 3, keep_alive: 4, ping: 5, select_known_packs: 14 }, serverbound: { finish_configuration: 3, keep_alive: 4, pong: 5, select_known_packs: 7 } },
  play: { clientbound: { keep_alive: 0x26 }, serverbound: { keep_alive: 0x18 } },
};

/**
 * Play keep-alives of versions before 1.20.2, which has no configuration
 * phase or packets report, by protocol: without an answer the server drops
 * the player after 30 seconds. 754 is 1.16.5.
 */
const PLAY_KEEP_ALIVE = { 754: { clientbound: 0x1f, serverbound: 0x10 } };

/**
 * The packet ids the bot needs, by phase and direction, from the version's
 * packets report, made once with the server's data generator and kept in
 * the corpus. `java` runs the server.
 */
export function packetIds(version, java) {
  const dir = path.join(corpus, 'reports', version);
  const file = path.join(dir, 'reports', 'packets.json');
  if (!existsSync(file)) {
    mkdirSync(dir, { recursive: true });
    const jar = path.join(corpus, 'servers', version, 'server.jar');
    execFileSync(java, ['-DbundlerMainClass=net.minecraft.data.Main', '-jar', jar, '--reports', '--output', dir], { cwd: dir, stdio: 'ignore' });
  }
  if (!existsSync(file)) return IDS_766;
  const report = JSON.parse(readFileSync(file, 'utf8'));
  const pick = (phase, direction) =>
    Object.fromEntries(Object.entries(report[phase]?.[direction] ?? {}).map(([k, v]) => [k.replace(/^minecraft:/, ''), v.protocol_id]));
  return {
    configuration: { clientbound: pick('configuration', 'clientbound'), serverbound: pick('configuration', 'serverbound') },
    play: { clientbound: pick('play', 'clientbound'), serverbound: pick('play', 'serverbound') },
  };
}

const varint = (n) => {
  const out = [];
  let v = n >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v) b |= 0x80;
    out.push(b);
  } while (v);
  return Buffer.from(out);
};

function readVarint(buf, at) {
  let n = 0;
  for (let i = 0; i < 5; i += 1) {
    if (at + i >= buf.length) return null;
    const b = buf[at + i];
    n |= (b & 0x7f) << (7 * i);
    if (!(b & 0x80)) return { value: n, size: i + 1 };
  }
  throw new Error('varint too long');
}

const string = (s) => {
  const b = Buffer.from(s, 'utf8');
  return Buffer.concat([varint(b.length), b]);
};
const uuidBytes = (u) => Buffer.from(u.replace(/-/g, ''), 'hex');

/**
 * Logs `name` in to the server on `port`. `ids` is null before 1.20.2
 * (protocol 764), which has no configuration phase. Resolves once the player is in
 * play with { close(), uuid, use() }, use() using what the player holds (since
 * 1.21); rejects if the server disconnects it first.
 * `log` gets a line for each step, `seen` the bytes of each packet in play
 * after its id.
 */
export function joinServer({ port, protocol, ids, name = 'Cubit', log = () => {}, seen = () => {} }) {
  const uuid = offlineUuid(name);
  return new Promise((resolve, reject) => {
    const socket = net.connect(port, '127.0.0.1');
    let threshold = -1;
    let state = 'login';
    let pending = Buffer.alloc(0);
    let settled = false;
    const fail = (e) => {
      if (!settled) {
        settled = true;
        reject(e);
      }
      socket.destroy();
    };
    const send = (id, payload = Buffer.alloc(0)) => {
      const body = Buffer.concat([varint(id), payload]);
      let frame;
      if (threshold >= 0) {
        const inner = body.length >= threshold ? Buffer.concat([varint(body.length), deflateSync(body)]) : Buffer.concat([varint(0), body]);
        frame = Buffer.concat([varint(inner.length), inner]);
      } else {
        frame = Buffer.concat([varint(body.length), body]);
      }
      socket.write(frame);
    };
    const toPlay = () => {
      state = 'play';
      log('in play');
      if (!settled) {
        settled = true;
        // The main hand, the first such action, looking straight ahead.
        const use = () => send(ids.play.serverbound.use_item, Buffer.concat([varint(0), varint(1), Buffer.alloc(8)]));
        resolve({ uuid, close: () => socket.end(), use });
      }
    };
    const onPacket = (id, data) => {
      if (state === 'login') {
        if (id === 0x00) return fail(new Error(`disconnected at login: ${data.toString('utf8', 1).slice(0, 200)}`));
        if (id === 0x03) {
          threshold = readVarint(data, 0).value;
          return;
        }
        if (id === 0x04) {
          // A plugin's question: answer that it is not understood.
          send(0x02, Buffer.concat([varint(readVarint(data, 0).value), Buffer.from([0])]));
          return;
        }
        if (id === 0x02) {
          log('logged in');
          if (protocol >= 764) {
            send(0x03);
            state = 'configuration';
          } else toPlay();
        }
        return;
      }
      if (state === 'play') seen(data);
      // Before 1.20.2 there is no table: keep-alives where the protocol is known, else nothing, which a stay under 30 seconds needs not.
      if (!ids) {
        const k = PLAY_KEEP_ALIVE[protocol];
        if (k && id === k.clientbound) send(k.serverbound, data);
        return;
      }
      const table = ids[state === 'configuration' ? 'configuration' : 'play'];
      const cb = table.clientbound;
      const sb = table.serverbound;
      if (id === cb.keep_alive && sb.keep_alive !== undefined) send(sb.keep_alive, data);
      else if (id === cb.ping && sb.pong !== undefined) send(sb.pong, data);
      else if (state === 'configuration') {
        if (id === cb.select_known_packs) send(sb.select_known_packs, varint(0));
        else if (id === cb.code_of_conduct && sb.accept_code_of_conduct !== undefined) send(sb.accept_code_of_conduct);
        else if (id === cb.finish_configuration) {
          send(sb.finish_configuration);
          toPlay();
        } else if (id === cb.disconnect) fail(new Error('disconnected while configuring'));
      }
    };
    socket.on('data', (chunk) => {
      pending = Buffer.concat([pending, chunk]);
      try {
        for (;;) {
          const len = readVarint(pending, 0);
          if (!len || pending.length < len.size + len.value) break;
          let body = pending.subarray(len.size, len.size + len.value);
          pending = pending.subarray(len.size + len.value);
          if (threshold >= 0) {
            const inner = readVarint(body, 0);
            body = inner.value === 0 ? body.subarray(inner.size) : inflateSync(body.subarray(inner.size));
          }
          const id = readVarint(body, 0);
          onPacket(id.value, body.subarray(id.size));
        }
      } catch (e) {
        fail(e);
      }
    });
    socket.on('error', fail);
    socket.on('close', () => fail(new Error(`connection closed in ${state}`)));
    socket.on('connect', () => {
      send(0x00, Buffer.concat([varint(protocol), string('127.0.0.1'), Buffer.from([port >> 8, port & 0xff]), varint(2)]));
      let hello;
      if (protocol < 759) hello = string(name);
      else if (protocol === 759) hello = Buffer.concat([string(name), Buffer.from([0])]);
      else if (protocol === 760) hello = Buffer.concat([string(name), Buffer.from([0, 1]), uuidBytes(uuid)]);
      else if (protocol < 764) hello = Buffer.concat([string(name), Buffer.from([1]), uuidBytes(uuid)]);
      else hello = Buffer.concat([string(name), uuidBytes(uuid)]);
      send(0x00, hello);
    });
  });
}
