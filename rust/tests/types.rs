//! Type checker tests: each program's inferred type (or the fact that it is
//! rejected) and, for accepted programs, what the VM leaves on the stack.

use parles::typechecker::show;
use parles::vm::{format_stack, load, run};
use parles::{compile_fragment as compile, serialize, Error};

/// What a program should do.
enum Want {
    /// It does not type check.
    Reject,
    /// It has this type.
    Type(&'static str),
    /// It has this type and leaves this stack (top first, as the VM prints
    /// it).
    Run(&'static str, &'static str),
}
use Want::{Reject, Run, Type};

const AP: &str = r"\ap [f : (forall A . A i64 -> A i64) -> f 1 f 2 3]; ";
const BOTH: &str = r#"\both [f : (forall A 'x . A 'x -> A 'x 'x) -> f 1 f "s"]; "#;

fn ap(rest: &str) -> String {
    format!("{}{}", AP, rest)
}

fn both(rest: &str) -> String {
    format!("{}{}", BOTH, rest)
}

fn s(src: &str) -> String {
    src.to_string()
}

#[rustfmt::skip]
fn cases() -> Vec<(String, Want)> {
    vec![
        // ---- words bound to quotes behave like built-ins
        (s(r"\inc [+ 1]; + inc 5 inc inc 6"), Run("(R -> R i64)", "[14]")),
        (s(r#"\sw [a b -> b a]; print sw 1 "x"; + 1 sw "x" 1"#), Run("(R -> R i64 str i64)", "[2, 'x', 1]")),
        (s(r#"print swap 1 "x"; + 1 swap "x" 1"#), Run("(R -> R i64 str i64)", "[2, 'x', 1]")),
        (s(r"\average [x y -> / + x y 2]; average 6 10"), Run("(R -> R i64)", "[8]")),
        (s(r#"\average [x y -> / + x y 2]; average "a" 10"#), Reject),
        (s(r"\myif [if]; + myif < 1 2 [+ 1] [+ 2] 5 myif > 1 2 [1] [2]"), Run("(R -> R i64)", "[8]")),
        (s(r#"\myif [if]; myif < 1 2 [1] ["x"]"#), Reject),
        (s(r#"\dup2 [x -> x x]; + dup2 4; dup2 "s""#), Run("(R -> R i64 str str)", "['s', 's', 8]")),
        (s(r"\inc [+ 1]; \add2 [inc inc]; add2 5"), Run("(R -> R i64)", "[7]")),
        (s(r"\drop [1]; drop"), Run("(R -> R i64)", "[1]")),

        // ---- signatures on bound words are checked, not just unified
        (s(r"\swap : (A any any -> A any any) [a : any b : any -> b a]; / swap 3 6"), Run("(R -> R i64)", "[2]")),
        (s(r#"\sw : (A 'y 'x -> A 'x 'y) [a b -> b a]; print sw 1 "x"; + 1 sw "x" 1"#), Run("(R -> R i64 str i64)", "[2, 'x', 1]")),
        (s(r"\sw : (A 'y 'x -> A 'y 'x) [a b -> b a]; sw 1 2"), Reject),
        (s(r"\myif : (A (A -> B) (A -> B) bool -> B) [if]; myif < 1 2 [1] [2]"), Run("(R -> R i64)", "[1]")),
        (s(r"\f : (A i64 -> A i64) [print]; f 1"), Reject),
        (s(r"\f : (A -> B) [x y -> / + x y 2]; f 6 10"), Reject),
        (s(r"\id : (A 'x -> A 'x) [x -> + x 0]; id 1"), Reject),

        // ---- arguments are monomorphic unless annotated with forall
        (s(r"\twice [f : (A -> A) -> f f]; twice [+ 1] 5"), Run("(R -> R i64)", "[7]")),
        (s(r"\twice [f -> call f call f]; twice [+ 1] 5"), Run("(R -> R i64)", "[7]")),
        (s(r"\ap [f : (A i64 -> A i64) -> f 1 f 2 3]; ap [+ 1]"), Reject),
        (s(r#"{x -> + x 1} "s""#), Reject),
        (s(r#"{x : i64 -> x} "s""#), Reject),

        // ---- higher-rank arguments
        (ap("ap [+ 1]"), Run("(R -> R i64 i64 i64)", "[2, 3, 3]")),
        (ap(r"\inc [+ 1]; ap [inc]"), Run("(R -> R i64 i64 i64)", "[2, 3, 3]")),
        (ap("{x -> ap [+ x]} 10"), Run("(R -> R i64 i64 i64)", "[11, 12, 3]")),
        (ap("{g : (forall B . B i64 -> B i64) -> ap [g]} [+ 1]"), Run("(R -> R i64 i64 i64)", "[2, 3, 3]")),
        (ap("ap [print]"), Reject),
        (ap("ap [+]"), Reject),
        (ap("[g : (B i64 -> B i64) -> ap [g]]"), Reject),
        (ap("ap swap 5 [+ 1]"), Reject),
        (both("both [dup]"), Run("(R -> R str str i64 i64)", "[1, 1, 's', 's']")),
        (both("both [x -> x x]"), Run("(R -> R str str i64 i64)", "[1, 1, 's', 's']")),
        (both("both [x -> x 1]"), Reject),
        (s(r#"\poly [f : (forall A 'x . A 'x -> A 'x) -> f 1 f "s"]; [y -> poly [z -> y]]"#), Reject),
        (both("[both]"), Type("(R -> R (forall S . S (forall T 'a . T 'a -> T 'a 'a) -> S str str i64 i64))")),
        (s("[ap : (forall R . R (forall A . A i64 -> A i64) -> R i64) -> ap [+ 1] ap [* 2]]"),
         Type("(R -> R (forall S . S (forall T . T (forall U . U i64 -> U i64) -> T i64) -> S i64 i64))")),

        // ---- inferred quote types
        (s("[x y -> / + x y 2]"), Type("(R -> R (forall S . S i64 i64 -> S i64))")),
        (s("[x -> x x]"), Type("(R -> R (forall S 'a . S 'a -> S 'a 'a))")),
        (s("[if]"), Type("(R -> R (forall S T . S (S -> T) (S -> T) bool -> T))")),
        (s("[f -> call f call f]"), Type("(R -> R (forall S . S (S -> S) -> S))")),
        (s("call if < 1 2 [[+ 1]] [[+ 2]] 5"), Run("(R -> R i64)", "[6]")),

        // ---- built-ins and parsing
        (s("dup 1"), Run("(R -> R i64 i64)", "[1, 1]")),
        (s("% 7 3 9"), Run("(R -> R i64 i64)", "[1, 9]")),
        (s(r"\x 5 6"), Run("(R -> R i64)", "[6]")),
        (s("; 1"), Run("(R -> R i64)", "[1]")),
        (s("(+ 2)"), Reject),
        (s("((1 |+ 2) |* (3 |+ 4))"), Run("(R -> R i64)", "[21]")),

        // ---- recursion: a word bound to a quote is in scope inside the quote
        (s(r"\fact [n -> if = n 0 [1] [* n fact - n 1]]; fact 5"), Run("(R -> R i64)", "[120]")),
        (s(r"\fib [n -> if < n 2 [n] [+ fib - n 1 fib - n 2]]; fib 15"), Run("(R -> R i64)", "[610]")),
        (s(r"\loop [n acc -> if = n 0 [acc] [loop - n 1 + acc n]]; loop 100000 0"), Run("(R -> R i64)", "[5000050000]")),
        (s(r"\gcd [a b -> if = b 0 [a] [gcd b % a b]]; gcd 48 18"), Run("(R -> R i64)", "[6]")),
        (s(r"\ack [m n -> if = m 0 [+ n 1] [if = n 0 [ack - m 1 1] [ack - m 1 ack m - n 1]]]; ack 2 3"), Run("(R -> R i64)", "[9]")),
        (s(r"\rep [n f -> if = n 0 [] [rep - n 1 f call f]]; rep 3 [+ 1] 10"), Run("(R -> R i64)", "[13]")),
        (s(r"\outer [n -> \inner [m -> if = m 0 [n] [inner - m 1]]; inner n]; outer 4"), Run("(R -> R i64)", "[4]")),
        (s(r"\fact : (A i64 -> A i64) [n -> if = n 0 [1] [* n fact - n 1]]; fact 5"), Run("(R -> R i64)", "[120]")),
        (s(r"\fact : (A i64 -> A str) [n -> if = n 0 [1] [* n fact - n 1]]; fact 5"), Reject),
        (ap(r"\fact [n -> if = n 0 [1] [* n fact - n 1]]; ap [fact]"), Run("(R -> R i64 i64 i64)", "[1, 2, 3]")),
        (s(r"\f [n -> if = n 0 [] [f - n 1 n]]; f 3"), Reject),
        (s(r#"\f [x -> if = x 0 ["done"] [f - x 1]]; + 1 f 2"#), Reject),
        (s(r"\loop [loop]; [loop]"), Type("(R -> R (forall S T . S -> T))")),
        (s(r"{\fact [n -> if = n 0 [1] [* n fact - n 1]]; fact 4}; fact 3"), Reject),

        // ---- mutual recursion: words defined one after another see each other
        (s(r"\even [n -> if = n 0 [1] [odd - n 1]]; \odd [n -> if = n 0 [0] [even - n 1]]; even 10 odd 7 even 7"),
         Run("(R -> R i64 i64 i64)", "[1, 1, 0]")),
        (s(r"\a [n -> if = n 0 [0] [+ 1 b - n 1]]; \b [n -> if = n 0 [0] [+ 1 c - n 1]]; \c [n -> if = n 0 [0] [+ 1 a - n 1]]; a 10"),
         Run("(R -> R i64)", "[10]")),
        (s(r"\even : (A i64 -> A i64) [n -> if = n 0 [1] [odd - n 1]]; \odd [n -> if = n 0 [0] [even - n 1]]; even 10"),
         Run("(R -> R i64)", "[1]")),
        (s(r#"\even [n -> if = n 0 [1] [odd - n 1]]; \odd [n -> if = n 0 ["no"] [even - n 1]]; even 10"#), Reject),
        (s(r"\f [g]; \g [1]; f"), Run("(R -> R i64)", "[1]")),
        (s(r"\f [[g]]; \g [5]; call f"), Run("(R -> R i64)", "[5]")),
        (s(r"\f [g]; f; \g [1]"), Reject),
        (s(r#"\use [id 1 id "s"]; \id [x -> x]; use"#), Run("(R -> R str i64)", "[1, 's']")),
        (s(r#"\f [x -> g x]; \g [x -> x]; f 1 f "s""#), Run("(R -> R str i64)", "[1, 's']")),
        (s(r#"\f [x -> if = x 0 [0] [g x]]; \g [x -> f - x 1]; f 1 f "s""#), Reject),
        (s(r"\outer [\e [n -> if = n 0 [1] [o - n 1]]; \o [n -> if = n 0 [0] [e - n 1]]; e]; outer 4 outer 3"),
         Run("(R -> R i64 i64)", "[1, 0]")),
        (s(r"{g -> \f [g]; \g [2]; f} 1"), Run("(R -> R i64)", "[2]")),
        (s(r"\d1 [+ 1]; \d2 [d1 d1]; \d3 [d2 d2]; \d4 [d3 d3]; \d5 [d4 d4]; \d6 [d5 d5]; \d7 [d6 d6]; \d8 [d7 d7]; \d9 [d8 d8]; \d10 [d9 d9]; d10 0"),
         Run("(R -> R i64)", "[512]")),
        (s("{a -> {a -> {a1 -> + a a1} 1} 2} 3"), Run("(R -> R i64)", "[3]")),
        (s("{ {f -> f 1} } [f]"), Reject),

        // ---- closures at every nesting depth
        (s(r"\f [drop [1] 5]; f"), Run("(R -> R i64)", "[5]")),
        (s(r"\k [x -> call [call [x]]]; k 5"), Run("(R -> R i64)", "[5]")),
        (s(r"\adder [n -> [+ n]]; call adder 3 4"), Run("(R -> R i64)", "[7]")),
        (s(r"\adder [n -> [m -> [+ + n m]]]; call call adder 1 2 3"), Run("(R -> R i64)", "[6]")),
        (s(r"\f [x -> {y -> [+ x y]} 2]; call f 1 10"), Run("(R -> R i64 i64)", "[3, 10]")),
        (s(r"\compose [f g -> [call f call g]]; call compose [+ 1] [* 2] 5"), Run("(R -> R i64)", "[11]")),
        (s(r"\a [x -> if < x 10 [+ x 1] [x]]; \b [a a]; \c [b b]; c 7"), Run("(R -> R i64)", "[10]")),
        (s(r"\f [a -> [b -> [c -> + a + b c]]]; call call f 1 2 3"), Run("(R -> R i64)", "[6]")),
        (s(r#"{f : (A str -> A) -> f "x"} [print]"#), Run("(R -> R)", "[]")),

        // ---- the empty program, and binding what is already on the stack
        (s(""), Run("(R -> R)", "[]")),
        (s(r"1 2; \x; + x"), Run("(R -> R i64)", "[3]")),
        (s(r"[+ 1]; \f; call f 2"), Run("(R -> R i64)", "[3]")),
        (s("{ {x ->}; 1 } 2"), Run("(R -> R i64)", "[1]")),
    ]
}

fn check(src: &str, want: &Want) -> Result<(), String> {
    let compiled = match compile(src) {
        Ok(compiled) => compiled,
        Err(Error::Type(e)) => {
            return match want {
                Reject => Ok(()),
                _ => Err(format!("rejected: {}", e)),
            }
        }
        Err(e) => return Err(e.to_string()),
    };
    let found = show(&compiled.ty);
    let (want_type, want_stack) = match want {
        Reject => return Err(format!("accepted with type {}", found)),
        Type(t) => (*t, None),
        Run(t, stack) => (*t, Some(*stack)),
    };
    if found != want_type {
        return Err(format!("type {}, expected {}", found, want_type));
    }
    if let Some(want_stack) = want_stack {
        // through the serialized form, as the command line does
        let (prog, entry) =
            load(&serialize(&compiled.prog, compiled.entry)).map_err(|e| e.to_string())?;
        let mut printed = Vec::new();
        let stack = format_stack(&run(&prog, entry, &mut printed)?);
        if stack != want_stack {
            return Err(format!("stack {}, expected {}", stack, want_stack));
        }
    }
    Ok(())
}

#[test]
fn type_cases() {
    let cases = cases();
    let mut failed = Vec::new();
    for (src, want) in &cases {
        if let Err(problem) = check(src, want) {
            failed.push(format!("{}\n      {}", src, problem));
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

/// Words defined inside a recursive word.  The quote of a recursive word is
/// inferred twice; the types of the words inside it are worked out the first
/// time and used again the second, unless they depend on something outside
/// them that may have changed.
#[test]
fn words_inside_recursive_words() {
    let cases = [
        // nothing from outside: kept
        (r"\f [n -> \g [m -> if < m 1 [0] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2", "[0]"),
        // uses the argument of the word around it: inferred apart from it
        // the second time, and kept with what it needs
        (r"\f [n -> \g [m -> if < m 1 [n] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2", "[0]"),
        // kept, and polymorphic where it is used
        (r#"\f [n -> \i [x -> x]; drop i "s"; if < n 1 [i 7] [f - n 1]]; f 2"#, "[7]"),
        // the binders inside a kept word are still on record: g is called,
        // v is pushed
        (r"\f [n -> \ap [g : (A i64 -> A i64) x -> g x]; if < n 1 [ap [+ 1] 1] [f - n 1]]; f 2", "[2]"),
        (r"\f [n -> \h [\v 5; \w [+ v]; w 1]; if < n 1 [h] [f - n 1]]; f 3", "[6]"),
        // a kept pair of words that use each other
        (
            r"\f [n -> \ev [k -> if < k 1 [1] [od - k 1]]; \od [k -> if < k 1 [0] [ev - k 1]];
              if < n 1 [ev 4] [f - n 1]]; f 2",
            "[1]",
        ),
        // three deep: the innermost uses the middle one's argument, and the
        // middle one, with it inside, is kept
        (
            r"\f [n -> \g [m -> \h [k -> if < k 1 [m] [h - k 1]]; if < m 1 [h 2] [g - m 1]];
              if < n 1 [g 3] [f - n 1]]; f 2",
            "[0]",
        ),
        // four deep: the innermost calls a function it is handed on the
        // argument of the outermost, so what is kept for it has a variable
        // that is given a value when the words are put back where they were
        (
            r"\f1 [a2 -> \f3 [a4 -> \f6 [a7 -> \f9 [a10 c11 -> if < a10 1 [call c11 a2] [f9 - a10 1 c11]];
              if < a7 1 [f9 2 [+ 1]] [f6 - a7 1]]; if < a4 1 [f6 2] [f3 - a4 1]]; f3 2]; f1 4",
            "[5]",
        ),
    ];
    for (src, stack) in cases {
        if let Err(problem) = check(src, &Run("(R -> R i64)", stack)) {
            panic!("{}\n      {}", src, problem);
        }
    }
    // this one never finished when the types were put away after the
    // stand-ins had been made equal to what they stood for
    let hung = r"\f1 [a2 -> \f3 [a4 -> \f6 [a7 -> \f9 [a10 c11 -> if < a10 1 [call c11 a2] [f9 1 c11]] ;
                 if < a7 1 [] [f6 1]] ; if < a4 1 [] [f3 - a4 1]] ; []]";
    assert!(compile(hung).is_ok());
    // a kept type is the same type the second time
    match compile(r#"\f [n -> \g [m -> if < m 1 ["s"] [g - m 1]]; if < n 1 [g 3] [+ 1 f - n 1]]; f 2"#) {
        Err(Error::Type(message)) => assert_eq!(message, "Cannot unify i64 with str"),
        _ => panic!("a string is not a number"),
    }
}

/// The whole message of a type error, for programs that have caught the
/// type checker out.
#[test]
fn type_error_messages() {
    let cases = [
        // the type found for the word quantifies the variable that stands
        // for the first `any`, and the failed check then gives it a value:
        // both types are shown with that value
        (
            r"\x : (A any -> A any) [f -> x]; f 1",
            "(forall R 'b 'c . R 'a 'b -> R 'c) is not as polymorphic as (forall S . S 'a -> S 'c)\n  \
             (Stack depth mismatch: R against S 'a; a quantified row variable cannot be given a particular shape)",
        ),
        // the guess for f after one pass mentions the type of v, by a
        // variable of that pass: in the next pass it is not to be
        // generalised in the quotes (a debug build checks this)
        (
            r"[\v; \f [a -> [[\w v; \g [\h []] w] f]];]",
            "Cannot infer a type for the recursive word(s) f; declare one",
        ),
        // a failed check inside a failed check
        (
            r#"\ap [f : (forall A . A (forall B . B i64 -> B i64) -> A i64) -> f [+ 1]]; ap [g : (forall B . B str -> B str) -> g "s"]"#,
            "(forall R . R (forall S . S str -> S str) -> R str) is not as polymorphic as \
             (forall T . T (forall U . U i64 -> U i64) -> T i64)\n  \
             ((forall R . R i64 -> R i64) is not as polymorphic as (forall S . S str -> S str)\n  \
             (Cannot unify str with i64))",
        ),
    ];
    for (src, message) in cases {
        match compile(src) {
            Err(Error::Type(found)) => assert_eq!(found, message, "{}", src),
            _ => panic!("{} should be a type error", src),
        }
    }
}

/// A word applied to its own result has no type that can be inferred: each
/// pass finds a type with the type assumed in the pass before at every row
/// variable of it, so the size is squared from pass to pass.  The compiler
/// used to run out of memory on these, some passes short of the number at
/// which it gives up.
#[test]
fn guessed_types_that_grow() {
    let cases = [
        // (found by mutating programs: `#;` took the first branch away)
        (r"[ x -> \ loop [ i acc -> if = i x #; [ acc ] [ loop loop + i 1 + acc i ] ] ; loop 0 0 ]", "loop"),
        (r"\f [c -> if c [f f]]; 1", "f"),
        (r"\f [c -> if c [f f f]]; 1", "f"),
        (r"\f [c -> if c [g g]]; \g [c -> if c [f f]]; 1", "f, g"),
        // inside a recursive word, where no type is copied whole before the
        // variables of one are looked for
        (r"\h [n -> \f [c -> if c [f f f f]]; if < n 1 [0] [h - n 1]]; h 3", "f"),
        (r"\h [n -> \f [c -> if = c n [f f]]; if < n 1 [0] [h - n 1]]; h 3", "f"),
        (r"\f [c -> \g [d -> if d [f g g]]; if c [g f]]; 1", "g"),
        (r"\f [c -> \v [f f]; if c [call v]]; 1", "f"),
    ];
    for (src, words) in cases {
        let message = format!("Cannot infer a type for the recursive word(s) {}; declare one", words);
        match compile(src) {
            Err(Error::Type(found)) => assert_eq!(found, message, "{}", src),
            _ => panic!("{} should be a type error", src),
        }
    }
    // with a declared type there is nothing to guess
    assert!(compile(r"\f : (A bool -> A) [c -> if c [f #f] []]; f #t").is_ok());
    match compile(r"\f : (A bool -> A) [c -> if c [f f] []]; 1") {
        Err(Error::Type(found)) => assert!(found.starts_with("Stack depth mismatch"), "{}", found),
        _ => panic!("f f should be a type error"),
    }
}

#[test]
fn syntax_errors() {
    for src in ["[1", "(1]", "\"abc", ": i64", "\\ 1", "x : 5", ".print", "1 . 2",
                "\\f : (forall . A -> A) [1]", "{x x -> 1} 1 2", "a -> b", "[1 -> 2]",
                "99999999999999999999", "1 ) 2", "]", "{1}}", "[1] ]; 2"] {
        match compile(src) {
            Err(Error::Syntax(_)) => {}
            Err(e) => panic!("{}: expected a syntax error, got: {}", src, e),
            Ok(_) => panic!("{}: expected a syntax error, but it compiled", src),
        }
    }
}

#[test]
fn runtime_errors() {
    let exec = |src: &str| {
        let compiled = compile(src).unwrap();
        run(&compiled.prog, compiled.entry, &mut Vec::new()).map(|stack| format_stack(&stack))
    };
    assert_eq!(exec("/ 1 0"), Err("division by zero".to_string()));
    assert_eq!(exec("+ 1"), Err("stack underflow".to_string()));
    assert_eq!(exec("* 9223372036854775807 2"), Err("integer overflow".to_string()));
    // division rounds down and the remainder takes the sign of the divisor
    assert_eq!(exec("/ -7 2 % -7 2 / 7 -2 % 7 -2"), Ok("[-4, 1, -4, -1]".to_string()));
    assert_eq!(exec("/% -7 2"), Ok("[-4, 1]".to_string()));
    // strings are shown as Python shows them
    assert_eq!(exec(r#""it's" "a\\b" "plain""#), Ok(r#"["it's", 'a\\b', 'plain']"#.to_string()));
}
