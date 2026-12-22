//! Translates Java commands to Bedrock's, a line each: `=` and the command,
//! `~` and one that loses a style, or `!` and what stands in the way:
//! cargo run --release -p cubit-bedrock --example command < commands.txt
use std::io::BufRead;

fn main() {
    for line in std::io::stdin().lock().lines().map_while(Result::ok).filter(|l| !l.is_empty()) {
        match cubit_bedrock::commands::to_bedrock(&line) {
            Ok(c) => println!("{} {}", if c.plainer { "~" } else { "=" }, c.text.replace('\n', "\\n")),
            Err(why) => println!("! {why}"),
        }
    }
}
