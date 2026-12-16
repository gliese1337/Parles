//! Literals: tuples `#(...)`, vectors `#[...]` and maps `#{...}`, and the
//! types `(tuple ...)`, `(vec 'a)` and `(map 'k 'v)`.
//!
//! Each case is a program with either its type, the stack it leaves (top
//! first, or the error that stops the VM) and what it prints, or the error
//! the compiler reports.

use parles::typechecker::show;
use parles::vm::{format_stack, load_program, run_program};
use parles::compile_fragment as compile;

enum Want {
    /// type, final stack or `VM: error`, printed text
    Gives(&'static str, &'static str, &'static str),
    /// the compiler's message
    Fails(&'static str),
}
use Want::{Fails, Gives};

const POINT: &str = "#type point {x : num y : num}; ";
const SIZE: &str = "#type size {x : num y : num}; ";
const OPT: &str = "#type (opt 'a) {none | some 'a}; ";

/// A program: declarations, then code.
fn p(decls: &[&str], code: &str) -> String {
    format!("{}{}", decls.concat(), code)
}

#[rustfmt::skip]
fn cases() -> Vec<(String, Want)> {
    vec![
        // ---- tuples
        (p(&[], r##"#(1 "a")"##), Gives("(R -> R (tuple num str))", "[#(1 'a')]", "")),
        (p(&[], r##"#()"##), Gives("(R -> R tuple)", "[#()]", "")),
        (p(&[], r##"#(+ 1 2 "x" #t)"##), Gives("(R -> R (tuple num str bool))", "[#(3 'x' 1)]", "")),
        (p(&[], r##"#(1; 2; 3)"##), Gives("(R -> R (tuple num num num))", "[#(3 2 1)]", "")),
        (p(&[], r##"#(#(1 2) "s" #())"##), Gives("(R -> R (tuple (tuple num num) str tuple))", "[#(#(1 2) 's' #())]", "")),
        (p(&[], r##"\pair [a b -> #(a b)]; pair 1 "s"; pair "s" 1"##), Gives("(R -> R (tuple num str) (tuple str num))", "[#('s' 1), #(1 's')]", "")),
        (p(&[], r##"[#(1 "a")]"##), Gives("(R -> R (forall S . S -> S (tuple num str)))", "[<closure>]", "")),
        (p(&[], r##"= #(1 "a") #(1 "a"); = #(1 "a") #(1 "b")"##), Gives("(R -> R bool bool)", "[0, 1]", "")),
        (p(&[], r##"= #(1 2) #(1 2 3)"##), Fails("Type error: Cannot unify (tuple num num num) with (tuple num num)")),
        (p(&[], r##"#(1 2) : (tuple num num)"##), Gives("(R -> R (tuple num num))", "[#(1 2)]", "")),
        (p(&[], r##"#(1 2) : (tuple num)"##), Fails("Type error: Cannot unify (tuple num num) with (tuple num)")),
        (p(&[], r##"[t : (tuple num str) -> t] #(1 "a")"##), Gives("(R -> R (tuple num str) (forall S . S (tuple num str) -> S (tuple num str)))", "[<closure>, #(1 'a')]", "")),
        (p(&[], r##"[t : tuple -> t] #()"##), Gives("(R -> R tuple (forall S . S tuple -> S tuple))", "[<closure>, #()]", "")),
        (p(&[], r##"[t : (tuple) -> t] #()"##), Gives("(R -> R tuple (forall S . S tuple -> S tuple))", "[<closure>, #()]", "")),
        (p(&[], r##"\t #(1 "a"); t t"##), Gives("(R -> R (tuple num str) (tuple num str))", "[#(1 'a'), #(1 'a')]", "")),
        (p(&[], r##"#([+ 1])"##), Gives("(R -> R (tuple (S num -> S num)))", "[#(<closure>)]", "")),
        // ---- vectors
        (p(&[], r##"#[1 2 3]"##), Gives("(R -> R (vec num))", "[#[1 2 3]]", "")),
        (p(&[], r##"#[]"##), Gives("(R -> R (vec 'a))", "[#[]]", "")),
        (p(&[], r##"#[+ 1 2 * 3 4]"##), Gives("(R -> R (vec num))", "[#[3 12]]", "")),
        (p(&[], r##"#[(+ 1 2) (* 3 4)]"##), Gives("(R -> R (vec num))", "[#[3 12]]", "")),
        (p(&[], r##"#[1 2 | +]"##), Gives("(R -> R (vec num))", "[#[3]]", "")),
        (p(&[], r##"#[#[1] #[] #[2 3]]"##), Gives("(R -> R (vec (vec num)))", "[#[#[1] #[] #[2 3]]]", "")),
        (p(&[], r##"#[1 "a"]"##), Fails("Type error: #[ ]: the values must all have the same type (Cannot unify str with num)")),
        (p(&[], r##"#[#[1] #["a"]]"##), Fails("Type error: #[ ]: the values must all have the same type (Cannot unify str with num)")),
        (p(&[], r##"\single [x -> #[x]]; single 1; single "s""##), Gives("(R -> R (vec num) (vec str))", "[#['s'], #[1]]", "")),
        (p(&[], r##"\e [#[]]; = e #[1]; = e #["s"]"##), Gives("(R -> R bool bool)", "[0, 0]", "")),
        (p(&[], r##"\e #[]; = e #[1]; = e #["s"]"##), Fails("Type error: Cannot unify str with num")),
        (p(&[], r##"[#[]]"##), Gives("(R -> R (forall S 'a . S -> S (vec 'a)))", "[<closure>]", "")),
        (p(&[], r##"= #[1 2] #[1 2]; = #[1 2] #[2 1]; = #[1 2] #[1 2 3]"##), Gives("(R -> R bool bool bool)", "[0, 0, 1]", "")),
        (p(&[], r##"#[1 2 3] : (vec num)"##), Gives("(R -> R (vec num))", "[#[1 2 3]]", "")),
        (p(&[], r##"#[1 2 3] : (vec str)"##), Fails("Type error: Cannot unify num with str")),
        (p(&[], r##"[v : (vec (vec num)) -> v] #[#[1]]"##), Gives("(R -> R (vec (vec num)) (forall S . S (vec (vec num)) -> S (vec (vec num))))", "[<closure>, #[#[1]]]", "")),
        (p(&[], r##"[v : vec -> v]"##), Fails("Type error: The type vec takes 1 argument, and is given 0")),
        (p(&[], r##"[v : (vec num str) -> v]"##), Fails("Type error: The type vec takes 1 argument, and is given 2")),
        (p(&[], r##"#[[+ 1] [* 2]]"##), Gives("(R -> R (vec (S num -> S num)))", "[#[<closure> <closure>]]", "")),
        (p(&[], r##"#[[dup] [x -> x x]]"##), Gives("(R -> R (vec (S 'a -> S 'a 'a)))", "[#[<closure> <closure>]]", "")),
        (p(&[], r##"#[[+ 1] ["s"]]"##), Fails("Type error: #[ ]: the values must all have the same type (Cannot unify str with num)")),
        (p(&[], r##"#[1 2 3].dup"##), Gives("(R -> R (vec num) (vec num))", "[#[1 2 3], #[1 2 3]]", "")),
        (p(&[], r##"length #[1 2 3]"##), Fails("Type error: Cannot unify (vec num) with str")),
        // ---- maps
        (p(&[], r##"#{"a" 1 "b" 2}"##), Gives("(R -> R (map str num))", "[#{'a' 1 'b' 2}]", "")),
        (p(&[], r##"#{}"##), Gives("(R -> R (map 'a 'b))", "[#{}]", "")),
        (p(&[], r##"#{"b" 1 "a" 2}"##), Gives("(R -> R (map str num))", "[#{'a' 2 'b' 1}]", "")),
        (p(&[], r##"#{3 "c" 1 "a" 2 "b"}"##), Gives("(R -> R (map num str))", "[#{1 'a' 2 'b' 3 'c'}]", "")),
        (p(&[], r##"#{"a" 1 "a" 2}"##), Gives("(R -> R (map str num))", "[#{'a' 1}]", "")),
        (p(&[], r##"#{"a" 1; "a" 2}"##), Gives("(R -> R (map str num))", "[#{'a' 2}]", "")),
        (p(&[], r##"#{\k "key"; k 1 "%s2" k 2}"##), Gives("(R -> R (map str num))", "[#{'key' 1 'key2' 2}]", "")),
        (p(&[], r##"#{#(1 2) "p" #(0 0) "o"}"##), Gives("(R -> R (map (tuple num num) str))", "[#{#(0 0) 'o' #(1 2) 'p'}]", "")),
        (p(&[], r##"#{#t "yes" #f "no"}"##), Gives("(R -> R (map bool str))", "[#{0 'no' 1 'yes'}]", "")),
        (p(&[], r##"#{"k" #[1] "j" #[]}"##), Gives("(R -> R (map str (vec num)))", "[#{'j' #[] 'k' #[1]}]", "")),
        (p(&[], r##"#{#[2] 1 #[1 0] 2 #[] 3 #[1] 4}"##), Gives("(R -> R (map (vec num) num))", "[#{#[] 3 #[1] 4 #[2] 1 #[1 0] 2}]", "")),
        (p(&[], r##"#{"ab" 1 "b" 2 "a" 3 "" 4 "B" 5}"##), Gives("(R -> R (map str num))", "[#{'' 4 'B' 5 'a' 3 'ab' 1 'b' 2}]", "")),
        (p(&[], r##"#{-1 "m" 10 "t" 2 "w"}"##), Gives("(R -> R (map num str))", "[#{-1 'm' 2 'w' 10 't'}]", "")),
        (p(&[], r##"#{#{} 1 #{1 2} 2}"##), Gives("(R -> R (map (map num num) num))", "[#{#{} 1 #{1 2} 2}]", "")),
        (p(&[], r##"#{1 2 3}"##), Fails("Type error: #{ }: the contents must leave a value for each key, and leave 3 values")),
        (p(&[], r##"#{1}"##), Fails("Type error: #{ }: the contents must leave a value for each key, and leave 1 value")),
        (p(&[], r##"#{1 "a" "b" 2}"##), Fails("Type error: #{ }: the keys must all have the same type (Cannot unify str with num)")),
        (p(&[], r##"#{1 "a" 2 3}"##), Fails("Type error: #{ }: the values must all have the same type (Cannot unify num with str)")),
        (p(&[], r##"= #{1 "a" 2 "b"} #{2 "b" 1 "a"}; = #{1 "a"} #{1 "b"}; = #{1 "a"} #{}"##), Gives("(R -> R bool bool bool)", "[0, 0, 1]", "")),
        (p(&[], r##"\mk [k v -> #{k v}]; mk 1 "a"; mk "a" 1"##), Gives("(R -> R (map num str) (map str num))", "[#{'a' 1}, #{1 'a'}]", "")),
        (p(&[], r##"#{} : (map str num)"##), Gives("(R -> R (map str num))", "[#{}]", "")),
        (p(&[], r##"#{1 2} : (map str num)"##), Fails("Type error: Cannot unify num with str")),
        (p(&[], r##"[m : (map str (vec num)) -> m] #{"a" #[1]}"##), Gives("(R -> R (map str (vec num)) (forall S . S (map str (vec num)) -> S (map str (vec num))))", "[<closure>, #{'a' #[1]}]", "")),
        (p(&[], r##"[m : (map num) -> m]"##), Fails("Type error: The type map takes 2 arguments, and is given 1")),
        (p(&[], r##"[m : map -> m]"##), Fails("Type error: The type map takes 2 arguments, and is given 0")),
        (p(&[], r##"#{[1] 1}"##), Gives("(R -> R (map (S -> S num) num))", "[#{<closure> 1}]", "")),
        // ---- what the contents may do
        (p(&[], r##"#(+)"##), Fails("Type error: #( ): the contents cannot take arguments from outside the brackets")),
        (p(&[], r##"5 #(drop)"##), Fails("Type error: #( ): the contents cannot take arguments from outside the brackets")),
        (p(&[], r##"#[+] 1 2"##), Fails("Type error: #[ ]: the contents cannot take arguments from outside the brackets")),
        (p(&[], r##"#(5 {a -> a})"##), Fails("Type error: #( ): the contents cannot take arguments from outside the brackets")),
        (p(&[], r##"7 #({a -> a})"##), Fails("Type error: #( ): the contents cannot take arguments from outside the brackets")),
        (p(&[], r##"[q] #({f -> f})"##), Fails("Type error: #( ): the contents cannot take arguments from outside the brackets")),
        (p(&[], r##"[f -> #(call f)]"##), Fails("Type error: #( ): cannot tell how many values the contents leave; declare a type for the code that leaves them")),
        (p(&[], r##"#[fail "no"]"##), Fails("Type error: #[ ]: cannot tell how many values the contents leave; declare a type for the code that leaves them")),
        (p(&[], r##"[f : (A -> A num num) -> #(f)] [1 2]"##), Gives("(R -> R (forall S . S -> S num num) (forall T . T (T -> T num num) -> T (tuple num num)))", "[<closure>, <closure>]", "")),
        (p(&[], r##"{f : (A -> A num) -> #(f) f} [1]"##), Gives("(R -> R num (tuple num))", "[#(1), 1]", "")),
        (p(&[], r##"#(x -> x)"##), Fails("Syntax error: Unexpected '->': #( ) is a literal and has no arguments")),
        (p(&[], r##"#[x -> x] 1"##), Fails("Syntax error: Unexpected '->': #[ ] is a literal and has no arguments")),
        (p(&[], r##"#{k v -> k v} 1 2"##), Fails("Syntax error: Unexpected '->': #{ } is a literal and has no arguments")),
        (p(&[], r##"#(\f [x -> x x]; f 1)"##), Gives("(R -> R (tuple num num))", "[#(1 1)]", "")),
        (p(&[], r##"\x 5; #(x; \x "s"; x); x"##), Gives("(R -> R (tuple str num) num)", "[5, #('s' 5)]", "")),
        (p(&[], r##"#(print "in"; 1); print "out""##), Gives("(R -> R (tuple num))", "[#(1)]", "in\nout\n")),
        (p(&[], r##"#[print "a"; 1 (print "b"; 2)]"##), Gives("(R -> R (vec num))", "[#[1 2]]", "a\nb\n")),
        (p(&[], r##"#(if #t [1 2] [3 4])"##), Gives("(R -> R (tuple num num))", "[#(1 2)]", "")),
        (p(&[OPT], r##"#(#match {none [0 0] | some [v -> v v]} some 1)"##), Gives("(R -> R (tuple num num))", "[#(1 1)]", "")),
        // ---- with words, recursion and declared types
        (p(&[], r##"\f [n -> if = n 0 [#[]] [f - n 1]]; f 3"##), Gives("(R -> R (vec 'a))", "[#[]]", "")),
        (p(&[], r##"\f [n -> if = n 0 [1] [f - n 1]]; #[f 3 f 4]"##), Gives("(R -> R (vec num))", "[#[1 1]]", "")),
        (p(&[], r##"\f [n acc -> if < n 1 [acc] [f - n 1 #(n acc)]]; 1"##), Fails("Type error: Recursive type: 'a occurs in (tuple num 'a)")),
        (p(&[], r##"\f [c -> if c [#[f #f]] [#[]]]; 1"##), Fails("Type error: #[ ]: cannot tell how many values the contents leave; declare a type for the code that leaves them")),
        (p(&[], r##"\rep [n x -> if = n 0 [#[]] [#[x]]]; rep 1 "a" rep 0 2"##), Gives("(R -> R (vec num) (vec str))", "[#['a'], #[]]", "")),
        (p(&[POINT], r##"#[point 1 2 point 0 5]"##), Gives("(R -> R (vec point))", "[#[(point 1 2) (point 0 5)]]", "")),
        (p(&[POINT], r##"#{point 1 2 "a" point 0 5 "b" point 0 5 "c"}"##), Gives("(R -> R (map point str))", "[#{(point 0 5) 'b' (point 1 2) 'a'}]", "")),
        (p(&[OPT], r##"#{some 2 "c" none "a" some 1 "b"}"##), Gives("(R -> R (map (opt num) str))", "[#{none 'a' (some 1) 'b' (some 2) 'c'}]", "")),
        (p(&[OPT], r##"#[none some 1]"##), Gives("(R -> R (vec (opt num)))", "[#[none (some 1)]]", "")),
        (p(&[POINT], r##"\p point 3 4; #(p.x p.y)"##), Gives("(R -> R (tuple num num))", "[#(3 4)]", "")),
        (p(&[OPT], r##"#match {none [#[]] | some [v -> #[v]]} some 2"##), Gives("(R -> R (vec num))", "[#[2]]", "")),
        (p(&[POINT, SIZE], r##"x #[1]"##), Fails("Type error: (vec num) has no field x")),
        (p(&[OPT], r##"#match {none [1] | some [v -> 2]} #[1]"##), Fails("Type error: Cannot unify (vec num) with (opt 'a)")),
        // ---- syntax
        (p(&[], r##"#;#[1 2] 3"##), Gives("(R -> R num)", "[3]", "")),
        (p(&[], r##"#(1 #; 2 3)"##), Gives("(R -> R (tuple num num))", "[#(1 3)]", "")),
        (p(&[], r##"#; #( 1 ] 2"##), Fails("Syntax error: Expected ')', saw ']' in a comment")),
        (p(&[], r##"#[1 2)"##), Fails("Syntax error: Expected ']', saw ')'")),
        (p(&[], r##"#(1 2]"##), Fails("Syntax error: Expected ')', saw ']'")),
        (p(&[], r##"#{1 2)"##), Fails("Syntax error: Expected '}', saw ')'")),
        (p(&[], r##"#[1 2"##), Fails("Syntax error: Expected ']', saw 'EOF'")),
        (p(&[], r##"# (1 2)"##), Fails("Type error: Unbound word: #")),
        (p(&[], r##"# [1]"##), Fails("Type error: Unbound word: #")),
        (p(&[], r##"foo#[1]"##), Fails("Type error: Unbound word: foo#")),
        (p(&[], r##"#[1]#[2]"##), Gives("(R -> R (vec num) (vec num))", "[#[1], #[2]]", "")),
        (p(&[], r##"#(1)"s""##), Gives("(R -> R str (tuple num))", "[#(1), 's']", "")),
        (p(&[], r##"\#( 1"##), Fails("Syntax error: Missing lambda argument: #(")),
        (p(&[], r##"#[ : num ]"##), Fails("Syntax error: Nothing to type")),
        (p(&[], r##"#( . )"##), Fails("Syntax error: Missing method receiver")),
        (p(&[], r##"#type vec {x : num}; 1"##), Fails("Type error: vec cannot be declared as a type")),
        (p(&[], r##"#type (map 'a) {m 'a}; 1"##), Fails("Type error: map cannot be declared as a type")),
        (p(&[], r##"#type tuple {t}; 1"##), Fails("Type error: tuple cannot be declared as a type")),
        (p(&[], r##"\vec [1]; \map [2]; \tuple [3]; + vec + map tuple"##), Gives("(R -> R num)", "[6]", "")),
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
fn literal_cases() {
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

/// The compiled form: `mark` where a literal begins and `tup`, `vec` or
/// `map` where it ends, around the code of its contents; nothing says how
/// many values there are.
#[test]
fn compiled_form() {
    let src = "\\x 5;\n#(x #[1 2] #{\"k\" + x 1})";
    let text = compile(src).unwrap().serialize();
    let expected = "\
0\n\
                    q 3 0 0\n\
                    s = mov #5\n\
                    r2 = pop\n\
                    n = mark\n\
                    n = mark\n\
                    s = mov #1\n\
                    s = mov r2\n\
                    r0 = pop\n\
                    r1 = pop\n\
                    s = add r0 r1\n\
                    s = mov \"aw==\n\
                    s = map\n\
                    n = mark\n\
                    s = mov #2\n\
                    s = mov #1\n\
                    s = vec\n\
                    s = mov r2\n\
                    s = tup";
    assert_eq!(text, expected);
}

/// What the machine does with a program that the compiler would not have
/// written: the end of a literal with no beginning, a map with a key and
/// no value, and contents that took more from the stack than they put on.
#[test]
fn machine_faults() {
    let run = |code: &str| {
        let program = load_program(&format!("0\nq 2 0 0\n{}", code)).unwrap();
        run_program(&program, &mut Vec::new()).map(|stack| format_stack(&stack))
    };
    assert_eq!(run("s = tup"), Err("the end of a literal that was not begun".to_string()));
    assert_eq!(run("n = mark\ns = mov #1\ns = map"), Err("map: a key has no value".to_string()));
    assert_eq!(run("s = mov #1\nn = mark\nn = pop\ns = vec"), Err("stack underflow".to_string()));
    assert_eq!(run("s = mov #7\nn = mark\ns = mov #1\ns = vec"), Ok("[#[1], 7]".to_string()));
}

/// The keys of a map are in one order whatever order they were written in,
/// each once, so maps with the same keys and values are equal and are shown
/// alike.  Of two equal keys the one worked out last stays, which is the
/// one written first on a line.
#[test]
fn maps_are_ordered_by_key() {
    let stack = |src: &str| outcome(src).unwrap().1;
    let keys: Vec<i64> = (0..200).map(|i| (i * 7919) % 211 - 100).collect();
    let forwards: String = keys.iter().map(|k| format!("{} \"v{}\" ", k, k)).collect();
    let backwards: String = keys.iter().rev().map(|k| format!("{} \"v{}\" ", k, k)).collect();
    let mut sorted = keys.clone();
    sorted.sort();
    sorted.dedup();
    let shown: Vec<String> = sorted.iter().map(|k| format!("{} 'v{}'", k, k)).collect();
    assert_eq!(stack(&format!("#{{{}}}", forwards)), format!("[#{{{}}}]", shown.join(" ")));
    assert_eq!(stack(&format!("= #{{{}}} #{{{}}}", forwards, backwards)), "[1]");
    assert_eq!(stack("#{1 \"first\" 2 \"x\" 1 \"second\"}"), "[#{1 'first' 2 'x'}]");
    assert_eq!(stack("\\f [x -> x]; \\g [x -> x]; = #{[f] 1 [g] 2} #{[g] 2 [f] 1}"), "[1]");
}
