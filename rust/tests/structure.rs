//! Programs: what the statements outside all brackets may do, the types
//! declared for words with `#type`, and `main`.
//!
//! (The other tests of the language are of fragments, which may leave what
//! they work out on the stack: see `parles::compile_fragment`.)

use parles::vm::{load_program, run_main, Stop};
use parles::compile;

/// What a program should do.
enum Want {
    /// It is not compiled: the message.
    Reject(&'static str),
    /// Given two arguments after its own name and that of its input, it
    /// prints these lines and ends with this status.
    Run(&'static str, i64),
    /// It is stopped by the machine, or stops itself with `fail`, having
    /// printed these lines: the message.
    Stop(&'static str, &'static str),
    /// It is not compiled, because it is stopped when the compiler runs
    /// its statements outside all brackets: the whole message.
    Init(&'static str),
}
use Want::{Init, Reject, Run, Stop as Stopped};

const TAKES: &str = "takes values from the stack, which is empty there";
const ONLY: &str = "on the stack; top-level code can only bind names";
const PRINT: &str = "Initialisation error: only main, and what it calls, can print";
const READ: &str = "Initialisation error: only main, and what it calls, can read";
const EARLY: &str = "Initialisation error: a word was called before its definition was reached";

#[rustfmt::skip]
fn cases() -> Vec<(&'static str, Want)> {
    vec![
        // ---- main is called with the number of arguments and the arguments
        ("", Run("", 0)),
        (r#"\main [argv argc -> print "%d" argc; 0]"#, Run("4\n", 0)),
        (r#"\main [argv argc -> print argv.at 0; print argv.at 3; argc]"#, Run("prog\ntwo\n", 4)),
        (r"\main [argv argc -> size argv]", Run("", 4)),
        (r"\main [argv argc -> - 0 1]", Run("", -1)),
        (r"\main [7 drop drop]", Run("", 7)),
        (r"\main [drop]", Run("", 4)),
        (r"\main [argv : (vec str) argc : num -> argc]", Run("", 4)),
        (r"\main : (A num (vec str) -> A num) [argv argc -> 2]", Run("", 2)),
        (r"\main : (A 'n 'v -> A 'n) [argv argc -> argc]", Run("", 4)),
        (r#"\main [argv argc -> print read; length read]"#, Run("the input\n", 0)),
        (r#"\say [print]; \main [argv argc -> say "from main"; [say "from a quote"] | call; 0]"#, Run("from main\nfrom a quote\n", 0)),
        (r#"\main [argv argc -> fail "%d arguments are too many" argc]"#, Stopped("", "4 arguments are too many")),
        (r#"\main [argv argc -> print "before"; / 1 0]"#, Stopped("before\n", "VM: division by zero")),
        // after the statements outside all brackets, which it can use
        (r#"\x 5; \y + x 1; \main [argv argc -> print "%d" y; 0]"#, Run("6\n", 0)),
        (r#"\main [argv argc -> print "%d" late; 0]; \late 5"#, Reject("Unbound word: late")),
        (r#"\table #{1 "one" 2 "two"}; \name [n -> table.get n]; \main [argv argc -> print name 2; 0]"#, Run("two\n", 0)),
        (r#"\main [argv argc -> helper; 0]; \helper [print "defined after main"]"#, Run("defined after main\n", 0)),

        // ---- a main of another type is a word like any other: nothing is called
        (r#"\main [print "takes nothing"]"#, Run("", 0)),
        (r"\main [0]", Run("", 0)),
        (r"\main [argv argc -> ]", Run("", 0)),
        (r#"\main [argv argc -> "a string"]"#, Run("", 0)),
        (r"\main [a b c -> 0]", Run("", 0)),
        (r"\main [argv : num argc -> 0]", Run("", 0)),
        (r"\main [argv argc -> + argv 1]", Run("", 0)),
        (r"\main : (A num (vec num) -> A num) [drop]", Run("", 0)),
        (r#"\x {\main [argv argc -> print "inside a bracket"; 0]; 1}"#, Run("", 0)),
        // nor is a value called, though it holds such a function
        (r"\main 5", Run("", 0)),
        (r#"\id [x -> x]; \main id [argv argc -> print "a value"; 0]"#, Run("", 0)),
        // several words called main: one that cannot be called with the
        // arguments is a word like any other, wherever it is,
        (r#"\main [argv argc -> print "first"; 0]; \main [x -> x]"#, Run("first\n", 0)),
        (r#"\main [x -> x]; \k 1; \main [argv argc -> print "second"; 0]"#, Run("second\n", 0)),
        (r#"\main [argv argc -> print "first"; 0]; \main [x -> x]; \main ["s"]"#, Run("first\n", 0)),
        // but a program has one main: two that can be called are one too
        // many, whether or not one takes the same as the other or is the
        // more specific
        (r#"\main [argv argc -> print "first"; 0]; \main [argv argc -> print "second"; 1]"#, Reject("A program has one main: 2 words called main can be called with the number of arguments and the arguments")),
        (r"\main [argv argc -> 1]; \main [argv : (vec str) argc : num -> 2]", Reject("A program has one main: 2 words called main can be called with the number of arguments and the arguments")),
        (r"\main [argv : (vec str) argc : num -> 2]; \main [argv argc -> 1]", Reject("A program has one main: 2 words called main can be called with the number of arguments and the arguments")),
        (r"\main [argv : (vec str) argc -> 1]; \main [argv argc : num -> 2]", Reject("A program has one main: 2 words called main can be called with the number of arguments and the arguments")),
        (r"\main [argv argc -> 1]; \main [argv argc -> 2]; \main [argv argc -> 3]", Reject("A program has one main: 3 words called main can be called with the number of arguments and the arguments")),
        // a value hides the words, as it does everywhere
        (r#"\main [argv argc -> print "word"; 0]; \main 5"#, Run("", 0)),
        // the other words called main are there to be called
        (r#"\main [argv argc -> main "from main"; 0]; \main [s -> print s]"#, Run("from main\n", 0)),
        // it can be called like any other word
        (r"\main [argv argc -> if > argc 0 [main #[] 0] [9]]", Run("", 9)),
        (r#"\main [argv argc -> 3]; \x main #["a"] 1"#, Run("", 3)),

        // ---- statements outside all brackets only bind names
        (r"5", Reject("A top-level expression leaves 1 value on the stack; top-level code can only bind names")),
        (r"1 2 3", Reject("A top-level expression leaves 3 values on the stack; top-level code can only bind names")),
        (r"\f [+ 1]; f 2; \main [argv argc -> 0]", Reject("A top-level expression leaves 1 value on the stack; top-level code can only bind names")),
        (r"+ 1", Reject("A top-level expression takes values from the stack, which is empty there")),
        (r"drop", Reject("A top-level expression takes values from the stack, which is empty there")),
        (r"\x 1; drop; \y 2", Reject("A top-level expression takes values from the stack, which is empty there")),
        (r"\x + 1", Reject("The top-level binding of x takes values from the stack, which is empty there")),
        (r"\x 1 2", Reject("The top-level binding of x leaves 1 value on the stack; top-level code can only bind names")),
        (r"\x", Reject("The top-level binding of x is 1 value short")),
        (r"\x {}", Reject("The top-level binding of x is 1 value short")),
        (r#"\x print "s""#, Reject("The top-level binding of x is 1 value short")),
        (r"\a \b 1", Reject("The top-level binding of b a is 1 value short")),
        (r"\a \b 1 2 3", Reject("The top-level binding of b a leaves 1 value on the stack; top-level code can only bind names")),
        // each statement by itself: what one leaves is not there for the next
        (r"1; \x", Reject("A top-level expression leaves 1 value on the stack; top-level code can only bind names")),
        (r"\x 1; 2; \y", Reject("A top-level expression leaves 1 value on the stack; top-level code can only bind names")),
        (r"\x 1; \y 2 3; \z", Reject("The top-level binding of y leaves 1 value on the stack; top-level code can only bind names")),
        // the first statement at fault is the one named
        (r"\a 1; \b 2 3; \c 4 5; 6", Reject("The top-level binding of b leaves 1 value on the stack; top-level code can only bind names")),
        // a statement may be any code that leaves the stack as it was
        (r"\x 1; drop x; {}; (drop 5); {\y 2; drop + x y}; \main [argv argc -> x]", Run("", 1)),
        (r"\a \b /% 17 5; \main [argv argc -> + * a 10 b]", Run("", 23)),
        (r"\s + 10 \t 1 2; \main [argv argc -> + * s 10 t]", Run("", 121)),
        (r"5 | \r \d /% 17; \m 5 | /% 17 | \n; \main [argv argc -> + + r d + m n]", Run("", 10)),
        (r"1 | \x; \main [argv argc -> x]", Run("", 1)),
        (r"\k {\i 4; * i 10}; \main [argv argc -> k]", Run("", 40)),
        (r"\x 1; ; ; \y 2; \main [argv argc -> + x y]", Run("", 3)),
        (r"\x 1; \x + x 1; \x * x 10; \main [argv argc -> x]", Run("", 20)),
        (r#"\f [x -> x]; \a f 1; \b f "s"; \main [argv argc -> print b; a]"#, Run("s\n", 1)),
        // inside brackets nothing has changed
        (r"\f [1 2 3]; \g [+ +]; \x {+ 1 2}; \y (+ 1 2); \main [argv argc -> + x + y g f]", Run("", 12)),
        // after definitions, as after anything else
        (r"\f [1 2 3]; \g [+ +]; \x {1 2 +}", Reject("The top-level binding of x takes values from the stack, which is empty there")),
        (r"\f [1]; drop; \x 2", Reject("A top-level expression takes values from the stack, which is empty there")),
        (r"\f [1]; \g [2]; \x f g", Reject("The top-level binding of x leaves 1 value on the stack; top-level code can only bind names")),
        (r"\x 1; \f [1]; f; \g [2]", Reject("A top-level expression leaves 1 value on the stack; top-level code can only bind names")),
        (r"\main [argv argc -> 1; 2; +]", Run("", 3)),
        // code that never returns leaves whatever is wanted; the compiler
        // runs these statements, so it is the compiler that is stopped
        (r#"fail "stopped"; \main [argv argc -> 0]"#, Init("Initialisation failed: stopped")),
        (r#"\x fail "no value"; \main [argv argc -> x]"#, Init("Initialisation failed: no value")),
        (r#"\x if #f [1] [fail "no value"]; \main [argv argc -> x]"#, Init("Initialisation failed: no value")),
        (r#"\x if #t [1] [fail "no value"]; \main [argv argc -> x]"#, Run("", 1)),
        (r#"\x fail "%d is no value" 7"#, Init("Initialisation failed: 7 is no value")),

        // ---- nothing is printed or read before main: such a program is
        // not compiled
        (r#"print "at the top""#, Init(PRINT)),
        (r#"\greet [print "hello"]; greet; \main [argv argc -> 0]"#, Init(PRINT)),
        (r#"\x {print "working out x"; 1}; \main [argv argc -> x]"#, Init(PRINT)),
        (r#"\say [f -> call f]; say [print "from a quote"]"#, Init(PRINT)),
        (r"\src read; \main [argv argc -> length src]", Init(READ)),
        (r"\n length read", Init(READ)),
        // (whether or not anything would come of it: the statement is run)
        (r#"\x if #f [print "never"; 1] [2]; \main [argv argc -> x]"#, Run("", 2)),
        (r#"\x if #t [print "always"; 1] [2]; \main [argv argc -> x]"#, Init(PRINT)),
        (r#"\noisy [print "noise"; 1]; \pick [n -> if > n 0 [noisy] [0]]; \x pick 0; \main [argv argc -> + x pick argc]"#, Run("noise\n", 1)),
        (r#"\noisy [print "noise"; 1]; \pick [n -> if > n 0 [noisy] [0]]; \x pick 1; \main [argv argc -> x]"#, Init(PRINT)),
        // whatever else would stop the program there stops the compiler
        (r"\x / 1 0; \main [argv argc -> x]", Init("Initialisation error: division by zero")),
        (r"\x #[1 2].at 2", Init("Initialisation error: at: no item 2 in a vector of 2 items")),
        (r#"\m #{"a" 1}; \x m.get "b""#, Init("Initialisation error: get: the map has no key 'b'")),
        (r"\big 9223372036854775807; \x + big 1", Init("Initialisation error: integer overflow")),
        // (a string is made without printing)
        (r#"\line "%d items" 3; \main [argv argc -> print line; 0]"#, Run("3 items\n", 0)),
        // a word that prints may be defined, and kept, before main: it is
        // calling it that is stopped
        (r#"\greet [print "hello"]; \kept #[[greet]]; \main [argv argc -> call kept.at 0; 0]"#, Run("hello\n", 0)),
        (r#"\greet [print "hello"]; \main [argv argc -> greet; 0]"#, Run("hello\n", 0)),
        // main's own call of main is not initialisation
        (r#"\main [argv argc -> if > argc 0 [print "outer"; main argv 0] [print "inner"; 0]]"#, Run("outer\ninner\n", 0)),

        // ---- a type declared for a word, which can then be used before its definition
        (r"#type even : (A num -> A bool); \odd [n -> if = n 0 [#f] [even - n 1]]; \limit 10; \even [n -> if = n 0 [#t] [odd - n 1]]; \main [argv argc -> if even limit [0] [1]]", Run("", 0)),
        (r"\odd [n -> if = n 0 [#f] [even - n 1]]; \limit 10; \even [n -> if = n 0 [#t] [odd - n 1]]; \main [argv argc -> 0]", Reject("Unbound word: even")),
        (r"#type g : (A -> A num); \f [+ 1 g]; \x 2; \g [x]; \main [argv argc -> f]", Run("", 3)),
        // the declaration may come anywhere outside the brackets
        (r"\f [+ 1 g]; \x 2; \g [x]; #type g : (A -> A num); \main [argv argc -> f]", Run("", 3)),
        (r"\f [+ 1 g]; #type g : (A -> A num); \x 2; \g [x]; \main [argv argc -> f]", Run("", 3)),
        // and the word is used at its declared type, however general the definition
        (r#"#type id : (A num -> A num); \a id 1; \id [x -> x]; \main [argv argc -> a]"#, Init(EARLY)),
        (r#"#type id : (A num -> A num); \id [x -> x]; \a id "s""#, Reject("Cannot unify str with num")),
        (r#"#type id : (forall A 'x . A 'x -> A 'x); \f [id 1 id "s"]; \k 0; \id [x -> x]; \main [argv argc -> drop swap f]"#, Run("", 1)),
        (r#"#type id : (A 'x -> A 'x); \f [id 1 id "s"]; \k 0; \id [x -> x]; \main [argv argc -> drop swap f]"#, Run("", 1)),
        (r"#type len : (A (list 'a) -> A num); #type (list 'a) {nil | cons 'a (list 'a)}; \xs cons 1 cons 2 nil; \len [#match {nil [0] | cons [h t -> + 1 len t]}]; \main [argv argc -> len xs]", Run("", 2)),
        // three words, each defined after a value: no two are in one group
        (r"#type a : (A num -> A num); #type b : (A num -> A num); #type c : (A num -> A num); \a [n -> if < n 1 [0] [+ 1 b - n 1]]; \x 1; \b [n -> if < n 1 [0] [+ 1 c - n 1]]; \y 2; \c [n -> if < n 1 [0] [+ 1 a - n 1]]; \main [argv argc -> a 10]", Run("", 10)),
        // a declared word in a group with words that are not declared
        (r"#type g : (A num -> A num); \f [n -> if < n 1 [0] [g - n 1]]; \g [n -> + 1 f n]; \h [g]; \main [argv argc -> h 3]", Run("", 4)),
        // the definition is checked against the declaration
        (r#"#type g : (A -> A num); \g ["s"]"#, Reject("(forall R . R -> R str) is not as polymorphic as (forall S . S -> S num)\n  (Cannot unify str with num)")),
        (r"#type g : (A 'x -> A 'x); \g [+ 1]", Reject("(forall R . R num -> R num) is not as polymorphic as (forall S 'a . S 'a -> S 'a)\n  (Cannot unify 'a with num: a quantified type variable cannot be given a particular type)")),
        (r"#type g : (A -> A num); \g [x -> x]", Reject("(forall R 'a . R 'a -> R 'a) is not as polymorphic as (forall S . S -> S num)\n  (Stack depth mismatch: R against S 'a; a quantified row variable cannot be given a particular shape)")),
        // a value of the same name hides the word, as it hides any other
        (r"#type g : (A -> A num); \g 5; \x g; \g [1]; \main [argv argc -> + x g]", Run("", 6)),
        (r"#type g : (A -> A num); \f [x -> \g 7; g]; \g [1]; \main [argv argc -> + g f 0]", Run("", 8)),
        // so does a word of the same name inside a bracket
        (r"#type g : (A -> A num); \f [\g [2]; g]; \k 0; \g [1]; \main [argv argc -> + * 10 f g]", Run("", 21)),
        // calling it before its definition has run is stopped
        (r"#type g : (A -> A num); \f [g]; \x f; \g [1]", Init(EARLY)),
        (r"#type g : (A -> A num); \x g; \g [1]", Init(EARLY)),
        (r"#type g : (A -> A num); \f [g]; \q [f]; \x 1; \g [1]; \main [argv argc -> q]", Run("", 1)),
        // what cannot be declared
        (r"#type g : num; \g [1]", Reject("Invalid #type declaration: the type declared for the word g must be a function type")),
        (r"#type g : (list num); \g [1]", Reject("Invalid #type declaration: the type declared for the word g must be a function type")),
        (r"#type #match : (A -> A)", Reject("#match is a reserved word and cannot be the name of a type")),
        (r"#type 'a : (A -> A)", Reject("'a is a type variable and cannot be the name of a type")),
        (r"[#type g : (A -> A num)]; \g [1]", Reject("A #type declaration must be a statement of its own, outside all brackets")),
        (r"1 #type g : (A -> A num)", Reject("A #type declaration must be a statement of its own, outside all brackets")),
        (r"#type g : (A -> A num); \f [g]", Reject("The word g has a declared type but no definition outside all brackets")),
        (r"#type g : (A -> A num)", Reject("The word g has a declared type but no definition outside all brackets")),
        (r"#type g : (A -> A num); \g 5", Reject("The word g has a declared type but no definition outside all brackets")),
        (r"#type g : (A -> A num); \x {\g [1]; g}", Reject("The word g has a declared type but no definition outside all brackets")),
        (r"#type g : (A -> A num); \f [\g [1]; g]", Reject("The word g has a declared type but no definition outside all brackets")),
        (r"#type g : (A -> A num); #type g : (A -> A num); \g [1]", Reject("The type of the word g is declared twice")),
        (r"#type g : (A -> A num); #type g : (A num -> A num); \g [1]", Reject("The type of the word g is declared twice")),
        (r"#type g : (A -> A num); \g [1]; \g [2]", Reject("The word g has a declared type and is defined more than once")),
        (r"#type g : (A -> A num); \g : (A -> A num) [1]", Reject("The word g has a type declared with #type; its definition cannot declare another")),
        (r"#type g : (A -> A any); \g [1]", Reject("The type declared for the word g cannot leave anything open: write a variable where it has any")),
        (r"#type g : (A -> A nothing); \g [1]", Reject("Unknown type: nothing")),
        // a type and a word may have one name, and each its declaration
        (r"#type pair {mk a : num b : num}; #type pair : (A num -> A pair); \pair [n -> mk n n]; \p pair 3; \main [argv argc -> + p.a p.b]", Run("", 6)),
        // comments
        (r"#; #type g : (A -> A num) \g 5; \main [argv argc -> g]", Run("", 5)),
        // ---- a main that fits where it is called, though its type is less general
        (r#"\greet [print "hello"]; \kept #[[greet]]; \main [argv argc -> call kept.at 0; argc]"#, Run("hello\n", 4)),
        (r"\step id [+ 1]; \id [x -> x]; \main [argv argc -> call step argc]", Reject("Unbound word: id")),
        (r"\id [x -> x]; \step id [+ 1]; \main [argv argc -> call step argc]", Run("", 5)),
        // not one that takes more than it is given
        (r"\main [a b c -> 0]", Run("", 0)),
        (r"\main [+]", Run("", 0)),
        // ---- what main leaves under its number is not looked at
        (r"\main [argv argc -> argc argc]", Run("", 4)),
        (r#"\main [argv argc -> print "ran"; [argc]; 0]"#, Run("ran\n", 0)),
        (r#"\main [argv argc -> 3 "under"]"#, Run("", 3)),
        (r#"\main [argv argc -> print "ran"; 7 argc argv #[1 2] #{"k" [argc]}]"#, Run("ran\n", 7)),
        (r#"\twice [x -> x x]; \main [argv argc -> print "ran"; twice twice 2]"#, Run("ran\n", 2)),
        // but the number is to be on top, and there is to be one
        (r#"\main [argv argc -> print "not called"; "on top" 3]"#, Run("", 0)),
        (r#"\main [argv argc -> print "not called"; argv argc]"#, Run("", 0)),
        (r#"\main [argv argc -> print "not called"]"#, Run("", 0)),
    ]
}

/// What a program does: the lines it prints and its exit status, or the
/// lines and the message it is stopped with; or the message of the compiler.
fn outcome(src: &str) -> Result<(String, Result<i64, String>), String> {
    let compiled = compile(src).map_err(|e| e.to_string())?;
    let program = load_program(&compiled.serialize()).map_err(|e| format!("does not load: {:?}", e))?;
    let args: Vec<String> = ["prog", "input", "one", "two"].iter().map(|s| s.to_string()).collect();
    let mut out = Vec::new();
    let ended = match run_main(&program, &args, &mut "the input".as_bytes(), &mut out) {
        Ok(status) => Ok(status),
        Err(Stop::Failed(message)) => Err(message),
        Err(Stop::Fault(message)) => Err(format!("VM: {}", message)),
    };
    Ok((String::from_utf8(out).unwrap(), ended))
}

#[test]
fn programs() {
    let mut failed = Vec::new();
    for (src, want) in cases() {
        let found = outcome(src);
        let ok = match (&want, &found) {
            (Reject(message), Err(found)) => {
                found.strip_prefix("Type error: ").or(found.strip_prefix("Syntax error: ")) == Some(*message)
            }
            (Run(printed, status), Ok((out, Ok(ended)))) => out == printed && ended == status,
            (Stopped(printed, message), Ok((out, Err(stopped)))) => out == printed && stopped == message,
            (Init(message), Err(found)) => found == message,
            _ => false,
        };
        if !ok {
            failed.push(format!("{}\n    {:?}", src, found));
        }
    }
    assert!(failed.is_empty(), "{} programs failed:\n{}", failed.len(), failed.join("\n"));
}

/// The messages that name the fault and where it is.
#[test]
fn messages() {
    for (src, part) in [("+ 1", TAKES), ("5", ONLY), (r"\x 1 2", ONLY)] {
        let message = compile(src).err().expect("rejected").to_string();
        assert!(message.starts_with("Type error: ") && message.ends_with(part), "{}: {}", src, message);
    }
}

/// A fragment is none of this: it may leave things, print where it likes,
/// and has no main to call.
#[test]
fn fragments_are_as_they_were() {
    use parles::compile_fragment;
    use parles::vm::{format_stack, run_program};
    let run = |src: &str| {
        let program = load_program(&compile_fragment(src).unwrap().serialize()).unwrap();
        let mut out = Vec::new();
        let stack = run_program(&program, &mut out).unwrap();
        (String::from_utf8(out).unwrap(), format_stack(&stack))
    };
    assert_eq!(run(r#"print "at the top"; 5"#), ("at the top\n".to_string(), "[5]".to_string()));
    assert_eq!(run(r#"\main [argv argc -> print "not called"; 0]; 1"#), (String::new(), "[1]".to_string()));
    // a declared type works in a fragment too
    assert_eq!(
        run(r"#type g : (A -> A num); \f [+ 1 g]; \x 2; \g [x]; f"),
        (String::new(), "[3]".to_string())
    );
    // and the compiled text of a program without a main has nothing in it
    let text = parles::compile(r"\x 5").unwrap().serialize();
    assert_eq!(text, "0\nq 0 0 0\n");
    let text = parles::compile(r"\main [argv argc -> 0]").unwrap().serialize();
    assert!(text.contains("n = args\n") && text.contains("n = exit r0"), "{}", text);
}

/// The call of main is the last thing a program does, and what was on the
/// way to it is run first, in the order it is written.
#[test]
fn order() {
    let found = outcome(
        r#"\log [s n -> fail "%s: %d" s n]; \a 1; \b + a 1; \c if > b 1 [log "c is being bound, b is" b] [0]; \main [argv argc -> 0]"#,
    );
    assert_eq!(found, Err("Initialisation failed: c is being bound, b is: 2".to_string()));
}
