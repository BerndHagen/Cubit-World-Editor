// Script language gate: Cubit's interpreter (`cubit-script`) against Node.js.
//
// The same scripts are run by both, and what they print must be the same
// line by line, but for the few programs that grow beyond what Cubit lets a
// script take: one script for each part of the language, and random
// programs (expressions over every operator and kind of value, loops with
// break and continue, closures, destructuring, try with finally, switch,
// lists and texts through their methods). Numbers are shown so that -0 and
// NaN are told apart. A script that throws must throw in both.
//
// With --negative Cubit's output is compared with that of the next script,
// and must differ.
//
//   node tools/gate/script.mjs [--programs <count>] [--seed <n>] [--negative] [--keep]
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const args = process.argv.slice(2);
const option = (name, otherwise) => (args.includes(name) ? Number(args[args.indexOf(name) + 1]) : otherwise);
const negative = args.includes('--negative');
const root = resolve(import.meta.dirname, '../..');

// Shown by the script itself, so that both show things the same way.
const PRELUDE = `function show(v, deep) {
  deep = deep || 0;
  if (typeof v === 'number') return v === 0 && 1 / v < 0 ? '-0' : String(v);
  if (typeof v === 'string') return JSON.stringify(v);
  if (typeof v === 'function') return 'function';
  if (Array.isArray(v)) return deep > 5 ? '[...]' : '[' + v.map((x) => show(x, deep + 1)).join(', ') + ']';
  if (v === null || typeof v !== 'object') return String(v);
  if (v.message !== undefined && v.name !== undefined) return 'an error';
  return deep > 5 ? '{...}' : '{' + Object.keys(v).map((k) => k + ': ' + show(v[k], deep + 1)).join(', ') + '}';
}
function out(...all) { print(all.map((v) => show(v)).join(' | ')); }
function near(n) { return Number.isFinite(n) && n !== 0 ? Number(n.toFixed(9)) : n; }
function fails(f) { try { f(); return 'no error'; } catch (e) { return 'an error'; } }
`;

const CASES = {
  numbers: `
    out(0.1 + 0.2, 1 / 3, 1e21, 1e-7, 123456789012345680000, 1.5e300, 5e-324, -0, 0 * -1, 100, 1e20, 0.000001);
    out(0xff, 0b101, 0o17, 1_000_000, .5, 5., 1e3, 2 ** 10, 2 ** -1, (-8) ** (1 / 3), 7 % 3, -7 % 3, 7 % -3, 5.5 % 2);
    out(1 / 0, -1 / 0, 0 / 0, NaN === NaN, Infinity > 1e308, 2 ** 3 ** 2);
    out(5 & 3, 5 | 3, 5 ^ 3, ~5, 1 << 31, 1 << 32, -1 >>> 0, -1 >> 1, -9 >>> 28, 2 ** 32 | 0, 2 ** 31 | 0, 1e20 | 0, NaN | 0);
    out(Number(''), Number(' 12 '), Number('1x'), Number('0x1F'), Number(null), Number(undefined), Number(true), Number([5]), Number([]), Number({}), Number('-5'), Number('-0x5'), Number('.5'), Number('5.'), Number('1e3'), Number('Infinity'), Number('inf'), Number('1_0'));
    out(+'3', -'3', +[], +{}, '5' * '2', '5' - 2, '5' + 2, 5 + '2', 5 + null, 5 + undefined, true + true, [] + [], [] + {}, 1 + [2, 3]);
    let n = 5; out(n++, n, ++n, n--, --n); n += 3; n -= 1; n *= 4; n /= 2; n %= 9; n **= 2; n <<= 2; n >>= 1; n >>>= 1; n |= 8; n &= 12; n ^= 5; out(n);
  `,
  number_texts: `
    for (const n of [0, 1, -1.5, 0.5, 1.005, 2.5, 1234.5678, 1e-10, 123456789.987654321, -0.0000001, 1e20, 1e21, 1.45, 8.345, -2.345, 0.05, 10.235])
      out(n.toFixed(), n.toFixed(1), n.toFixed(2), n.toFixed(5));
    for (const n of [0, 255, -255, 0.5, 3.75, 1e9, 123456.789, 0.1, 1 / 3, -7.3]) out(n.toString(2), n.toString(16), n.toString(36), n.toString(10), n.toString());
    out(parseInt('42px'), parseInt('0x1f'), parseInt('z', 36), parseInt('101', 2), parseInt(''), parseInt('-12.9'), parseInt('9', 8), parseInt('0x1f', 10), parseInt(' 7'), parseInt('12', 1), parseInt('12', 0), parseInt(null), parseInt(5.9), parseInt('999999999999821655123'), parseInt('ffffffffffffffffff', 16), Number('0xfffffffffffff7ff'), 0xfffffffffffff7ff, parseInt('zzzzzzzzzzzz', 36));
    out(parseFloat('3.14abc'), parseFloat('.5.5'), parseFloat('-1e3x'), parseFloat('1e'), parseFloat('abc'), parseFloat('-Infinity'), parseFloat('+2'), parseFloat('5.'), parseFloat('.'), parseFloat('-.5'));
    out(Number.isInteger(5), Number.isInteger(5.5), Number.isInteger('5'), Number.isSafeInteger(2 ** 53), Number.isSafeInteger(2 ** 53 - 1), isNaN('x'), Number.isNaN('x'), isFinite('5'), Number.isFinite('5'));
    out(Number.EPSILON, Number.MAX_VALUE, Number.MIN_VALUE, Number.MAX_SAFE_INTEGER, Number.MIN_SAFE_INTEGER);
    out(fails(() => (5).toFixed(101)), fails(() => (5).toString(1)));
  `,
  math: `
    for (const n of [0, -0, 0.5, -0.5, 1.5, -1.5, 2.5, -2.5, 0.49999999999999994, 7.9, -7.9, NaN, Infinity, -Infinity, 4503599627370495.5])
      out(Math.abs(n), Math.floor(n), Math.ceil(n), Math.round(n), Math.trunc(n), Math.sign(n));
    out(Math.max(), Math.min(), Math.max(1, 3, 2), Math.min(1, NaN), Math.max(-0, 0), Math.min(0, -0), Math.max('5', 2), Math.max(...[4, 9, 2]), Math.max(null, -1));
    for (const n of [0, 0.3, 1, 2, 10, -0.7]) out(near(Math.sin(n)), near(Math.cos(n)), near(Math.tan(n)), near(Math.atan(n)), near(Math.exp(n)), near(Math.log(n)), near(Math.log2(n)), near(Math.log10(n)), near(Math.sqrt(n)), near(Math.cbrt(n)), near(Math.asin(n)), near(Math.acos(n)), near(Math.sinh(n)), near(Math.cosh(n)), near(Math.tanh(n)));
    out(near(Math.atan2(1, -1)), Math.atan2(0, -0) > 3, Math.pow(2, 10), Math.pow(1, Infinity), Math.pow(0, 0), Math.pow(NaN, 0), Math.pow(-2, 0.5), Math.hypot(3, 4), Math.hypot(), Math.hypot(NaN, 1), Math.hypot(Infinity, NaN), near(Math.PI), near(Math.E), near(Math.SQRT2), near(Math.LN2));
    const r = Math.random(); out(r >= 0 && r < 1);
    out(fails(() => { Math.PI = 3; }));
  `,
  equality: `
    const all = [0, -0, 1, '', '0', '1', 'a', null, undefined, true, false, NaN, [], [1], {}];
    for (const a of all) out(all.map((b) => (a == b ? 1 : 0) + (a === b ? 2 : 0) + (a < b ? 4 : 0) + (a <= b ? 8 : 0) + (a > b ? 16 : 0) + (a >= b ? 32 : 0)).join(' '));
    for (const a of all) out(!a, typeof a, !!a, a ? 'y' : 'n', String(a), '' + a, Boolean(a));
    out(typeof out, typeof Math, 'b' > 'a', 'B' > 'a', '10' < '9', 10 < '9', 'abc' < 'abcd');
    const same = {}; out(same === same, same == {}, [1] == 1, '1,2' == [1, 2]);
  `,
  logical: `
    out(0 || 'x', 0 ?? 'x', null ?? 'x', undefined ?? null ?? 3, 1 && 2, 0 && 2, '' || null, (null || undefined) ?? 'z');
    let a = 0, b = null, c = 5; a ||= 7; b ??= 8; c &&= 9; out(a, b, c); a ||= 1; b ??= 2; c &&= 0; out(a, b, c);
    const o = { n: 1, deep: { f: () => 'called', list: [1, 2] } };
    out(o?.n, o?.missing?.more.still, o.deep?.f(), o.missing?.(), o.deep.list?.[1], o.gone?.[0].x, null?.x, o.deep.g?.(1));
    let count = 0; const tick = () => { count++; return null; }; tick()?.x[count++]; out(count); out((1, 2, 3), void 5);
    true || tick(); false && tick(); 1 ?? tick(); out(count);
  `,
  texts: `
    const t = 'Oak Planks, oak_log'; out(t.length, t[0], t[99], t.at(-1), t.charAt(2), t.charAt(99), t.charCodeAt(0), t.charCodeAt(99), t.codePointAt(1));
    out(t.slice(4), t.slice(-3), t.slice(4, -4), t.slice(5, 2), t.substring(5, 2), t.substring(-3, 3), t.substring(4), t.slice(NaN, 3));
    out(t.indexOf('oak'), t.indexOf('zz'), t.indexOf('a', 2), t.lastIndexOf('a'), t.includes('Plank'), t.includes('Oak', 1), t.startsWith('Oak'), t.startsWith('Planks', 4), t.endsWith('log'), t.endsWith('Oak', 3));
    out(t.split(' '), t.split(''), t.split(), t.split(', ', 1), ''.split(','), ''.split(''), 'a,,b'.split(','), 'abc'.split('abc'));
    out(t.replace('a', '[$&]'), t.replaceAll('a', (m, i) => m + i), 'aaa'.replace('a', '$$'), 'abc'.replaceAll('', '-'), 'x'.replace('y', 'z'), 'abab'.replaceAll('ab', 'ba'));
    out(t.toUpperCase(), t.toLowerCase(), '  x '.trim(), '  x '.trimStart(), '  x '.trimEnd(), 'ab'.repeat(3), 'ab'.repeat(0), '5'.padStart(3, '0'), '5'.padEnd(4, 'ab'), '12345'.padStart(3), 'x'.padStart(3));
    out('a' + 1 + 2, 1 + 2 + 'a', \`x\${1 + 1}y\${\`in\${'ner'}\`}\`, 'it\\'s', "q\\"q", 'tab\\tnew\\nline', '\\u0041\\x42\\u{43}', 'a\\
b', 'é'.length, '😀'.length, [...'a😀b'].length, '😀'.codePointAt(0), 'a'.concat('b', 1, null));
    out(String.fromCharCode(72, 105), 'b'.localeCompare('a'), 'a'.localeCompare('b'), 'a'.localeCompare('a'), fails(() => 'x'.repeat(-1)), fails(() => null.length), fails(() => 'x'.nothing()));
    for (const c of 'ab') out(c); for (const i in 'ab') out(i); out('b' in { b: 1 }, 'abc'['1']);
  `,
  lists: `
    const l = [5, 1, 10, 2]; out(l.length, l[0], l[9], l.at(-1), l.at(9), l.indexOf(10), l.indexOf('5'), l.includes(2), [NaN].includes(NaN), [NaN].indexOf(NaN), l.lastIndexOf(2));
    out(l.push(7, 8), l.pop(), l.shift(), l.unshift(0, 3), l); out([].pop(), [].shift());
    out([...l].sort(), [...l].sort((a, b) => a - b), [...l].sort((a, b) => b - a), ['b', undefined, 'a', 'C'].sort(), [3, 20, 100].sort(), [...l].reverse());
    out(l.slice(1, 3), l.slice(-2), l.slice(2, 1), l.slice(), l.concat([1], 2, [[3]]), l.join('-'), l.join(), [null, undefined, 1].join(), [1, [2, [3]]].join(';'), String([1, [2, 3]]));
    const s = [1, 2, 3, 4, 5]; out(s.splice(1, 2), s, s.splice(1, 0, 'a', 'b'), s, s.splice(-1), s, s.splice(1), s, s.splice(0, -1), s);
    out(l.map((x) => x * 2), l.map((x, i) => i), l.filter((x) => x > 2), l.reduce((a, b) => a + b), l.reduce((a, b) => a + b, ''), l.reduceRight((a, b) => a + '-' + b), fails(() => [].reduce((a) => a)), [].reduce((a) => a, 'empty'));
    out(l.some((x) => x > 5), l.every((x) => x > 5), [].some(() => true), [].every(() => false), l.find((x) => x > 2), l.find(() => false), l.findIndex((x) => x === 10), l.findIndex(() => false), l.findLast((x) => x < 10), l.findLastIndex((x) => x < 10));
    out([1, [2, [3, [4]]]].flat(), [1, [2, [3, [4]]]].flat(2), [1, [2, [3, [4]]]].flat(Infinity), [1, 2].flatMap((x) => [x, [x * 2]]), [1, [2]].flat(0));
    out(new Array(3).fill(0), Array.from({ length: 3 }, (_, i) => i * i), Array.from('abc'), Array.from(new Set([1, 1, 2])), Array.of(7, 8), new Array(1, 2), [1, 2, 3, 4].fill(9, 1, -1), Array.isArray([]), Array.isArray({ length: 1 }));
    const grow = []; grow[2] = 'x'; out(grow.length, grow[2]); grow.length = 1; out(grow.length); grow.length = 0; out(grow);
    let seen = []; l.forEach((x, i, all) => seen.push(x + i + all.length)); out(seen); for (const i in l) seen.push(i); out(seen.length);
    out([...l.keys()], [...l.entries()], [...l.values()], ...[1, 2], [...[], ...'hi', ...new Map([[1, 2]])], [1, 2, 3,].length, fails(() => new Array(-1)), l['1'], l.x);
    const while_going = [1, 2, 3]; const got = []; for (const x of while_going) { got.push(x); if (x < 3 && while_going.length < 6) while_going.push(x + 10); } out(got);
    const people = [{ n: 'a', k: 2 }, { n: 'b', k: 1 }, { n: 'c', k: 2 }, { n: 'd', k: 1 }]; out(people.sort((a, b) => a.k - b.k).map((p) => p.n).join(''));
  `,
  objects: `
    const key = 'z'; const a = 1; const o = { a, b: 2, 'c d': 3, [key + 1]: 4, 5: 'five', f() { return this.b; }, g: function () { return this.a; }, 1: 'one' };
    out(o, o.f(), o.g(), o['c d'], o.z1, o[5], o['5'], o.none, Object.keys(o), Object.values(o).length, Object.entries({ x: 1, y: [2] }));
    o.b = 20; o['new'] = 1; delete o['c d']; out(o.b, 'a' in o, 'c d' in o, delete o.none, Object.keys(o), o.hasOwnProperty('a'));
    out({ ...o, a: 9, ...null, ...[7, 8] }.a, { ...[7, 8] }, Object.assign({ q: 1 }, { r: 2 }, null, { q: 3 }), Object.fromEntries([['k', 1], ['l', 2]]), Object.fromEntries(new Map([['m', 1]])));
    const ice = Object.freeze({ x: 1 }); out(fails(() => { ice.x = 2; }), fails(() => { delete ice.x; }), ice.x);
    let order = []; for (const k in { b: 1, 2: 1, a: 1, 1: 1 }) order.push(k); out(order); const deep = { l: { m: { n: 1 } } }; deep.l.m.n += 5; deep.l['m'].n++; out(deep);
    const alias = deep; alias.x = 1; out(deep.x, String({}), {} + '', [{}] + ''); const many = {}; for (let i = 0; i < 50; i++) many['k' + i] = i; for (let i = 0; i < 50; i += 2) delete many['k' + i]; many.k0 = 'back'; out(Object.keys(many).join(), many.k49, many.k2);
  `,
  destructuring: `
    const [a, , b = 5, ...rest] = [1, 2, undefined, 4, 5]; out(a, b, rest); const { x, y: { z = 3, ...more }, w: renamed = 'd', ...others } = { x: 1, y: { p: 1, q: 2 }, o1: 1, o2: 2 }; out(x, z, more, renamed, others);
    let p = 1, q = 2; [p, q] = [q, p]; out(p, q); const o = {}; [o.a, o['b']] = [1, 2]; ({ m: o.c, n: [o.d] = [9] } = { m: 3 }); out(o);
    const f = ({ a = 1, b } = {}, [c, d = c] = [7], ...e) => [a, b, c, d, e]; out(f(), f({ b: 2 }, [3], 4, 5), f({ a: null }));
    for (const [k, v] of Object.entries({ a: 1, b: 2 })) out(k, v); for (const { n, l: [first] } of [{ n: 1, l: [2] }]) out(n, first); const [c1, c2] = 'hi'; out(c1, c2); const [m1] = new Map([['k', 'v']]); out(m1);
    out(fails(() => { const { a } = null; }), fails(() => { const [a] = 5; }), fails(() => { const [a] = {}; })); const { length } = 'four'; out(length); const { ['a' + 1]: comp } = { a1: 'yes' }; out(comp);
  `,
  functions: `
    function add(a, b = a + 1) { return a + b; } out(add(1), add(1, 1), add(1, undefined), add(1, null), add.name, add.length, before(2)); function before(n) { return n * 2; }
    const fact = function me(n) { return n < 2 ? 1 : n * me(n - 1); }; out(fact(10)); const sum = (...n) => n.reduce((a, b) => a + b, 0); out(sum(1, 2, 3), sum());
    const counter = () => { let c = 0; return { up: () => ++c, get: () => c }; }; const c1 = counter(), c2 = counter(); c1.up(); c1.up(); c2.up(); out(c1.get(), c2.get());
    const fs = []; for (let i = 0; i < 3; i++) fs.push(() => i); out(fs.map((f) => f())); const vs = []; for (var v = 0; v < 3; v++) vs.push(() => v); out(vs.map((f) => f())); const os = []; for (const k of [7, 8]) os.push(() => k); out(os.map((f) => f()));
    const steps = []; for (let i = 0; i < 4; i++) { steps.push(() => i); i++; } out(steps.map((f) => f())); const ws = []; let w = 0; while (w < 3) { const held = w * 10; ws.push(() => held); w++; } out(ws.map((f) => f()));
    const o = { n: 5, arrow() { return [1, 2].map((x) => x * this.n); }, plain() { return (function () { return this; })(); } }; out(o.arrow(), o.plain()); const m = o.arrow; out(fails(() => m()));
    out(add.call(null, 4, 5), add.apply(null, [6, 7]), (() => ({ a: 1 }))(), ((a) => a)(...[3, 4]), (function () { return arguments_free; var arguments_free = 1; })());
    const compose = (...f) => (x) => f.reduceRight((v, g) => g(v), x); out(compose((x) => x + 1, (x) => x * 2)(5)); const fib = (n) => (n < 2 ? n : fib(n - 1) + fib(n - 2)); out(fib(18)); out(typeof hoisted); { function hoisted() {} } out(fails(() => { tooSoon; let tooSoon = 1; }), fails(() => { const k = 1; k2 = k; let k2; }));
    let late = () => lateValue; let lateValue = 3; out(late()); const isEven = (n) => n === 0 || isOdd(n - 1), isOdd = (n) => n !== 0 && isEven(n - 1); out(isEven(10)); out(fails(() => { const deep = () => deep(); deep(); }));
    function swap(a) { a = 5; return a; } let kept = 1; swap(kept); out(kept); const param = (a, f = () => a) => { a = 9; return f(); }; out(param(1));
  `,
  flow: `
    for (let i = 0, j = 10; i < j; i += 3, j--) out(i, j); let n = 0; do { n++; if (n === 2) continue; if (n > 4) break; out(n); } while (n < 10); while (true) { if (++n > 8) break; } out(n);
    outer: for (let i = 0; i < 4; i++) { for (let j = 0; j < 4; j++) { if (j === 2) continue outer; if (i === 2) break outer; out(i, j); } } block: { out('in'); if (n) break block; out('never'); }
    const s = (v) => { const r = []; switch (v) { case 1: r.push('one'); case 2: r.push('two'); break; default: r.push('other'); case 3: r.push('three'); break; case 'x': { const y = 1; return 'x' + y; } } return r; }; out(s(1), s(2), s(3), s(4), s('x'), s('1'));
    const t = (f) => { const r = []; try { r.push('try'); f(); r.push('after'); return r; } catch (e) { r.push(e.message ?? e); return r; } finally { r.push('finally'); } }; out(t(() => 1), t(() => { throw new Error('bad'); }), t(() => { throw 'text'; }), t(() => null.x).length);
    const over = () => { try { return 1; } finally { return 2; } }; out(over()); const loop = () => { for (const i of [1, 2, 3]) { try { if (i === 2) continue; if (i === 3) return 'r' + i; } finally { out('f' + i); } } }; out(loop()); try { try { throw new TypeError('in'); } finally { out('inner'); } } catch ({ name, message }) { out(name, message); } try { throw 1; } catch { out('bare'); }
    const e = new Error('m'); out(e.message, e.name, String(e), new RangeError('r').name, String(new Error())); if (0) out('a'); else if ('') out('b'); else out('c'); for (;;) { break; } for (const x of []) out(x); ;;; { } let i = 5; while (i --> 3) out(i);
    var twice = 1; var twice; out(twice); { let twice = 2; out(twice); } out(twice); const nested = () => { try { throw new Error('a'); } catch (e) { try { throw new Error('b'); } catch (e) { out(e.message); } return e.message; } }; out(nested()); for (var q of [1, 2]); out(q); switch (3) { } out(fails(() => { throw undefined; }));
  `,
  tables: `
    const m = new Map([['a', 1], ['b', 2]]); m.set('c', 3).set('a', 9); out(m.size, m.get('a'), m.get('z'), m.has('b'), m.delete('b'), m.delete('b'), [...m], [...m.keys()], [...m.values()], [...m.entries()]);
    const s = new Set([3, 1, 3, 2]); s.add(1).add(4); out(s.size, [...s], s.has(3), s.delete(3), [...s], [...s.entries()]); m.forEach((v, k) => out(k, v)); s.forEach((v, k) => out(k, v)); const o = {}, l = []; const k = new Map([[o, 'o'], [l, 'l'], [NaN, 'n'], [0, 'z'], ['0', 't'], [null, 'nl'], [undefined, 'u'], [true, 'tr']]);
    out(k.get(o), k.get({}), k.get(l), k.get(NaN), k.get(-0), k.get('0'), k.get(null), k.get(), k.get(true), k.get('true')); for (const [key, v] of m) { out(key, v); if (m.size < 5) m.set('n' + m.size, 0); } for (const v of s) { s.delete(v); if (v < 10) s.add(v + 9); } out([...s]); m.clear(); out(m.size, [...m]); m.set(1, 1); out([...m]); out(String(new Map()), typeof new Set(), new Map(null).size);
    const tally = new Map(); for (const c of 'mississippi') tally.set(c, (tally.get(c) ?? 0) + 1); out([...tally].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1)));
  `,
  json: `
    const v = { a: [1, 'two', null, undefined, NaN, true, { b: {} }, []], t: 'q"\\\\\\n\\u0001é', u: undefined, f: () => 1, n: -0, e: 1e21 };
    print(JSON.stringify(v)); print(JSON.stringify(v, null, 2)); print(JSON.stringify([], null, 2) + JSON.stringify({}, null, '--') + JSON.stringify([1, [2]], null, '--')); out(JSON.stringify(undefined), JSON.stringify(() => 1), JSON.stringify(null), JSON.stringify('x'));
    out(JSON.parse('{"a": [1, 2.5e1, -3, "x\\\\u0041\\\\n"], "b": {"c": null, "d": false}}'), JSON.parse(' 5 '), JSON.parse('"t"')); for (const bad of ['', '{', '[1,]', "{'a':1}", '01', '1 2', '{"a"}', 'undefined', '+1', '.5', '1.', '"\\n"', 'nul', '-']) out(bad, fails(() => JSON.parse(bad))); out(fails(() => { const l = []; l.push(l); JSON.stringify(l); }));
  `,
  line_ends: `
    let a = 1
    let b = a
    ;[1, 2].forEach((x) => { b += x })
    out(a, b)
    const f = () => {
      return
      5
    }
    out(f())
    a
    ++b
    out(a, b)
    const long = a
      + b
      * 2
    out(long) /* a comment
      over lines */ out('after it')
    // a last one
    const chain = [3, 1, 2]
      .map((x) => x + 1)
      .filter((x) => x > 2)
    out(chain); if (a) out('yes')
    else out('no')
    do a++; while (a < 5) out(a)
  `,
  precedence: `
    out(1 + 2 * 3, (1 + 2) * 3, 1 < 2 === true, !1 + 1, -2 ** 2 === undefined ? 0 : 1 || 0 && 0);
    out(1 + 1 + '1' + 1 + 1, 5 - 3 - 1, 100 / 10 / 2, 1 << 2 + 1, 1 | 2 & 3 ^ 1, 3 > 2 > 1, true ? false ? 1 : 2 : 3, typeof 1 + 1, - -1, !!'x', typeof typeof 1, 4 + +'3', 5 - -5);
  `.replace('-2 ** 2', '(-2) ** 2'),
  wrong: `missing_name + 1;`,
  wrong_const: `const a = 1; a = 2;`,
  wrong_throw: `out(1); throw new Error('the end');`,
  wrong_syntax: `let a = ; out(1);`,
  wrong_twice: `let a = 1; let a = 2;`,
  wrong_return_text: `const f = () => { return 'a' 'b'; };`,
  wrong_break: `if (1) { break; }`,
  wrong_call: `const o = {}; o.go();`,
  wrong_power: `out(-2 ** 2);`,
  wrong_mix: `out(1 ?? 2 || 3);`,
  wrong_paren: `out((1 + 2);`,
  wrong_text: `out('abc);`,
};

// ----- Random programs

function generator(seed) {
  let s = seed >>> 0;
  const next = () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const below = (n) => Math.floor(next() * n);
  const pick = (all) => all[below(all.length)];
  let names = 0;

  const plain = () => pick([
    () => String(below(20)), () => String(below(20)), () => `(-${below(9)})`, () => (next() * 10).toFixed(2), () => pick(['0', '(-0)', 'NaN', 'Infinity', '1e21', '2147483648', '1e-7']),
    () => pick(["''", "'a'", "'ab c'", "'7'", "'-1.5'", "'x,y'"]), () => pick(['true', 'false', 'null', 'undefined']),
  ])();
  const list = (vars, d) => `[${Array.from({ length: below(5) }, () => (next() < 0.1 ? `...${listLike(vars, d - 1)}` : expr(vars, d - 1))).join(', ')}]`;
  const listLike = (vars, d) => pick([
    () => list(vars, d), () => `${list(vars, d)}.map((x, i) => ${expr([...vars, 'x', 'i'], d - 1)})`, () => `${list(vars, d)}.filter((x) => ${expr([...vars, 'x'], d - 1)})`,
    () => `${list(vars, d)}.slice(${plain()}, ${plain()})`, () => `${list(vars, d)}.concat(${expr(vars, d - 1)})`, () => `${list(vars, d)}.reverse()`, () => `${list(vars, d)}.sort()`,
    () => `[3, 1, 2, 11].sort((a, b) => ${pick(['a - b', 'b - a', 'a % 3 - b % 3', '0'])})`, () => `String(${expr(vars, d - 1)}).split(${pick(["''", "','", "'a'"])})`, () => `${list(vars, d)}.flat(${pick(['', '2'])})`,
    () => `Object.keys(${object(vars, d)})`, () => `[...new Set(${list(vars, d)})]`, () => `Object.entries(${object(vars, d)})`,
  ])();
  const object = (vars, d) => `{ ${Array.from({ length: below(4) }, () => pick([() => `${pick(['a', 'b', 'c', '1', "'d e'"])}: ${expr(vars, d - 1)}`, () => `[${plain()}]: ${expr(vars, d - 1)}`, () => `...${next() < 0.5 ? list(vars, d - 1) : '{ a: 1, b: 2 }'}`])()).join(', ')} }`;
  function expr(vars, d) {
    if (d <= 0) return vars.length && next() < 0.6 ? pick(vars) : plain();
    const e = () => expr(vars, d - 1);
    return pick([
      () => plain(), () => (vars.length ? pick(vars) : plain()),
      () => `(${e()} ${pick(['+', '-', '*', '/', '%', '+', '-', '*'])} ${e()})`, () => `(${e()} ${pick(['&', '|', '^', '<<', '>>', '>>>'])} ${e()})`,
      () => `(${e()} ${pick(['<', '>', '<=', '>=', '==', '!=', '===', '!=='])} ${e()})`, () => `(${e()} ${pick(['&&', '||'])} ${e()})`, () => `((${e()}) ?? (${e()}))`,
      () => `(${e()} ? ${e()} : ${e()})`, () => `(${pick(['-', '+', '!', '~', 'typeof ', 'void '])}${e()})`, () => listLike(vars, d - 1), () => `(${object(vars, d - 1)})`,
      () => `${listLike(vars, d - 1)}[${e()}]`, () => `${listLike(vars, d - 1)}.${pick(['length', 'join()', "join('-')", 'at(-1)', 'at(1)', 'pop()', 'shift()'])}`, () => `${listLike(vars, d - 1)}.${pick(['includes', 'indexOf', 'push', 'unshift', 'lastIndexOf'])}(${e()})`,
      () => `${listLike(vars, d - 1)}.${pick(['some', 'every', 'find', 'findIndex', 'findLast'])}((x) => ${expr([...vars, 'x'], d - 2)})`, () => `${listLike(vars, d - 1)}.reduce((a, b) => ${expr([...vars, 'a', 'b'], d - 2)}, ${plain()})`,
      () => `(${object(vars, d - 1)})${pick(['.a', "['b']", '.c?.a', '.a?.[0]', "?.['d e']"])}`, () => `\`\${${e()}}-\${${e()}}\``, () => `String(${e()}).${pick(['length', 'toUpperCase()', 'slice(1)', "indexOf('a')", 'slice(-2)', "replace('a', 'b')", "padStart(4, '.')", 'trim()', 'charAt(1)', "replaceAll('1', '')", 'substring(1, 3)'])}`,
      () => `Math.${pick(['floor', 'round', 'abs', 'ceil', 'trunc', 'sign'])}(${e()})`, () => `Math.${pick(['max', 'min'])}(${e()}, ${e()})`, () => `((x, y = ${e()}) => ${expr([...vars, 'x', 'y'], d - 2)})(${e()})`, () => `Number(${e()})`, () => `parseInt(${e()})`, () => `(([p, q = 1, ...r]) => ${expr([...vars, 'p', 'q', 'r'], d - 2)})(${listLike(vars, d - 1)})`,
      () => `(({ a, b: m = 2, ...r }) => ${expr([...vars, 'a', 'm', 'r'], d - 2)})(${object(vars, d - 1)})`,
    ])();
  }
  function statements(vars, changes, d, loop, inFunction) {
    const own = [...vars];
    const mine = [...changes];
    return Array.from({ length: 1 + below(4) }, () => {
      const e = () => expr(own, 2);
      const inner = (more = [], l = loop) => `{ ${statements([...own, ...more], mine, d - 1, l, inFunction)} }`;
      const simple = [
        () => `out(${e()});`,
        () => { const n = `v${names++}`; const text = `let ${n} = ${e()};`; own.push(n); mine.push(n); return text; },
        () => (mine.length ? `${pick(mine)} ${pick(['=', '+=', '-=', '??=', '||=', '&&=', '*=', '|='])} ${e()};` : `out(${e()});`),
        () => (mine.length ? `out(${pick(['++', '--'])}${pick(mine)}, ${pick(mine)}${pick(['++', '--'])});` : ''),
        () => (mine.length > 1 ? `[${mine[0]}, ${mine[1]}] = [${e()}, ${e()}];` : ''),
      ];
      const deep = [
        () => `if (${e()}) ${inner()} else ${inner()}`,
        () => { const n = `i${names++}`; return `for (let ${n} = 0; ${n} < ${1 + below(4)}; ${n}++) ${inner([n], true)}`; },
        () => { const n = `k${names++}`; return `for (const ${n} of ${listLike(own, 1)}) ${inner([n], true)}`; },
        () => { const n = `k${names++}`; return `for (const ${n} in ${pick([() => object(own, 1), () => list(own, 1)])()}) ${inner([n], true)}`; },
        () => { const n = `e${names++}`; return `try ${inner()} catch (${n}) { out('caught', typeof ${n}); ${statements(own, mine, d - 1, loop, inFunction)} }${next() < 0.5 ? ` finally { out('finally'); ${statements(own, mine, d - 2, false, false)} }` : ''}`; },
        () => `switch (${e()}) { case ${plain()}: out('A'); ${pick(['break;', ''])} default: out('B'); ${pick(['break;', ''])} case ${plain()}: out('C'); }`,
        () => { const n = `f${names++}`; const a = `a${names++}`; const text = `const ${n} = (${a}) => { ${statements([...own, a], [...mine, a], d - 1, false, true)} return ${expr([...own, a], 1)}; }; out(${n}(${e()})); out(${n}(1));`; return text; },
        () => `throw ${pick([() => e(), () => `new Error(String(${e()}))`])()};`,
        () => (loop ? `if (${e()}) ${pick(['break', 'continue'])};` : `out(${e()});`),
        () => (inFunction ? `if (${e()}) return ${e()};` : `out(${e()});`),
      ];
      return pick(d > 0 && next() < 0.55 ? deep : simple)();
    }).join('\n');
  }
  return () => {
    names = 0;
    return `let v_a = ${plain()}, v_b = ${plain()};\n${statements(['v_a', 'v_b'], ['v_a', 'v_b'], 3, false, false)}\nout(v_a, v_b);`;
  };
}

// ----- Both run

function byNode(source) {
  const lines = [];
  const print = (...a) => lines.push(a.join(' '));
  try {
    new Function('print', `'use strict';\n${source}`)(print);
  } catch {
    lines.push('!');
  }
  return lines.join('\n');
}

const folder = mkdtempSync(join(tmpdir(), 'cubit-script-gate-'));
const scripts = new Map(Object.entries(CASES));
const program = generator(option('--seed', 1));
for (let i = 0; i < option('--programs', 4000); i++) scripts.set(`random${String(i).padStart(6, '0')}`, program());
const files = [join(folder, 'scripts'), join(folder, 'said')];
writeFileSync(files[0], [...scripts.values()].map((s) => PRELUDE + s).join('\u0001'));

execFileSync('cargo', ['run', '-q', '--release', '-p', 'cubit-script', '--example', 'script_run', '--', ...files], { cwd: root, stdio: 'inherit' });

const all = readFileSync(files[1], 'utf8').split('\u0001');
const names = [...scripts.keys()];
let failed = 0;
let stopped = 0;
let lines = 0;
let threw = 0;
for (const [i, name] of names.entries()) {
  const said = all[negative ? (i + 1) % names.length : i];
  const cubit = said.trimEnd().split('\n').map((l) => (l.startsWith('!') ? '!' : l));
  // Cubit stops what takes too much, for good; Node.js would be taken down by it.
  if (!negative && /^!.*(of memory it may take|goes on and on)/m.test(said)) {
    stopped++;
    continue;
  }
  const node = byNode(PRELUDE + scripts.get(name)).trimEnd().split('\n');
  lines += node.length;
  threw += node.at(-1) === '!' ? 1 : 0;
  const at = [...Array(Math.max(cubit.length, node.length)).keys()].find((l) => cubit[l] !== node[l]);
  if (at === undefined) continue;
  failed++;
  if (!negative && failed <= 12) {
    console.log(`\n${name}, line ${at + 1} of what it prints\n  Node.js: ${node[at]}\n  Cubit:   ${cubit[at] === '!' ? said.trimEnd().split('\n').at(-1) : cubit[at]}`);
    if (name.startsWith('random') && scripts.get(name).length < 900) console.log(scripts.get(name).replace(/^/gm, '    '));
  }
}
if (args.includes('--keep')) console.log(`The scripts are in ${folder}`);
else rmSync(folder, { recursive: true, force: true });
console.log(`\n${names.length} scripts, ${lines} lines, ${threw} that throw, ${stopped} stopped by Cubit's limits: ${failed} differ`);
const good = negative ? failed > names.length * 0.9 : failed === 0 && stopped < names.length / 1000;
console.log(good ? 'PASS' : 'FAIL');
process.exit(good ? 0 : 1);
