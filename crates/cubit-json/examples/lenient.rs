//! Reads texts as the game's lenient parser would, for
//! tools/gate/lenient-json.mjs: a text's UTF-8 in hexadecimal on each line
//! of standard input; its value, or `refused`, on each line of output.

use std::fmt::Write;
use std::io::Read;

use cubit_json::{Json, parse_lenient};

fn hex(s: &str, out: &mut String) {
    for b in s.bytes() {
        let _ = write!(out, "{b:02x}");
    }
}

fn show(json: &Json, out: &mut String) {
    match json {
        Json::Null => out.push('z'),
        Json::Bool(b) => out.push(if *b { 't' } else { 'f' }),
        Json::Number(n) => _ = write!(out, "n{:016x}", n.to_bits()),
        Json::String(s) => {
            out.push('s');
            hex(s, out);
        }
        Json::Array(items) => {
            out.push('[');
            for i in items {
                show(i, out);
                out.push(',');
            }
            out.push(']');
        }
        Json::Object(entries) => {
            out.push('{');
            for (k, v) in entries {
                hex(k, out);
                out.push(':');
                show(v, out);
                out.push(',');
            }
            out.push('}');
        }
    }
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("text on standard input");
    let mut out = String::new();
    for line in input.lines() {
        let bytes: Vec<u8> =
            (0..line.len() / 2).map(|i| u8::from_str_radix(&line[2 * i..2 * i + 2], 16).unwrap()).collect();
        match parse_lenient(std::str::from_utf8(&bytes).expect("UTF-8")) {
            Ok(json) => show(&json, &mut out),
            Err(_) => out.push_str("refused"),
        }
        out.push('\n');
    }
    print!("{out}");
}
