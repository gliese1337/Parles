//! Several words of one name: a use means the word that fits what it is
//! used on, and the most specific of those that do.
//!
//! Each case is a fragment with either its type, the stack it leaves (top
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

#[rustfmt::skip]
fn cases() -> Vec<(&'static str, Want)> {
    vec![
        // ---- which word a use means: the one that fits
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; show 5; show "five""##, Gives("(R -> R str str)", "['five', '5']", "")),
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; print show 5; print show "five""##, Gives("(R -> R)", "[]", "5\nfive\n")),
        (r##"\+ [a : str b : str -> "%s%s" a b]; + "ab" "cd"; + 1 2; \add [+]; add 1 2"##, Gives("(R -> R str num num)", "[3, 3, 'abcd']", "")),
        (r##"\= [a : str b : num -> #f]; = 1 1; = "a" 1; = "a" "a""##, Gives("(R -> R bool bool bool)", "[1, 0, 1]", "")),
        (r##"\f [x : num -> 1]; { \f [x : str -> 2]; f 1; f "a" }; f 3"##, Gives("(R -> R num num num)", "[1, 2, 1]", "")),
        (r##"\f [x : num -> 1]; \g [ \f [x : str -> 2]; f 1 f "a" ]; g"##, Gives("(R -> R num num)", "[1, 2]", "")),
        (r##"\neg [n : num -> - 0 n]; \neg [b : bool -> not b]; neg 1; neg #t; \both [neg neg]; both 2; if neg #f [1] [2]"##, Gives("(R -> R num bool num num)", "[1, 2, 0, -1]", "")),
        (r##"\pair [a : num b : num -> #(a b)]; \pair [a : str b : str -> #(a b)]; #0 pair 1 2; #1 pair "a" "b""##, Gives("(R -> R num str)", "['b', 1]", "")),
        // ---- constructors, fields and built-in words are words of their names too
        (r##"#type point {x : num y : num}; #type size {x : num y : num}; \x [s : str -> s]; x point 1 2; x "s"; x size 3 4"##, Gives("(R -> R num str num)", "[3, 's', 1]", "")),
        (r##"#type point {x : num y : num}; \point [s : str -> 0]; point 1 2; point "a""##, Gives("(R -> R point num)", "[0, (point 1 2)]", "")),
        (r##"\size [s : str -> length s]; size "abc"; size #[1 2]; size #{1 2}; size #(1 2 3)"##, Gives("(R -> R num num num num)", "[3, 1, 2, 3]", "")),
        (r##"\iter [n : num -> n]; iter 3; done iter #[1 2]; done iter #{}"##, Gives("(R -> R num bool bool)", "[1, 0, 3]", "")),
        (r##"\get [s : str i -> char-at s i]; get "abc" 1; get #{1 2} 1"##, Gives("(R -> R num num)", "[2, 98]", "")),
        (r##"\length [n : num -> n]; length 7; length "seven""##, Gives("(R -> R num num)", "[5, 7]", "")),
        // ---- the most specific of the words that fit
        (r##"\show [x -> "?"]; \show [n : num -> "%d" n]; show 5; show #t"##, Gives("(R -> R str str)", "['?', '5']", "")),
        (r##"#type (list 'a) {nil | cons 'a (list 'a)}; \k [x -> 0]; \k [l : (list 'a) -> 1]; \k [l : (list num) -> 2]; k 5; k cons "a" nil; k cons 1 nil"##, Gives("(R -> R num num num)", "[2, 1, 0]", "")),
        (r##"\f [a : num b -> 1]; \f [a b : num -> 2]; f 1 "x"; f "x" 1"##, Gives("(R -> R num num)", "[2, 1]", "")),
        (r##"\f [a : num b -> 1]; \f [a b : num -> 2]; \f [a : num b : num -> 3]; f 1 "x"; f "x" 1; f 1 1"##, Gives("(R -> R num num num)", "[3, 2, 1]", "")),
        (r##"\f [a : num b -> 1]; \f [a b : num -> 2]; f 1 1"##, Fails("Type error: Cannot tell which f is meant for R num num: (R num 'a -> R num), (R 'a num -> R num) fit and none of them is more specific than the others")),
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; show #t"##, Fails("Type error: No show fits (R bool -> R 'a): there are (R str -> R str), (R num -> R str)")),
        // ---- a definition that takes what an earlier one takes replaces it
        (r##"\inc [+ 1]; \inc [+ 2]; inc 1"##, Gives("(R -> R num)", "[3]", "")),
        (r##"\f [+ 1]; f 1; \f [n : num -> "s"]; f 3"##, Gives("(R -> R num str)", "['s', 2]", "")),
        (r##"\zero [0]; \zero [""]; zero"##, Gives("(R -> R str)", "['']", "")),
        (r##"\inc [+ 1]; \inc [inc inc]; inc 1"##, Gives("(R -> R num)", "[2]", "")),
        // ---- a variable that is not a definition hides the words of its name
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; [show -> show] 5; \show 7; show"##, Gives("(R -> R num (forall S 'a . S 'a -> S 'a) num)", "[7, <closure>, 5]", "")),
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; [show : (A num -> A num) -> show 1] [+ 1]"##, Gives("(R -> R (forall S . S num -> S num) (forall T . T (T num -> T num) -> T num))", "[<closure>, <closure>]", "")),
        // ---- a type written for the use chooses
        (r##"\show [x -> "?"]; \show [n : num -> "%d" n]; show : (A any -> A str) 5; show : (A num -> A str) 5"##, Gives("(R -> R str str)", "['5', '?']", "")),
        (r##"\show [x -> "?"]; \show [n : num -> "%d" n]; show : (A 'x -> A str) 5; 5.show"##, Gives("(R -> R str str)", "['5', '?']", "")),
        (r##"\zero [0]; \one [x : num -> 1]; \one [x : str -> "one"]; one : (A str -> A str) "a""##, Gives("(R -> R str)", "['one']", "")),
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; show : (A bool -> A str) #t"##, Fails("Type error: No show takes R bool, as the type written for it says")),
        (r##"\show [x -> "?"]; \show [y -> "!"]; \show [n : num -> "%d" n]; show : (A str -> A str) "a""##, Gives("(R -> R str)", "['!']", "")),
        (r##"\twice [f : (forall A . A num -> A num) -> f f 1]; \twice [s : str -> s]; twice : (A (forall B . B num -> B num) -> A num) [+ 1]; twice "a""##, Gives("(R -> R num str)", "['a', 3]", "")),
        (r##"\twice [f : (forall A . A num -> A num) -> f f 1]; \twice [s : str -> s]; twice [+ 1]"##, Fails("Type error: (R num -> R num) is not as polymorphic as (forall S . S num -> S num): its type is fixed by its surroundings.\n  (A polymorphic argument must be a quote literal, or a quote around a polymorphic word, passed directly.)")),
        // ---- a use waits for the type of its value, and its function is for that one type
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; \disp [x -> show x]; disp 5"##, Gives("(R -> R str)", "['5']", "")),
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; \disp [show]; disp "a""##, Gives("(R -> R str)", "['a']", "")),
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; \both [a b -> "%s %s" show a show b]; both 1 "x""##, Gives("(R -> R str)", "['1 x']", "")),
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; \disp [x -> show x]; disp 5; disp "five""##, Fails("Type error: Cannot unify str with num")),
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; \disp [x -> show x]; 1"##, Fails("Type error: Cannot tell which show is meant in disp ((R str -> R str), (R num -> R str)); declare the type of the value")),
        (r##"\show [n : num -> "%d" n]; \show [s : str -> s]; [x -> show x]"##, Fails("Type error: Cannot tell which show is meant ((R str -> R str), (R num -> R str)); declare the type of the value")),
        (r##"\show [x -> "?"]; \show [n : num -> "%d" n]; \twice [f : (A num -> A str) x -> f x]; twice [show] 1"##, Gives("(R -> R str)", "['1']", "")),
        // ---- what every candidate has in one place is known at once
        (r##"\put2 [m : (map str num) k : str -> m.put k 1]; \put2 [m : (map str num) k : num -> m.put "n" k]; \f [m k -> size put2 m k]; f #{} "a""##, Gives("(R -> R num)", "[1]", "")),
        (r##"\st [n : num s : str -> + n length s]; \st [b : bool s : str -> length s]; \f [x s -> + 1 st x "ab" | + length s]; f 1 "c""##, Gives("(R -> R num)", "[5]", "")),
        // ---- the result rules a word out where the arguments do not decide
        (r##"#type a {a num}; #type b {b num}; \norm [x -> #match {a [n -> a + n 1]} x]; \norm [x -> #match {b [n -> b + n 2]} x]; \use [x -> #match {a [n -> n]} norm x]; use a 1; \use2 [x -> #match {b [n -> n]} norm x]; use2 b 1"##, Gives("(R -> R num num)", "[3, 2]", "")),
        (r##"\id2 [x : num -> x]; \id2 [x : str -> x]; \f [x -> + 1 id2 x]; f 2; \g [x -> length id2 x]; g "ab""##, Gives("(R -> R num num)", "[2, 3]", "")),
        (r##"\mk [n : num -> #[n]]; \mk [s : str -> #{s 1}]; size mk 1; size mk "a""##, Gives("(R -> R num num)", "[1, 1]", "")),
        (r##"\conv [n : num -> "%d" n]; \conv [x -> 0]; length conv 5; + 1 conv #t"##, Gives("(R -> R num num)", "[1, 1]", "")),
        (r##"\conv [n : num -> "%d" n]; \conv [x -> 0]; + 1 conv 5"##, Fails("Type error: Cannot unify str with num")),
        // ---- at the end of the program, the most specific word that could fit
        (r##"#type (list 'a) {nil | cons 'a (list 'a)}; \f [n : num -> 1]; \f [n : num l : (list num) -> 2]; f 2 nil"##, Gives("(R -> R num)", "[2]", "")),
        (r##"\show [x -> "?"]; \show [n : num -> "%d" n]; \disp [x -> show x]; 1"##, Gives("(R -> R num)", "[1]", "")),
        // ---- different numbers of arguments: the longest that fits, and only what is known to be there
        (r##"\area [r -> * 3 * r r]; \area [w h -> * w h]; area 3 4; (area 3); + (area 3) 4"##, Gives("(R -> R num num num)", "[31, 27, 12]", "")),
        (r##"\area [r -> * r r]; \area [w h -> * w h]; \f [x -> + x area 3]; f 1; f 2"##, Gives("(R -> R num num)", "[11, 10]", "")),
        (r##"\area [r -> * r r]; \area [w h -> * w h]; \f [area 3]; f; 5 f"##, Gives("(R -> R num num num)", "[5, 9, 9]", "")),
        (r##"\area [r -> * r r]; \area [w h -> * w h]; #( area 3 area 2 5 ); #[ (area 1) (area 2) ]; #{ (area 1) (area 2 3) }"##, Gives("(R -> R (tuple num) (vec num) (map num num))", "[#{1 6}, #[1 4], #(30)]", "")),
        (r##"\area [r -> * r r]; \area [w h -> * w h]; + (area area 2) 4; call [area 3] 4"##, Gives("(R -> R num num num)", "[9, 4, 20]", "")),
        (r##"#type p {v : num}; \area [r -> * r r]; \area [w h -> * w h]; 2 #struct p {v : area 3}; 3.area"##, Gives("(R -> R p num)", "[6, (p 9)]", "")),
        (r##"\area [r -> * r r]; \area [w h -> * w h]; 4 | area 3"##, Fails("Type error: Pipe mismatch")),
        (r##"\area [r -> * r r]; \area [w h -> * w h]; 4 | area : (A num num -> A num) 3"##, Gives("(R -> R num)", "[12]", "")),
        (r##"\t [a : num b : num -> + a b]; \t [a : str -> a]; \t [-> 7]; t 1 2; (t "a"); (t)"##, Gives("(R -> R num str num)", "[7, 'a', 3]", "")),
        (r##"\f [a b c d -> 4]; \f [g : (A -> A num num) -> 1]; f [1 2]; f 1 2 3 "x""##, Gives("(R -> R num num)", "[4, 1]", "")),
        (r##"\f [a b c d -> 4]; 1 2 3; \f [g : (A -> A num num) -> 1]; f [1 2]"##, Fails("Type error: Cannot tell which f is meant for R num num num (S -> S num num): (R (S -> S num num) -> R num), (R 'a 'b 'c 'd -> R num) fit and none of them is more specific than the others")),
        // ---- words of one name that use each other, and themselves
        (r##"#type (list 'a) {nil | cons 'a (list 'a)}; \length [#match {nil [0] | cons [h t -> + 1 length t]}]; length cons 1 cons 2 nil; length "abc""##, Gives("(R -> R num num)", "[3, 2]", "")),
        (r##"#type (list 'a) {nil | cons 'a (list 'a)}; #type tree {leaf num | node (list tree)}; \sum [#match {leaf [n -> n] | node [kids -> sum kids]}]; \sum [#match {nil [0] | cons [h t -> + sum h sum t]}]; sum node cons leaf 1 cons node (cons leaf 2 cons leaf 3 nil) nil"##, Gives("(R -> R num)", "[6]", "")),
        (r##"#type (list 'a) {nil | cons 'a (list 'a)}; #type tree {leaf num | node (list tree)}; \sum [#match {nil [0] | cons [h t -> + sum h sum t]}]; \sum [#match {leaf [n -> n] | node [kids -> sum kids]}]; sum node cons leaf 1 cons leaf 2 nil"##, Gives("(R -> R num)", "[3]", "")),
        (r##"#type (list 'a) {nil | cons 'a (list 'a)}; #type ty {tv num | fn stk stk}; #type stk {stk num (list ty)}; \ftv [t acc -> #match {tv [n -> cons n acc] | fn [i o -> ftv o ftv i acc]} t]; \ftv [items acc -> #match {nil [acc] | cons [h t -> ftv t ftv h acc]} items]; \ftv [s acc -> #match {stk [row items -> ftv items cons row acc]} s]; ftv (fn (stk 1 cons tv 2 nil) (stk 3 nil)) nil"##, Gives("(R -> R (list num))", "[(cons 3 (cons 2 (cons 1 nil)))]", "")),
        (r##"\even [n -> if = n 0 [#t] [odd - n 1]]; \odd [n -> if = n 0 [#f] [even - n 1]]; \even [s : str -> #f]; even 10; even "x""##, Gives("(R -> R bool bool)", "[0, 1]", "")),
        (r##"\f [n -> if = n 0 [0] [f - n 1]]; \f [s : str -> f 3]; f "a"; f 2"##, Gives("(R -> R num num)", "[0, 0]", "")),
        (r##"\f [n : num -> \f [s : str -> length s]; + f "abc" if < n 1 [0] [f - n 1]]; f 2"##, Gives("(R -> R num)", "[9]", "")),
        (r##"\neg [x : num -> - 0 x]; \neg [b : bool -> not b]; \f [n -> \g [m -> \h [k -> if < k 1 [neg m] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 2] [f - n 1]]; f 2"##, Gives("(R -> R num)", "[0]", "")),
        (r##"\sh [v : (vec num) -> size v]; \sh [m : (map num num) -> size m]; \all [x y -> + sh x sh y]; all #[1 2] #{1 2}"##, Gives("(R -> R num)", "[3]", "")),
        // ---- a word for lists that uses the word for the items is for one type of item
        (r##"#type (list 'a) {nil | cons 'a (list 'a)}; \show [n : num -> "%d" n]; \show [s : str -> s]; \show [#match {nil [""] | cons [h t -> "%s %s" show h show t]}]; show cons 1 cons 2 nil"##, Gives("(R -> R str)", "['1 2 ']", "")),
        (r##"#type (list 'a) {nil | cons 'a (list 'a)}; \show [n : num -> "%d" n]; \show [s : str -> s]; \show [#match {nil [""] | cons [h t -> "%s %s" show h show t]}]; show cons 1 nil; show cons "a" nil"##, Fails("Type error: No show fits (R str (list str) -> R str 'a): there are (R (list num) -> R str), (R str -> R str), (R num -> R str)")),
        (r##"#type (list 'a) {nil | cons 'a (list 'a)}; \show [n : num -> "%d" n]; \show [#match {nil [""] | cons [h t -> "%s %s" show h show t]}]; show cons (cons 1 nil) nil"##, Fails("Type error: No show fits (R (list (list num)) -> R 'a): there are (R (list num) -> R str), (R num -> R str)")),
        // ---- two definitions that say nothing to tell them apart need a type
        (r##"\room [n : num -> n]; \room [s : str -> length s]; \fits [t -> < 0 room t]; \fits [s -> > 0 room s]; fits 1"##, Fails("Type error: Cannot tell which room is meant in fits ((R str -> R num), (R num -> R num)); declare the type of the value")),
        (r##"\room [n : num -> n]; \room [s : str -> length s]; \fits [t : num -> < 0 room t]; \fits [s : str -> > 0 room s]; fits 1; fits "a""##, Gives("(R -> R bool bool)", "[0, 1]", "")),
        // ---- what an earlier word of the name takes can get in the way
        (r##"#type point {x : num y : num}; #type size {x : num y : num}; \f [p : point -> x p]; \f [p -> y p]; f point 1 2"##, Fails("Type error: Cannot tell which f is meant ((R 'a -> R 'b), (R point -> R num)); declare the type of the value")),
        (r##"\it [m : (map 'k 'v) -> iter m call [\it [m : (map 'k 'v) iter m]; it #{1 "a"}]]; 1"##, Fails("Type error: Cannot infer a type for the recursive word(s) it; declare one")),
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
fn overloading_cases() {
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

/// Nothing is looked up when the program runs: each use is a call of the
/// one word it means, and a program with overloaded words compiles to what
/// it compiles to with a name for each.
#[test]
fn compiled_as_under_other_names() {
    let over = r#"\show [n : num -> "%d" n]; \show [s : str -> s]; \both [a b -> "%s %s" show a show b]; both 1 "x""#;
    let plain = r#"\shown [n : num -> "%d" n]; \shows [s : str -> s]; \both [a b -> "%s %s" shown a shows b]; both 1 "x""#;
    assert_eq!(compile(over).unwrap().serialize(), compile(plain).unwrap().serialize());
}

/// A use is looked at again only when something it waits for is found
/// out, and no further down the stack than its candidates reach: many uses
/// on a high stack, and many that wait together, take time in proportion.
#[test]
fn many_uses() {
    let words = r#"\show [n : num -> "%d" n]; \show [s : str -> s]; "#;
    // 3,000 values left on the stack, each by an overloaded word
    let high = format!("{}{}", words, "show 1; ".repeat(3000));
    let compiled = compile(&high).unwrap();
    assert_eq!(compiled.ty.output.top.len(), 3000);
    // 2,000 uses that wait until the function is used
    let waiting = format!("{}\\f [x -> {} 0]; f 1", words, "drop show x; ".repeat(2000));
    assert_eq!(show(&compile(&waiting).unwrap().ty), "(R -> R num)");
}
