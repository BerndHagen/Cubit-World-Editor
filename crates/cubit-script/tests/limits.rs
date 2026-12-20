//! A script can take neither the time nor the memory nor the stack of Cubit.

use std::time::{Duration, Instant};

use cubit_script::{Heap, Host, ScriptError, Value};

struct Clock {
    lines: Vec<String>,
    until: Instant,
}

impl Host for Clock {
    fn globals(&mut self, heap: &Heap) -> Vec<(&'static str, Value)> {
        let numbers = heap.object().goes_through(0);
        vec![("numbers", Value::Object(numbers)), ("refuse", heap.host_function("refuse", 0))]
    }

    fn call(&mut self, _: &Heap, _: u32, _: &[Value]) -> Result<Value, String> {
        Err("not today".to_owned())
    }

    fn next(&mut self, _: &Heap, _: u32, place: u64) -> Option<(u64, Value)> {
        #[allow(clippy::cast_precision_loss)]
        (place < 4).then_some((place + 1, Value::Number(place as f64)))
    }

    fn print(&mut self, line: &str) {
        self.lines.push(line.to_owned());
    }

    fn stopped(&self) -> bool {
        Instant::now() > self.until
    }

    fn tick(&mut self) -> Result<(), String> {
        if Instant::now() > self.until { Err("stopped".to_owned()) } else { Ok(()) }
    }
}

const SMALL: usize = 32 << 20;

fn run(source: &str) -> (Result<(), ScriptError>, Vec<String>) {
    run_in(source, SMALL, Duration::from_millis(400))
}

fn run_in(source: &str, memory: usize, time: Duration) -> (Result<(), ScriptError>, Vec<String>) {
    let mut clock = Clock { lines: Vec::new(), until: Instant::now() + time };
    let out = cubit_script::run(source, &mut clock, 7, memory);
    (out, clock.lines)
}

#[test]
fn what_never_ends_is_stopped() {
    for source in [
        "while (true) {}",
        "for (;;) ;",
        "while (true) { try { while (true) {} } catch (e) {} finally {} }",
        "const l = [1]; for (const x of l) { l.push(1); l.shift(); l.unshift(0); }",
        "const f = () => { while (1) ; }; [1].map(f);",
        "let a = 0; do a++; while (a >= 0)",
        "let l = new Array(400000).fill(0); while (true) l.indexOf(1);",
        "let l = new Array(400000).fill(0); while (true) l.unshift(l.pop());",
        "let l = ['x'.repeat(1000)]; for (let i = 0; i < 12; i++) l = [l, l]; while (true) String(l);",
        "const m = new Map([[1, 1]]); for (const [k] of m) { m.delete(k); m.set(k + 1, 1); }",
    ] {
        let started = Instant::now();
        let e = run(source).0.expect_err(source);
        assert_eq!(e.message, "stopped", "{source}");
        assert!(started.elapsed() < Duration::from_secs(5), "{source}: {:?}", started.elapsed());
    }
}

/// One step alone may take long: it is stopped within it.
#[test]
fn a_single_long_step_is_stopped() {
    for rest in ["String(l);", "l.join();", "JSON.stringify(l);", "'' + l;", "[l, l].sort();"] {
        let source =
            format!("let l = [1, 2, 3]; for (let i = 0; i < 45; i++) l = [l, l]; {rest} while (true);");
        let started = Instant::now();
        let e = run_in(&source, cubit_script::MEMORY, Duration::from_millis(400)).0.expect_err(rest);
        assert_eq!(e.message, "stopped", "{rest}");
        assert!(started.elapsed() < Duration::from_secs(2), "{rest}: {:?}", started.elapsed());
    }
}

#[test]
fn what_takes_too_much_is_stopped() {
    for source in [
        "let t = 'x'; while (true) t += t;",
        "const l = []; while (true) l.push('a text of its own ' + l.length);",
        "let l = [1]; while (true) l = l.concat(l);",
        "let l = [1]; while (true) l = [...l, ...l];",
        "const l = []; l[4000000000] = 1;",
        "'x'.repeat(2 ** 31);",
        "'x'.padStart(2 ** 31);",
        "new Array(2 ** 31);",
        "Array.from({ length: 2 ** 31 });",
        "const o = {}; let i = 0; while (true) o['key' + i++] = i;",
        "const m = new Map(); const t = 'x'.repeat(100000); let i = 0; while (true) m.set(t + i++, 1);",
        "let l = []; while (true) l = [l, l.length];",
        "let t = 'x'.repeat(1000000); t.replaceAll('', t);",
        "let t = 'ab'.repeat(5000000); while (true) t = JSON.stringify([t, t]);",
        "let l = ['x']; for (let i = 0; i < 50; i++) l = [l, l]; print(String(l).length); while (1);",
        "let l = ['x']; for (let i = 0; i < 50; i++) l = [l, l]; '' + l; while (1);",
        "let l = ['x']; for (let i = 0; i < 50; i++) l = [l, l]; l.join('-'); while (1);",
        "let l = ['x']; for (let i = 0; i < 50; i++) l = [l, l]; JSON.stringify(l);",
        "const fs = []; while (true) { const big = 'y'.repeat(1000) + fs.length; fs.push(() => big); }",
    ] {
        let e = run(source).0.expect_err(source);
        assert!(e.message.contains("memory") || e.message == "stopped", "{source}: {e}");
    }
}

#[test]
fn a_catch_does_not_hold_what_stops_it() {
    let (out, lines) = run(
        "try { let t = 'x'; while (true) t += t; } catch { print('caught'); } finally { print('f'); } print('on');",
    );
    assert!(out.unwrap_err().message.contains("memory"));
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn what_stands_too_deep_is_refused() {
    let nested = |open: &str, close: &str, n: usize| format!("{}1{}", open.repeat(n), close.repeat(n));
    for source in [
        nested("(", ")", 100_000),
        nested("[", "]", 100_000),
        format!("{}1", "-".to_owned() + &" - ".repeat(100_000)),
        format!("{}1", "!".repeat(100_000)),
        format!("1{}", " + 1".repeat(100_000)),
        format!("1{}", " ** 1".repeat(100_000)),
        format!("let a = {{}}; a{}", "?.a".repeat(100_000)),
        format!("let a = 1; {}", "if (a) ".repeat(100_000)),
        format!("{}{}", "{".repeat(100_000), "}".repeat(100_000)),
        format!("{}1", "a = ".repeat(100_000)),
        format!("{}1", "1 ? 1 : ".repeat(100_000)),
        format!("{}1", "() => ".repeat(100_000)),
        "`${".repeat(100_000),
        "let x = [".repeat(100_000),
    ] {
        let started = Instant::now();
        assert!(run(&source).0.is_err(), "{}", &source[..20]);
        assert!(started.elapsed() < Duration::from_secs(2), "{}: {:?}", &source[..20], started.elapsed());
    }
    // As long as may be, in as many calls as may be.
    let long = format!(
        "const f = (n) => 1{} + f(n + 1); try {{ f(0); }} catch (e) {{ print(e.message); }}",
        " + n".repeat(3_900)
    );
    let (out, lines) = run(&long);
    out.unwrap();
    assert!(lines[0].contains("too deep"), "{lines:?}");
}

#[test]
fn a_million_things_in_one_another_go_again() {
    for source in [
        "let l = null; for (let i = 0; i < 1000000; i++) l = { l }; print('made'); l = null; print('gone');",
        "let l = []; for (let i = 0; i < 1000000; i++) l = [l]; print('made'); l = 0; print('gone');",
        "const a = {}; const b = { a }; a.b = b; a.f = () => a; print('made'); print('gone');",
        "let f = () => 0; for (let i = 0; i < 1000000; i++) { const g = f; f = () => g; } print('made'); f = 0; print('gone');",
    ] {
        let (out, lines) = run_in(source, cubit_script::MEMORY, Duration::from_secs(60));
        assert_eq!((out, lines), (Ok(()), vec!["made".to_owned(), "gone".to_owned()]), "{source}");
    }
}

#[test]
fn an_error_says_its_line() {
    for (source, line, words) in [
        ("let a = 1;\na.b.c = 2;", 2, "undefined"),
        ("print(1);\n\nnothing_here();", 3, "nothing_here"),
        ("const a = 1;\na = 2;", 2, "a"),
        ("print('a);", 1, "text"),
        ("let a = [1,\n2;", 2, ""),
        ("\n\nrefuse();", 3, "not today"),
        ("throw new Error('mine');", 1, "mine"),
        ("class A {}", 1, "classes"),
        ("let a = /x/;", 1, "regular expressions"),
        ("import x from 'y';", 1, "alone"),
        ("const f = () => { break; };", 1, "loop"),
        ("\nlet x = 5 in 3;", 2, "in"),
    ] {
        let e = run(source).0.expect_err(source);
        assert_eq!(e.line, line, "{source}: {e}");
        assert!(e.message.contains(words), "{source}: {e}");
    }
    assert_eq!(run("try { refuse(); } catch (e) { print(e.message); }").1, ["not today"]);
    assert_eq!(
        run("for (const n of numbers) print(n); print([...numbers].length);").1,
        ["0", "1", "2", "3", "4"]
    );
}

#[test]
fn what_is_printed_is_short_enough_to_read() {
    let source = "let l = ['x']; for (let i = 0; i < 50; i++) l = [l, l, l]; print(l, { a: [1, 'b'], m: new Map([['k', 2]]) }); print(new Array(5000).fill('ab')); throw l;";
    let (out, lines) = run(source);
    assert!(lines[0].ends_with(r#"{a: [1, "b"], m: Map {"k" => 2}}"#), "{}", lines[0]);
    assert!(lines[1].ends_with("... 4900 more]"), "{}", lines[1]);
    assert!(lines.iter().all(|l| l.len() < 50_000) && out.unwrap_err().message.len() < 10_000);
}

#[test]
fn a_script_run_again_does_the_same() {
    let source = "print([1, 2, 3].map(() => Math.random()).join());";
    assert_eq!(run(source).1, run(source).1);
}
