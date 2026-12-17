//! The compiler written in Parles, `../selfhost/parlesc.par`: compiled by
//! this compiler and run on this machine, it must write for a program what
//! this compiler writes, and stop with the same message where this one does,
//! for a fragment (given the argument `--fragment`) as for a program.
//!
//! The test that it compiles itself to the same text takes a quarter of a
//! minute in a release build and far longer in a debug build, where it is
//! left out: `cargo test --release`.

use parles::vm::{load_program, run_main, Program, Stop};
use parles::parser::Mode;
use parles::{compile, compile_fragment};
use std::path::Path;

fn source() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../selfhost/parlesc.par");
    std::fs::read_to_string(path).expect("the compiler in Parles is in ../selfhost")
}

/// The compiler in Parles, compiled by the one in Rust: the text and the
/// loaded program.
fn compiler() -> (String, Program) {
    let text = compile(&source()).expect("the compiler in Parles compiles").serialize();
    let program = load_program(&text).expect("the compiled compiler loads");
    (text, program)
}

/// What the compiler in Parles writes for a program or a fragment, or its
/// message.
fn selfhosted(compiler: &Program, src: &str, fragment: bool) -> Result<String, String> {
    selfhosted_file(compiler, src, fragment, "-")
}

/// The same for the program that is the file at `path`, from where the
/// files it imports are looked for.
fn selfhosted_file(compiler: &Program, src: &str, fragment: bool, path: &str) -> Result<String, String> {
    let mut out = Vec::new();
    // its arguments: its own name, the name of its input and the mode
    let mut args = vec!["parlesc.code".to_string(), path.to_string()];
    if fragment {
        args.push("--fragment".to_string());
    }
    match run_main(compiler, &args, &mut src.as_bytes(), &mut out) {
        Ok(status) => {
            assert_eq!(status, 0, "the compiler in Parles ends with status 0");
            Ok(String::from_utf8(out).expect("the output is text"))
        }
        Err(Stop::Failed(message)) => Err(message),
        Err(Stop::Fault(message)) => Err(format!("VM: {}", message)),
    }
}

/// What this compiler writes for a program or a fragment, as `parlesc`
/// prints it.
fn native(src: &str, fragment: bool) -> Result<String, String> {
    let compiled = if fragment { compile_fragment(src) } else { compile(src) };
    compiled.map(|c| format!("{}\n", c.serialize())).map_err(|e| e.to_string())
}

/// The same for the program that is the file at `path`.
fn native_file(src: &str, fragment: bool, path: &str) -> Result<String, String> {
    let mode = if fragment { Mode::Fragment } else { Mode::Program };
    let mut read = |path: &str| std::fs::read_to_string(path).map_err(|e| e.to_string());
    let compiled = parles::compile_file(src, mode, path, &mut read);
    compiled.map(|c| format!("{}\n", c.serialize())).map_err(|e| e.to_string())
}

#[test]
fn compiles_programs_as_parlesc_does() {
    let (_, compiler) = compiler();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    // the sources in the test directories, and whether each is a fragment
    let mut sources = Vec::new();
    for (sub, fragment) in [("../tests", true), ("tests/fragments", true), ("tests/programs", false)] {
        for entry in std::fs::read_dir(dir.join(sub)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().map_or(false, |e| e == "par") {
                let name = path.to_string_lossy().into_owned();
                sources.push((std::fs::read_to_string(&path).unwrap(), fragment, name));
            }
        }
    }
    assert!(sources.len() >= 27);
    // programs: what the statements outside all brackets may do, words with
    // declared types, and main
    let programs = [
        "",
        r#"\main [argv argc -> print "%d" argc; 0]"#,
        r#"\x 5; \y + x 1; \inc [+ 1]; \main [argv argc -> print "%d" inc y; argc]"#,
        r"#type even : (A num -> A bool); \odd [n -> if = n 0 [#f] [even - n 1]]; \limit 10; \even [n -> if = n 0 [#t] [odd - n 1]]; \main [argv argc -> if even limit [0] [1]]",
        r"#type g : (A -> A num); \f [+ 1 g]; \x 2; \g [x]; \main [argv argc -> f]",
        r"#type id : (forall A 'x . A 'x -> A 'x); \a id 1; \id [x -> x]; \main [argv argc -> a]",
        r"#type len : (A (list 'a) -> A num); #type (list 'a) {nil | cons 'a (list 'a)}; \xs cons 1 nil; \len [#match {nil [0] | cons [h t -> + 1 len t]}]; \main [argv argc -> len xs]",
        r"#type g : (A -> A num); \g 5; \h [g]; \g [1]; \main [a b -> + g h]",
        r"#; #type g : (A -> A num) \g 5; \main [a b -> g]",
        r"\a \b /% 17 5; \s + 10 \t 1 2; 5 | \r \d /% 17; \m 5 | /% 17 | \n; \main [argv argc -> + a + b + s + t + r + d + m n]",
        r"\x 1; {\y 2; drop + x y}; \k {\i 4; * i 10}; \main [argv argc -> k]",
        r#"\f [fail "x"]; f; \y 2; \main [argv argc -> y]"#,
        // (the compiler in Parles does not have words of one name and
        // different types yet: with several words called main, it looks at
        // the last only; see tests/structure.rs for what this one does)
        r"\main [x -> x]; \main [argv argc -> 0]",
        r#"\main [print "no arguments, no number"]"#,
        r"\main 5",
        r"\main [0]",
        r"\main [argc : str argv -> 0]",
        r"\main [argv argc -> argv.size]",
        r#"\main [argv argc -> argv.at 0 | length]"#,
        r"#type main : (A num (vec str) -> A num); \x 1; \main [drop drop x]",
        r#"print "at the top""#,
        r"\src read; \main [argv argc -> length src]",
        // rejected: by the parser, by the declarations of words, by the rule
        // for statements outside all brackets
        r"#type g : num; \g [1]",
        r"#type g : (A -> A num",
        r"[#type g : (A -> A num)]; \g [1]",
        r"#type #match : (A -> A)",
        r"#type g : (A -> A num); \f [g]",
        r"#type g : (A -> A num); #type g : (A -> A num); \g [1]",
        r"#type g : (A -> A num); \g [1]; \g [2]",
        r"#type g : (A -> A num); \g : (A -> A num) [1]",
        r"#type g : (A -> A any); \g [1]",
        r"#type g : (A -> A nothing); \g [1]",
        r"#type g : (A -> A num); [\g [1]; g]; \x",
        r#"#type g : (A -> A num); \g ["s"]"#,
        r"#type g : (A 'x -> A 'x); \g [+ 1]",
        r"5",
        r"+ 1",
        r"\x + 1",
        r"\x 1 2",
        r"\x",
        r"\x; \y",
        r"\a \b 1",
        r"\a \b 1 2 3",
        r"1 2; \x; \y",
        r"\x 1; x; \y 2",
        r"\f [1]; f",
        r"\x 1; {\y 2; + x y}",
        r"\x 1; drop",
        r"\x 1 | + 2 | dup",
        r"\x if #t [1] [fail]",
        r"\loop [loop]; \x loop; x",
        // several words of one name (see tests/overloading.rs), in programs
        r#"\show [n : num -> "%d" n]; \show [s : str -> s]; \main [argv argc -> print show argc; print show argv.at 0; 0]"#,
        r"\main [n : num -> + n 1]; \main [argv argc -> main argc]",
        r"\main [argv argc -> 1]; \main [argv : (vec str) argc : num -> 2]",
        r"\main [a b -> 1]; \main [argv : (vec str) argc : num -> 2]",
        r#"\area [r -> * r r]; \area [w h -> * w h]; \a area 3 4; \b area 3; \main [argv argc -> print "%d %d" a b; 0]"#,
        r"\area [r -> * r r]; \area [w h -> * w h]; area 3; \main [argv argc -> 0]",
        r#"\show [n : num -> "%d" n]; \show [s : str -> s]; \disp [x -> print show x]; \main [argv argc -> disp argc; disp "a"; 0]"#,
        r#"\show [n : num -> "%d" n]; \show [s : str -> s]; \main [argv argc -> print show #t; 0]"#,
        r"\f [a : num b -> 1]; \f [a b : num -> 2]; \main [argv argc -> f 1 1]",
        r#"#type show : (A num -> A str); \show ["%d"]; \show [s : str -> s]; \main [argv argc -> 0]"#,
        // modules (see tests/modules.rs), without files
        r#"#mod m {\a 1; #export \b [+ a]}; \main [argv argc -> print "%d" m::b 2; 0]"#,
        r"#mod m {\a 1; #export \b [+ a]}; \main [argv argc -> m::a]",
        r"#mod o {\k 2; #export #mod i {#export \dbl [* k]}; #export \quad [n -> i::dbl i::dbl n]}; \main [argv argc -> o::quad o::i::dbl 1]",
        r"#mod a {#export #mod b {#export #mod c {#export \x 7}}}; #import a::b; #import a::b::c as d; \main [argv argc -> + c::x d::x]",
        r"#mod m {#export \a 1; #export \b 2; #export #mod i {#export \c 3}}; #import m {a i}; \main [argv argc -> + a i::c]",
        r"#mod m {#export \a 1}; #import m {zz}; \main [argv argc -> 0]",
        r"#mod a {#export \x 1; #export #mod i {#export \y 2}}; #mod b {#import a as q; #export q::x q::i q}; \main [argv argc -> + b::x + b::i::y b::q::i::y]",
        r"#mod m {#export nope}; \main [argv argc -> 0]",
        r#"#mod m {#export \v [n : num -> 1]; \v 7; #export \v [s : str -> 2]}; \main [argv argc -> m::v "s"]"#,
        r#"#mod a {#export \show [n : num -> "a%d" n]}; #mod b {#export \show [n : num -> "b%d" n]}; #import a; #import b; \main [argv argc -> print show 5; 0]"#,
        r#"#mod a {#export \show [n : num -> "a"]}; #mod b {#export \show [n : num -> "b"]}; #mod c {#export #import a; #export #import b}; #import c; \main [argv argc -> print show 1; 0]"#,
        r"#mod a {#export #type pt {x : num y : num}}; \main [argv argc -> \p #struct a::pt {y : 2 x : 1}; + p.a::x * 10 p.a::y]",
        r"#mod a {#type t {leaf num}; #export \mk [leaf]}; \main [argv argc -> #match {a::leaf [n -> n]} a::mk 1]",
        r"#mod a {#export #type t {leaf num}}; #mod b {#export #type u {leaf str}}; #import a; #import b; \main [argv argc -> 0]",
        r"#mod a {#export #type t {leaf num}}; #type t {mine}; #import a; \main [argv argc -> 0]",
        r#"#mod m {#type f : (A num -> A num); #export \g [f]; #export \f [+ 1]}; #type f : (A str -> A str); \f [s -> s]; \main [argv argc -> print f "s"; m::g m::f 1]"#,
        r"#mod m {#type f : (A num -> A num); #export \f [+ 1]; \f 3}; \main [argv argc -> 0]",
        r"#mod m {#export \main [argv argc -> 9]}; #import m; \main [argv argc -> 2]",
        r"\main [argv argc -> 1]; \main [argv argc -> 2]; \main [s : str -> s]",
        r"\q [#mod m {\x 1}; 1]; \main [argv argc -> 0]",
        r"#mod m {\x 1}; #mod m {\y 2}; \main [argv argc -> 0]",
        r"#mod m {}; #import m as; \main [argv argc -> 0]",
        r"#mod m {#export \x 1}; \f [m::x -> 2]; \main [argv argc -> 0]",
        r"#; #mod m {#export \x 1}; #mod n {#; #export \x 1; #export \y 2}; #; #export #mod z {\q 1}; \main [argv argc -> n::y]",
        r"#mod m {#export \x 5}; #import m; #export x",
        // (what a name that was imported more than once exports)
        r"#mod a {#export \v 3}; #mod b {#export #import a; #import a}; \main [argv argc -> b::v]",
        r"#mod a {#export \v 3}; #mod b {#import a; #export #import a}; \main [argv argc -> b::v]",
        r"#mod b {\v 0; #export v; #mod a {#export v}; #import a}; \main [argv argc -> b::v]",
        r"#mod b {#export \v 4; #mod a {#export v}; #import a}; \main [argv argc -> b::v]",
        // (an import that is repeated)
        r"#mod a {#export \f [n : num -> 1]}; #import a; \f [n : num -> 2]; #import a; \main [argv argc -> f 0]",
        r"#mod a {#export \v 3}; #import a; \v 0; #import a; \main [argv argc -> v]",
        r"#mod a {#export \v 3; #export \f [n : num -> 1]}; #import a {v}; \f [n : num -> 2]; #import a; \main [argv argc -> + v f 0]",
        r"#mod a {#export \v 3; #export \v [n : num -> 1]}; #mod b {#export #import a; #import a}; \main [argv argc -> b::v 1]",
        r"#mod a {#export #type t {c num}}; #mod b {#import a; #export #import a}; \main [argv argc -> #match {b::c [n -> n]} b::c 5]",
        r"#mod a {#export \f [n : num -> 1]}; #mod b {#import a; \f [n : num -> 2]; #export #import a; #export \g [f 0]}; \main [argv argc -> + b::g * 10 b::f 0]",
        r"#mod a {#export \v 3}; #mod b {#import a; \v 0; #export #import a}; \main [argv argc -> b::v]",
        r"#mod a {#export \v [n : num -> 1]}; #mod b {#export #import a; #export \v [n : num -> 2]; #import a; #export \w [v 5]}; \main [argv argc -> + b::w * 10 b::v 5]",
        r"#mod b {#export \v [n : num -> 1]; #mod d {#export v}; #export \v [n : num -> 2]; #import d}; \main [argv argc -> b::v 5]",
        r"#mod a {#export \v 3; #export \v [n : num -> 1]}; #mod b {#import a; #export v; \v [n : num -> 8]; #mod d {#export v}; #export #import d; #export v}; \main [argv argc -> b::v 1]",
        r"#mod b {\v 0; #mod a {#export v}; #import a}; \main [argv argc -> b::v]",
        r"#mod a {#export \v 3}; #mod b {#import a; #export v; #import a {v}}; \main [argv argc -> b::v]",
        r"#mod a {#export \v 3}; #mod b {#export #import a; \v 0; #import a}; \main [argv argc -> b::v]",
        r"#mod a {#export \v 3}; #mod c {#export \v [n : num -> 1]}; #mod b {#export #import a; #import c; #import a}; \main [argv argc -> b::v]",
        r"#mod a {#export \v [n : num -> 1]}; #mod b {#export #import a; #import a}; \main [argv argc -> b::v 5]",
        r"#mod a {#export \v [n : num -> 1]}; #mod b {#export #import a; \v 0; #import a}; \main [argv argc -> b::v 5]",
        r"#mod a {#export \v [n : num -> 1]}; #mod b {#import a; #export v; \v 0; #import a}; \main [argv argc -> b::v 5]",
        r#"#mod a {#export \show [s : str -> 1]; #mod c {#export show}; #import c}; \main [argv argc -> a::show "s"]"#,
        r#"#mod a {\show [s : str -> 1]; #export \show [n : num -> 2]; #mod c {#export show}; #import c}; \main [argv argc -> a::show "s"]"#,
        r"#mod a {\show [s : str -> 1]; #export \show [n : num -> 2]; #mod c {#export show}; #import c}; \main [argv argc -> a::show 1]",
        r#"#mod a {\show [s : str -> 1]; \show [n : num -> 2]; #mod c {#export show}; #export #import c}; \main [argv argc -> + a::show 1 a::show "s"]"#,
    ];
    for src in programs {
        assert_eq!(selfhosted(&compiler, src, false), native(src, false), "{}", src);
    }
    // (each is the file it is, so that the files it imports are found)
    for (src, fragment, path) in &sources {
        assert_eq!(
            selfhosted_file(&compiler, src, *fragment, path),
            native_file(src, *fragment, path),
            "{}",
            src
        );
    }
    // fragments, which are also compared as programs: most of them leave
    // something on the stack, and are rejected for it
    let also = [
        "",
        r"\fact [n -> if = n 0 [1] [* n fact - n 1]]; fact 10",
        r#"#type (list 'a) {nil | cons 'a (list 'a)}; \len [#match {nil [0] | cons [h t -> + 1 len t]}]; len cons "a" nil"#,
        r#"#type point {x : num y : num}; #type size {x : num y : num}; \p #struct point {y : 4 x : 3}; "%d %s" p.x "λ→""#,
        r"\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; ap [+ 1]",
        r#"\pair [a b -> #(a b)]; #[pair 1 "s"]; #{"k" #[1 2] "j" #[]} : (map str (vec num)); #()"#,
        r#"\v #[10 20 30]; \m #{"a" 1 "b" 2}; \t #(1 "s" #[2]); v.at 1; m.get "b"; m.has "c"; size v; size m; size t; #1 t; #2 t | size"#,
        r#"\last [v -> v.at - v.size 1]; \swap2 [t -> #(#1 t #0 t)]; last #[1 2 3]; swap2 #(1 "a"); [at] [get] [has]"#,
        r"#type p {size : num}; #type q {a #0 : num | b}; \at 5; + size p 4 + at #0 #(1)",
        r#"\count [w m -> m.put w + 1 if m.has w [m.get w] [0]]; count "a" count "b" count "a" #{}; [put]; #{1 2}.put 3 4 | size"#,
        "#type point {x : num y : num}; #struct point {x : ({a -> a} 5) y : {b -> b} 2}",
        r#"\f : (A num str -> A) [drop drop]; f "s" 1; \label : (A str num -> A str) [n : num s : str -> "%s=%d" s n]; label 5 "x"; [a b c -> a]"#,
        r#"\sum [c acc -> if done c [acc] [next c | {k v r -> sum r + acc v}]]; sum iter #[1 2 3] 0; sum iter #{"a" 5} 0; [done] [next]"#,
        r#"\it [v : (vec 'a) -> iter v]; it #["a"]; it #[1]; [c : (cursor str num) -> next c]; \next 5; next"#,
        r#"#type p {next : num done : str}; next p 4 "s"; done p 4 "s"; iter #[1]"#,
        r#"\f [x -> + x 1 * x 2]; \a \b f 5; \x \y \z 1 "two" 3; print a print b \a \b "p" "q"; \s + 10 \t 1 2"#,
        r"\a 2 | /% 7 | \b; 2 | \c \d /% 7; \e 5 | + g \g 1; \h {\i 1 2; i}; #[\j \k 1 2; j k]; #type t {k}; a",
        r#"\show [n : num -> "%d" n]; \show [s : str -> s]; \both [a b -> "%s %s" show a show b]; both 1 "x"; \disp [show]; disp 2"#,
        r#"\show [x -> "?"]; \show [n : num -> "%d" n]; show 5; show #t; show : (A any -> A str) 5; \+ [a : str b : str -> "%s%s" a b]; + 1 2"#,
        r"\area [r -> * r r]; \area [w h -> * w h]; area 3 4; + (area 3) 4; \f [x -> + x area 3]; f 1; #[(area 1) (area 2)]",
        r"#type (list 'a) {nil | cons 'a (list 'a)}; #type tree {leaf num | node (list tree)}; \sum [#match {nil [0] | cons [h t -> + sum h sum t]}]; \sum [#match {leaf [n -> n] | node [kids -> sum kids]}]; sum node cons leaf 1 nil",
        r#"#type a {a num}; #type b {b num}; \norm [x -> #match {a [n -> a + n 1]} x]; \norm [x -> #match {b [n -> b + n 2]} x]; \use [x -> #match {a [n -> n]} norm x]; use a 1; \size [s : str -> length s]; size #(1 2); size "s""#,
        // rejected: by the parser, by the declarations, by the type checker
        "[1",
        r#""%q""#,
        "#type a {b}; #type a {c}; 1",
        r#"+ 1 "a""#,
        "(+ 1)",
        r"\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; ap [print]",
        "#type point {x : num y : num}; #type size {x : num y : num}; [p -> x p]",
        "#type shape {circle r : num | empty}; #match {circle [r -> r]} empty",
        r"\f [n -> if = n 0 [] [1 f - n 1]]; f 3",
        "undefined 1",
        "#[1 2)",
        "#(x -> x)",
        "#type vec {v}; 1",
        r#"#[1 "s"]"#,
        "#{1 2 3}",
        "5 #(drop)",
        "[f -> #[call f]]",
        "[v : (vec num str) -> v]",
        "#[1 2].at #t",
        r#"#{"a" 1}.get 1"#,
        "size 5",
        "[v -> size v]",
        r#"#2 #(1 "a")"#,
        "#0 #[1]",
        "[t -> #0 t]",
        "#01 #(1)",
        "[v -> iter v]",
        "iter #(1 2)",
        "next #[1]",
        "#type cursor {c}; 1",
        "[c : (cursor num) -> c]",
        "#type point {x : num y : num}; #struct point {x : {a -> a} y : 2} 7",
        r"\a {\b 1 2}; b",
        r#"\f : (A num str -> A) [drop drop]; f 1 "s""#,
        r#"\f : (A -> A num str) [1 "s"]; f"#,
        r"2 | \a \b /% 7; + b",
        r"[\a \b 1 2; x -> x]",
        r#"\show [n : num -> "%d" n]; \show [s : str -> s]; show #t"#,
        r"\f [a : num b -> 1]; \f [a b : num -> 2]; f 1 1",
        r#"\show [n : num -> "%d" n]; \show [s : str -> s]; \disp [x -> show x]; 1"#,
        r#"\show [n : num -> "%d" n]; \show [s : str -> s]; show : (A bool -> A str) #t"#,
        r#"\room [n : num -> n]; \room [s : str -> length s]; \fits [t -> < 0 room t]; \fits [s -> > 0 room s]; fits 1"#,
        r"\it [m : (map 'k 'v) -> iter m call [\it [m : (map 'k 'v) iter m]; it #{1 2}]]; 1",
    ];
    for src in also {
        assert_eq!(selfhosted(&compiler, src, true), native(src, true), "{}", src);
        assert_eq!(selfhosted(&compiler, src, false), native(src, false), "{}", src);
    }
}

/// The programs of `tests/initialise.cases`, which do their work before
/// `main`: the compiler in Parles runs it as this one does, on a machine of
/// its own, and writes the same values, or stops with the same message.
#[test]
fn initialises_programs_as_parlesc_does() {
    let (_, compiler) = compiler();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/initialise.cases");
    let cases = std::fs::read_to_string(path).unwrap();
    let mut count = 0;
    for line in cases.lines().filter(|line| !line.trim().is_empty()) {
        let (want, src) = line.split_once('\t').unwrap();
        let found = native(src, false);
        assert_eq!(found.is_err(), want.starts_with("Initialisation"), "{}", src);
        assert_eq!(selfhosted(&compiler, src, false), found, "{}", src);
        count += 1;
    }
    assert!(count >= 60);
}

/// Recursive words whose guessed types grow without end (see `GUESSED_SIZE`
/// in the type checker): both compilers give up, with the same words.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in a debug build; run with --release")]
fn gives_up_on_types_that_grow() {
    let (_, compiler) = compiler();
    let programs = [
        r"[ x -> \ loop [ i acc -> if = i x #; [ acc ] [ loop loop + i 1 + acc i ] ] ; loop 0 0 ]",
        r"\f [c -> if c [g g]]; \g [c -> if c [f f]]; 1",
        r"\h [n -> \f [c -> if = c n [f f f]]; if < n 1 [0] [h - n 1]]; h 3",
    ];
    for src in programs {
        let found = native(src, true);
        assert!(matches!(&found, Err(m) if m.contains("Cannot infer a type")), "{}", src);
        assert_eq!(selfhosted(&compiler, src, true), found, "{}", src);
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in a debug build; run with --release")]
fn compiles_itself() {
    let (text, compiler) = compiler();
    assert_eq!(selfhosted(&compiler, &source(), false), Ok(format!("{}\n", text)));
}
