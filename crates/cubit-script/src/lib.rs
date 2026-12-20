//! Scripts in JavaScript's syntax, run by an interpreter of Cubit's own.
//!
//! A script is another person's work that somebody wants to try on a world
//! they care for. So it runs in here and nowhere else: it has no files, no
//! network and no other program, only what the [`Host`] gives it by name. It
//! may take so much memory and no more, and the host is asked again and
//! again whether it shall go on, so it can always be stopped. A script that
//! fails says why and where ([`ScriptError`]).
//!
//! The language is JavaScript without classes, regular expressions, modules,
//! generators and promises, each named where a script uses it. What there
//! is does what JavaScript does: `tools/gate/script.mjs` has Node.js run the
//! same scripts.
//!
//! [`Head`] reads what a script says of itself at its top: its name, what it
//! does, and the settings it asks for.

mod builtin;
mod head;
mod lex;
mod parse;
mod resolve;
mod run;
mod tree;
mod value;

use std::rc::Rc;

pub use head::{Head, Kind, Setting};
pub use value::{Heap, ListValue, NativeValue, ObjectValue, TextValue, Value};

use run::{HOST, Run, Thrown};

/// A line and a column (up to 1023) as one number.
fn at(line: u32, column: u32) -> u32 {
    line.min(0x3F_FFFF) << 10 | column.min(1023)
}

/// Why a script did not run to its end, and where in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptError {
    pub message: String,
    /// From 1; 0 where no place in the script is meant.
    pub line: u32,
    pub column: u32,
}

impl ScriptError {
    fn new(message: impl Into<String>, at: u32) -> Self {
        Self { message: message.into(), line: at >> 10, column: at & 1023 }
    }
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line == 0 {
            return write!(f, "{}", self.message);
        }
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ScriptError {}

/// What a script works on: the names it finds beside the language's own.
pub trait Host: Send {
    /// The host's names and what they are, such as an object with functions
    /// ([`Heap::host_function`]) in it.
    fn globals(&mut self, heap: &Heap) -> Vec<(&'static str, Value)>;

    /// Runs the host function of a number. An error is thrown in the script,
    /// which may catch it.
    fn call(&mut self, heap: &Heap, function: u32, args: &[Value]) -> Result<Value, String>;

    /// The thing at a place of what an object goes through
    /// ([`ObjectValue::goes_through`]), 0 its start, and the place to go on
    /// from; `None` at its end.
    fn next(&mut self, heap: &Heap, what: u32, place: u64) -> Option<(u64, Value)> {
        let _ = (heap, what, place);
        None
    }

    /// Takes a line the script prints.
    fn print(&mut self, line: &str);

    /// Asked every few thousand steps: an error stops the script for good.
    fn tick(&mut self) -> Result<(), String>;

    /// Whether the next [`Host::tick`] stops the script: asked within a
    /// single long step, such as writing a list of lists as text.
    fn stopped(&self) -> bool {
        false
    }
}

impl Heap {
    /// A function the host runs under a number ([`Host::call`]).
    pub fn host_function(&self, name: &'static str, number: u32) -> Value {
        Value::Native(NativeValue(name, HOST + number))
    }
}

impl ObjectValue {
    /// Nothing in it can be changed by the script.
    #[must_use]
    pub fn fixed(self) -> Self {
        self.0.frozen.set(true);
        self
    }

    /// `for (... of object)` asks the host for each ([`Host::next`]).
    #[must_use]
    pub fn goes_through(self, what: u32) -> Self {
        self.0.iterated.set(Some(what));
        self
    }
}

/// The stack a script runs on: deep calls, and things that hold one another
/// a million deep as they go. Only what is used of it is taken.
const STACK: usize = 1 << 30;
/// The most memory a script may take, where the host asks for no less.
pub const MEMORY: usize = 512 << 20;

/// Runs a script. `seed` starts `Math.random`, so a script run again does
/// the same; `memory` is the most it may take, up to [`MEMORY`].
pub fn run(source: &str, host: &mut dyn Host, seed: u64, memory: usize) -> Result<(), ScriptError> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("script".to_owned())
            .stack_size(STACK)
            .spawn_scoped(scope, || run_here(source, host, seed, memory.min(MEMORY)));
        match thread {
            Ok(t) => t.join().unwrap_or_else(|_| Err(ScriptError::new("the script failed within Cubit", 0))),
            Err(e) => Err(ScriptError::new(format!("the script did not start: {e}"), 0)),
        }
    })
}

/// Whether a script reads as one, without running it; `names` are the host's.
pub fn check(source: &str, names: &[&str]) -> Result<(), ScriptError> {
    let script = parse::parse(&lex::lex(source)?)?;
    let heap = Heap::new(MEMORY);
    let own = builtin::globals(&heap);
    let known = |name: &str| (names.contains(&name) || own.iter().any(|(n, _)| *n == name)).then_some(0);
    resolve::resolve(&script, &known)
}

fn run_here(source: &str, host: &mut dyn Host, seed: u64, memory: usize) -> Result<(), ScriptError> {
    let script = parse::parse(&lex::lex(source)?)?;
    let heap = Heap::new(memory);
    let mut globals = host.globals(&heap);
    globals.extend(builtin::globals(&heap));
    let place = |name: &str| globals.iter().position(|(n, _)| *n == name).and_then(|i| u32::try_from(i).ok());
    resolve::resolve(&script, &place)?;
    let mut run = Run::new(heap, host, globals, seed);
    let out = run.script(&Rc::new(script));
    let out = out.map_err(|thrown| match thrown {
        Thrown::Value(v, at) => ScriptError::new(run::thrown_text(&v), at),
        Thrown::Stop(why, at) => ScriptError::new(why, at),
        Thrown::Nothing => ScriptError::new("a ?. stands where it cannot", 0),
    });
    run.globals.clear();
    run.heap.made.borrow_mut().take_apart();
    out
}
