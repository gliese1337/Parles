//! The words that let a program read its input, take strings apart, compare
//! values and stop: `read`, `length`, `char-at`, `slice`, `=` and `fail`.
//!
//! Each case is a program and its input, with either its type, the stack it
//! leaves (top first) and what it prints, or the way it stops.

use parles::typechecker::show;
use parles::vm::{format_stack, load_program, run_with, Stop};
use parles::compile_fragment as compile;

enum Want {
    /// type, final stack, printed text
    Gives(&'static str, &'static str, &'static str),
    /// the program's own `fail`: printed text, message
    Fails(&'static str, &'static str),
    /// the machine's error
    Faults(&'static str),
    /// the compiler's message
    Rejected(&'static str),
}
use Want::{Faults, Fails, Gives, Rejected};

const LIST: &str = "#type (list 'a) {nil | cons 'a (list 'a)}; ";

#[rustfmt::skip]
fn cases() -> Vec<(String, &'static str, Want)> {
    let s = |src: &str| src.to_string();
    let list = |src: &str| format!("{}{}", LIST, src);
    vec![
        // ---- read: what is left of the input, so the second time nothing
        (s("read"), "hello\n", Gives("(R -> R str)", r"['hello\n']", "")),
        (s("read"), "", Gives("(R -> R str)", "['']", "")),
        (s("read read"), "abc", Gives("(R -> R str str)", "['', 'abc']", "")),
        (s("print read"), "a\nb", Gives("(R -> R)", "[]", "a\nb\n")),

        // ---- length and char-at count characters, not bytes
        (s("length read"), "héllo λ", Gives("(R -> R i64)", "[7]", "")),
        (s(r#"length "" length "abc" length "%d" 12345"#), "", Gives("(R -> R i64 i64 i64)", "[0, 3, 5]", "")),
        (s(r"\s read; s.char-at 0 s.char-at 1 char-at s 6 s.length"), "héllo λ",
            Gives("(R -> R i64 i64 i64 i64)", "[104, 233, 955, 7]", "")),
        (s(r#""%c%c" char-at "aλ" 1 char-at "aλ" 0"#), "", Gives("(R -> R str)", "['λa']", "")),
        (s(r#"char-at "abc" 3"#), "", Faults("char-at: no position 3 in a string of 3 characters")),
        (s(r#"char-at "aλc" -1"#), "", Faults("char-at: no position -1 in a string of 3 characters")),
        (s(r#"char-at "" 0"#), "", Faults("char-at: no position 0 in a string of 0 characters")),
        (s("length 5"), "", Rejected("Type error: Cannot unify i64 with str")),
        (s(r#"char-at 1 "a""#), "", Rejected("Type error: Cannot unify i64 with str")),
        // a loop over a string, and a word that takes a part of one
        (s(r#"\s read; \sum [i acc -> if < i s.length [sum + i 1 + acc s.char-at i] [acc]]; sum 0 0"#), "abc",
            Gives("(R -> R i64)", "[294]", "")),
        (s(r#"\sub [s from to -> if < from to ["%c%s" s.char-at from sub s + from 1 to] [""]]; sub "hello, world" 7 12"#), "",
            Gives("(R -> R str)", "['world']", "")),

        // ---- slice: the characters from one position up to another
        (s(r#"slice "hello, world" 7 12"#), "", Gives("(R -> R str)", "['world']", "")),
        (s(r#"\s "héllo λ"; s.slice 0 5 s.slice 6 7 s.slice 3 3 s.slice 0 s.length"#), "",
            Gives("(R -> R str str str str)", "['héllo', 'λ', '', 'héllo λ']", "")),
        (s(r#"length slice read 1 3 slice "" 0 0"#), "aλcd", Gives("(R -> R str i64)", "[2, '']", "")),
        (s(r#"\word [s i -> s.slice i + i 3]; word "abcdef" 1 = "bcd" word "abcdef" 1"#), "",
            Gives("(R -> R bool str)", "['bcd', 1]", "")),
        (s(r#"slice "abc" 2 1"#), "", Faults("slice: no part from 2 to 1 in a string of 3 characters")),
        (s(r#"slice "abc" 0 4"#), "", Faults("slice: no part from 0 to 4 in a string of 3 characters")),
        (s(r#"slice "aλ" -1 1"#), "", Faults("slice: no part from -1 to 1 in a string of 2 characters")),
        (s(r#"slice "aλ" 1 3"#), "", Faults("slice: no part from 1 to 3 in a string of 2 characters")),
        (s(r#"slice 1 2 3"#), "", Rejected("Type error: Cannot unify i64 with str")),
        (s(r#"slice "a" "b" 1"#), "", Rejected("Type error: Cannot unify str with i64")),

        // ---- =: any two values of one type
        (s(r#"= "ab" "ab" = "ab" "ac" = read "x""#), "x", Gives("(R -> R bool bool bool)", "[1, 0, 1]", "")),
        (s(r#"= "" "" = "λ" "λ" = "a" "A""#), "", Gives("(R -> R bool bool bool)", "[1, 1, 0]", "")),
        (s("= 1 1 = 1 2"), "", Gives("(R -> R bool bool)", "[1, 0]", "")),
        (s("= #t #f = #t #t = < 1 2 > 2 1"), "", Gives("(R -> R bool bool bool)", "[0, 1, 1]", "")),
        (s(r#"= 1 "a""#), "", Rejected("Type error: Cannot unify str with i64")),
        (s(r#"= #t 1"#), "", Rejected("Type error: Cannot unify i64 with bool")),
        (s(r#"\eq [=]; eq 1 1 eq "a" "b""#), "", Gives("(R -> R bool bool)", "[1, 0]", "")),
        (s(r#"\same [a b -> = a b]; same 1 1 same "a" "b""#), "", Gives("(R -> R bool bool)", "[1, 0]", "")),
        (s(r#"\is [x : i64 -> = x 1]; is "a""#), "", Rejected("Type error: Cannot unify str with i64")),
        (s(r#"#type p {x : i64 y : str}; = p 1 "a" p 1 "a" = p 1 "a" p 2 "a" = p 1 "a" p 1 "b""#), "",
            Gives("(R -> R bool bool bool)", "[1, 0, 0]", "")),
        (list("= cons 1 cons 2 nil cons 1 cons 2 nil = cons 1 nil nil = nil cons 1 nil = nil nil"), "",
            Gives("(R -> R bool bool bool bool)", "[1, 0, 0, 1]", "")),
        (list(r#"= cons "a" nil cons 1 nil"#), "", Rejected("Type error: Cannot unify i64 with str")),
        (s("#type a {a1 | a2}; #type b {b1}; = a1 b1"), "", Rejected("Type error: Cannot unify b with a")),
        // functions are equal only if they are the same closure
        (s(r"\f [+ 1]; = [f] [f] = [+ 1] [+ 1]"), "", Gives("(R -> R bool bool)", "[1, 0]", "")),
        (s(r"\k [n -> [+ n]]; \a k 1; = a a = a k 1"), "", Gives("(R -> R bool bool)", "[1, 0]", "")),
        // < and > are still for numbers
        (s(r#"< "a" "b""#), "", Rejected("Type error: Cannot unify str with i64")),

        // ---- fail: stops there, with what was printed before
        (s(r#"print "before"; fail "it went wrong"; print "after""#), "", Fails("before\n", "it went wrong")),
        (s(r#"fail "%s: bad %d" "x" 3"#), "", Fails("", "x: bad 3")),
        (s(r#"fail read"#), "from the input", Fails("", "from the input")),
        // it fits wherever a value is wanted, since it leaves nothing behind
        (s(r#"+ 1 if = 1 1 [2] [fail "no"]"#), "", Gives("(R -> R i64)", "[3]", "")),
        (s(r#""%s" if = 1 2 ["yes"] [fail "no"]"#), "", Fails("", "no")),
        (s(r#"#type (option 'a) {none | some 'a}; \need [#match {some [v -> v] | none [fail "nothing there"]}]; + need some 1 need some 2"#), "",
            Gives("(R -> R i64)", "[3]", "")),
        (s(r#"#type (option 'a) {none | some 'a}; \need [#match {some [v -> v] | none [fail "nothing there"]}]; + need some 1 need none"#), "",
            Fails("", "nothing there")),
        (s("fail 5"), "", Rejected("Type error: Cannot unify i64 with str")),
        (s(r#"fail "a"; + 1 "b""#), "", Rejected("Type error: Cannot unify str with i64")),
    ]
}

fn outcome(src: &str, input: &str) -> Result<(String, String, String), (String, Stop)> {
    let rejected = |message: String| (String::new(), Stop::Fault(format!("compiler: {}", message)));
    let compiled = compile(src).map_err(|e| rejected(e.to_string()))?;
    // through the serialized form, as the command line does
    let program = load_program(&compiled.serialize()).map_err(|e| rejected(e.to_string()))?;
    let mut printed = Vec::new();
    let result = run_with(&program, &mut input.as_bytes(), &mut printed);
    let printed = String::from_utf8(printed).unwrap();
    match result {
        Ok(stack) => Ok((show(&compiled.ty), format_stack(&stack), printed)),
        Err(stop) => Err((printed, stop)),
    }
}

#[test]
fn io_cases() {
    let cases = cases();
    let mut failed = Vec::new();
    for (src, input, want) in &cases {
        let found = outcome(src, input);
        let ok = match (&found, want) {
            (Ok((ty, stack, printed)), Gives(t, s, p)) => ty == t && stack == s && printed == p,
            (Err((printed, Stop::Failed(message))), Fails(p, m)) => printed == p && message == m,
            (Err((_, Stop::Fault(message))), Faults(m)) => message == m,
            (Err((_, Stop::Fault(message))), Rejected(m)) => *message == format!("compiler: {}", m),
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

/// Input that is not text stops the machine, and only when it is read.
#[test]
fn input_that_is_not_utf8() {
    let run = |src: &str| {
        let program = load_program(&compile(src).unwrap().serialize()).unwrap();
        run_with(&program, &mut &b"\xff\xfe"[..], &mut Vec::new()).map(|stack| format_stack(&stack))
    };
    assert_eq!(run("read"), Err(Stop::Fault("the input is not UTF-8".to_string())));
    assert_eq!(run("1"), Ok("[1]".to_string()));
}
