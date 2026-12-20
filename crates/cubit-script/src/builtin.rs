//! What the language brings: `Math`, the methods of lists, texts, `Map`s and
//! `Set`s, `Object`, `Array`, `Number`, `String` and `JSON`.

use std::cell::Cell;
use std::cmp::Ordering;
use std::rc::Rc;

use crate::run::{Eval, Run, int, number, power, whole};
use crate::value::{
    Heap, ListValue, NativeValue, ObjectValue, TableValue, TextValue, Value, fixed_text, number_text,
    text_number,
};

type Call = fn(&mut Run<'_>, &[Value], u32) -> Eval;

/// The language's functions: the object each is a member of (none for one
/// that stands alone), its name, and what it does.
const FUNCTIONS: &[(&str, &str, Call)] = &[
    ("Math", "abs", |r, a, _| math(r, a, f64::abs)),
    ("Math", "floor", |r, a, _| math(r, a, f64::floor)),
    ("Math", "ceil", |r, a, _| math(r, a, f64::ceil)),
    ("Math", "round", |r, a, _| math(r, a, |n| if n.fract() == -0.5 { n.ceil() } else { n.round() })),
    ("Math", "trunc", |r, a, _| math(r, a, f64::trunc)),
    ("Math", "sign", |r, a, _| math(r, a, |n| if n == 0.0 || n.is_nan() { n } else { n.signum() })),
    ("Math", "sqrt", |r, a, _| math(r, a, f64::sqrt)),
    ("Math", "cbrt", |r, a, _| math(r, a, f64::cbrt)),
    ("Math", "exp", |r, a, _| math(r, a, f64::exp)),
    ("Math", "log", |r, a, _| math(r, a, f64::ln)),
    ("Math", "log2", |r, a, _| math(r, a, f64::log2)),
    ("Math", "log10", |r, a, _| math(r, a, f64::log10)),
    ("Math", "sin", |r, a, _| math(r, a, f64::sin)),
    ("Math", "cos", |r, a, _| math(r, a, f64::cos)),
    ("Math", "tan", |r, a, _| math(r, a, f64::tan)),
    ("Math", "asin", |r, a, _| math(r, a, f64::asin)),
    ("Math", "acos", |r, a, _| math(r, a, f64::acos)),
    ("Math", "atan", |r, a, _| math(r, a, f64::atan)),
    ("Math", "sinh", |r, a, _| math(r, a, f64::sinh)),
    ("Math", "cosh", |r, a, _| math(r, a, f64::cosh)),
    ("Math", "tanh", |r, a, _| math(r, a, f64::tanh)),
    ("Math", "atan2", |r, a, _| Ok(Value::Number(num(r, a, 0).atan2(num(r, a, 1))))),
    ("Math", "pow", |r, a, _| Ok(Value::Number(power(num(r, a, 0), num(r, a, 1))))),
    ("Math", "hypot", |r, a, _| {
        Ok(Value::Number(a.iter().map(|v| r.number_of(v)).fold(0.0, |s: f64, n| s.hypot(n))))
    }),
    ("Math", "min", |r, a, _| Ok(Value::Number(extreme(r, a, f64::INFINITY, |n, best| n < best)))),
    ("Math", "max", |r, a, _| Ok(Value::Number(extreme(r, a, f64::NEG_INFINITY, |n, best| n > best)))),
    ("Math", "random", |r, _, _| Ok(Value::Number(random(&mut r.random)))),
    ("Object", "keys", |r, a, at| {
        let keys = keys(&needed(r, a, at)?).into_iter().map(|k| r.heap.text(&*k)).collect();
        Ok(r.heap.list(keys))
    }),
    ("Object", "values", |r, a, at| {
        let values = members(&needed(r, a, at)?).into_iter().map(|(_, v)| v).collect();
        Ok(r.heap.list(values))
    }),
    ("Object", "entries", |r, a, at| {
        let pairs = members(&needed(r, a, at)?);
        let pairs = pairs.into_iter().map(|(k, v)| r.heap.list(vec![r.heap.text(&*k), v])).collect();
        Ok(r.heap.list(pairs))
    }),
    ("Object", "assign", |r, a, at| {
        let to = needed(r, a, at)?;
        for (k, v) in a.iter().skip(1).flat_map(members) {
            r.put(&to, &k, v, at)?;
        }
        Ok(to)
    }),
    ("Object", "fromEntries", |r, a, at| {
        let o = r.heap.object();
        for pair in r.collect(&arg(a, 0), at)? {
            let (k, v) = (r.get(&pair, "0", at)?, r.get(&pair, "1", at)?);
            o.set(&r.key_of(&k), v);
        }
        Ok(Value::Object(o))
    }),
    ("Object", "freeze", |_, a, _| {
        if let Value::Object(o) = arg(a, 0) {
            o.0.frozen.set(true);
        }
        Ok(arg(a, 0))
    }),
    ("Array", "isArray", |_, a, _| Ok(Value::Bool(matches!(a.first(), Some(Value::List(_)))))),
    ("Array", "of", |r, a, _| Ok(r.heap.list(a.to_vec()))),
    ("Array", "from", |r, a, at| {
        let of = arg(a, 0);
        let mut items = match &of {
            Value::Object(o) if o.0.iterated.get().is_none() => {
                // Something with a length: so many places, its own members in them.
                let n =
                    whole(r.number_of(&o.get("length").unwrap_or_default()).trunc().max(0.0)).unwrap_or(0);
                r.room(at, n.saturating_mul(32))?;
                (0..n).map(|i| o.get(&i.to_string()).unwrap_or_default()).collect()
            }
            v => r.collect(v, at)?,
        };
        if let Some(f) = a.get(1).filter(|f| !f.is_nullish()) {
            for (i, v) in items.iter_mut().enumerate() {
                *v = r.call(f, Value::Undefined, &[std::mem::take(v), number(i)], at)?;
            }
        }
        Ok(r.heap.list(items))
    }),
    ("Number", "isInteger", |_, a, _| is_number(a, |n| n.is_finite() && n.fract() == 0.0)),
    ("Number", "isSafeInteger", |_, a, _| {
        is_number(a, |n| n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0)
    }),
    ("Number", "isFinite", |_, a, _| is_number(a, f64::is_finite)),
    ("Number", "isNaN", |_, a, _| is_number(a, f64::is_nan)),
    ("Number", "parseFloat", |r, a, _| Ok(Value::Number(parse_float(&text(r, a, 0))))),
    ("Number", "parseInt", |r, a, _| Ok(Value::Number(parse_int(&text(r, a, 0), num(r, a, 1))))),
    ("String", "fromCharCode", |r, a, _| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // As the language takes them.
        let units: Vec<u16> = a.iter().map(|v| int(r.number_of(v)) as u16).collect();
        Ok(r.heap.text(String::from_utf16_lossy(&units)))
    }),
    ("JSON", "stringify", |r, a, at| {
        let indent = match arg(a, 2) {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Between 0 and 10.
            Value::Number(n) => " ".repeat(n.clamp(0.0, 10.0) as usize),
            Value::Text(t) => t.part(0, 10),
            _ => String::new(),
        };
        let mut out = String::new();
        Ok(if json(r, &arg(a, 0), &indent, 0, &mut out, at)? { r.heap.text(out) } else { Value::Undefined })
    }),
    ("JSON", "parse", |r, a, at| {
        let t = text(r, a, 0);
        r.room(at, t.len().saturating_mul(16))?;
        let mut p = Json { heap: &r.heap, text: t.as_bytes(), i: 0, depth: 0 };
        let v = p.whole();
        v.map_err(|why| r.error(at, format!("that is not JSON: {why}")))
    }),
    ("", "String", |r, a, _| {
        let t = a.first().map(|v| r.text_of(v)).unwrap_or_default();
        Ok(r.heap.text(t))
    }),
    ("", "Number", |r, a, _| Ok(Value::Number(a.first().map_or(0.0, |v| r.number_of(v))))),
    ("", "Boolean", |_, a, _| Ok(Value::Bool(arg(a, 0).truthy()))),
    ("", "parseInt", |r, a, _| Ok(Value::Number(parse_int(&text(r, a, 0), num(r, a, 1))))),
    ("", "parseFloat", |r, a, _| Ok(Value::Number(parse_float(&text(r, a, 0))))),
    ("", "isNaN", |r, a, _| Ok(Value::Bool(num(r, a, 0).is_nan()))),
    ("", "isFinite", |r, a, _| Ok(Value::Bool(num(r, a, 0).is_finite()))),
    ("", "Error", |r, a, _| Ok(error(r, "Error", a))),
    ("", "print", print),
    ("console", "log", print),
    ("console", "info", print),
    ("console", "warn", print),
    ("console", "error", print),
];

const CONSTANTS: &[(&str, &str, f64)] = &[
    ("Math", "PI", std::f64::consts::PI),
    ("Math", "E", std::f64::consts::E),
    ("Math", "LN2", std::f64::consts::LN_2),
    ("Math", "LN10", std::f64::consts::LN_10),
    ("Math", "LOG2E", std::f64::consts::LOG2_E),
    ("Math", "LOG10E", std::f64::consts::LOG10_E),
    ("Math", "SQRT2", std::f64::consts::SQRT_2),
    ("Math", "SQRT1_2", std::f64::consts::FRAC_1_SQRT_2),
    ("Number", "EPSILON", f64::EPSILON),
    ("Number", "MAX_VALUE", f64::MAX),
    ("Number", "MIN_VALUE", 5e-324),
    ("Number", "MAX_SAFE_INTEGER", 9_007_199_254_740_991.0),
    ("Number", "MIN_SAFE_INTEGER", -9_007_199_254_740_991.0),
    ("Number", "POSITIVE_INFINITY", f64::INFINITY),
    ("Number", "NEGATIVE_INFINITY", f64::NEG_INFINITY),
    ("Number", "NaN", f64::NAN),
];

/// The names every script has.
pub(crate) fn globals(heap: &Heap) -> Vec<(&'static str, Value)> {
    let mut out: Vec<(&'static str, Value)> = Vec::new();
    let mut put = |of: &'static str, name: &'static str, v: Value| {
        if of.is_empty() {
            // `Number` and its like are both: called, and with members.
            out.push((name, v));
            return;
        }
        let o = match out.iter().find(|(n, _)| *n == of) {
            Some((_, Value::Object(o))) => o.clone(),
            _ => {
                let o = heap.object();
                out.push((of, Value::Object(o.clone())));
                o
            }
        };
        o.set(&name.into(), v);
    };
    for (i, (of, name, _)) in FUNCTIONS.iter().enumerate() {
        // Those that are both are found as members of an object that is called.
        let native = Value::Native(NativeValue(name, u32::try_from(i).unwrap_or(u32::MAX)));
        if of.is_empty() && matches!(*name, "String" | "Number") {
            put(name, "", native);
        } else {
            put(of, name, native);
        }
    }
    for (of, name, n) in CONSTANTS {
        put(of, name, Value::Number(*n));
    }
    for (_, v) in &out {
        if let Value::Object(o) = v {
            o.0.frozen.set(true);
        }
    }
    out
}

pub(crate) fn call(r: &mut Run<'_>, n: u32, args: &[Value], at: u32) -> Eval {
    (FUNCTIONS[n as usize].2)(r, args, at)
}

fn arg(a: &[Value], i: usize) -> Value {
    a.get(i).cloned().unwrap_or_default()
}

fn num(r: &Run<'_>, a: &[Value], i: usize) -> f64 {
    r.number_of(&arg(a, i))
}

fn text(r: &Run<'_>, a: &[Value], i: usize) -> String {
    r.text_of(&arg(a, i))
}

fn math(r: &Run<'_>, a: &[Value], f: fn(f64) -> f64) -> Eval {
    Ok(Value::Number(f(num(r, a, 0))))
}

fn extreme(r: &Run<'_>, a: &[Value], start: f64, better: fn(f64, f64) -> bool) -> f64 {
    let mut best = start;
    for v in a {
        let n = r.number_of(v);
        if n.is_nan() {
            return n;
        }
        if better(n, best)
            || (n == 0.0
                && best == 0.0
                && n.is_sign_negative() != best.is_sign_negative()
                && better(n.signum(), best.signum()))
        {
            best = n;
        }
    }
    best
}

/// The next of a row of numbers from 0 to 1, the same for the same start.
pub(crate) fn random(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    #[allow(clippy::cast_precision_loss)] // 53 bits, which a number holds.
    let n = (z >> 11) as f64;
    n / 9_007_199_254_740_992.0
}

fn is_number(a: &[Value], f: fn(f64) -> bool) -> Eval {
    Ok(Value::Bool(arg(a, 0).as_number().is_some_and(f)))
}

fn needed(r: &Run<'_>, a: &[Value], at: u32) -> Eval {
    let v = arg(a, 0);
    if v.is_nullish() { Err(r.error(at, format!("an object is needed, not {}", v.kind()))) } else { Ok(v) }
}

fn print(r: &mut Run<'_>, a: &[Value], _: u32) -> Eval {
    let mut line = String::new();
    for (i, v) in a.iter().enumerate() {
        line.push_str(if i > 0 { " " } else { "" });
        show(v, 0, &mut line);
    }
    r.host.print(&line);
    Ok(Value::Undefined)
}

fn error(r: &Run<'_>, name: &str, a: &[Value]) -> Value {
    let message =
        a.first().filter(|v| !matches!(v, Value::Undefined)).map(|v| r.text_of(v)).unwrap_or_default();
    r.error_value(name, &message)
}

/// `new Name(...)`.
pub(crate) fn make(r: &mut Run<'_>, name: &str, a: &[Value], at: u32) -> Eval {
    match name {
        "Map" | "Set" => {
            let t = r.heap.table(name == "Set");
            if a.first().is_some_and(|v| !v.is_nullish()) {
                for v in r.collect(&a[0], at)? {
                    r.room(at, 256)?;
                    if t.0.set {
                        t.set(v.clone(), v);
                    } else {
                        t.set(r.get(&v, "0", at)?, r.get(&v, "1", at)?);
                    }
                }
            }
            Ok(Value::Table(t))
        }
        "Array" => {
            let [Value::Number(n)] = a else { return Ok(r.heap.list(a.to_vec())) };
            let n = whole(*n).ok_or_else(|| r.error(at, "a list's length is a whole number"))?;
            r.room(at, n.saturating_mul(32))?;
            Ok(r.heap.list(vec![Value::Undefined; n]))
        }
        "Error" | "TypeError" | "RangeError" => Ok(error(r, name, a)),
        "Object" => Ok(Value::Object(r.heap.object())),
        _ => Err(
            r.error(at, format!("new {name} is not part of Cubit's scripts; Map, Set, Array and Error are"))
        ),
    }
}

// ----- What things hold

pub(crate) fn members(v: &Value) -> Vec<(Rc<str>, Value)> {
    match v {
        Value::Object(o) => o.entries(),
        Value::List(l) => {
            l.to_vec().into_iter().enumerate().map(|(i, v)| (i.to_string().as_str().into(), v)).collect()
        }
        Value::Text(t) => {
            let each = (0..t.len()).map(|i| (i.to_string().as_str().into(), fixed_text(&t.part(i, i + 1))));
            each.collect()
        }
        _ => Vec::new(),
    }
}

pub(crate) fn keys(v: &Value) -> Vec<Rc<str>> {
    members(v).into_iter().map(|(k, _)| k).collect()
}

/// How deep things in things are written out.
const DEEP: usize = 60;

/// How long a text being written may get.
pub(crate) struct Limit<'a> {
    pub most: usize,
    /// Whether the script is to stop: asked now and then.
    pub stopped: &'a dyn Fn() -> bool,
    asked: Cell<u32>,
    /// It was too long, or stopped.
    pub hit: Cell<bool>,
}

impl<'a> Limit<'a> {
    pub fn new(most: usize, stopped: &'a dyn Fn() -> bool) -> Self {
        Self { most, stopped, asked: Cell::new(0), hit: Cell::new(false) }
    }

    fn reached(&self, out: &str) -> bool {
        let asked = self.asked.get().wrapping_add(1);
        self.asked.set(asked);
        if out.len() > self.most || (asked.is_multiple_of(4096) && (self.stopped)()) {
            self.hit.set(true);
        }
        self.hit.get()
    }
}

/// A value as text, as `String(value)` gives it, written to `out` until
/// the limit says it is enough: lists in lists may hold the same ones again and
/// again, and make far more text than there are things.
pub(crate) fn write_text(v: &Value, depth: usize, out: &mut String, most: &Limit<'_>) {
    match v {
        Value::Undefined | Value::Unset | Value::Cell(_) => out.push_str("undefined"),
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&number_text(*n)),
        Value::Text(t) => out.push_str(t.as_str()),
        Value::List(_) if depth > DEEP => {}
        Value::List(l) => write_joined(l, ",", depth, out, most),
        Value::Object(o) if o.0.error.get() => {
            let part = |k: &str, out: &mut String| {
                if let Some(v) = o.get(k).filter(|_| depth <= DEEP) {
                    write_text(&v, depth + 1, out, most);
                }
            };
            part("name", out);
            let name = out.len();
            out.push_str(": ");
            part("message", out);
            if out.len() == name + 2 {
                out.truncate(name);
            }
        }
        Value::Object(_) => out.push_str("[object Object]"),
        Value::Table(t) => out.push_str(if t.0.set { "[object Set]" } else { "[object Map]" }),
        Value::Function(f) => {
            out.push_str("function ");
            out.push_str(&f.0.function.name);
            out.push_str("() { ... }");
        }
        Value::Native(n) => {
            out.push_str("function ");
            out.push_str(n.0);
            out.push_str("() { [native code] }");
        }
    }
}

fn write_joined(l: &ListValue, between: &str, depth: usize, out: &mut String, most: &Limit<'_>) {
    for (i, v) in l.to_vec().iter().enumerate() {
        if most.reached(out) {
            return;
        }
        if i > 0 {
            out.push_str(between);
        }
        if !v.is_nullish() {
            write_text(v, depth + 1, out, most);
        }
    }
}

/// The most one value shows of itself.
const SHOWN: usize = 20_000;

/// A value as `print` shows it: a text as it is, a thing with what it holds.
fn show(v: &Value, depth: usize, out: &mut String) {
    /// So many of a list's items are shown.
    const MOST: usize = 100;
    let inner = |v: &Value, out: &mut String| match v {
        Value::Text(t) => json_text(t.as_str(), out),
        v => show(v, depth + 1, out),
    };
    let count = match v {
        Value::List(l) => l.len(),
        Value::Object(o) if !o.0.error.get() => o.len(),
        Value::Table(t) => t.len(),
        Value::Text(t) if depth == 0 => return out.push_str(t.as_str()),
        v => return write_text(v, depth, out, &Limit::new(SHOWN, &|| false)),
    };
    if out.len() > SHOWN || depth > 4 {
        return out.push_str("...");
    }
    let next = |i: usize, out: &mut String| {
        if i > 0 {
            out.push_str(", ");
        }
        i < MOST && out.len() <= SHOWN
    };
    let (mut shown, mut at) = (0, 0);
    let close = match v {
        Value::List(l) => {
            out.push('[');
            while shown < count && next(shown, out) {
                inner(&l.get(shown), out);
                shown += 1;
            }
            ']'
        }
        Value::Table(t) => {
            out.push_str(if t.0.set { "Set {" } else { "Map {" });
            while shown < count
                && next(shown, out)
                && let Some((after, k, v)) = t.next(at)
            {
                inner(&k, out);
                if !t.0.set {
                    out.push_str(" => ");
                    inner(&v, out);
                }
                (shown, at) = (shown + 1, after);
            }
            '}'
        }
        v => {
            out.push('{');
            for (k, v) in members(v) {
                if !next(shown, out) {
                    break;
                }
                out.push_str(&k);
                out.push_str(": ");
                inner(&v, out);
                shown += 1;
            }
            '}'
        }
    };
    if shown < count {
        out.push_str(&format!("... {} more", count - shown));
    }
    out.push(close);
}

pub(crate) fn text_order(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() { a.cmp(b) } else { a.encode_utf16().cmp(b.encode_utf16()) }
}

// ----- Methods

const LIST_METHODS: &[&str] = &[
    "at",
    "concat",
    "entries",
    "every",
    "fill",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "forEach",
    "includes",
    "indexOf",
    "join",
    "keys",
    "lastIndexOf",
    "map",
    "pop",
    "push",
    "reduce",
    "reduceRight",
    "reverse",
    "shift",
    "slice",
    "some",
    "sort",
    "splice",
    "toString",
    "unshift",
    "values",
];
const TEXT_METHODS: &[&str] = &[
    "at",
    "charAt",
    "charCodeAt",
    "codePointAt",
    "concat",
    "endsWith",
    "includes",
    "indexOf",
    "lastIndexOf",
    "padEnd",
    "padStart",
    "repeat",
    "replace",
    "replaceAll",
    "slice",
    "split",
    "startsWith",
    "substring",
    "toLowerCase",
    "toString",
    "toUpperCase",
    "trim",
    "trimEnd",
    "trimStart",
    "localeCompare",
];
const TABLE_METHODS: &[&str] =
    &["add", "clear", "delete", "entries", "forEach", "get", "has", "keys", "set", "values"];

pub(crate) fn has_method(of: &Value, name: &str) -> bool {
    match of {
        Value::List(_) => LIST_METHODS.contains(&name),
        Value::Text(_) => TEXT_METHODS.contains(&name),
        Value::Table(_) => TABLE_METHODS.contains(&name),
        Value::Number(_) => matches!(name, "toFixed" | "toString"),
        _ => false,
    }
}

/// A method of a value; `None` where it has none of the name.
pub(crate) fn method(r: &mut Run<'_>, of: &Value, name: &str, a: &[Value], at: u32) -> Eval<Option<Value>> {
    r.work(
        match of {
            Value::List(l) => l.len(),
            Value::Text(t) => t.as_str().len(),
            Value::Table(t) => t.len(),
            _ => 0,
        },
        at,
    )?;
    match of {
        Value::List(l) => list_method(r, l, name, a, at),
        Value::Text(t) => text_method(r, t, name, a, at),
        Value::Table(t) => table_method(r, t, name, a, at),
        Value::Number(n) => Ok(match name {
            "toFixed" => {
                let digits = whole(num(r, a, 0)).or(a.is_empty().then_some(0)).filter(|d| *d <= 100);
                let digits = digits.ok_or_else(|| r.error(at, "toFixed takes 0 to 100 digits"))?;
                Some(r.heap.text(to_fixed(*n, digits)))
            }
            "toString" => {
                let radix = if a.is_empty() { 10.0 } else { num(r, a, 0) };
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Checked first.
                let radix = (2.0..=36.0).contains(&radix).then_some(radix as u32);
                let radix = radix.ok_or_else(|| r.error(at, "toString takes a base of 2 to 36"))?;
                Some(r.heap.text(in_base(*n, radix)))
            }
            _ => None,
        }),
        Value::Object(o) => Ok(match name {
            "hasOwnProperty" => Some(Value::Bool(o.get(&text(r, a, 0)).is_some())),
            "toString" => Some(r.heap.text(r.text_of(of))),
            _ => None,
        }),
        Value::Function(_) | Value::Native(_) => match name {
            "call" => r.call(of, arg(a, 0), a.get(1..).unwrap_or_default(), at).map(Some),
            "apply" => {
                let args = if arg(a, 1).is_nullish() { Vec::new() } else { r.collect(&arg(a, 1), at)? };
                r.call(of, arg(a, 0), &args, at).map(Some)
            }
            _ => Ok(None),
        },
        Value::Bool(_) if name == "toString" => Ok(Some(r.heap.text(r.text_of(of)))),
        _ => Ok(None),
    }
}

/// A place counted from the start, or with a minus from the end, within a length.
fn place(r: &Run<'_>, a: &[Value], i: usize, len: usize, otherwise: usize) -> usize {
    let v = arg(a, i);
    if matches!(v, Value::Undefined) {
        return otherwise;
    }
    let n = r.number_of(&v);
    let n = if n.is_nan() { 0.0 } else { n.trunc() };
    let Value::Number(len_f) = number(len) else { return otherwise };
    let n = if n < 0.0 { (len_f + n).max(0.0) } else { n.min(len_f) };
    whole(n).unwrap_or(len)
}

fn list_method(r: &mut Run<'_>, l: &ListValue, name: &str, a: &[Value], at: u32) -> Eval<Option<Value>> {
    let len = l.len();
    // What a function given says of each item, until `done` with it.
    let each =
        |r: &mut Run<'_>, from_end: bool, done: &mut dyn FnMut(usize, &Value, Value) -> bool| -> Eval<()> {
            let f = arg(a, 0);
            for n in 0..len {
                let i = if from_end { len - 1 - n } else { n };
                if i >= l.len() && !from_end {
                    break;
                }
                let v = l.get(i);
                let said =
                    r.call(&f, Value::Undefined, &[v.clone(), number(i), Value::List(l.clone())], at)?;
                if done(i, &v, said) {
                    break;
                }
            }
            Ok(())
        };
    Ok(Some(match name {
        "push" => {
            r.room(at, a.len() * 64)?;
            l.change(|items| items.extend_from_slice(a));
            number(l.len())
        }
        "pop" => l.change(Vec::pop).unwrap_or_default(),
        "shift" => l.change(|items| if items.is_empty() { Value::Undefined } else { items.remove(0) }),
        "unshift" => {
            r.room(at, a.len() * 64)?;
            l.change(|items| items.splice(0..0, a.iter().cloned()).for_each(drop));
            number(l.len())
        }
        "at" => {
            let n = num(r, a, 0);
            let n = if n.is_nan() { 0.0 } else { n.trunc() };
            let Value::Number(len) = number(len) else { return Ok(None) };
            whole(if n < 0.0 { len + n } else { n }).map(|i| l.get(i)).unwrap_or_default()
        }
        "slice" => {
            let (from, to) = (place(r, a, 0, len, 0), place(r, a, 1, len, len));
            r.room(at, to.saturating_sub(from) * 32)?;
            let items = l.change(|items| items.get(from..to.max(from)).unwrap_or_default().to_vec());
            r.heap.list(items)
        }
        "splice" => {
            let from = place(r, a, 0, len, 0);
            let count = if a.len() < 2 { len - from } else { place(r, a, 1, len, 0).min(len - from) };
            // A minus here is none, not a place from the end.
            let count = if a.len() >= 2 && num(r, a, 1) < 0.0 { 0 } else { count };
            let new = a.get(2..).unwrap_or_default().to_vec();
            let gone: Vec<Value> = l.change(|items| items.splice(from..from + count, new).collect());
            r.heap.list(gone)
        }
        "concat" => {
            let mut items = l.to_vec();
            for v in a {
                match v {
                    Value::List(more) => {
                        r.room(at, (items.len() + more.len()) * 32)?;
                        items.extend(more.to_vec());
                    }
                    v => items.push(v.clone()),
                }
            }
            r.heap.list(items)
        }
        "join" => {
            let between = if matches!(arg(a, 0), Value::Undefined) { ",".to_owned() } else { text(r, a, 0) };
            r.room(at, len.saturating_mul(between.len()))?;
            r.heap.text(r.text_by(|out, most| write_joined(l, &between, 0, out, most)))
        }
        "toString" => r.heap.text(r.text_of(&Value::List(l.clone()))),
        "reverse" => {
            l.change(|items| items.reverse());
            Value::List(l.clone())
        }
        "fill" => {
            let (from, to) = (place(r, a, 1, len, 0), place(r, a, 2, len, len));
            let v = arg(a, 0);
            l.change(|items| items.get_mut(from..to.max(from)).unwrap_or_default().fill(v));
            Value::List(l.clone())
        }
        "includes" => {
            let v = arg(a, 0);
            let nan = matches!(v, Value::Number(n) if n.is_nan());
            Value::Bool(l.change(|items| {
                items.iter().any(|i| i.same(&v) || (nan && matches!(i, Value::Number(n) if n.is_nan())))
            }))
        }
        "indexOf" => found(l.change(|items| items.iter().position(|i| i.same(&arg(a, 0))))),
        "lastIndexOf" => found(l.change(|items| items.iter().rposition(|i| i.same(&arg(a, 0))))),
        "forEach" => {
            each(r, false, &mut |_, _, _| false)?;
            Value::Undefined
        }
        "map" => {
            r.room(at, len * 32)?;
            let mut out = Vec::with_capacity(len);
            each(r, false, &mut |_, _, said| {
                out.push(said);
                false
            })?;
            r.heap.list(out)
        }
        "filter" => {
            let mut out = Vec::new();
            each(r, false, &mut |_, v, said| {
                if said.truthy() {
                    out.push(v.clone());
                }
                false
            })?;
            r.heap.list(out)
        }
        "some" | "every" => {
            let some = name == "some";
            let mut settled = false;
            each(r, false, &mut |_, _, said| {
                settled = said.truthy() == some;
                settled
            })?;
            Value::Bool(settled == some)
        }
        "find" | "findIndex" | "findLast" | "findLastIndex" => {
            let mut hit = None;
            each(r, name.contains("Last"), &mut |i, v, said| {
                let yes = said.truthy();
                if yes {
                    hit = Some((i, v.clone()));
                }
                yes
            })?;
            if name.ends_with("Index") {
                found(hit.map(|(i, _)| i))
            } else {
                hit.map(|(_, v)| v).unwrap_or_default()
            }
        }
        "reduce" | "reduceRight" => {
            let back = name == "reduceRight";
            let mut places: Vec<usize> = (0..len).collect();
            if back {
                places.reverse();
            }
            let mut places = places.into_iter();
            let mut sum = match a.get(1) {
                Some(v) => v.clone(),
                None => match places.next() {
                    Some(i) => l.get(i),
                    None => {
                        return Err(
                            r.error(at, format!("{name} of an empty list needs a value to start with"))
                        );
                    }
                },
            };
            for i in places {
                sum = r.call(
                    &arg(a, 0),
                    Value::Undefined,
                    &[sum, l.get(i), number(i), Value::List(l.clone())],
                    at,
                )?;
            }
            sum
        }
        "flat" | "flatMap" => {
            let of = if name == "flat" {
                l.to_vec()
            } else {
                let mut out = Vec::new();
                each(r, false, &mut |_, _, said| {
                    out.push(said);
                    false
                })?;
                out
            };
            let deep = if name == "flat" && !a.is_empty() { num(r, a, 0) } else { 1.0 };
            let mut out = Vec::new();
            flatten(r, of, deep.min(60.0), &mut out, at)?;
            r.heap.list(out)
        }
        "sort" => {
            let items = l.to_vec();
            let by = arg(a, 0);
            let sorted = sort(r, items, &by, at)?;
            l.change(|items| *items = sorted);
            Value::List(l.clone())
        }
        "keys" => r.heap.list((0..len).map(number).collect()),
        "values" => r.heap.list(l.to_vec()),
        "entries" => {
            r.room(at, len * 200)?;
            let pairs = l.to_vec().into_iter().enumerate().map(|(i, v)| r.heap.list(vec![number(i), v]));
            r.heap.list(pairs.collect())
        }
        _ => return Ok(None),
    }))
}

fn found(i: Option<usize>) -> Value {
    i.map_or(Value::Number(-1.0), number)
}

fn flatten(r: &Run<'_>, items: Vec<Value>, deep: f64, out: &mut Vec<Value>, at: u32) -> Eval<()> {
    for v in items {
        match v {
            Value::List(l) if deep >= 1.0 => flatten(r, l.to_vec(), deep - 1.0, out, at)?,
            v => out.push(v),
        }
        if out.len().is_power_of_two() {
            r.room(at, out.len() * 32)?;
        }
    }
    Ok(())
}

/// Sorted as `sort` does: by a function, or as texts; nothing at the end; equals keep their order.
fn sort(r: &mut Run<'_>, items: Vec<Value>, by: &Value, at: u32) -> Eval<Vec<Value>> {
    let (mut items, nothing): (Vec<Value>, Vec<Value>) =
        items.into_iter().partition(|v| !matches!(v, Value::Undefined));
    if matches!(by, Value::Undefined) {
        let mut keyed: Vec<(String, Value)> = items.into_iter().map(|v| (r.text_of(&v), v)).collect();
        keyed.sort_by(|(a, _), (b, _)| text_order(a, b));
        items = keyed.into_iter().map(|(_, v)| v).collect();
    } else {
        // Runs of growing length put together: a function may fail or say nonsense at any time.
        let mut width = 1;
        while width < items.len() {
            let mut next = Vec::with_capacity(items.len());
            for pair in items.chunks(width * 2) {
                let (a, b) = pair.split_at(width.min(pair.len()));
                let (mut i, mut j) = (0, 0);
                while i < a.len() && j < b.len() {
                    let said = r.call(by, Value::Undefined, &[a[i].clone(), b[j].clone()], at)?;
                    if r.number_of(&said) > 0.0 {
                        next.push(b[j].clone());
                        j += 1;
                    } else {
                        next.push(a[i].clone());
                        i += 1;
                    }
                }
                next.extend_from_slice(&a[i..]);
                next.extend_from_slice(&b[j..]);
            }
            items = next;
            width *= 2;
        }
    }
    items.extend(nothing);
    Ok(items)
}

fn text_method(r: &mut Run<'_>, t: &TextValue, name: &str, a: &[Value], at: u32) -> Eval<Option<Value>> {
    let s = t.as_str();
    // Where a byte of the text is, as the language counts.
    let units = |byte: usize| number(s[..byte].encode_utf16().count());
    let nowhere = Value::Number(-1.0);
    Ok(Some(match name {
        "toString" => Value::Text(t.clone()),
        "toUpperCase" => r.heap.text(s.to_uppercase()),
        "toLowerCase" => r.heap.text(s.to_lowercase()),
        "trim" => r.heap.text(s.trim()),
        "trimStart" => r.heap.text(s.trim_start()),
        "trimEnd" => r.heap.text(s.trim_end()),
        "concat" => {
            let more: Vec<String> = a.iter().map(|v| r.text_of(v)).collect();
            r.room(at, s.len() + more.iter().map(String::len).sum::<usize>())?;
            r.heap.text(format!("{s}{}", more.concat()))
        }
        "includes" => {
            let from = t.part(place(r, a, 1, t.len(), 0), t.len());
            Value::Bool(from.contains(&text(r, a, 0)))
        }
        "startsWith" => Value::Bool(t.part(place(r, a, 1, t.len(), 0), t.len()).starts_with(&text(r, a, 0))),
        "endsWith" => Value::Bool(t.part(0, place(r, a, 1, t.len(), t.len())).ends_with(&text(r, a, 0))),
        "indexOf" => {
            let from = place(r, a, 1, t.len(), 0);
            let (head, rest) = (t.part(0, from), t.part(from, t.len()));
            rest.find(&text(r, a, 0)).map_or(nowhere, |i| units(head.len() + i))
        }
        "lastIndexOf" => s.rfind(&text(r, a, 0)).map_or(nowhere, units),
        "at" => {
            let n = num(r, a, 0);
            let n = if n.is_nan() { 0.0 } else { n.trunc() };
            let Value::Number(len) = number(t.len()) else { return Ok(None) };
            match whole(if n < 0.0 { len + n } else { n }).filter(|i| *i < t.len()) {
                Some(i) => r.heap.text(t.part(i, i + 1)),
                None => Value::Undefined,
            }
        }
        "charAt" => {
            let i = whole(num(r, a, 0).trunc()).unwrap_or(0);
            r.heap.text(t.part(i, i + 1))
        }
        "charCodeAt" | "codePointAt" => {
            let i = if a.is_empty() { Some(0) } else { whole(num(r, a, 0).trunc()) };
            let code = |i: usize| {
                if name == "charCodeAt" {
                    s.encode_utf16().nth(i).map(f64::from)
                } else {
                    t.part(i, i + 2).chars().next().map(|c| f64::from(u32::from(c)))
                }
            };
            match i.and_then(code) {
                Some(n) => Value::Number(n),
                None if name == "charCodeAt" => Value::Number(f64::NAN),
                None => Value::Undefined,
            }
        }
        "slice" => r.heap.text(t.part(place(r, a, 0, t.len(), 0), place(r, a, 1, t.len(), t.len()))),
        "substring" => {
            // A minus is the start here, and the two places may be either way round.
            let part = |i: usize, otherwise: usize| {
                let v = arg(a, i);
                if matches!(v, Value::Undefined) {
                    otherwise
                } else {
                    whole(r.number_of(&v).trunc()).unwrap_or(0).min(t.len())
                }
            };
            let (x, y) = (part(0, 0), part(1, t.len()));
            r.heap.text(t.part(x.min(y), x.max(y)))
        }
        "repeat" => {
            let n = whole(num(r, a, 0).trunc())
                .ok_or_else(|| r.error(at, "repeat takes how often, 0 or more"))?;
            r.room(at, s.len().saturating_mul(n))?;
            r.heap.text(s.repeat(n))
        }
        "padStart" | "padEnd" => {
            let to = whole(num(r, a, 0).trunc()).unwrap_or(0);
            let with = if matches!(arg(a, 1), Value::Undefined) { " ".to_owned() } else { text(r, a, 1) };
            let missing = to.saturating_sub(t.len());
            if missing == 0 || with.is_empty() {
                return Ok(Some(Value::Text(t.clone())));
            }
            r.room(at, missing.saturating_mul(4))?;
            let units: Vec<u16> = with.encode_utf16().cycle().take(missing).collect();
            let pad = String::from_utf16_lossy(&units);
            r.heap.text(if name == "padStart" { format!("{pad}{s}") } else { format!("{s}{pad}") })
        }
        "split" => {
            let most = if matches!(arg(a, 1), Value::Undefined) {
                usize::MAX
            } else {
                whole(num(r, a, 1)).unwrap_or(0)
            };
            r.room(at, s.len().saturating_mul(100))?;
            let by = arg(a, 0);
            let parts: Vec<Value> = match &by {
                Value::Undefined => vec![Value::Text(t.clone())],
                by => {
                    let by = r.text_of(by);
                    if by.is_empty() {
                        (0..t.len()).take(most).map(|i| r.heap.text(t.part(i, i + 1))).collect()
                    } else {
                        s.split(&by).take(most).map(|p| r.heap.text(p)).collect()
                    }
                }
            };
            r.heap.list(parts)
        }
        "replace" | "replaceAll" => {
            let what = text(r, a, 0);
            let mut out = String::new();
            let mut rest = s;
            while let Some(i) = rest.find(&what) {
                let with = match arg(a, 1) {
                    f @ (Value::Function(_) | Value::Native(_)) => {
                        let hit = r.heap.text(what.as_str());
                        let place = units(s.len() - rest.len() + i);
                        let said = r.call(&f, Value::Undefined, &[hit, place, Value::Text(t.clone())], at)?;
                        r.text_of(&said)
                    }
                    v => r.text_of(&v).replace("$$", "\u{0}").replace("$&", &what).replace('\u{0}', "$"),
                };
                r.room(at, out.len() + with.len())?;
                out.push_str(&rest[..i]);
                out.push_str(&with);
                rest = &rest[i + what.len()..];
                if name == "replace" {
                    break;
                }
                if what.is_empty() {
                    let Some(c) = rest.chars().next() else { break };
                    out.push(c);
                    rest = &rest[c.len_utf8()..];
                }
            }
            out.push_str(rest);
            r.heap.text(out)
        }
        "localeCompare" => Value::Number(match text_order(s, &text(r, a, 0)) {
            Ordering::Less => -1.0,
            Ordering::Equal => 0.0,
            Ordering::Greater => 1.0,
        }),
        _ => return Ok(None),
    }))
}

fn table_method(r: &mut Run<'_>, t: &TableValue, name: &str, a: &[Value], at: u32) -> Eval<Option<Value>> {
    let all = |r: &Run<'_>, f: &dyn Fn(Value, Value) -> Value| {
        let (mut out, mut i) = (Vec::new(), 0);
        while let Some((next, k, v)) = t.next(i) {
            out.push(f(k, v));
            i = next;
        }
        r.heap.list(out)
    };
    Ok(Some(match (name, t.0.set) {
        ("has", _) => Value::Bool(t.get(&arg(a, 0)).is_some()),
        ("get", false) => t.get(&arg(a, 0)).unwrap_or_default(),
        ("set", false) => {
            r.room(at, 256)?;
            t.set(arg(a, 0), arg(a, 1));
            Value::Table(t.clone())
        }
        ("add", true) => {
            r.room(at, 256)?;
            t.set(arg(a, 0), arg(a, 0));
            Value::Table(t.clone())
        }
        ("delete", _) => Value::Bool(t.remove(&arg(a, 0))),
        ("clear", _) => {
            t.clear();
            Value::Undefined
        }
        ("keys", _) => all(r, &|k, _| k),
        ("values", _) => all(r, &|_, v| v),
        ("entries", _) => {
            r.room(at, t.len() * 256)?;
            let heap = &r.heap;
            all(r, &|k, v| heap.list(vec![k, v]))
        }
        ("forEach", _) => {
            let mut i = 0;
            while let Some((next, k, v)) = t.next(i) {
                r.call(&arg(a, 0), Value::Undefined, &[v, k, Value::Table(t.clone())], at)?;
                i = next;
            }
            Value::Undefined
        }
        _ => return Ok(None),
    }))
}

// ----- Numbers as texts

/// `toFixed`: a number halfway goes up, away from nothing.
fn to_fixed(n: f64, digits: usize) -> String {
    if !n.is_finite() || n.abs() >= 1e21 {
        return number_text(n);
    }
    let long = format!("{:.*}", digits + 40, n.abs());
    let cut = long.len() - 40;
    let (kept, rest) = long.split_at(cut);
    let halfway = rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0');
    let body = if halfway {
        // Up by one in the last place.
        let mut bytes: Vec<u8> = kept.trim_end_matches('.').bytes().collect();
        let mut carry = true;
        for b in bytes.iter_mut().rev().filter(|b| b.is_ascii_digit()) {
            if !carry {
                break;
            }
            carry = *b == b'9';
            *b = if carry { b'0' } else { *b + 1 };
        }
        let text = String::from_utf8(bytes).unwrap_or_default();
        if carry { format!("1{text}") } else { text }
    } else {
        format!("{:.digits$}", n.abs())
    };
    let nothing = body.bytes().all(|b| matches!(b, b'0' | b'.'));
    if n < 0.0 && !(nothing && n == 0.0) { format!("-{body}") } else { body }
}

fn in_base(n: f64, radix: u32) -> String {
    if radix == 10 || !n.is_finite() {
        return number_text(n);
    }
    let base = f64::from(radix);
    let digit = |d: f64| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Below the base.
        char::from_digit(d as u32, radix).unwrap_or('0')
    };
    let mut whole = n.abs().trunc();
    let mut head: Vec<char> = Vec::new();
    while whole >= 1.0 {
        head.push(digit(whole % base));
        whole = (whole / base).trunc();
    }
    if head.is_empty() {
        head.push('0');
    }
    let mut out: String = if n < 0.0 { "-".to_owned() } else { String::new() };
    out.extend(head.iter().rev());
    let mut rest = n.abs().fract();
    if rest > 0.0 {
        out.push('.');
        // As many as tell the number from those beside it.
        let mut step = (n.abs().next_up() - n.abs()) / 2.0;
        loop {
            rest *= base;
            step *= base;
            let d = rest.trunc();
            rest -= d;
            if rest > 0.5 && rest + step > 1.0 {
                out.push(digit(d + 1.0));
                break;
            }
            out.push(digit(d));
            if rest < step {
                break;
            }
        }
    }
    out
}

fn parse_float(text: &str) -> f64 {
    let t = text.trim_start();
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    let sign = t.len() - body.len();
    if body.starts_with("Infinity") {
        return if t.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let mut n = digits(body);
    if body[n..].starts_with('.') {
        let more = digits(&body[n + 1..]);
        n += if n + more > 0 { 1 + more } else { 0 };
    }
    if n > 0
        && let Some(power) = body[n..].strip_prefix(['e', 'E'])
    {
        let signed = usize::from(power.starts_with(['+', '-']));
        let len = digits(&power[signed..]);
        if len > 0 {
            n += 1 + signed + len;
        }
    }
    if n == 0 { f64::NAN } else { text_number(&t[..sign + n]) }
}

fn parse_int(text: &str, radix: f64) -> f64 {
    let t = text.trim_start();
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    let hex = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X"));
    let (body, radix) = match (int(radix), hex) {
        (0 | 16, Some(hex)) => (hex, 16),
        (0, None) => (body, 10),
        (r, _) => (body, r),
    };
    let Some(radix) = u32::try_from(radix).ok().filter(|r| (2..=36).contains(r)) else { return f64::NAN };
    let end = body.find(|c: char| !c.is_digit(radix)).unwrap_or(body.len());
    if end == 0 {
        return f64::NAN;
    }
    let n = crate::value::whole_number(&body[..end], radix);
    if t.starts_with('-') { -n } else { n }
}

// ----- JSON

fn json_text(t: &str, out: &mut String) {
    use std::fmt::Write;
    out.push('"');
    for c in t.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c < ' ' => write!(out, "\\u{:04x}", u32::from(c)).expect("a text takes all"),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Writes a value as JSON; false for one JSON has no form for.
fn json(r: &mut Run<'_>, v: &Value, indent: &str, depth: usize, out: &mut String, at: u32) -> Eval<bool> {
    if depth > 200 {
        return Err(
            r.error(at, "this holds itself, or too many things in one another, to be written as JSON")
        );
    }
    r.room(at, out.len())?;
    r.step(at)?;
    let line = |out: &mut String, depth: usize| {
        if !indent.is_empty() {
            out.push('\n');
            out.push_str(&indent.repeat(depth));
        }
    };
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&if n.is_finite() { number_text(*n) } else { "null".to_owned() }),
        Value::Text(t) => json_text(t.as_str(), out),
        Value::List(l) => {
            out.push('[');
            let items = l.to_vec();
            for (i, v) in items.iter().enumerate() {
                out.push_str(if i > 0 { "," } else { "" });
                line(out, depth + 1);
                if !json(r, v, indent, depth + 1, out, at)? {
                    out.push_str("null");
                }
            }
            if !items.is_empty() {
                line(out, depth);
            }
            out.push(']');
        }
        Value::Object(_) | Value::Table(_) => {
            let o = if let Value::Object(o) = v { o.entries() } else { Vec::new() };
            out.push('{');
            let mut first = true;
            for (k, v) in o {
                let start = out.len();
                out.push_str(if first { "" } else { "," });
                line(out, depth + 1);
                json_text(&k, out);
                out.push_str(if indent.is_empty() { ":" } else { ": " });
                if json(r, &v, indent, depth + 1, out, at)? {
                    first = false;
                } else {
                    out.truncate(start);
                }
            }
            if !first {
                line(out, depth);
            }
            out.push('}');
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// No zero before other digits, and digits on both sides of a point.
fn is_json_number(word: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let body = word.strip_prefix('-').unwrap_or(word);
    let (body, power) = body.split_once(['e', 'E']).map_or((body, None), |(b, p)| (b, Some(p)));
    let (whole, part) = body.split_once('.').map_or((body, None), |(w, p)| (w, Some(p)));
    digits(whole)
        && (whole == "0" || !whole.starts_with('0'))
        && part.is_none_or(digits)
        && power.is_none_or(|p| digits(p.strip_prefix(['+', '-']).unwrap_or(p)))
}

struct Json<'a> {
    heap: &'a Heap,
    text: &'a [u8],
    i: usize,
    depth: usize,
}

impl Json<'_> {
    fn blank(&mut self) {
        while matches!(self.text.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn whole(&mut self) -> Result<Value, String> {
        let v = self.value()?;
        self.blank();
        if self.i < self.text.len() { Err(self.wrong("something stands after it")) } else { Ok(v) }
    }

    fn wrong(&self, what: &str) -> String {
        format!("{what} at {}", self.i + 1)
    }

    fn eat(&mut self, b: u8) -> bool {
        self.blank();
        let there = self.text.get(self.i) == Some(&b);
        self.i += usize::from(there);
        there
    }

    fn value(&mut self) -> Result<Value, String> {
        self.blank();
        self.depth += 1;
        if self.depth > 200 {
            return Err(self.wrong("too many things in one another"));
        }
        let v = match self.text.get(self.i) {
            Some(b'"') => {
                let t = self.string()?;
                self.heap.text(t)
            }
            Some(b'[') => {
                self.i += 1;
                let mut items = Vec::new();
                if !self.eat(b']') {
                    loop {
                        items.push(self.value()?);
                        if self.eat(b']') {
                            break;
                        }
                        if !self.eat(b',') {
                            return Err(self.wrong(", or ] is missing"));
                        }
                    }
                }
                self.heap.list(items)
            }
            Some(b'{') => {
                self.i += 1;
                let o: ObjectValue = self.heap.object();
                if !self.eat(b'}') {
                    loop {
                        self.blank();
                        let key = self.string()?;
                        if !self.eat(b':') {
                            return Err(self.wrong(": is missing"));
                        }
                        let v = self.value()?;
                        o.set(&key.as_str().into(), v);
                        if self.eat(b'}') {
                            break;
                        }
                        if !self.eat(b',') {
                            return Err(self.wrong(", or } is missing"));
                        }
                    }
                }
                Value::Object(o)
            }
            _ => {
                let rest = &self.text[self.i..];
                let n = rest.iter().take_while(|b| b.is_ascii_alphanumeric() || b"+-.".contains(b)).count();
                let word = std::str::from_utf8(&rest[..n]).unwrap_or_default();
                let v = match word {
                    "null" => Value::Null,
                    "true" => Value::Bool(true),
                    "false" => Value::Bool(false),
                    w if is_json_number(w) => {
                        Value::Number(w.parse().map_err(|_| self.wrong("a number is wrong"))?)
                    }
                    _ => return Err(self.wrong("a value is missing")),
                };
                self.i += n;
                v
            }
        };
        self.depth -= 1;
        Ok(v)
    }

    fn string(&mut self) -> Result<String, String> {
        if self.text.get(self.i) != Some(&b'"') {
            return Err(self.wrong("a text is missing"));
        }
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let b = *self.text.get(self.i).ok_or_else(|| self.wrong("a text has no end"))?;
            self.i += 1;
            match b {
                b'"' => return String::from_utf8(out).map_err(|_| self.wrong("a text is wrong")),
                b'\\' => {
                    let e = *self.text.get(self.i).ok_or_else(|| self.wrong("a text has no end"))?;
                    self.i += 1;
                    let c = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'"' | b'\\' | b'/' => char::from(e),
                        b'u' => self.unit()?,
                        _ => return Err(self.wrong("a \\ is wrong")),
                    };
                    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                b if b < b' ' => return Err(self.wrong("a text has no end on its line")),
                b => out.push(b),
            }
        }
    }

    /// `\uXXXX`, two of them where one character needs two.
    fn unit(&mut self) -> Result<char, String> {
        let mut read = || {
            let digits = self.text.get(self.i..self.i + 4).and_then(|d| std::str::from_utf8(d).ok());
            let unit = digits.and_then(|d| u16::from_str_radix(d, 16).ok());
            self.i += 4;
            unit.ok_or_else(|| format!("a \\u is wrong at {}", self.i))
        };
        let first = read()?;
        let mut units = vec![first];
        if (0xD800..0xDC00).contains(&first) && self.text.get(self.i..self.i + 2) == Some(b"\\u") {
            self.i += 2;
            let digits = self.text.get(self.i..self.i + 4).and_then(|d| std::str::from_utf8(d).ok());
            units.extend(digits.and_then(|d| u16::from_str_radix(d, 16).ok()));
            self.i += 4;
        }
        Ok(char::decode_utf16(units).next().and_then(Result::ok).unwrap_or(char::REPLACEMENT_CHARACTER))
    }
}
