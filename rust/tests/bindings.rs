//! Bindings in the value of a binding: `\a \b f x; ...` binds two of the
//! values that `f x` leaves, and so on for any number.  Each `\name` takes
//! one value when it runs, and a line runs from its end, so the name written
//! last takes the top of the stack; what runs after a binding in the same
//! brackets is in its scope.
//!
//! Each case is a program with either its type, the stack it leaves (top
//! first, or the error that stops the VM) and what it prints, or the error
//! the compiler reports.

use parles::typechecker::show;
use parles::compile_fragment as compile;
use parles::vm::{format_stack, load_program, run_program};

enum Want {
    /// type, final stack or `VM: error`, printed text
    Gives(&'static str, &'static str, &'static str),
    /// the compiler's message
    Fails(&'static str),
}
use Want::{Fails, Gives};

#[rustfmt::skip]
fn cases() -> Vec<(&'static str, Want)> {
    vec![
        // ---- two results, three, five
        (r##"\f [x -> + x 1 * x 2]; \a \b f 5; a b"##, Gives("(R -> R num num)", "[10, 6]", "")),
        (r##"\a \b "top" "second"; a b"##, Gives("(R -> R str str)", "['second', 'top']", "")),
        (r##"\a \b \c 1 "two" 3; a b c"##, Gives("(R -> R num str num)", "[3, 'two', 1]", "")),
        (r##"\a \b \c \d \e 1 2 3 4 5; print "%d %d %d %d %d" a b c d e"##, Gives("(R -> R)", "[]", "5 4 3 2 1\n")),
        (r##"\rem \quot /% 17 5; quot rem"##, Gives("(R -> R num num)", "[3, 2]", "")),
        // ---- it is the same as binding them one statement at a time
        (r##"/% 17 5; \quot; \rem; quot rem"##, Gives("(R -> R num num)", "[3, 2]", "")),
        // ---- declared types
        (r##"\a : str \b : num 1 "s"; a b"##, Gives("(R -> R num str)", "['s', 1]", "")),
        (r##"\a : num \b : num 1 "s"; a b"##, Fails("Type error: Cannot unify str with num")),
        // ---- fewer values than names, and more
        (r##"\a \b 1; + a b"##, Gives("(R num -> R num)", "VM: stack underflow", "")),
        (r##"\a \b 1 2 3; + a b"##, Gives("(R -> R num num)", "[3, 3]", "")),
        (r##"(\a \b 1; a)"##, Fails("Type error: Paren bodies cannot require arguments")),
        // ---- the scope: the lines that follow, and what is written before
        // the names on their own line
        (r##"print a print b \a \b "top" "second""##, Gives("(R -> R)", "[]", "top\nsecond\n")),
        (r##"{print a; print b} \a \b "top" "second""##, Gives("(R -> R)", "[]", "second\ntop\n")),
        (r##"\a {\b 1 2; b}; a"##, Gives("(R -> R num num)", "[1, 2]", "")),
        (r##"\a {\b 1 2}; b"##, Fails("Type error: Unbound word: b")),
        (r##"\a (\b 1 2); b"##, Fails("Type error: Unbound word: b")),
        (r##"[\a \b 1 2; a]; b"##, Fails("Type error: Unbound word: b")),
        // ---- code between the names runs between the bindings
        (r##"\a + 10 \b 1 2; a b"##, Gives("(R -> R num num)", "[12, 1]", "")),
        (r##"\a b \b 1; a"##, Gives("(R -> R num)", "[1]", "")),
        (r##"\a 1 \b 2; \c + a b \d 3; a b c d"##, Gives("(R -> R num num num num)", "[1, 2, 3, 3]", "")),
        // ---- a name bound again
        (r##"\x 1; \a + x 5 \x 2; a x"##, Gives("(R -> R num num)", "[7, 2]", "")),
        (r##"\a \a 1 2; a"##, Gives("(R -> R num)", "[2]", "")),
        (r##"\a \b 1 2; \b \a a b; a b"##, Gives("(R -> R num num)", "[2, 1]", "")),
        // ---- words among them
        (r##"\a \f [+ 1] 5; f a"##, Gives("(R -> R num)", "[6]", "")),
        (r##"\f [+ 1] \a 5; f a"##, Gives("(R -> R num)", "[6]", "")),
        (r##"\a \id [x -> x] 5; id a id "s""##, Gives("(R -> R str num)", "[5, 's']", "")),
        (r##"\two [x -> x x]; \a \b two 1; \c \d two "s"; a b c d"##, Gives("(R -> R str str num num)", "[1, 1, 's', 's']", "")),
        // ---- with pipes
        (r##"\a \b 2 | /% 7; a b"##, Gives("(R -> R num num)", "[1, 3]", "")),
        (r##"\a 2 | /% 7 | \b; a b"##, Gives("(R -> R num num)", "[1, 3]", "")),
        (r##"2 | \a \b /% 7; a b"##, Gives("(R -> R num num)", "[1, 3]", "")),
        (r##"\a 5 | + b \b 1; a b"##, Gives("(R -> R num num)", "[6, 1]", "")),
        (r##"2 | \a \b /% 7; + b"##, Fails("Type error: Pipe mismatch")),
        // ---- in quotes, literals, fields and arms
        (r##"[\a \b /% 7 2; - a b]; call"##, Gives("(R -> R num)", "[-2]", "")),
        (r##"\go [n -> \last \rest /% n 10; if = rest 0 [last] [+ last go rest]]; go 1234"##, Gives("(R -> R num)", "[10]", "")),
        (r##"#[\a \b 1 2; a b a]"##, Gives("(R -> R (vec num))", "[#[2 1 2]]", "")),
        (r##"#(\a \b 1 "s"; a b)"##, Gives("(R -> R (tuple str num))", "[#('s' 1)]", "")),
        (r##"#type pt {x : num y : num}; #struct pt {x : \a \b 1 2; + a b y : 3}; x"##, Gives("(R -> R num)", "[3]", "")),
        (r##"#type (opt 'a) {none | some 'a}; #match {none [0] | some [n -> \a \b n n; + a b]} some 4"##, Gives("(R -> R num)", "[8]", "")),
        (r##"\a if #t [\b \c 1 2; - b c] [3]; a"##, Gives("(R -> R num)", "[1]", "")),
        // ---- declarations can follow such a line
        (r##"\a \b 1 2; #type t {k}; a"##, Gives("(R -> R num)", "[2]", "")),
        (r##"[\a \b 1 2; x -> x]"##, Fails("Syntax error: Unexpected '->'")),
    ]
}

fn outcome(src: &str) -> Result<(String, String, String), String> {
    let compiled = compile(src).map_err(|e| e.to_string())?;
    // through the serialized form, as the command line does
    let program = load_program(&compiled.serialize()).map_err(|e| e.to_string())?;
    let mut printed = Vec::new();
    let stack = match run_program(&program, &mut printed) {
        Ok(stack) => format_stack(&stack),
        Err(e) => format!("VM: {}", e),
    };
    Ok((show(&compiled.ty), stack, String::from_utf8(printed).unwrap()))
}

#[test]
fn binding_cases() {
    let cases = cases();
    let mut failed = Vec::new();
    for (src, want) in &cases {
        let found = outcome(src);
        let ok = match (&found, want) {
            (Ok((ty, stack, printed)), Gives(t, s, p)) => ty == t && stack == s && printed == p,
            (Err(message), Fails(m)) => message == m,
            _ => false,
        };
        if !ok {
            failed.push(format!("{}\n      {:?}", src, found));
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} cases failed:\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}

/// The parser does not recurse on a binding in the value of a binding, and
/// takes time in proportion to their number.
#[test]
fn many_bindings_of_one_value() {
    let n = if cfg!(debug_assertions) { 2_000 } else { 20_000 };
    let mut src = String::new();
    for i in 0..n {
        src.push_str(&format!("\\v{} ", i));
    }
    for i in 0..n {
        src.push_str(&format!("{} ", i));
    }
    src.push_str(&format!("; v0 v1 v{}", n - 1));
    assert_eq!(outcome(&src).unwrap().1, format!("[{}, {}, 0]", n - 1, n - 2));
}
