//! The compiler: reads a Parles program from standard input (or from the
//! file named as the only argument) and writes the compiled program to
//! standard output.
//!
//! ```text
//! parlesc [--fragment] [--llvm] [program.par]
//! ```
//!
//! With `--fragment` the source is compiled as a fragment: code that may
//! leave things on the stack, with no `main` (see `parles::compile_fragment`).
//! `parlesvm --fragment` runs the result.
//!
//! With `--llvm` what is written is not the program that the machine loads
//! but the same program as LLVM code (see `parles::llvm`), which `clang`
//! compiles and links with the library of this crate:
//!
//! ```text
//! parlesc --llvm program.par > program.ll
//! clang -O1 program.ll target/release/libparles.a -o program
//! ```
//!
//! The statements of a program that are outside all brackets are run here,
//! by the compiler, and what is written is what they made.  A program that
//! is stopped there is not compiled: the message says what stopped it
//! (`Initialisation error: ...`), or is that of its own `fail`
//! (`Initialisation failed: ...`).

use std::io::{Read, Write};
use std::process::exit;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let (mut fragment, mut llvm) = (false, false);
    while let Some(option) = args.first().filter(|arg| arg.starts_with("--")) {
        match option.as_str() {
            "--fragment" => fragment = true,
            "--llvm" => llvm = true,
            _ => break,
        }
        args.remove(0);
    }
    // the files that the program imports are looked for from where it is
    let path = args.first().cloned().unwrap_or_default();
    let source = match args.as_slice() {
        [] => {
            let mut source = String::new();
            std::io::stdin().read_to_string(&mut source).map(|_| source)
        }
        [path] => std::fs::read_to_string(path),
        _ => {
            eprintln!(
                "usage: parlesc [--fragment] [--llvm] [program.par]  (reads standard input without a file)"
            );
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
    let mode = if fragment { parles::parser::Mode::Fragment } else { parles::parser::Mode::Program };
    let mut loader = |path: &str| std::fs::read_to_string(path).map_err(|e| e.to_string());
    let compiled = parles::compile_file(&source, mode, &path, &mut loader);
    match compiled {
        Ok(compiled) => {
            let text = if llvm {
                match parles::llvm::llvm(&compiled, fragment) {
                    Ok(text) => text,
                    Err(e) => {
                        eprintln!("{}", e);
                        exit(1);
                    }
                }
            } else {
                compiled.serialize() + "\n"
            };
            if std::io::stdout().write_all(text.as_bytes()).is_err() {
                exit(1);
            }
        }
        Err(e) => {
            eprintln!("{}", e);
            exit(1);
        }
    }
}
