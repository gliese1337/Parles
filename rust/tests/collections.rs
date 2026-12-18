//! The words that take tuples, vectors and maps apart: `at`, `get`, `has`,
//! `size`, and `#0`, `#1` and so on; and `put`, which makes a map with one
//! more key.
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

const OPT: &str = "#type (opt 'a) {none | some 'a}; ";

/// A program: declarations, then code.
fn p(decls: &[&str], code: &str) -> String {
    format!("{}{}", decls.concat(), code)
}

#[rustfmt::skip]
fn cases() -> Vec<(String, Want)> {
    vec![
        // ---- at: the item of a vector at a position
        (p(&[], r##"#[10 20 30].at 1"##), Gives("(R -> R i64)", "[20]", "")),
        (p(&[], r##"at #[10 20 30] 0; at #[10 20 30] 2"##), Gives("(R -> R i64 i64)", "[30, 10]", "")),
        (p(&[], r##"#["a" "b"].at 1"##), Gives("(R -> R str)", "['b']", "")),
        (p(&[], r##"(#[#[1] #[2 3]].at 1).at 0"##), Gives("(R -> R i64)", "[2]", "")),
        (p(&[], r##"[at]"##), Gives("(R -> R (forall S 'a . S i64 (vec 'a) -> S 'a))", "[<closure>]", "")),
        (p(&[], r##"#[10 20 30].at 3"##), Gives("(R -> R i64)", "VM: at: no item 3 in a vector of 3 items", "")),
        (p(&[], r##"#[10].at -1"##), Gives("(R -> R i64)", "VM: at: no item -1 in a vector of 1 item", "")),
        (p(&[], r##"#[].at 0 | + 1"##), Gives("(R -> R i64)", "VM: at: no item 0 in a vector of 0 items", "")),
        (p(&[], r##"#[1 2].at "a""##), Fails("Type error: Cannot unify str with i64")),
        (p(&[], r##"#(1 2).at 0"##), Fails("Type error: Cannot unify (tuple i64 i64) with (vec 'a)")),
        (p(&[], r##"#{1 2}.at 1"##), Fails("Type error: Cannot unify (map i64 i64) with (vec 'a)")),
        (p(&[], r##""abc".at 1"##), Fails("Type error: Cannot unify str with (vec 'a)")),
        (p(&[], r##"\last [v -> v.at - v.size 1]; last #[1 2 3]; last #["a"]"##), Gives("(R -> R i64 str)", "['a', 3]", "")),
        (p(&[], r##"\v #[1 2 3]; \sum [i acc -> if = i v.size [acc] [sum + i 1 + acc v.at i]]; sum 0 0"##), Gives("(R -> R i64)", "[6]", "")),
        // ---- get and has: what a key of a map stands for, and whether it is one
        (p(&[], r##"#{"a" 1 "b" 2}.get "b""##), Gives("(R -> R i64)", "[2]", "")),
        (p(&[], r##"get #{1 "one" 2 "two"} 1"##), Gives("(R -> R str)", "['one']", "")),
        (p(&[], r##"#{"a" 1 "b" 2}.has "c"; #{"a" 1 "b" 2}.has "a""##), Gives("(R -> R bool bool)", "[1, 0]", "")),
        (p(&[], r##"#{}.has 1"##), Gives("(R -> R bool)", "[0]", "")),
        (p(&[], r##"[get] [has]"##), Gives("(R -> R (forall S 'a 'b . S 'a (map 'a 'b) -> S bool) (forall T 'c 'd . T 'c (map 'c 'd) -> T 'd))", "[<closure>, <closure>]", "")),
        (p(&[], r##"#{"a" 1}.get "c""##), Gives("(R -> R i64)", "VM: get: the map has no key 'c'", "")),
        (p(&[], r##"#{#(1 2) "p"}.get #(1 3)"##), Gives("(R -> R str)", "VM: get: the map has no key #(1 3)", "")),
        (p(&[], r##"#{#(1 2) "p" #(0 0) "o"}.get #(1 2)"##), Gives("(R -> R str)", "['p']", "")),
        (p(&[], r##"#{#[2] 1 #[1 0] 2 #[] 3}.get #[1 0]; #{#[2] 1}.has #[]"##), Gives("(R -> R i64 bool)", "[0, 2]", "")),
        (p(&[], r##"#{"k" #[1 2]}.get "k" | size"##), Gives("(R -> R i64)", "[2]", "")),
        (p(&[], r##"(#{1 #{2 "x"}}.get 1).get 2"##), Gives("(R -> R str)", "['x']", "")),
        (p(&[], r##"#{"a" 1}.get 1"##), Fails("Type error: Cannot unify i64 with str")),
        (p(&[], r##"#[1 2 3].get 1"##), Fails("Type error: Cannot unify (vec i64) with (map 'a 'b)")),
        (p(&[], r##"#{"a" 1}.has 1"##), Fails("Type error: Cannot unify i64 with str")),
        (p(&[], r##"\f [m k -> if m.has k [m.get k] [0]]; f #{"a" 1} "a"; f #{1 5} 2"##), Gives("(R -> R i64 i64)", "[0, 1]", "")),
        (p(&[OPT], r##"\find [m k -> if m.has k [some m.get k] [none]]; find #{1 "a"} 1; find #{"a" 1} "b""##), Gives("(R -> R (opt str) (opt i64))", "[none, (some 'a')]", "")),
        (p(&[], r##"\m #{"a" 1 "a" 2}; m.get "a"; size m"##), Gives("(R -> R i64 i64)", "[1, 1]", "")),
        // ---- put: a map in which a key stands for a value, and that is otherwise the map given
        (p(&[], r##"#{"a" 1}.put "b" 2"##), Gives("(R -> R (map str i64))", "[#{'a' 1 'b' 2}]", "")),
        (p(&[], r##"put #{} 1 "x""##), Gives("(R -> R (map i64 str))", "[#{1 'x'}]", "")),
        (p(&[], r##"\m #{"a" 1 "b" 2}; \m2 m.put "a" 10; m; m2; size m2"##), Gives("(R -> R (map str i64) (map str i64) i64)", "[2, #{'a' 10 'b' 2}, #{'a' 1 'b' 2}]", "")),
        (p(&[], r##"\m #{2 "b"}; ((m.put 3 "c").put 1 "a").put 2 "B"; m.has 1"##), Gives("(R -> R (map i64 str) bool)", "[0, #{1 'a' 2 'B' 3 'c'}]", "")),
        (p(&[], r##"= ((#{}.put 1 2).put 3 4) #{3 4 1 2}; = (#{}.put 1 2) #{1 3}"##), Gives("(R -> R bool bool)", "[0, 1]", "")),
        (p(&[], r##"[put]"##), Gives("(R -> R (forall S 'a 'b . S 'a 'b (map 'b 'a) -> S (map 'b 'a)))", "[<closure>]", "")),
        (p(&[], r##"\count [w m -> m.put w + 1 if m.has w [m.get w] [0]]; count "a" count "b" count "a" #{}"##), Gives("(R -> R (map str i64))", "[#{'a' 2 'b' 1}]", "")),
        (p(&[], r##"\fill [m i -> if = i 0 [m] [fill (m.put i * i i) - i 1]]; \m fill #{} 1000; size m; m.get 31; m.has 0"##), Gives("(R -> R i64 i64 bool)", "[0, 961, 1000]", "")),
        (p(&[], r##"(#{}.put #(1 "a") #[1 2]).get #(1 "a")"##), Gives("(R -> R (vec i64))", "[#[1 2]]", "")),
        (p(&[], r##"#{"a" 1}.put 2 2"##), Fails("Type error: Cannot unify i64 with str")),
        (p(&[], r##"#{"a" 1}.put "b" "c""##), Fails("Type error: Cannot unify str with i64")),
        (p(&[], r##"#[1 2].put 0 5"##), Fails("Type error: Cannot unify (vec i64) with (map 'a 'b)")),
        (p(&[], r##"\put [7]; put"##), Gives("(R -> R i64)", "[7]", "")),
        // ---- size: of a tuple, a vector or a map
        (p(&[], r##"size #[1 2 3]; size #{1 2}; size #(1 "a" 2); size #()"##), Gives("(R -> R i64 i64 i64 i64)", "[0, 3, 1, 3]", "")),
        (p(&[], r##"#[].size; #{}.size"##), Gives("(R -> R i64 i64)", "[0, 0]", "")),
        (p(&[], r##"size 5"##), Fails("Type error: size: i64 is not a tuple, a vector or a map")),
        (p(&[], r##"size "abc""##), Fails("Type error: size: str is not a tuple, a vector or a map")),
        (p(&[], r##"size [1]"##), Fails("Type error: size: (R -> R i64) is not a tuple, a vector or a map")),
        (p(&[OPT], r##"size some 1"##), Fails("Type error: size: (opt i64) is not a tuple, a vector or a map")),
        (p(&[], r##"[v -> size v]"##), Fails("Type error: Cannot tell whether size is given a tuple, a vector or a map; declare the type of the value")),
        (p(&[], r##"size"##), Fails("Type error: Cannot tell whether size is given a tuple, a vector or a map; declare the type of the value")),
        (p(&[], r##"[v : (vec i64) -> size v]"##), Gives("(R -> R (forall S . S (vec i64) -> S i64))", "[<closure>]", "")),
        (p(&[], r##"\n [v -> size v]; n #[1]; n #[2 3]"##), Gives("(R -> R i64 i64)", "[2, 1]", "")),
        (p(&[], r##"\n [v -> size v]; n #[1]; n #["a"]"##), Fails("Type error: Cannot unify str with i64")),
        (p(&[], r##"\n [v -> size v]; n #[1]; n #{1 2}"##), Fails("Type error: Cannot unify (map i64 i64) with (vec i64)")),
        (p(&[], r##"\empty [v : (vec 'a) -> = 0 size v]; empty #[1]; empty #["a"]; empty #[]"##), Gives("(R -> R bool bool bool)", "[1, 0, 0]", "")),
        (p(&[], r##"\keys [m : (map 'k 'v) -> size m]; keys #{"a" 1}; keys #{1 "a" 2 "b"}"##), Gives("(R -> R i64 i64)", "[2, 1]", "")),
        (p(&[], r##"\f [n v -> if < n 1 [size v] [f - n 1 v]]; f 2 #[1 2]"##), Gives("(R -> R i64)", "[2]", "")),
        (p(&[], r##"[size] #[1]; \f; \v; call f v"##), Gives("(R -> R i64)", "[1]", "")),
        // ---- #0, #1, ...: the item of a tuple at a position
        (p(&[], r##"#(1 "a" #t).#1"##), Gives("(R -> R str)", "['a']", "")),
        (p(&[], r##"#0 #(1 "a"); #1 #(1 "a")"##), Gives("(R -> R i64 str)", "['a', 1]", "")),
        (p(&[], r##"\t #(1 "a" #[2]); #(#2 t #1 t #0 t)"##), Gives("(R -> R (tuple (vec i64) str i64))", "[#(#[2] 'a' 1)]", "")),
        (p(&[], r##"#0 #1 #(1 #(2 3))"##), Gives("(R -> R i64)", "[2]", "")),
        (p(&[], r##"#(1 #(2 3)).#1.#0"##), Gives("(R -> R i64)", "[2]", "")),
        (p(&[], r##"(#[#(1 "a") #(2 "b")].at 1).#1"##), Gives("(R -> R str)", "['b']", "")),
        (p(&[], r##"#2 #(1 "a")"##), Fails("Type error: #2: (tuple i64 str) has only 2 items, #0 to #1")),
        (p(&[], r##"#1 #(1)"##), Fails("Type error: #1: (tuple i64) has only 1 item, #0")),
        (p(&[], r##"#0 #()"##), Fails("Type error: #0: tuple has no items")),
        (p(&[], r##"#0 #[1]"##), Fails("Type error: #0: (vec i64) is not a tuple")),
        (p(&[], r##"#t.#0"##), Fails("Type error: #0: bool is not a tuple")),
        (p(&[], r##"[t -> #0 t]"##), Fails("Type error: Cannot tell which tuple #0 is taken from; declare the type of the value")),
        (p(&[], r##"#3"##), Fails("Type error: Cannot tell which tuple #3 is taken from; declare the type of the value")),
        (p(&[], r##"[t : (tuple i64 str) -> #1 t]"##), Gives("(R -> R (forall S . S (tuple i64 str) -> S str))", "[<closure>]", "")),
        (p(&[], r##"\first [t -> #0 t]; first #(1 2); first #(3 4)"##), Gives("(R -> R i64 i64)", "[3, 1]", "")),
        (p(&[], r##"\first [t -> #0 t]; first #(1 2); first #("a" 2)"##), Fails("Type error: Cannot unify str with i64")),
        (p(&[], r##"\first [t -> #0 t]; first #(1 2); first #(1 2 3)"##), Fails("Type error: Cannot unify (tuple i64 i64 i64) with (tuple i64 i64)")),
        (p(&[], r##"\swap2 [t -> #(#1 t #0 t)]; swap2 #(1 "a")"##), Gives("(R -> R (tuple str i64))", "[#('a' 1)]", "")),
        (p(&[], r##"\pick [t -> if < #0 t 1 [#1 t] [#2 t]]; pick #(0 "a" "b"); pick #(1 "a" "b")"##), Gives("(R -> R str str)", "['b', 'a']", "")),
        (p(&[], r##"\f [n t -> if < n 1 [#0 t] [f - n 1 t]]; f 2 #(1 2)"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[], r##"\ap [f : (forall A . A i64 -> A i64) -> f 1 f 2 3]; #([+ 1] 2); \t; call #0 t #1 t"##), Gives("(R -> R i64)", "[3]", "")),
        (p(&[], r##"#01 #(1)"##), Fails("Type error: Unbound word: #01")),
        (p(&[], r##"#-1 #(1)"##), Fails("Type error: Unbound word: #-1")),
        (p(&[], r##"#1x #(1)"##), Fails("Type error: Unbound word: #1x")),
        (p(&[], r##"#4294967296 #(1)"##), Fails("Type error: Unbound word: #4294967296")),
        (p(&[], r##"#4294967295 #(1)"##), Fails("Type error: #4294967295: (tuple i64) has only 1 item, #0")),
        (p(&[], r##"# #(1)"##), Fails("Type error: Unbound word: #")),
        // ---- a variable, a constructor or a field of the same name comes first
        (p(&[], r##"\size [9]; size; \#0 5; #0"##), Gives("(R -> R i64 i64)", "[5, 9]", "")),
        (p(&[], r##"\at [+]; at 1 2; \get [x -> x]; get "g"; \has 3; has"##), Gives("(R -> R i64 str i64)", "[3, 'g', 3]", "")),
        (p(&[], r##"{size -> size} 1"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[], r##"#type p {size : i64}; size p 4"##), Gives("(R -> R i64)", "[4]", "")),
        (p(&[], r##"#type p {size : i64}; size #[1]"##), Fails("Type error: Cannot unify (vec i64) with p")),
        (p(&[], r##"#type p {size : i64}; #type q {size : str}; size p 4; size q "s""##), Gives("(R -> R i64 str)", "['s', 4]", "")),
        (p(&[], r##"#type p {size : i64}; #type q {size : str}; size #[1]"##), Fails("Type error: (vec i64) has no field size")),
        (p(&[], r##"#type p {a size : i64 | b}; size #[1]"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[], r##"#type p {at | get i64}; at; get 1"##), Gives("(R -> R p p)", "[(get 1), at]", "")),
        (p(&[], r##"#type p {#0 : i64}; #0 p 7"##), Gives("(R -> R i64)", "[7]", "")),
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
fn collection_cases() {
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

/// The compiled form: one instruction for each word, after the pops that
/// bring its operands to the registers; the position of `#1` is in the
/// instruction.
#[test]
fn compiled_form() {
    let src = "\\v #[1]; \\m #{1 2}; \\t #(1 2);\nv.at 0; m.get 1; m.has 1; size v; #1 t";
    let text = compile(src).unwrap().serialize();
    let code: Vec<&str> = text.lines().filter(|l| !l.contains("mov") && !l.contains("mark")).collect();
    #[rustfmt::skip]
    let expected = [
        "0", "q 5 0 0", "s = vec", "r2 = pop", "s = map", "r3 = pop", "s = tup", "r4 = pop",
        "r0 = pop", "r1 = pop", "s = at r0 r1",
        "r0 = pop", "r1 = pop", "s = key r0 r1",
        "r0 = pop", "r1 = pop", "s = has r0 r1",
        "r0 = pop", "s = size r0",
        "r0 = pop", "s = at r0 #1",
    ];
    assert_eq!(code, expected);
    // `put` takes the value from the stack itself, as `slice` takes where
    // the part ends
    let text = compile("put #{} 1 2").unwrap().serialize();
    let code: Vec<&str> = text.lines().collect();
    #[rustfmt::skip]
    let expected = [
        "0", "q 2 0 0", "s = mov #2", "s = mov #1", "n = mark", "s = map",
        "r0 = pop", "r1 = pop", "s = put r0 r1",
    ];
    assert_eq!(code, expected);
}

/// What the machine does with a program that the compiler would not have
/// written: the words given values of the wrong kind.
#[test]
fn machine_faults() {
    let run = |code: &str| {
        let program = load_program(&format!("0\nq 2 0 0\n{}", code)).unwrap();
        run_program(&program, &mut Vec::new()).map(|stack| format_stack(&stack))
    };
    let vector = "n = mark\ns = mov #7\ns = vec\nr0 = pop\n";
    let map = "n = mark\ns = mov #7\ns = mov #1\ns = map\nr0 = pop\n";
    assert_eq!(run(&format!("{}s = at r0 #0", vector)), Ok("[7]".to_string()));
    assert_eq!(run(&format!("{}s = size r0", map)), Ok("[1]".to_string()));
    assert_eq!(run(&format!("{}s = key r0 #1", map)), Ok("[7]".to_string()));
    assert_eq!(run(&format!("{}s = at r0 #0", map)), Err("expected a vector or a tuple, found #{1 7}".to_string()));
    assert_eq!(run(&format!("{}s = key r0 #0", vector)), Err("expected a map, found a vector".to_string()));
    assert_eq!(run(&format!("{}s = has r0 #0", vector)), Err("expected a map, found a vector".to_string()));
    assert_eq!(run("s = size #5"), Err("expected a tuple, a vector or a map, found 5".to_string()));
    assert_eq!(run(&format!("s = mov #9\n{}s = put r0 #2", map)), Ok("[#{1 7 2 9}]".to_string()));
    assert_eq!(run(&format!("s = mov #9\n{}s = put r0 #2", vector)), Err("expected a map, found a vector".to_string()));
    assert_eq!(run(&format!("{}s = put r0 #2", map)), Err("stack underflow".to_string()));
    assert_eq!(run(&format!("{}s = at r0 r1", vector)), Err("expected a number, found None".to_string()));
}

/// A key is found by halving, among any number of keys of any type that
/// can be a key.
#[test]
fn keys_are_found() {
    let stack = |src: &str| outcome(src).unwrap().1;
    let keys: Vec<i64> = (0..300).map(|i| (i * 7919) % 613 - 300).collect();
    let pairs: String = keys.iter().map(|k| format!("{} {} ", k, k * 2)).collect();
    let mut src = format!("\\m #{{{}}};\n", pairs);
    for k in -301..=313 {
        src.push_str(&format!("if m.has {} [m.get {}] [0] | + ", k, k));
    }
    src.push_str("0");
    let sum: i64 = keys.iter().map(|k| k * 2).sum();
    assert_eq!(stack(&src), format!("[{}]", sum));
    let words: String = (0..200).map(|i| format!("\"w{}\" {} ", (i * 37) % 200, i)).collect();
    assert_eq!(stack(&format!("\\m #{{{}}}; m.get \"w74\"; m.has \"w200\"; size m", words)), "[200, 0, 2]");
    assert_eq!(
        stack("\\m #{#(1 \"b\") 1 #(1 \"a\") 2 #(0 \"z\") 3}; m.get #(1 \"a\"); m.has #(0 \"a\")"),
        "[0, 2]"
    );
}

/// Maps made from one another with `put`: each is what it was when it was
/// made, whatever was made from it afterwards, and two with the same keys
/// and values are equal, and are one key of a map, in whatever order the
/// keys were put in.
#[test]
fn maps_made_with_put() {
    let stack = |src: &str| outcome(src).unwrap().1;
    // 20,000 keys in no order, put in one at a time; the maps on the way
    // are kept in a list and looked at afterwards
    let src = r"#type (list 'a) {nil | cons 'a (list 'a)};
        \key [i -> % (* i 7919) 20011];
        \fill [m i n -> if < i n [fill (m.put (key i) i) + i 1 n] [m]];
        \sum [m i n acc -> if < i n [sum m + i 1 n + acc m.get key i] [acc]];
        \steps [m i n acc -> if < i n [steps (m.put (key i) i) + i 1 n cons m acc] [cons m acc]];
        \sizes [k -> #match {nil [#t] | cons [m t -> if = k size m [sizes - k 1 t] [#f]]}];
        \all fill #{} 0 20000;
        size all; sum all 0 20000 0; all.has 20011;
        sizes 300 steps #{} 0 300 nil;
        = (fill (fill #{} 0 500) 500 1000) (fill (fill #{} 500 1000) 0 500);
        = (fill #{} 0 500) (fill #{} 0 501);
        (#{}.put (fill (fill #{} 0 50) 50 100) 1).get (fill (fill #{} 50 100) 0 50)";
    assert_eq!(stack(src), "[1, 0, 1, 1, 0, 199990000, 20000]");
    // the keys come out in order
    assert_eq!(
        stack(r##"\add [m k -> m.put k "v"]; add (add (add (add (add #{} 3) 1) 5) 2) 4"##),
        "[#{1 'v' 2 'v' 3 'v' 4 'v' 5 'v'}]"
    );
    // maps inside maps, 100,000 deep, are compared and freed without recursion
    let deep = r"#type t {leaf | node (map i64 t)};
        \grow [x i -> if = i 0 [x] [grow (node #{}.put 0 x) - i 1]];
        = (grow leaf 100000) (grow leaf 100000)";
    assert_eq!(stack(deep), "[1]");
}
