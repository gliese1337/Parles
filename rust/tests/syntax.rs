//! The syntax added after the conversion from the Python implementation: printf-style strings,
//! `#;` comments, and the boolean words `#t`, `#f`, `and` and `or`.
//!
//! Each case is a program with either its type, the stack it leaves (top
//! first, or the error that stops the VM) and what it prints, or the error
//! the compiler reports.

use parles::typechecker::show;
use parles::vm::{format_stack, load, run};
use parles::{compile_fragment as compile, serialize};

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
        // ---- strings: plain, and formats that take arguments
        (r##""plain""##, Gives("(R -> R str)", "['plain']", "")),
        (r##""100%%""##, Gives("(R -> R str)", "['100%']", "")),
        (r##""""##, Gives("(R -> R str)", "['']", "")),
        (r##""%d" 5"##, Gives("(R -> R str)", "['5']", "")),
        (r##""%s=%d" "x" 5"##, Gives("(R -> R str)", "['x=5']", "")),
        (r##""%s=%d""##, Gives("(R num str -> R str)", "VM: stack underflow", "")),
        (r##"print "%d + %d = %d" 1 2 + 1 2"##, Gives("(R -> R)", "[]", "1 + 2 = 3\n")),
        (r##"print "[%5d] [%-5d] [%05d] [%+d] [%x] [%#X] [%o] [%c]" 42 42 42 42 255 255 8 955"##, Gives("(R -> R)", "[]", "[   42] [42   ] [00042] [+42] [ff] [0XFF] [10] [λ]\n")),
        (r##"print "[%5s] [%-5s] [%.2s]" "ab" "ab" "abcdef""##, Gives("(R -> R)", "[]", "[   ab] [ab   ] [ab]\n")),
        (r##""%d" "x""##, Fails("Type error: Cannot unify str with num")),
        (r##""%s" 5"##, Fails("Type error: Cannot unify num with str")),
        (r##""%d%%" 50"##, Gives("(R -> R str)", "['50%']", "")),
        (r##"\greet ["hello, %s!"]; greet "world""##, Gives("(R -> R str)", "['hello, world!']", "")),
        (r##"\twice [f : (A -> A) -> f f]; twice ["<%s>"] "x""##, Gives("(R -> R str)", "['<<x>>']", "")),
        (r##"\show : (A num -> A str) ["%d"]; show 7"##, Gives("(R -> R str)", "['7']", "")),
        (r##"\show : (A str -> A str) ["%d"]; show "x""##, Fails("Type error: (forall R . R num -> R str) is not as polymorphic as (forall S . S str -> S str)\n  (Cannot unify str with num)")),
        (r##"\n 3; "%d items" n"##, Gives("(R -> R str)", "['3 items']", "")),
        (r##"5 | "%d" | print"##, Gives("(R -> R)", "[]", "5\n")),
        // ---- escapes, and strings that are not well formed
        (r##""a\tb\\c\"d\ne\0f""##, Gives("(R -> R str)", "['a\\tb\\\\c\"d\\ne\\x00f']", "")),
        (r##""\q""##, Fails("Syntax error: Unknown escape in a string: \\q")),
        (r##""50% but""##, Fails("Syntax error: Unknown format directive '% b' (the conversions are d i x X o c s; write %% for a percent sign)")),
        (r##""%""##, Fails("Syntax error: Unfinished format directive '%' at the end of a string (write %% for a percent sign)")),
        (r##""abc"##, Fails("Syntax error: Unclosed String")),
        // ---- formatting that fails at run time
        (r##"print "%c%c" 104 105"##, Gives("(R -> R)", "[]", "hi\n")),
        (r##""%c" -1"##, Gives("(R -> R str)", "VM: %c: -1 is not a character", "")),
        (r##""%s and %s" "a""##, Gives("(R str -> R str)", "VM: stack underflow", "")),
        // ---- booleans
        (r##"#t #f"##, Gives("(R -> R bool bool)", "[1, 0]", "")),
        (r##"if #t [1] [2]"##, Gives("(R -> R num)", "[1]", "")),
        (r##"and #t #f or #t #f and #t #t or #f #f"##, Gives("(R -> R bool bool bool bool)", "[0, 1, 1, 0]", "")),
        (r##"not or #f and #t < 1 2"##, Gives("(R -> R bool)", "[0]", "")),
        (r##"and 1 #t"##, Fails("Type error: Cannot unify num with bool")),
        (r##"or #t "x""##, Fails("Type error: Cannot unify str with bool")),
        (r##"\both [and]; both #t #t"##, Gives("(R -> R bool)", "[1]", "")),
        (r##"if and > 2 1 not #f ["yes"] ["no"]"##, Gives("(R -> R str)", "['yes']", "")),
        // ---- comments
        (r##"#; foo 1 2"##, Gives("(R -> R num num)", "[1, 2]", "")),
        (r##"#;(foo bar) + 1 2"##, Gives("(R -> R num)", "[3]", "")),
        (r##"#;[foo bar] #;{foo bar} 1"##, Gives("(R -> R num)", "[1]", "")),
        (r##"+ 1 #; 5 2"##, Gives("(R -> R num)", "[3]", "")),
        (r##"#; #; a b 7"##, Gives("(R -> R num)", "[7]", "")),
        (r##"#; (a #; b (c)) 7"##, Gives("(R -> R num)", "[7]", "")),
        (r##"\f [a #; b -> a]; f 1 2"##, Gives("(R -> R num num)", "[1, 2]", "")),
        (r##"1 #; x : num 2"##, Gives("(R -> R num num)", "[1, 2]", "")),
        (r##"1 #; x : (A num -> A) 2"##, Gives("(R -> R num num)", "[1, 2]", "")),
        (r##"\f : (A num #; str -> A num) [+ 1]; f 1"##, Gives("(R -> R num)", "[2]", "")),
        (r##"#; "unknown \q escape and %q directive" 3"##, Gives("(R -> R num)", "[3]", "")),
        (r##"#; 99999999999999999999999 3"##, Gives("(R -> R num)", "[3]", "")),
        // ---- an operator can be commented out; what it applied to stays
        (r##"1 #; ; 2"##, Gives("(R -> R num num)", "[1, 2]", "")),
        (r##"print "a" ; print "b""##, Gives("(R -> R)", "[]", "a\nb\n")),
        (r##"print "a" #; ; print "b""##, Gives("(R -> R)", "[]", "b\na\n")),
        (r##"#; ; 1"##, Gives("(R -> R num)", "[1]", "")),
        (r##"#; -> 1"##, Gives("(R -> R num)", "[1]", "")),
        (r##"#; : 1"##, Gives("(R -> R num)", "[1]", "")),
        (r##"+ 1 #; \ 2"##, Gives("(R -> R num)", "[3]", "")),
        (r##"1 #; ! 2"##, Gives("(R -> R num num)", "[1, 2]", "")),
        (r##"5 #; | "%d""##, Gives("(R num -> R str num)", "VM: stack underflow", "")),
        (r##"#; #; ; x 1"##, Gives("(R -> R num)", "[1]", "")),
        (r##"#; #; x ; 1"##, Gives("(R -> R num)", "[1]", "")),
        (r##"#; #; \ x 5"##, Gives("(R -> R num)", "[5]", "")),
        (r##"#; x #; : num 1"##, Fails("Type error: Unbound word: num")),
        // ---- which leaves code that may be wrong without it
        (r##"#; \x 5"##, Fails("Type error: Unbound word: x")),
        (r##"\x 5 #; ; x"##, Fails("Type error: Unbound word: x")),
        (r##"call [x #; -> 1]"##, Fails("Type error: Unbound word: x")),
        (r##"1 #; : num"##, Fails("Type error: Unbound word: num")),
        (r##"\f : (A num #; -> A num) [+ 1]; f 1"##, Fails("Type error: Unknown type: A")),
        (r##"\f : (forall A . A num #; -> A num) [+ 1]; f 1"##, Fails("Syntax error: Invalid type declaration: expected '->'")),
        // ---- comments that comment nothing out, or do not end
        (r##"1 #;"##, Fails("Syntax error: Nothing to comment out: '#;' before 'EOF'")),
        (r##"1 #; ) 2"##, Fails("Syntax error: Nothing to comment out: '#;' before ')'")),
        (r##"[1 #; ]"##, Fails("Syntax error: Nothing to comment out: '#;' before ']'")),
        (r##"#; (a b"##, Fails("Syntax error: Expected ')', saw 'EOF' in a comment")),
        (r##"#; (a b] 1"##, Fails("Syntax error: Expected ')', saw ']' in a comment")),
        (r##"#; "abc"##, Fails("Syntax error: Unclosed String")),
        (r##"#; x : 1"##, Fails("Syntax error: Invalid type declaration in a comment")),
        // ---- # is an ordinary character except in #;
        (r##"# 1"##, Fails("Type error: Unbound word: #")),
        (r##"\# 4; # ; #"##, Gives("(R -> R num num)", "[4, 4]", "")),
        // ---- the dot takes the one thing before it
        (r##"#t.not.not; 5.dup"##, Gives("(R -> R bool num num)", "[5, 5, 1]", "")),
        (r##""hello there".print"##, Gives("(R -> R)", "[]", "hello there\n")),
        (r##"1 .+ 2"##, Gives("(R -> R num)", "[3]", "")),
        (r##"+ 1 2 .dup"##, Gives("(R -> R num num)", "[3, 2]", "")),
        (r##"\inc [+ 1]; + 5.inc 10.inc"##, Gives("(R -> R num)", "[17]", "")),
        (r##"\inc [+ 1]; 5.inc.inc; (+ 1 2).inc; {* 2 3}.inc"##, Gives("(R -> R num num num)", "[7, 4, 7]", "")),
        (r##"\add [+]; (1.add 2).add 3"##, Gives("(R -> R num)", "[6]", "")),
        (r##"\x 4; * x.dup"##, Gives("(R -> R num)", "[16]", "")),
        (r##"print "%d and %d" 1.dup"##, Gives("(R -> R)", "[]", "1 and 1\n")),
        (r##"5 | dup.drop"##, Fails("Type error: Receiver expression cannot require arguments")),
        (r##"[1 2].call"##, Gives("(R -> R num num)", "[1, 2]", "")),
        (r##"(1 2).dup"##, Fails("Type error: Receiver expression must produce a single output")),
        (r##"+ 1 .dup"##, Gives("(R -> R num)", "[2]", "")),
        (r##".dup"##, Fails("Syntax error: Missing method receiver")),
        (r##"1; .dup"##, Fails("Syntax error: Missing method receiver")),
        (r##"1 | .dup"##, Fails("Syntax error: Missing method receiver")),
        // ---- a type declared for code is checked
        (r##"5 : num; "s" : str; 5 : any; + 1 5 : 'x"##, Gives("(R -> R num str num num)", "[6, 5, 's', 5]", "")),
        (r##"5 : str"##, Fails("Type error: Cannot unify num with str")),
        (r##""a" : num"##, Fails("Type error: Cannot unify str with num")),
        (r##"5 : (A -> A)"##, Fails("Type error: Cannot unify num with (R -> R)")),
        (r##"5 : bool"##, Fails("Type error: Cannot unify num with bool")),
        (r##"\x 1; x : num"##, Gives("(R -> R num)", "[1]", "")),
        (r##"\x 1; x : str"##, Fails("Type error: Cannot unify num with str")),
        (r##"call [x -> x : num] "s""##, Fails("Type error: Cannot unify str with num")),
        (r##"[x : num -> x : str]"##, Fails("Type error: Cannot unify num with str")),
        (r##"\f [+ 1]; f : (A num -> A num) 2"##, Gives("(R -> R num)", "[3]", "")),
        (r##"\f [+ 1]; f : (A str -> A num) 2"##, Fails("Type error: Cannot unify str with num")),
        (r##"\f [+ 1]; f : num 2"##, Fails("Type error: Stack depth mismatch: R num would have to contain itself")),
        (r##"\five [5]; five : num"##, Gives("(R -> R num)", "[5]", "")),
        (r##"\five [5]; five : str"##, Fails("Type error: Cannot unify num with str")),
        (r##"dup : (A num -> A num num) 1"##, Gives("(R -> R num num)", "[1, 1]", "")),
        (r##"dup : (A num -> A num num) "s""##, Fails("Type error: Cannot unify str with num")),
        (r##"dup : (forall A . A str -> A str str) "s""##, Gives("(R -> R str str)", "['s', 's']", "")),
        (r##"[+ 1]; \h; h : (A num -> A num); 1"##, Gives("(R -> R (S num -> S num) num)", "[1, <closure>]", "")),
        (r##"[+ 1]; \h; h : num"##, Fails("Type error: Cannot unify (forall R . R num -> R num) with num")),
        (r##"[+ 1]; \h; h : (A str -> A num)"##, Fails("Type error: Cannot unify str with num")),
        (r##"[+ 1] : (A num -> A num); [+ 1] : (forall A . A num -> A num)"##, Gives("(R -> R (forall S . S num -> S num) (forall T . T num -> T num))", "[<closure>, <closure>]", "")),
        (r##"[+ 1] : (A str -> A num)"##, Fails("Type error: Cannot unify str with num")),
        (r##"[+ 1] : num"##, Fails("Type error: Cannot unify (forall R . R num -> R num) with num")),
        (r##"[x -> x] : (forall A . A num -> A str)"##, Fails("Type error: (forall R 'a . R 'a -> R 'a) is not as polymorphic as (forall S . S num -> S str)\n  (Cannot unify num with str)")),
        (r##"(+ 1 2) : num; {* 2 3} : num"##, Gives("(R -> R num num)", "[6, 3]", "")),
        (r##"(+ 1 2) : str"##, Fails("Type error: Cannot unify num with str")),
        (r##"{+ 1} : (A num -> A num) 2"##, Gives("(R -> R num)", "[3]", "")),
        (r##"{+ 1} : (A str -> A num) 2"##, Fails("Type error: Cannot unify str with num")),
        (r##"{1 2} : num"##, Fails("Type error: Stack depth mismatch: R num would have to contain itself")),
        (r##"5.dup : (A -> A num num)"##, Gives("(R -> R num num)", "[5, 5]", "")),
        (r##"5.dup : num"##, Fails("Type error: Stack depth mismatch: R num would have to contain itself")),
        (r##""%d" : (A num -> A str) 5"##, Gives("(R -> R str)", "['5']", "")),
        (r##""%d" : (A str -> A str) 5"##, Fails("Type error: Cannot unify str with num")),
        (r##""%d" : str 5"##, Fails("Type error: Stack depth mismatch: R num would have to contain itself")),
        (r##""100%%" : str; "plain" : str; 5 : num : num"##, Gives("(R -> R str str num)", "[5, 'plain', '100%']", "")),
        (r##"(1) : num : str"##, Fails("Type error: Cannot unify num with str")),
        (r##"5 : foo"##, Fails("Type error: Unknown type: foo")),
        (r##"(5) : foo"##, Fails("Type error: Unknown type: foo")),
        (r##"x#;y"##, Fails("Type error: Unbound word: x#")),
        (r##"print "a";#; print "b"; print "c""##, Gives("(R -> R str)", "['b']", "a\nc\n")),
        (r##""s"#;x 1"##, Gives("(R -> R num str)", "['s', 1]", "")),
        // ---- other spellings: `∀` for `forall`, `→` for `->`, as whole words
        (r##"\ap [f : (∀ A . A num → A num) → f 1 f 2 3]; ap [+ 1]"##, Gives("(R -> R num num num)", "[2, 3, 3]", "")),
        (r##"\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; ap [+ 1]"##, Gives("(R -> R num num num)", "[2, 3, 3]", "")),
        (r##"λinc [x → + x 1]; inc 4"##, Gives("(R -> R num)", "[5]", "")),
        (r##"{x → + x 1} 4"##, Gives("(R -> R num)", "[5]", "")),
        (r##"\f : (∀ A . A → A num) [dup]; 1"##, Fails("Type error: (forall R 'a . R 'a -> R 'a 'a) is not as polymorphic as (forall S . S -> S num)\n  (Stack depth mismatch: R against S 'a; a quantified row variable cannot be given a particular shape)")),
        (r##"#; → 1"##, Gives("(R -> R num)", "[1]", "")),
        (r##"\x→ 5; \∀y 6; x→ ∀y"##, Gives("(R -> R num num)", "[5, 6]", "")),
        (r##"{x→ 1} 4"##, Fails("Type error: Unbound word: x→")),
        // ---- `λ` begins a binding, as `\` does, and is a letter inside a word
        (r##"λx 5; x"##, Gives("(R -> R num)", "[5]", "")),
        (r##"λ x 5; x"##, Gives("(R -> R num)", "[5]", "")),
        (r##"λx : num 5; λf [+ x]; f 1"##, Gives("(R -> R num)", "[6]", "")),
        (r##"λaλb 5; \xλ 6; !yλλ 7; aλb xλ yλλ"##, Gives("(R -> R num num num)", "[5, 6, 7]", "")),
        (r##"{aλ bλλ -> - aλ bλλ} 5 3"##, Gives("(R -> R num)", "[2]", "")),
        (r##""s"λx 5; x"##, Gives("(R -> R str num)", "[5, 's']", "")),
        (r##"λx 5; !yλx 6; x yλx"##, Gives("(R -> R num num)", "[5, 6]", "")),
        (r##"λx 5; λ"##, Fails("Syntax error: Missing lambda argument: EOF")),
        (r##"λλx 5"##, Fails("Syntax error: Missing lambda argument: \\")),
        (r##"\λ 5"##, Fails("Syntax error: Missing lambda argument: \\")),
        (r##"λ5 x"##, Fails("Syntax error: Missing lambda argument: 5")),
        (r##"#; λx 5"##, Fails("Type error: Unbound word: x")),
        (r##"print "λ%s" "xλ""##, Gives("(R -> R)", "[]", "λxλ\n")),
        // ---- a stack in a type is written from the bottom up: the row
        // variable, then the items, the top one last
        (r##"\f : (A num str -> A) [drop drop]; f "s" 1"##, Gives("(R -> R)", "[]", "")),
        (r##"\f : (A num str -> A) [drop drop]; f 1 "s""##, Fails("Type error: Cannot unify num with str")),
        (r##"\f : (A -> A num str) [1 "s"]; f"##, Fails("Type error: (forall R . R -> R str num) is not as polymorphic as (forall S . S -> S num str)\n  (Cannot unify num with str)")),
        (r##"\label : (A str num -> A str) [n : num s : str -> "%s=%d" s n]; label 5 "x""##, Gives("(R -> R str)", "['x=5']", "")),
        (r##"1 "s" #t"##, Gives("(R -> R bool str num)", "[1, 's', 1]", "")),
        (r##"[a b c -> a]"##, Gives("(R -> R (forall S 'a 'b 'c . S 'a 'b 'c -> S 'c))", "[<closure>]", "")),
        (r##"[/%] [if]"##, Gives("(R -> R (forall S T . S (S -> T) (S -> T) bool -> T) (forall U . U num num -> U num num))", "[<closure>, <closure>]", "")),
    ]
}

fn outcome(src: &str) -> Result<(String, String, String), String> {
    let compiled = compile(src).map_err(|e| e.to_string())?;
    // through the serialized form, as the command line does
    let (prog, entry) = load(&serialize(&compiled.prog, compiled.entry)).map_err(|e| e.to_string())?;
    let mut printed = Vec::new();
    let stack = match run(&prog, entry, &mut printed) {
        Ok(stack) => format_stack(&stack),
        Err(e) => format!("VM: {}", e),
    };
    Ok((show(&compiled.ty), stack, String::from_utf8(printed).unwrap()))
}

#[test]
fn syntax_cases() {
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

/// A string literal may span lines, and a comment may too.
#[test]
fn across_lines() {
    assert_eq!(outcome("\"two\nlines\"").unwrap().1, "['two\\nlines']");
    assert_eq!(outcome("#; [a\n b\n c]\n 1 #;\n 2").unwrap().1, "[1]");
}
