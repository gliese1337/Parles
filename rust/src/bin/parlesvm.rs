//! The virtual machine: runs a compiled program and prints the stack it
//! leaves, top first.
//!
//! ```text
//! parlesvm [program [input]]
//! ```
//!
//! The program is read from the file named, or from standard input if there
//! is no name or the name is `-`.  What the program reads with `read` is the
//! file named as its input, or else whatever is left of standard input,
//! which is nothing if the program itself came from there.

use parles::vm::{format_stack, load_program, run_with, LoadError, Stop};
use std::io::{BufWriter, Read, Write};
use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (program, input) = match args.as_slice() {
        [] => ("-", "-"),
        [program] => (program.as_str(), "-"),
        [program, input] => (program.as_str(), input.as_str()),
        _ => {
            eprintln!("usage: parlesvm [program [input]]  (`-` or nothing is standard input)");
            exit(2);
        }
    };
    let text = if program == "-" {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).map(|_| text)
    } else {
        std::fs::read_to_string(program)
    };
    let mut input: Box<dyn Read> = if input == "-" {
        Box::new(std::io::stdin())
    } else {
        match std::fs::File::open(input) {
            Ok(file) => Box::new(file),
            Err(e) => {
                eprintln!("VM: cannot read the input {}: {}", input, e);
                exit(1);
            }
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
    let result = run_with(&program, &mut input, &mut out);
    let finished = match &result {
        Ok(stack) => writeln!(out, "Final Stack: {}", format_stack(stack)),
        Err(_) => Ok(()),
    };
    if finished.and_then(|_| out.flush()).is_err() {
        exit(1);
    }
    match result {
        Ok(_) => {}
        // the program's own message, as it wrote it
        Err(Stop::Failed(message)) => {
            eprintln!("{}", message);
            exit(1);
        }
        Err(Stop::Fault(message)) => {
            eprintln!("VM: {}", message);
            exit(1);
        }
    }
}
