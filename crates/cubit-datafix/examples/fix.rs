//! Brings block entities and items into 26.3's form, for
//! tools/gate/text-fix.mjs: `block_entity` or `item`, the data version and
//! the SNBT's UTF-8 in hexadecimal on each line of standard input; what
//! comes out on each line of output.

use std::fmt::Write;
use std::io::Read;

use cubit_datafix::{Report, legacy, old};
use cubit_nbt::Tag;

const V26_3: i32 = 5023;

fn text(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match u32::from(c) {
            n if !(0x20..=0x7e).contains(&n) || c == '"' || c == '\\' => _ = write!(out, "\\u{{{n:x}}}"),
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn show(tag: &Tag, out: &mut String) {
    match tag {
        Tag::Compound(c) => {
            let mut entries: Vec<(String, &Tag)> = c.iter().map(|(k, v)| (k.to_string(), v)).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            out.push('{');
            for (k, v) in entries {
                text(&k, out);
                out.push(':');
                show(v, out);
                out.push(',');
            }
            out.push('}');
        }
        Tag::List(l) => {
            out.push('[');
            for t in l.iter() {
                show(t, out);
                out.push(',');
            }
            out.push(']');
        }
        Tag::String(s) => text(&s.to_string_lossy(), out),
        other => {
            let name = format!("{:?}", other.kind()).to_uppercase();
            let _ = write!(out, "{name}{}", cubit_nbt::snbt::to_snbt(other));
        }
    }
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("text on standard input");
    let mut out = String::new();
    for line in input.lines() {
        let mut parts = line.split(' ');
        let (kind, version, hex) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
        let version: i32 = version.parse().expect("a data version");
        let bytes: Vec<u8> =
            (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        let snbt = std::str::from_utf8(&bytes).expect("UTF-8");
        let Ok(Tag::Compound(mut c)) = cubit_nbt::snbt::parse(snbt) else { panic!("no compound: {snbt}") };
        let mut report = Report::default();
        let is_item = kind == "item";
        let mut from = version;
        if from <= 1343 {
            if is_item {
                old::item(&mut c, version);
                legacy::item(&mut c, &mut report);
            } else {
                old::block_entity(&mut c, version);
                legacy::block_entity(&mut c, None, &mut report);
            }
            from = legacy::FLATTENED;
        }
        if is_item {
            cubit_datafix::item(&mut c, from, V26_3, &mut report);
        } else {
            cubit_datafix::block_entity(&mut c, from, V26_3, &mut report);
        }
        show(&Tag::Compound(c), &mut out);
        out.push('\n');
    }
    print!("{out}");
}
