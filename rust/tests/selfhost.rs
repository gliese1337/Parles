//! The compiler written in Parles, `../selfhost/parlesc.par`: compiled by
//! this compiler and run on this machine, it must write for a program what
//! this compiler writes, and stop with the same message where this one does.
//!
//! The test that it compiles itself to the same text takes a quarter of a
//! minute in a release build and far longer in a debug build, where it is
//! left out: `cargo test --release`.

use parles::vm::{load_program, run_with, Program, Stop};
use parles::compile;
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

/// What the compiler in Parles writes for a program, or its message.
fn selfhosted(compiler: &Program, src: &str) -> Result<String, String> {
    let mut out = Vec::new();
    match run_with(compiler, &mut src.as_bytes(), &mut out) {
        Ok(_) => Ok(String::from_utf8(out).expect("the output is text")),
        Err(Stop::Failed(message)) => Err(message),
        Err(Stop::Fault(message)) => Err(format!("VM: {}", message)),
    }
}

/// What this compiler writes for a program, as `parlesc` prints it.
fn native(src: &str) -> Result<String, String> {
    compile(src).map(|c| format!("{}\n", c.serialize())).map_err(|e| e.to_string())
}

#[test]
fn compiles_programs_as_parlesc_does() {
    let (_, compiler) = compiler();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut programs = Vec::new();
    for sub in ["../tests", "tests/programs"] {
        for entry in std::fs::read_dir(dir.join(sub)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().map_or(false, |e| e == "par") {
                programs.push(std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    assert!(programs.len() >= 17);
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
    ];
    for src in programs.iter().map(|p| p.as_str()).chain(also) {
        assert_eq!(selfhosted(&compiler, src), native(src), "{}", src);
    }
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
        let found = native(src);
        assert!(matches!(&found, Err(m) if m.contains("Cannot infer a type")), "{}", src);
        assert_eq!(selfhosted(&compiler, src), found, "{}", src);
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in a debug build; run with --release")]
fn compiles_itself() {
    let (text, compiler) = compiler();
    assert_eq!(selfhosted(&compiler, &source()), Ok(format!("{}\n", text)));
}
