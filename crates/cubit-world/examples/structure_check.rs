//! Checks Cubit's structure file readers and writers against real files:
//! every file under the given folders must read, and must come back the
//! same through each format Cubit writes (positions without a block come
//! back as air from Sponge and Litematica files, which have no gaps).
//!
//!   cargo run --release -p cubit-world --example structure_check -- <folder-or-file>... [--show]
//!
//! `tools/structures/fetch.mjs` gathers the test files: every structure of
//! each corpus server jar, and files other tools wrote. `--show` prints each
//! file's size, version and contents.
//!
//!   cargo run --release -p cubit-world --example structure_check -- --same <expected> <actual>
//!
//! compares two files instead: `expected` translated to `actual`'s game
//! version must hold the same block at every position it has a block for,
//! the same block entity data and as many entities; the app check uses it to
//! compare what was pasted and saved with the file it came from.
use std::path::{Path, PathBuf};

use cubit_chunk::BlockState;
use cubit_nbt::{Compound, Tag};
use cubit_world::clipboard::Clipboard;
use cubit_world::structure::{self, Format};

fn files(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let mut entries: Vec<_> =
            std::fs::read_dir(path).expect("readable folder").flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            files(&p, out);
        }
    } else if structure::Format::for_name(&path.to_string_lossy()).is_some() {
        out.push(path.to_owned());
    }
}

/// A compound as text with its keys sorted at every depth: key order
/// carries no meaning in NBT.
fn canonical(c: &Compound) -> String {
    fn tag(t: &Tag) -> String {
        match t {
            Tag::Compound(c) => canonical(c),
            Tag::List(l) => format!("[{}]", l.iter().map(tag).collect::<Vec<_>>().join(",")),
            other => format!("{other:?}"),
        }
    }
    let mut parts: Vec<String> = c.iter().map(|(k, v)| format!("{k:?}:{}", tag(v))).collect();
    parts.sort();
    format!("{{{}}}", parts.join(","))
}

/// Where the copy back differs from the original, or `None`.
fn difference(a: &Clipboard, b: &Clipboard, gaps_kept: bool) -> Option<String> {
    if a.size() != b.size() || a.data_version() != b.data_version() {
        return Some(format!(
            "size {:?} dv {} came back {:?} dv {}",
            a.size(),
            a.data_version(),
            b.size(),
            b.data_version()
        ));
    }
    let air = BlockState::new("minecraft:air");
    let [sx, sy, sz] = a.size().map(|v| i32::try_from(v).unwrap_or(0));
    for y in 0..sy {
        for z in 0..sz {
            for x in 0..sx {
                let want = a.block([x, y, z]).or(if gaps_kept { None } else { Some(&air) });
                if want != b.block([x, y, z]) {
                    return Some(format!("{x} {y} {z}: {want:?} came back {:?}", b.block([x, y, z])));
                }
            }
        }
    }
    let strip = |c: &Clipboard| {
        let mut v: Vec<_> = c
            .block_entity_list()
            .iter()
            .map(|(p, d)| {
                let mut d = d.clone();
                for k in ["x", "y", "z"] {
                    d.remove(k);
                }
                (*p, canonical(&d))
            })
            .collect();
        v.sort();
        v
    };
    if strip(a) != strip(b) {
        let (sa, sb) = (strip(a), strip(b));
        let first = sa.iter().zip(&sb).find(|(x, y)| x != y).map(|(x, y)| {
            format!(
                "{x:?}
      came back {y:?}"
            )
        });
        return Some(format!(
            "block entities differ ({} came back {}){}",
            a.block_entity_count(),
            b.block_entity_count(),
            first
                .map(|f| format!(
                    ":
      {f}"
                ))
                .unwrap_or_default()
        ));
    }
    let ents = |c: &Clipboard| {
        let mut v: Vec<String> = c
            .entities()
            .iter()
            .map(|e| {
                let mut e = e.clone();
                e.remove("UUID");
                canonical(&e)
            })
            .collect();
        v.sort();
        v
    };
    if ents(a) != ents(b) {
        return Some(format!("entities differ ({} came back {})", a.entity_count(), b.entity_count()));
    }
    None
}

/// `--same expected actual`: whether `actual` holds what `expected` does, in its own version.
fn same(expected: &Path, actual: &Path) -> bool {
    let read = |p: &Path| {
        structure::read(&std::fs::read(p).expect("readable file")).expect("a structure file Cubit reads")
    };
    let (want, got) = (read(expected), read(actual));
    let (want, translation) = want.for_version(got.data_version());
    let mut problems = Vec::new();
    if want.size() != got.size() {
        problems.push(format!("size {:?}, expected {:?}", got.size(), want.size()));
    } else {
        let [sx, sy, sz] = want.size().map(|v| i32::try_from(v).unwrap_or(0));
        for y in 0..sy {
            for z in 0..sz {
                for x in 0..sx {
                    if let Some(w) = want.block([x, y, z])
                        && Some(w) != got.block([x, y, z])
                    {
                        problems.push(format!(
                            "{x} {y} {z}: {:?}, expected {w}",
                            got.block([x, y, z]).map(ToString::to_string)
                        ));
                    }
                }
            }
        }
        let data = |c: &Clipboard| {
            let mut v: Vec<_> = c
                .block_entity_list()
                .iter()
                .map(|(p, d)| {
                    let mut d = d.clone();
                    for k in ["x", "y", "z", "keepPacked"] {
                        d.remove(k);
                    }
                    (*p, canonical(&d))
                })
                .collect();
            v.sort();
            v
        };
        if data(&want) != data(&got) {
            problems.push(format!(
                "block entities differ:
    expected {:?}
    found    {:?}",
                data(&want),
                data(&got)
            ));
        }
        if want.entity_count() != got.entity_count() {
            problems.push(format!("{} entities, expected {}", got.entity_count(), want.entity_count()));
        }
    }
    println!(
        "{} against {}: translated from data version {} ({} kinds changed), {}",
        actual.display(),
        expected.display(),
        read(expected).data_version(),
        translation.changed,
        if problems.is_empty() { "the same".to_owned() } else { format!("{} differences", problems.len()) }
    );
    let shown = std::env::var("CUBIT_SHOW_ALL").map_or(10, |_| usize::MAX);
    for p in problems.iter().take(shown) {
        println!("  {p}");
    }
    problems.is_empty()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, expected, actual] = args.as_slice()
        && flag == "--same"
    {
        std::process::exit(if same(Path::new(expected), Path::new(actual)) { 0 } else { 1 });
    }
    let show = args.iter().any(|a| a == "--show");
    let mut all = Vec::new();
    for a in args.iter().filter(|a| !a.starts_with("--")) {
        files(Path::new(a), &mut all);
    }
    let (mut read, mut refused, mut failed) = (0usize, Vec::new(), Vec::new());
    for path in &all {
        let clip = match structure::read(&std::fs::read(path).expect("readable file")) {
            Ok(c) => c,
            Err(e) => {
                refused.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        read += 1;
        if show {
            let (solid, known) = clip.counts();
            println!(
                "{}: {:?} dv {} kinds {} blocks {solid} known {known} block entities {} entities {}",
                path.display(),
                clip.size(),
                clip.data_version(),
                clip.palette().len(),
                clip.block_entity_count(),
                clip.entity_count()
            );
            for state in clip.palette() {
                println!("    {state}");
            }
            for (id, pos) in clip.entity_positions() {
                println!("    {id} at {pos:?}");
            }
        }
        for (format, gaps_kept) in
            [(Format::Sponge, false), (Format::Structure, true), (Format::Litematica, false)]
        {
            let back = structure::write(&clip, format, "Check").and_then(|bytes| structure::read(&bytes));
            let problem = match back {
                Ok(b) => difference(&clip, &b, gaps_kept),
                Err(e) => Some(e.to_string()),
            };
            if let Some(p) = problem {
                failed.push(format!("{} as {format:?}: {p}", path.display()));
            }
        }
    }
    println!(
        "{} files: {read} read and written back in 3 formats, {} refused, {} round trips failed",
        all.len(),
        refused.len(),
        failed.len()
    );
    for r in refused.iter().take(20) {
        println!("  refused {r}");
    }
    for f in failed.iter().take(20) {
        println!("  failed {f}");
    }
    if !failed.is_empty() {
        std::process::exit(1);
    }
}
