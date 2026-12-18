//! Programs of many statements, and deeply nested brackets.
//!
//! Each `;` and each `\\name` nests the code after it, so a program of n
//! statements is a tree n levels deep, and brackets nest as deep as they are
//! written, in code and in type declarations.  Nothing in the compiler may
//! recurse once per level: not the parser, not a pass over the tree or over
//! a type, and not the freeing of either.  The same goes for the virtual
//! machine and its chains of environments.
//!
//! Everything here runs on a thread with a small stack, where recursion of
//! that kind overflows long before the sizes used.

use parles::ast::{Lit, Node};
use parles::parser::parse;
use parles::vm::{format_stack, load_program, run, run_program};
use parles::{compile_fragment as compile, Error};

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
            Err(Error::Init(_)) | Err(Error::Failed(_)) => "initialisation",
            Ok(_) => "compiles",
        })
    };
    assert_eq!(kind(format!("{};\n+ 1 \"x\"", defs)), "type");
    assert_eq!(kind(format!("{};\nnowhere", defs)), "type");
    assert_eq!(kind(format!("{};\n1 )", defs)), "syntax");
    assert_eq!(kind(format!("{{ {};\n1 ]", defs)), "syntax");
    assert_eq!(kind(format!("{};\n{{x x -> 1}}", defs)), "syntax");
}

// ---------------------------------------------------------------- brackets

const DEPTH: usize = 100_000;

/// `open` written DEPTH times, then `inside`, then `close` DEPTH times.
fn nested(open: &str, inside: &str, close: &str) -> String {
    open.repeat(DEPTH) + inside + &close.repeat(DEPTH)
}

/// Parses on a small stack, and frees the tree there; returns the error.
fn parse_error(src: String) -> Option<String> {
    on_small_stack(move || parse(&src).err().map(|e| e.to_string()))
}

#[test]
fn nested_brackets_parse() {
    let shapes = [
        ("[", "]"),
        ("(", ")"),
        ("{", "}"),
        ("[{(", ")}]"),
        // with an argument list
        ("[x -> x ", "]"),
        ("{x y -> ", "}"),
        // the bracket runs first in its line, or last
        ("1 {", "}"),
        ("{", "} 1"),
        // inside the value of a binding, after a pipe, after a statement
        ("\\v [", "]"),
        ("1 | (", ")"),
        ("1; [", "]"),
        ("\\v 1; {", "}"),
    ];
    for (open, close) in shapes {
        assert_eq!(parse_error(nested(open, "1", close)), None, "{} ... {}", open, close);
    }
}

#[test]
fn nesting_is_kept() {
    let depth = on_small_stack(|| {
        let tree = parse(&nested("[", "7", "]")).unwrap().unwrap();
        let mut node = &tree;
        let mut depth = 0;
        while let Node::Scope(scope) = node {
            depth += 1;
            node = scope.body.as_deref().unwrap();
        }
        assert!(matches!(node, Node::Literal(l) if l.val == Lit::Num(7)));
        depth
    });
    assert_eq!(depth, DEPTH);
}

/// The value of a binding is a line inside the line that binds it, and so is
/// the right-hand side of a pipe.
#[test]
fn nested_lines_parse() {
    assert_eq!(parse_error("\\v ".repeat(DEPTH) + "1"), None);
    assert_eq!(parse_error("1 | ".repeat(DEPTH) + "1"), None);
    assert_eq!(parse_error("\\v 1 | ".repeat(DEPTH) + "1"), None);
}

#[test]
fn nested_types_parse() {
    let ty = nested("(A ", "i64", " -> A i64)");
    assert_eq!(parse_error(format!("x : {}", ty)), None);
    assert_eq!(parse_error(format!("\\f : {} [];", ty)), None);
    assert_eq!(parse_error(format!("[f : {} -> f]", ty)), None);
    // a declaration that the parser reads and throws away
    assert_eq!(parse_error(format!("[] : {}", ty)), None);
    let forall = nested("(forall A . A ", "i64", " -> A i64)");
    assert_eq!(parse_error(format!("x : {}", forall)), None);
}

/// An error found at the bottom of the nesting, or after it: everything read
/// so far is freed on the way out.
#[test]
fn errors_in_nested_brackets() {
    let message = |src: String| parse_error(src).unwrap();
    assert_eq!(message("[".repeat(DEPTH)), "Syntax error: Expected ']', saw 'EOF'");
    assert_eq!(message(nested("[", ")", "]")), "Syntax error: Expected ']', saw ')'");
    assert_eq!(message(nested("{", "1", "}") + " ]"), "Syntax error: Unmatched ']'");
    assert_eq!(message(nested("[", ".", "]")), "Syntax error: Missing method receiver");
    assert_eq!(message(nested("[1 ", "\"abc", "]")), "Syntax error: Unclosed String");
    let ty = nested("(A ", "i64", " -> A i64)");
    assert_eq!(
        message(format!("x : {}", &ty[..ty.len() - 1])),
        "Syntax error: Invalid type declaration: expected ')'"
    );
    assert_eq!(message(format!("x : {} )", ty)), "Syntax error: Unmatched ')'");
    assert_eq!(
        message(format!("x : {}", nested("(forall A . A ", "", ")"))),
        "Syntax error: Invalid type declaration: expected '->'"
    );
    // (brackets with no arrow are a declared type and its arguments)
    assert_eq!(parse_error(format!("x : {}", nested("(A ", "", ")"))), None);
}

#[test]
fn a_deep_comment() {
    assert_eq!(exec(format!("#; {} 7", nested("[x -> (", "y", ")]"))), "[7]");
}

// ---------------------------------------------------------------- every pass

/// How deep the programs that are compiled and run nest.
const LEVELS: usize = 20_000;

/// `open` written LEVELS times, then `inside`, then `close` LEVELS times.
fn levels(open: &str, inside: &str, close: &str) -> String {
    open.repeat(LEVELS) + inside + &close.repeat(LEVELS)
}

/// The message of the error that compiling on a small stack gives.
fn compile_error(src: String) -> String {
    on_small_stack(move || compile(&src).err().expect("an error").to_string())
}

#[test]
fn nested_scopes_run() {
    assert_eq!(exec(levels("{", "7", "}")), "[7]");
    assert_eq!(exec(levels("(", "7", ")")), "[7]");
    assert_eq!(exec(levels("[{(", "7", ")}]")), "[<closure>]");
    // scopes with arguments
    assert_eq!(exec(levels("{x -> ", "7", "} 7")), "[7]");
    assert_eq!(exec(levels("{x -> + x ", "0", "} 1")), format!("[{}]", LEVELS));
    // a scope that runs first in its line, and one that runs last
    assert_eq!(exec(levels("+ 1 {", "0", "}")), format!("[{}]", LEVELS));
    assert_eq!(exec(levels("{", "0", "} | + 1")), format!("[{}]", LEVELS));
}

#[test]
fn nested_quotes_run() {
    assert_eq!(exec(levels("call [", "7", "]")), "[7]");
    assert_eq!(exec(levels("call [x -> ", "7", "] 7")), "[7]");
    assert_eq!(exec(levels("if #t [", "7", "] [8]")), "[7]");
    assert_eq!(exec(levels("if #f [8] [", "7", "]")), "[7]");
    // a quote that is only made: its type is as deep as it is
    assert_eq!(exec(levels("[", "7", "]")), "[<closure>]");
    assert_eq!(exec(levels("[x -> ", "x", "]")), "[<closure>]");
}

/// Closures inside closures: every level has a variable that the next level
/// uses, so the machine's environments form a chain as long as the nesting.
#[test]
fn nested_closures_run() {
    let uses_the_one_before = (1..LEVELS).map(|i| format!("call [a{} -> + a{} ", i, i - 1));
    let src = format!(
        "call [a0 -> {}a{}{}",
        uses_the_one_before.collect::<String>(),
        LEVELS - 1,
        "] 1".repeat(LEVELS)
    );
    assert_eq!(exec(src), format!("[{}]", LEVELS));
    // one variable used through every level, and every variable used at the
    // bottom
    assert_eq!(exec(format!("call [x -> {}] 5", levels("call [", "x", "]"))), "[5]");
    let n = 2_000;
    let all: String = (0..n).map(|i| format!("call [a{} -> ", i)).collect();
    let sum: String = (0..n).map(|i| format!("+ a{} ", i)).collect();
    assert_eq!(exec(format!("{}{}0{}", all, sum, "] 1".repeat(n))), format!("[{}]", n));
}

#[test]
fn nested_definitions_run() {
    // a word defined in a word defined in a word
    let defs: String = (0..LEVELS).map(|i| format!("\\f{} [", i)).collect();
    let uses: String = (0..LEVELS).rev().map(|i| format!("]; f{}", i)).collect();
    assert_eq!(exec(format!("{}7{}", defs, uses)), "[7]");
    // with a second word beside each, so that every level is a group
    let defs: String = (0..LEVELS).map(|i| format!("\\g{} [1]; \\f{} [", i, i)).collect();
    let uses: String = (0..LEVELS).rev().map(|i| format!("]; + f{} g{}", i, i)).collect();
    assert_eq!(exec(format!("{}7{}", defs, uses)), format!("[{}]", LEVELS + 7));
    // recursive words inside recursive words: each quote is inferred twice,
    // and the time would double with each level if the words inside were
    // inferred again each time
    let n = LEVELS / 10;
    let defs: String = (0..n).map(|i| format!("\\f{} [x{} -> ", i, i)).collect();
    let bodies: String = (0..n)
        .rev()
        .map(|i| {
            let then = if i + 1 < n { format!("f{} 1", i + 1) } else { "0".to_string() };
            format!("if = x{} 0 [{}] [f{} - x{} 1]]; ", i, then, i, i)
        })
        .collect();
    assert_eq!(exec(format!("{}{}f0 3", defs, bodies)), "[0]");
    // the same, with every word using the argument of the word around it:
    // the words inside cannot be kept as they are, and are inferred apart
    let bodies: String = (0..n)
        .rev()
        .map(|i| {
            let then = if i + 1 < n { format!("f{} 1", i + 1) } else { "0".to_string() };
            let then = if i > 0 { format!("+ x{} {}", i - 1, then) } else { then };
            format!("if = x{} 0 [{}] [f{} - x{} 1]]; ", i, then, i, i)
        })
        .collect();
    assert_eq!(exec(format!("{}{}f0 3", defs, bodies)), "[0]");
    // a binding in the value of a binding (each takes what the one inside
    // it leaves, which after the innermost is nothing: it only compiles)
    let binds: String = (0..LEVELS).map(|i| format!("\\v{} ", i)).collect();
    assert!(on_small_stack(move || compile(&format!("{}7", binds)).is_ok()));
}

/// The type of a recursive word may be as big as its code is deep, also
/// when it is found from a guess: what is taken for a type that will never
/// stop growing (see `GUESSED_SIZE` in the type checker) is far more than
/// the code accounts for.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in a debug build; run with --release")]
fn big_guessed_types_check() {
    // (more levels than a type may have in a small program)
    let n = 150_000;
    let src = format!("\\f [n -> if < n 1 [{}1{}] [f - n 1]]; 7", "[".repeat(n), "]".repeat(n));
    assert!(on_small_stack(move || compile(&src).is_ok()));
}

/// Pipes and method calls nest to the left, one level for each.
#[test]
fn long_chains_run() {
    assert_eq!(exec(format!("1{}", " | + 1".repeat(LEVELS))), format!("[{}]", LEVELS + 1));
    assert_eq!(exec(format!("#t{}", " .not".repeat(LEVELS))), "[1]");
}

#[test]
fn nested_types_check() {
    // f takes a function that takes a function that takes ...
    let ty = levels("(A ", "(A -> A)", " -> A)");
    assert_eq!(exec(format!("\\f : {} [drop]; 7", ty)), "[7]");
    assert_eq!(exec(format!("\\f [g : {} -> 7]; f [drop]", ty)), "[7]");
    let poly = levels("(forall A . A ", "(A -> A)", " -> A)");
    assert_eq!(exec(format!("\\f : {} [drop]; 7", poly)), "[7]");
    // a declaration that the word does not have
    let message = compile_error(format!("\\f : {} [dup]; 7", ty));
    assert!(message.starts_with("Type error: (forall R 'a . R 'a -> R 'a 'a) is not as"), "{}", &message[..80]);
}

/// Errors found at the bottom of the nesting, by each pass that finds
/// errors, and messages that show a type as deep as the nesting.
#[test]
fn errors_at_the_bottom() {
    assert_eq!(compile_error(levels("call [", "nowhere", "]")), "Type error: Unbound word: nowhere");
    assert_eq!(compile_error(levels("{", "+ 1 \"x\"", "}")), "Type error: Cannot unify str with i64");
    assert_eq!(
        compile_error(levels("[", "{x x -> 1}", "]")),
        "Syntax error: Variable bound twice in one scope: x"
    );
    let message = compile_error(format!("+ 1 {}", levels("[", "7", "]")));
    assert!(message.starts_with("Type error: Cannot unify (forall R . R -> R (forall S . S -> S "));
    assert!(message.ends_with(" with i64"));
    assert!(message.len() > 10 * LEVELS);
}

// ---------------------------------------------------------------- declared types

const TYPES: &str = "#type (opt 'a) {none | some 'a}; #type point {x : i64 y : i64}; \
                     #type (list 'a) {nil | cons 'a (list 'a)};\n";

/// Compiles and runs a program that declares types, on a small stack, and
/// frees everything there; returns the final stack, or how long it is as
/// text if `count` is set.
fn exec_types(src: String, count: bool) -> String {
    on_small_stack(move || {
        let compiled = compile(&src).unwrap();
        let program = load_program(&compiled.serialize()).unwrap();
        let stack = format_stack(&run_program(&program, &mut Vec::new()).unwrap());
        if count {
            stack.len().to_string()
        } else {
            stack
        }
    })
}

/// `#match` inside an arm of `#match`, and `#struct` inside a field of
/// `#struct`, as deep as it goes.
#[test]
fn nested_matches_and_structs_run() {
    let open = "#match {none [";
    let close = "] | some [v -> 0]} none";
    assert_eq!(exec_types(format!("{}{}", TYPES, levels(open, "1", close)), false), "[1]");
    let open = "#match {some [v -> 0] | #else [v -> ";
    let close = "]} none";
    assert_eq!(exec_types(format!("{}{}", TYPES, levels(open, "1", close)), false), "[1]");
    let open = "#struct point {x : 1 y : (x ";
    let close = ")}";
    let src = format!("{}{}", TYPES, levels(open, "point 1 2", close));
    assert_eq!(exec_types(src, false), "[(point 1 1)]");
}

/// A type inside a type, in a value and in a declaration.
#[test]
fn nested_declared_types_check() {
    let value = format!("{}none", "some ".repeat(LEVELS));
    let shown = exec_types(format!("{}{}", TYPES, value), true);
    assert_eq!(shown, ("(some ".len() * LEVELS + "none".len() + LEVELS + 2).to_string());
    let ty = levels("(opt ", "i64", ")");
    assert_eq!(exec_types(format!("{}\\v : {} none; 1", TYPES, ty), false), "[1]");
    let src = format!("{}\\v : {} {}\"s\"; 1", TYPES, ty, "some ".repeat(LEVELS));
    assert_eq!(compile_error(src), "Type error: Cannot unify str with i64");
    assert_eq!(exec_types(format!("#type deep {{mk {}}};\n{}1", ty, TYPES), false), "[1]");
}

/// A list of a million items is built, gone through, shown and freed, none
/// of it by recursion.
#[test]
fn long_lists_run() {
    let build = "\\build [n acc -> if = n 0 [acc] [build - n 1 cons n acc]];\n";
    let len = "\\len [acc -> #match {nil [acc] | cons [h t -> len + acc 1 t]}];\n";
    let src = format!("{}{}{}len 0 build 1000000 nil", TYPES, build, len);
    assert_eq!(exec_types(src, false), "[1000000]");
    let shown = exec_types(format!("{}{}build 1000000 nil", TYPES, build), true);
    assert_eq!(shown, "13888901");
}

/// Two lists of a million items are compared, without recursion.
#[test]
fn long_lists_are_compared() {
    let build = "\\build [n acc -> if = n 0 [acc] [build - n 1 cons n acc]];\n";
    let src = format!(
        "{}{}\\a build 1000000 nil; \\b build 1000000 nil; \\c build 1000000 cons 0 nil;\n\
         = a b = a c = a a",
        TYPES, build
    );
    assert_eq!(exec_types(src, false), "[1, 0, 1]");
}

/// A type declared for code that has a type declared for it, and so on,
/// and a call of a method of a method call's result.
#[test]
fn nested_declared_code_runs() {
    assert_eq!(exec(format!("(1){}", " : i64".repeat(LEVELS))), "[1]");
    let message = compile_error(format!("(1){} : str", " : i64".repeat(LEVELS)));
    assert_eq!(message, "Type error: Cannot unify i64 with str");
    let src = format!("\\inc [+ 1]; + 1{} 1", ".inc".repeat(LEVELS));
    assert_eq!(exec(src), format!("[{}]", LEVELS + 2));
}

/// Many declarations, every one with a field of the same name.
#[test]
fn many_types() {
    let decls = lines(N, |i| format!("#type t{} {{c{} f{} : i64 g : i64}}", i, i, i));
    assert_eq!(exec_types(format!("{};\ng c0 1 2; g c{} 3 4", decls, N - 1), false), "[4, 2]");
}

// ---------------------------------------------------------------- literals

/// Tuples in tuples, vectors in vectors and maps in maps, as deep as it
/// goes: compiled, run, shown and freed, none of it by recursion.
#[test]
fn nested_literals_run() {
    for (open, close) in [("#(", ")"), ("#[", "]"), ("#{1 ", "}")] {
        let shown = exec_types(levels(open, "7", close), true);
        assert_eq!(shown, (LEVELS * (open.len() + close.len()) + "[7]".len()).to_string(), "{}", open);
    }
    // a type as deep, written out and checked against the value
    let (ty, value) = (levels("(vec ", "i64", ")"), levels("#[", "7", "]"));
    assert_eq!(exec(format!("\\v : {} {}; 1", ty, value)), "[1]");
    let message = compile_error(format!("\\v : {} {}; 1", ty, levels("#[", "\"s\"", "]")));
    assert_eq!(message, "Type error: Cannot unify str with i64");
}

/// Values as deep are compared, and put in order as the keys of a map.
#[test]
fn nested_literals_are_compared() {
    let deep = |inside: &str| levels("#[", inside, "]");
    let src = format!(
        "\\a {}; \\b {}; \\c {};\n= a b = a c drop #{{a 1 c 2 b 3}}",
        deep("7"),
        deep("7"),
        deep("8")
    );
    assert_eq!(exec(src), "[1, 0]");
}

/// A vector of many items, and a map of as many keys written in no order.
#[test]
fn long_literals_run() {
    const ITEMS: usize = N;
    let items: String = (0..ITEMS).map(|i| format!("{} ", (i * 7919) % 10_007)).collect();
    let shown = exec_types(format!("= #[{}] #[{}]", items, items), false);
    assert_eq!(shown, "[1]");
    let pairs: String = (0..ITEMS).map(|i| format!("{} {} ", (i * 7919) % 10_007, i)).collect();
    let back: String = (0..ITEMS).rev().map(|i| format!("{} {} ", (i * 7919) % 10_007, i)).collect();
    assert_eq!(exec_types(format!("= #{{{}}} #{{{}}}", pairs, back), false), "[1]");
}

// High stacks
//
// Code that leaves n values on the stack has a type with n items.  The
// type checker must not go through them once for every value (see "High
// stacks" in typechecker.rs): it did, and a literal of 8,000 numbers took
// seconds and most of a gigabyte.  At these sizes that would be hours, and
// more memory than there is.

/// How many values: enough that time or memory that grew with the square
/// of it would not be had.
const HIGH: usize = if cfg!(debug_assertions) { 4_000 } else { 100_000 };

/// `count` times `item`, with the number of the repetition for `{}`.
fn times(count: usize, item: &str) -> String {
    (0..count).map(|i| item.replace("{}", &i.to_string())).collect::<Vec<_>>().join(" ")
}

/// The type of a program that compiles.
fn type_of(src: String) -> String {
    on_small_stack(move || parles::typechecker::show(&compile(&src).unwrap().ty))
}

/// Values pushed one after another: numbers, strings, the results of words
/// that take arguments, of brackets and of literals, quotes.
#[test]
fn high_stacks_of_values() {
    assert_eq!(type_of(format!("#[{}]", times(HIGH, "{}"))), "(R -> R (vec i64))");
    assert_eq!(type_of(format!("#[{}]", times(HIGH, "\"s{}\""))), "(R -> R (vec str))");
    assert_eq!(type_of(format!("#{{{}}}", times(HIGH, "{} \"v\""))), "(R -> R (map i64 str))");
    assert_eq!(type_of(format!("#[{}]", times(HIGH, "+ {} 1"))), "(R -> R (vec i64))");
    assert_eq!(type_of(format!("#[{}]", times(HIGH, "(* {} 2)"))), "(R -> R (vec i64))");
    assert_eq!(type_of(format!("#[{}]", times(HIGH, "#({} \"a\")"))), "(R -> R (vec (tuple i64 str)))");
    assert_eq!(type_of(format!("#[{}]", times(HIGH, "[{}]"))), "(R -> R (vec (S -> S i64)))");
    assert_eq!(type_of(format!("\\f [a -> + a 1]; #[{}]", times(HIGH, "f {}"))), "(R -> R (vec i64))");
    assert_eq!(
        type_of(format!("#type p {{x : i64 y : i64}}; #[{}]", times(HIGH, "#struct p {x : {} y : 2}"))),
        "(R -> R (vec p))"
    );
    assert_eq!(exec(format!("size #[{}]", times(HIGH, "{}"))), format!("[{}]", HIGH));
    assert_eq!(exec(format!("#[{}].at 7", times(HIGH, "{}"))), "[7]");
}

/// Values taken one after another from a high stack, by words that take
/// one or two, and a word that leaves them all at once.
#[test]
fn high_stacks_taken_down() {
    assert_eq!(exec(format!("{} {}", times(HIGH - 1, "+"), times(HIGH, "1"))), format!("[{}]", HIGH));
    assert_eq!(exec(format!("{} {} 7", times(HIGH, "drop"), times(HIGH, "{}"))), "[7]");
    assert_eq!(exec(format!("\\f [{}]; {} f", times(HIGH, "1"), times(HIGH - 1, "drop"))), "[1]");
    assert_eq!(exec(format!("drop drop {} 1", times(HIGH, "dup"))).len(), 3 * HIGH - 3);
    assert_eq!(exec(format!("{}; 7", times(HIGH, "drop {};"))), "[7]");
}

/// A variable whose type is not known where it is used, used many times:
/// the variables made for its uses must not come to stand each for the
/// next (see "Short cuts").
#[test]
fn high_stacks_of_one_unknown() {
    assert_eq!(type_of(format!("\\x 5; #[{}]", times(HIGH, "x"))), "(R -> R (vec i64))");
    assert_eq!(
        type_of(format!("[x -> #[{}]]", times(HIGH, "x"))),
        "(R -> R (forall S 'a . S 'a -> S (vec 'a)))"
    );
    assert_eq!(
        type_of(format!("#type (opt 'a) {{none | some 'a}}; [x -> #[{}]]", times(HIGH, "some x"))),
        "(R -> R (forall S 'a . S 'a -> S (vec (opt 'a))))"
    );
    assert_eq!(
        type_of(format!("\\x 5; #[{}]", times(HIGH, "#(x 1)"))),
        "(R -> R (vec (tuple i64 i64)))"
    );
    assert_eq!(
        type_of(format!("#type (list 'a) {{nil | cons 'a (list 'a)}}; #[{}]", times(HIGH, "nil"))),
        "(R -> R (vec (list 'a)))"
    );
}

/// A function held in a variable, called many times: each call makes the
/// row variable of what the function leaves stand for a new one, and those
/// must not be gone along from the first every time (see "Short cuts").
#[test]
fn a_function_called_many_times() {
    let n = HIGH / 5;
    let args = times(n, "a{}");
    let src = format!("[f -> {{{} -> 0}} {}] [x -> x]; 7", args, times(n, "call f 0"));
    assert_eq!(exec(src), "[7, <closure>, <closure>]");
}

/// An error at the top of a high stack is found, and reads as it should.
#[test]
fn errors_on_high_stacks() {
    let message = compile_error(format!("#[\"s\" {}]", times(HIGH, "{}")));
    assert_eq!(message, "Type error: #[ ]: the values must all have the same type (Cannot unify i64 with str)");
    let message = compile_error(format!("+ \"s\" {}", times(HIGH, "{}")));
    assert_eq!(message, "Type error: Cannot unify str with i64");
    // a stack that would have to contain itself, under many values
    let message = compile_error(format!("[c -> call c c {}]", times(HIGH, "{}")));
    assert!(message.starts_with("Type error: Stack depth mismatch: "), "{}", &message[..60.min(message.len())]);
    assert!(message.ends_with("would have to contain itself"), "{}", &message[..60.min(message.len())]);
}
