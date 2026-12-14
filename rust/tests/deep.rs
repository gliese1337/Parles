//! Programs of many statements.
//!
//! Each `;` and each `\\name` nests the code after it, so a program of n
//! statements is a tree n levels deep.  The compiler must not recurse once
//! per level, when it builds the tree, in any pass over it, or when it frees
//! it.  Everything here runs on a thread with a small stack, where recursion
//! of that kind overflows long before the sizes used.

use parles::vm::{format_stack, run};
use parles::{compile, Error};

const N: usize = 10_000;
const STACK: usize = 512 * 1024;

fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(STACK).spawn(f).unwrap().join().unwrap()
}

fn lines(n: usize, line: impl Fn(usize) -> String) -> String {
    (0..n).map(line).collect::<Vec<_>>().join(";\n")
}

/// Compiles and runs on a small stack; returns the final stack.
fn exec(src: String) -> String {
    on_small_stack(move || {
        let compiled = compile(&src).unwrap();
        format_stack(&run(&compiled.prog, compiled.entry, &mut Vec::new()).unwrap())
    })
}

#[test]
fn many_definitions() {
    let src = lines(N, |i| format!("\\f{} [+ {}]", i, i)) + ";\nf1 f2 0";
    assert_eq!(exec(src), "[3]");
}

#[test]
fn many_definitions_each_using_the_last() {
    let src = format!(
        "\\f0 [+ 1];\n{};\nf{} 0",
        lines(N - 1, |i| format!("\\f{} [f{} + 1]", i + 1, i)),
        N - 1
    );
    assert_eq!(exec(src), format!("[{}]", N));
}

#[test]
fn many_definitions_each_using_the_next() {
    let src = format!("{};\n\\f{} [+ 1];\nf0 0", lines(N, |i| format!("\\f{} [f{}]", i, i + 1)), N);
    assert_eq!(exec(src), "[1]");
}

#[test]
fn many_values() {
    let src = lines(N, |i| format!("\\v{} + {} 1", i, i)) + ";\n+ v0 v1";
    assert_eq!(exec(src), "[3]");
}

#[test]
fn many_statements() {
    let src = lines(N, |i| format!("drop {}", i)) + ";\n7";
    assert_eq!(exec(src), "[7]");
}

#[test]
fn many_statements_in_a_quote() {
    let src = format!("\\f [{};\n7];\nf", lines(N, |i| format!("\\v{} {}; drop v{}", i, i, i)));
    assert_eq!(exec(src), "[7]");
}

#[test]
fn a_long_line() {
    let src = "drop 1 ".repeat(N) + "7";
    assert_eq!(exec(src), "[7]");
}

#[test]
fn many_comments() {
    let src = "#; ".repeat(N) + &"x ".repeat(N) + "7";
    assert_eq!(exec(src), "[7]");
}

/// An error found after the tree is built: the tree is freed on the way out.
#[test]
fn errors_at_the_end() {
    let defs = lines(N, |i| format!("\\f{} [+ {}]", i, i));
    let kind = |src: String| {
        on_small_stack(move || match compile(&src) {
            Err(Error::Syntax(_)) => "syntax",
            Err(Error::Type(_)) => "type",
            Err(Error::Internal(_)) => "internal",
            Ok(_) => "compiles",
        })
    };
    assert_eq!(kind(format!("{};\n+ 1 \"x\"", defs)), "type");
    assert_eq!(kind(format!("{};\nnowhere", defs)), "type");
    assert_eq!(kind(format!("{};\n1 )", defs)), "syntax");
    assert_eq!(kind(format!("{{ {};\n1 ]", defs)), "syntax");
    assert_eq!(kind(format!("{};\n{{x x -> 1}}", defs)), "syntax");
}
