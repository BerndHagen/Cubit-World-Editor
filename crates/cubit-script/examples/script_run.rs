//! Runs each script of a file and writes what it prints to another, with `!`
//! and why at the end of one that fails: `tools/gate/script.mjs`
//! compares that with what Node.js prints.

use cubit_script::{Heap, Host, Value};

#[derive(Default)]
struct Paper(String, u32);

impl Host for Paper {
    fn globals(&mut self, _: &Heap) -> Vec<(&'static str, Value)> {
        Vec::new()
    }

    fn call(&mut self, _: &Heap, _: u32, _: &[Value]) -> Result<Value, String> {
        Ok(Value::Undefined)
    }

    fn print(&mut self, line: &str) {
        self.0.push_str(line);
        self.0.push('\n');
    }

    fn tick(&mut self) -> Result<(), String> {
        // Some three million steps: none of the gate's scripts needs as many.
        self.1 += 1;
        if self.1 > 200 { Err("it goes on and on".to_owned()) } else { Ok(()) }
    }
}

/// Stands between scripts, and between what they print.
const PARTING: &str = "\u{1}";

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let (from, to) = (args.next().expect("the scripts"), args.next().expect("where to write"));
    let source = std::fs::read_to_string(from)?;
    let said: Vec<String> = source
        .split(PARTING)
        .map(|script| {
            let mut paper = Paper::default();
            let started = std::time::Instant::now();
            if let Err(e) = cubit_script::run(script, &mut paper, 1, cubit_script::MEMORY) {
                paper.0.push_str(&format!("!{e}\n"));
            }
            if started.elapsed().as_secs() >= 2 {
                eprintln!("{:?} for {script}", started.elapsed());
            }
            paper.0
        })
        .collect();
    std::fs::write(to, said.join(PARTING))
}
