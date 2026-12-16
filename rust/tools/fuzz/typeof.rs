//! Compiles each line of standard input, a program, and prints one line for it: `T`, the
//! program's type and its compiled form (with `\n` for the ends of lines), separated by tabs;
//! or `E` and the compiler's message; or `P` if the compiler panicked.
//!
//! For sound.py, which runs the programs that were accepted.  Copy this file to
//! `examples/typeof.rs` and build it, as a debug build so that the type checker's assertions
//! are on:
//!
//! ```text
//! mkdir -p examples && cp tools/fuzz/typeof.rs examples/ && cargo build --example typeof
//! cargo build --release
//! python3 tools/fuzz/gen_data.py 4000 1 fields > programs.txt
//! python3 tools/fuzz/sound.py target/debug/examples/typeof target/release/parlesvm programs.txt
//! ```

use std::io::BufRead;
fn main() {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let src = line.unwrap();
        let compiled = std::panic::catch_unwind(|| {
            parles::compile_fragment(&src).map(|c| (parles::typechecker::show(&c.ty), c.serialize()))
        });
        match compiled {
            Ok(Ok((ty, text))) => println!("T\t{}\t{}", ty, text.replace('\n', "\\n")),
            Ok(Err(e)) => println!("E\t{}", e.to_string().replace('\n', " / ")),
            Err(_) => println!("P\tpanic"),
        }
    }
}
