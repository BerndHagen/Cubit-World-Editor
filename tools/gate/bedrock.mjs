// What the Bedrock gates share: the Bedrock Dedicated Server of the corpus
// set up in a scratch folder of its own, and a server run that takes
// commands and waits for what it says.
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawn } from 'node:child_process';
import { copyFileSync, existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { corpus } from './lib.mjs';

/** The newest Bedrock server in the corpus, or the one named. */
export function serverVersion(named) {
  const servers = path.join(corpus, 'bedrock', 'servers');
  const version = named ?? (existsSync(servers) ? readdirSync(servers).sort().at(-1) : undefined);
  if (!version) throw new Error(`No Bedrock server in ${servers}`);
  return version;
}

/**
 * A fresh scratch folder `<out>/<name>-<version>` with the server and the
 * world "gate"; returns the folder and the world's.
 */
export function prepare(out, name, version) {
  const servers = path.join(corpus, 'bedrock', 'servers');
  const dir = path.join(out, `${name}-${version}`);
  rmSync(dir, { recursive: true, force: true });
  const link = (from, to) => {
    mkdirSync(to, { recursive: true });
    for (const e of readdirSync(from, { withFileTypes: true })) {
      if (e.name === 'bds.zip' || e.name === 'bds.zip.sha256' || e.name === 'worlds') continue;
      const a = path.join(from, e.name);
      const b = path.join(to, e.name);
      if (e.isDirectory()) link(a, b);
      // Large files the server only reads are linked; everything else is copied, so a file the server rewrites never changes the corpus.
      else if (statSync(a).size > 1024 * 1024) linkSync(a, b);
      else copyFileSync(a, b);
    }
  };
  link(path.join(servers, version), dir);
  const props = path.join(dir, 'server.properties');
  // Nobody joins: the allow list stays on and empty (the server refuses an allow list without Xbox sign-in, so
  // online mode stays on), the server is not shown on the LAN, and its signaling binds to localhost. Bedrock has no
  // setting to bind its game port to localhost only.
  const set = {
    'level-name': 'gate',
    'level-seed': '12345',
    'server-port': '19232',
    'server-portv6': '19233',
    'allow-list': 'true',
    'online-mode': 'true',
    'enable-lan-visibility': 'false',
    'server-ip': '127.0.0.1',
    'content-log-file-enabled': 'false',
  };
  writeFileSync(
    props,
    readFileSync(props, 'utf8')
      .split(/\r?\n/)
      .map((l) => {
        const k = l.replace(/^#\s*/, '').split('=')[0];
        return k in set && l.includes('=') ? `${k}=${set[k]}` : l;
      })
      .join('\n'),
  );
  return { dir, world: path.join(dir, 'worlds', 'gate') };
}

/** Starts the server in `dir`; `send` types a command, `until` waits for a line, `stop` stops it and waits. */
export function server(dir) {
  const p = spawn(path.join(dir, process.platform === 'win32' ? 'bedrock_server.exe' : 'bedrock_server'), [], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
  let log = '';
  const waiters = [];
  const feed = (d) => {
    log += d;
    for (const w of [...waiters]) if (w.re.test(log.slice(w.from))) (waiters.splice(waiters.indexOf(w), 1), w.resolve());
  };
  p.stdout.on('data', feed);
  p.stderr.on('data', feed);
  let gone = null;
  const exited = new Promise((r) =>
    p.once('exit', (code) => {
      gone = code;
      for (const w of waiters.splice(0)) w.reject(new Error(`the server exited (${code}) before it said ${w.re}; it said:\n${log.slice(-2000)}`));
      r();
    }),
  );
  return {
    get log() {
      return log;
    },
    send: (c) => p.stdin.write(`${c}\n`),
    /**
     * Types a command and waits for the server's answer to it: the first
     * line it logs after it. Sent one at a time, as the server drops the
     * answers of commands typed faster than it runs them.
     */
    async command(c, ms = 15000) {
      const from = log.length;
      p.stdin.write(`${c}\n`);
      await this.until(/\] .*\S.*\r?\n/, ms, from);
      return /\] (.*\S)/.exec(log.slice(from))[1];
    },
    until: (re, ms = 120000, from = 0) =>
      new Promise((resolve, reject) => {
        if (re.test(log.slice(from))) return resolve();
        if (gone !== null) return reject(new Error(`the server exited (${gone}) before it said ${re}`));
        const timer = setTimeout(() => {
          waiters.splice(waiters.indexOf(w), 1);
          reject(new Error(`the server did not say ${re} in ${ms / 1000} s; it said:\n${log.slice(-2000)}`));
        }, ms);
        const done = (f) => (v) => (clearTimeout(timer), f(v));
        const w = { re, from, resolve: done(resolve), reject: done(reject) };
        waiters.push(w);
      }),
    stop: async () => {
      p.stdin.write('stop\n');
      const t = setTimeout(() => p.kill(), 60000);
      await exited;
      clearTimeout(t);
    },
  };
}

