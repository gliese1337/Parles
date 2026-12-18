//! The compiler: reads a Parles program from standard input (or from the
//! file named as the only argument) and writes the compiled program to
//! standard output.
//!
//! ```text
//! parlesc [--fragment] [--llvm] [program.par]
//! parlesc [--fragment] [-O0|-O1|-O2|-O3] [-c] -o program [program.par]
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
//! With `-o` the compiler makes the program of the system by itself, with
//! the LLVM, the linker and the library that it carries: no `clang` and no
//! file of this crate is needed (`parles::native`).  A program that uses the
//! word `native` is given them too, and makes programs in its turn: the
//! compiler in Parles is one.
//! That is so when the crate was built with the feature `native`; a compiler
//! built without it says so.  `-O` is how fast the code is to be, as for
//! clang (`-O1` if it is not given: `-O0` is made much sooner, and is
//! slower), and with `-c` what is written is the object file, not linked.
//!
//! ```text
//! parlesc -o program program.par
//! ./program
//! ```
//!
//! The options are in any order, before the name of the program or after.
//!
//! The statements of a program that are outside all brackets are run here,
//! by the compiler, and what is written is what they made.  A program that
//! is stopped there is not compiled: the message says what stopped it
//! (`Initialisation error: ...`), or is that of its own `fail`
//! (`Initialisation failed: ...`).

use std::io::{Read, Write};
use std::process::exit;

/// What programs are made with (`parles::native`): `build.rs` made it.
#[cfg(feature = "native")]
static LOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/load"));

const USAGE: &str = "usage: parlesc [--fragment] [--llvm] [program.par]  (reads standard input without a file)
       parlesc [--fragment] [-O0|-O1|-O2|-O3] [-c] -o program [program.par]";

fn usage() -> ! {
    eprintln!("{}", USAGE);
    exit(2);
}

/// What `-o` asks for.
#[cfg_attr(not(feature = "native"), allow(dead_code))]
struct Native {
    /// The file to write.
    out: String,
    /// How fast the code is to be: the number of `-O`.
    level: u8,
    /// Whether the file is the object file (`-c`) and not the program.
    object: bool,
}

/// Makes the program, or the object file, of the LLVM code.
#[cfg(feature = "native")]
fn make(code: &str, name: &str, wanted: &Native) -> Result<(), String> {
    let out = std::path::Path::new(&wanted.out);
    let name = if name.is_empty() { "-" } else { name };
    parles::native::make(code, wanted.level, name, out, !wanted.object)
        .map_err(|e| format!("Cannot make {}: {}", wanted.out, e))
}

/// A compiler that was built without LLVM makes none.
#[cfg(not(feature = "native"))]
fn make(_code: &str, _name: &str, _wanted: &Native) -> Result<(), String> {
    Err(WITHOUT.to_string())
}

#[cfg(not(feature = "native"))]
const WITHOUT: &str = "This parlesc cannot make programs by itself: it was built without LLVM \
    (`cargo build --features native` builds one that can). \
    `parlesc --llvm` writes the code that clang makes a program of.";

fn main() {
    let (mut fragment, mut llvm, mut object) = (false, false, false);
    let (mut out, mut level) = (None, None);
    let mut files: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--fragment" => fragment = true,
            "--llvm" => llvm = true,
            "-c" => object = true,
            "-O0" => level = Some(0),
            "-O1" => level = Some(1),
            "-O2" => level = Some(2),
            "-O3" => level = Some(3),
            "-o" => match args.next() {
                Some(file) if out.is_none() => out = Some(file),
                _ => usage(),
            },
            #[cfg(feature = "native")]
            "--version" => {
                parles::native::carry(LOAD);
                match parles::native::version() {
                    Ok((llvm, system)) => println!("parlesc {} (LLVM {}, {})", env!("CARGO_PKG_VERSION"), llvm, system),
                    Err(e) => {
                        eprintln!("{}", e);
                        exit(1);
                    }
                }
                return;
            }
            // (a file may be called `-`, and is then read as any other)
            _ if arg.starts_with('-') && arg != "-" => usage(),
            _ => files.push(arg),
        }
    }
    // `-o` is for a program of the system, and the rest of it is for `-o`
    let native = match out {
        Some(out) if !llvm => Some(Native { out, level: level.unwrap_or(1), object }),
        None if !object && level.is_none() => None,
        _ => usage(),
    };
    #[cfg(feature = "native")]
    parles::native::carry(LOAD);
    #[cfg(not(feature = "native"))]
    if native.is_some() {
        eprintln!("{}", WITHOUT);
        exit(1);
    }
    // the files that the program imports are looked for from where it is
    let path = files.first().cloned().unwrap_or_default();
    let source = match files.as_slice() {
        [] => {
            let mut source = String::new();
            std::io::stdin().read_to_string(&mut source).map(|_| source)
        }
        [path] => std::fs::read_to_string(path),
        _ => usage(),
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
            let text = if llvm || native.is_some() {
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
            if let Some(wanted) = native {
                if let Err(e) = make(&text, &path, &wanted) {
                    eprintln!("{}", e);
                    exit(1);
                }
            } else if std::io::stdout().write_all(text.as_bytes()).is_err() {
                exit(1);
            }
        }
        Err(e) => {
            eprintln!("{}", e);
            exit(1);
        }
    }
}
