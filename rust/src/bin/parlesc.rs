//! The compiler: reads a Parles program from standard input (or from the
//! file named as the only argument) and writes the compiled program to
//! standard output.

use std::io::{Read, Write};
use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = match args.as_slice() {
        [] => {
            let mut source = String::new();
            std::io::stdin().read_to_string(&mut source).map(|_| source)
        }
        [path] => std::fs::read_to_string(path),
        _ => {
            eprintln!("usage: parlesc [program.par]  (reads standard input without an argument)");
            exit(2);
        }
    };
    let source = match source {
        Ok(source) => source,
        Err(e) => {
            eprintln!("Cannot read the program: {}", e);
            exit(1);
        }
    };
    match parles::compile(&source) {
        Ok(compiled) => {
            let text = parles::serialize(&compiled.prog, compiled.entry);
            if writeln!(std::io::stdout(), "{}", text).is_err() {
                exit(1);
            }
        }
        Err(e) => {
            eprintln!("{}", e);
            exit(1);
        }
    }
}
