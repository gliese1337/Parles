//! The virtual machine: reads a compiled program from standard input (or
//! from the file named as the only argument), runs it, and prints the stack
//! it leaves, top first.

use parles::vm::{format_stack, load_program, run_program, LoadError};
use std::io::{BufWriter, Read, Write};
use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = match args.as_slice() {
        [] => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text).map(|_| text)
        }
        [path] => std::fs::read_to_string(path),
        _ => {
            eprintln!("usage: parlesvm [program]  (reads standard input without an argument)");
            exit(2);
        }
    };
    let text = match text {
        Ok(text) => text,
        Err(e) => {
            eprintln!("VM: cannot read the program: {}", e);
            exit(1);
        }
    };
    let program = match load_program(&text) {
        Ok(loaded) => loaded,
        Err(LoadError::NoProgram) => {
            println!("VM: No Program");
            return;
        }
        Err(e) => {
            eprintln!("VM: invalid program: {}", e);
            exit(1);
        }
    };
    let stdout = std::io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let result = run_program(&program, &mut out);
    let finished = match &result {
        Ok(stack) => writeln!(out, "Final Stack: {}", format_stack(stack)),
        Err(_) => Ok(()),
    };
    if finished.and_then(|_| out.flush()).is_err() {
        exit(1);
    }
    if let Err(e) = result {
        eprintln!("VM: {}", e);
        exit(1);
    }
}
