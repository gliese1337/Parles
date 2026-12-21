//! The compiler: reads a Parles program from standard input (or from the
//! file named as the only argument) and writes the compiled program to
//! standard output.
//!
//! ```text
//! parlesc [--fragment] [--llvm] [program.par]
//! parlesc [--fragment] [-O0|-O1|-O2|-O3] [-c] -o program [program.par]
//! parlesc --shared-library archive.a -o library.so
//! ```
//!
//! and, with `--llvm` or `-o`, how the program is linked: `-L directory`
//! (as often as wanted), `--static-library name` (likewise), `-static`.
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
//! A program that calls C functions names its libraries (`#library`), and
//! they are what the program is linked with.  `-L directory` is a place
//! to look for them before the others (those of `PARLES_LIBRARY_PATH`, and
//! the system's).  `--static-library name` has the library `name` taken
//! from its archive, whether or not the program asks for that itself
//! (`#library static`), or names the library at all.  `-static` makes a
//! program with no shared library in it, the C library's included: every
//! library is then taken from its archive.  All three are lines at the
//! head of the LLVM code (`parles::llvm`), which the linker inside reads;
//! with `--llvm` they are written, and it is for whoever links the code to
//! do as they say.
//!
//! `--shared-library archive.a -o library.so` has nothing to do with a
//! program: it makes a shared library of an archive, with the linker that
//! the compiler carries, for `parlesvm`, which can load a shared library
//! and not an archive.  (`-L` says where the libraries that the archive
//! uses are.)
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
       parlesc [--fragment] [-O0|-O1|-O2|-O3] [-c] -o program [program.par]
       parlesc --shared-library archive.a -o library.so
       with --llvm or -o: [-L directory]... [--static-library name]... [-static]";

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
    // how the program is linked: where libraries are looked for, the ones
    // that are to be their archives, whether all of them are
    let (mut search, mut archives, mut fixed): (Vec<String>, Vec<String>, bool) = (Vec::new(), Vec::new(), false);
    // an archive to make a shared library of
    let mut shared: Option<String> = None;
    // (what is written into a line of the code has no end of a line in it)
    let plain = |text: &str, name: bool| {
        !text.is_empty() && !text.chars().any(|c| (c as u32) < 32 || c as u32 == 127 || (name && c == ' '))
    };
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
            "-static" => fixed = true,
            "-L" => match args.next() {
                Some(dir) if plain(&dir, false) => search.push(dir),
                _ => usage(),
            },
            "--static-library" => match args.next() {
                Some(name) if plain(&name, true) => archives.push(name),
                _ => usage(),
            },
            "--shared-library" => match args.next() {
                Some(archive) if shared.is_none() => shared = Some(archive),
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
    // a shared library of an archive: nothing is compiled
    if let Some(archive) = shared {
        let alone = !fragment && !llvm && !object && level.is_none() && !fixed && archives.is_empty() && files.is_empty();
        let Some(out) = out.filter(|_| alone) else { usage() };
        #[cfg(feature = "native")]
        {
            parles::native::carry(LOAD);
            if let Err(e) = parles::native::shared(std::path::Path::new(&archive), std::path::Path::new(&out), &search) {
                eprintln!("Cannot make {}: {}", out, e);
                exit(1);
            }
            return;
        }
        #[cfg(not(feature = "native"))]
        {
            let _ = (archive, out);
            eprintln!("{}", WITHOUT);
            exit(1);
        }
    }
    // (how a program is linked is said for a program of the system, or for
    // the code of one)
    if (fixed || !search.is_empty() || !archives.is_empty()) && !llvm && out.is_none() {
        usage();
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
        Ok(mut compiled) => {
            for name in &archives {
                compiled.foreign.archive(name);
            }
            compiled.foreign.search = search;
            compiled.foreign.fixed = fixed;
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
