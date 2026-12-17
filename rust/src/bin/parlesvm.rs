//! The virtual machine: runs a compiled program.
//!
//! ```text
//! parlesvm [program [input [argument ...]]]
//! parlesvm --fragment [program [input]]
//! ```
//!
//! The program is read from the file named, or from standard input if there
//! is no name or the name is `-`.  What the program reads with `read` is the
//! file named as its input, or else whatever is left of standard input,
//! which is nothing if the program itself came from there.
//!
//! The program's `main` is given everything on the command line from the
//! name of the program on, as it was written there: the name of the program
//! is argument 0 and that of the input argument 1.  The exit status is the
//! number that `main` leaves, and 0 if the program has no `main`.
//!
//! With `--fragment`, what is run is a fragment (the output of `parlesc
//! --fragment`): it has no arguments, and the stack it leaves is printed
//! after it, top first.

use parles::vm::{format_stack, load_program, run_main_once, run_with, LoadError, Stop};
use std::io::{BufWriter, Read, Write};
use std::process::exit;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let fragment = args.first().map_or(false, |arg| arg == "--fragment");
    if fragment {
        args.remove(0);
        if args.len() > 2 {
            eprintln!("usage: parlesvm --fragment [program [input]]  (a fragment has no arguments)");
            exit(2);
        }
    }
    let program = args.first().map_or("-", |arg| arg.as_str());
    let input = args.get(1).map_or("-", |arg| arg.as_str());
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
    let loaded = load_program(&text);
    drop(text);
    let program = match loaded {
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
    let result = if fragment {
        match run_with(&program, &mut input, &mut out) {
            Ok(stack) => writeln!(out, "Final Stack: {}", format_stack(&stack)).map(|_| 0).map_err(|_| None),
            Err(stop) => Err(Some(stop)),
        }
    } else {
        run_main_once(program, &args, &mut input, &mut out).map_err(Some)
    };
    if out.flush().is_err() {
        exit(1);
    }
    match result {
        // (as much of the number as the system takes)
        Ok(status) => exit(status as i32),
        Err(None) => exit(1),
        // the program's own message, as it wrote it
        Err(Some(Stop::Failed(message))) => {
            eprintln!("{}", message);
            exit(1);
        }
        Err(Some(Stop::Fault(message))) => {
            eprintln!("VM: {}", message);
            exit(1);
        }
    }
}
