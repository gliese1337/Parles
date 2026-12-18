//! Going through a vector or a map: `iter`, a cursor at its start; `done`,
//! whether a cursor is at the end; and `next`, the key and the value a
//! cursor is at, and a cursor at the place after.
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

const LIST: &str = "#type (list 'a) {nil | cons 'a (list 'a)}; ";

/// A program: declarations, then code.
fn p(decls: &[&str], code: &str) -> String {
    format!("{}{}", decls.concat(), code)
}

#[rustfmt::skip]
fn cases() -> Vec<(String, Want)> {
    vec![
        // ---- iter: a cursor at the start of a vector or a map
        (p(&[], r##"iter #[10 20 30]"##), Gives("(R -> R (cursor i64 i64))", "[<cursor 0 #[10 20 30]>]", "")),
        (p(&[], r##"iter #{"b" 1 "a" 2}"##), Gives("(R -> R (cursor str i64))", "[<cursor 0 #{'a' 2 'b' 1}>]", "")),
        // ---- done and next: whether a cursor is at the end; the key and the value it is at, and a cursor at the place after
        (p(&[], r##"done iter #[10]; done iter #[]; done iter #{}; done iter #{1 2}"##), Gives("(R -> R bool bool bool bool)", "[0, 1, 1, 0]", "")),
        (p(&[], r##"next iter #[10 20 30]"##), Gives("(R -> R (cursor i64 i64) i64 i64)", "[0, 10, <cursor 1 #[10 20 30]>]", "")),
        (p(&[], r##"next iter #{"b" 1 "a" 2}"##), Gives("(R -> R (cursor str i64) i64 str)", "['a', 2, <cursor 1 #{'a' 2 'b' 1}>]", "")),
        (p(&[], r##"#[10 20 30].iter.next"##), Gives("(R -> R (cursor i64 i64) i64 i64)", "[0, 10, <cursor 1 #[10 20 30]>]", "")),
        (p(&[], r##"\c iter #["x" "y"]; next c | {k v r -> next r}"##), Gives("(R -> R (cursor i64 str) str i64)", "[1, 'y', <cursor 2 #['x' 'y']>]", "")),
        (p(&[], r##"\c iter #["x" "y"]; next c | {k v r -> next r | {k2 v2 r2 -> done r2 done r done c}}"##), Gives("(R -> R bool bool bool)", "[1, 0, 0]", "")),
        (p(&[], r##"\c iter #[1 2]; next c; next c"##), Gives("(R -> R (cursor i64 i64) i64 i64 (cursor i64 i64) i64 i64)", "[0, 1, <cursor 1 #[1 2]>, 0, 1, <cursor 1 #[1 2]>]", "")),
        (p(&[], r##"next iter #[] | {k v r -> + k 1}"##), Gives("(R -> R i64)", "VM: next: the cursor is at the end", "")),
        (p(&[], r##"next iter #{} | {k v r -> done r}"##), Gives("(R -> R bool)", "VM: next: the cursor is at the end", "")),
        (p(&[], r##"next iter #[5] | {k v r -> next r} | {k v r -> + k v}"##), Gives("(R -> R i64)", "VM: next: the cursor is at the end", "")),
        // ---- the types: iter is for the one type its value turns out to have
        (p(&[], r##"[iter]"##), Fails("Type error: Cannot tell whether iter is given a vector or a map; declare the type of the value")),
        (p(&[], r##"[done] [next]"##), Gives("(R -> R (forall S 'a 'b . S (cursor 'a 'b) -> S (cursor 'a 'b) 'b 'a) (forall T 'c 'd . T (cursor 'c 'd) -> T bool))", "[<closure>, <closure>]", "")),
        (p(&[], r##"[v -> iter v]"##), Fails("Type error: Cannot tell whether iter is given a vector or a map; declare the type of the value")),
        (p(&[], r##"[v : (vec 'a) -> iter v]"##), Gives("(R -> R (forall S 'a . S (vec 'a) -> S (cursor i64 'a)))", "[<closure>]", "")),
        (p(&[], r##"[m : (map 'k 'v) -> iter m]"##), Gives("(R -> R (forall S 'a 'b . S (map 'a 'b) -> S (cursor 'a 'b)))", "[<closure>]", "")),
        (p(&[], r##"[c -> next c]"##), Gives("(R -> R (forall S 'a 'b . S (cursor 'a 'b) -> S (cursor 'a 'b) 'b 'a))", "[<closure>]", "")),
        (p(&[], r##"\it [v : (vec 'a) -> iter v]; it #[1]; it #["a"]"##), Gives("(R -> R (cursor i64 i64) (cursor i64 str))", "[<cursor 0 #['a']>, <cursor 0 #[1]>]", "")),
        (p(&[], r##"\it [v -> iter v]; it #[1]; it #[2 3]"##), Gives("(R -> R (cursor i64 i64) (cursor i64 i64))", "[<cursor 0 #[2 3]>, <cursor 0 #[1]>]", "")),
        (p(&[], r##"\it [v -> iter v]; it #[1]; it #{1 2}"##), Fails("Type error: Cannot unify (map i64 i64) with (vec i64)")),
        (p(&[], r##"\it [v -> iter v]; it #[1]; it #["a"]"##), Fails("Type error: Cannot unify str with i64")),
        (p(&[], r##"iter #(1 2)"##), Fails("Type error: iter: (tuple i64 i64) is not a vector or a map")),
        (p(&[], r##"iter 5"##), Fails("Type error: iter: i64 is not a vector or a map")),
        (p(&[], r##"iter "abc""##), Fails("Type error: iter: str is not a vector or a map")),
        (p(&[], r##"iter iter #[1]"##), Fails("Type error: iter: (cursor i64 i64) is not a vector or a map")),
        (p(&[], r##"next #[1]"##), Fails("Type error: Cannot unify (vec i64) with (cursor 'a 'b)")),
        (p(&[], r##"done #{1 2}"##), Fails("Type error: Cannot unify (map i64 i64) with (cursor 'a 'b)")),
        // ---- going through
        (p(&[], r##"\sum [c acc -> if done c [acc] [next c | {k v r -> sum r + acc v}]]; sum iter #[1 2 3] 0; sum iter #{"a" 5 "b" 6} 0"##), Gives("(R -> R i64 i64)", "[11, 6]", "")),
        (p(&[], r##"\each [f c -> if done c [] [next c; \k; \v; \r; call f k v; each f r]]; each [k v -> print "%s=%d" k v] iter #{"b" 1 "a" 2}; each [i s -> print "%d:%s" i s] iter #["x" "y"]"##), Gives("(R -> R)", "[]", "a=2\nb=1\n0:x\n1:y\n")),
        (p(&[], r##"\fold [f : (A 'v 'k 'acc -> A 'acc) acc c -> if done c [acc] [next c; \k; \v; \r; fold [f] (f acc k v) r]]; fold [acc k v -> + acc v] 0 iter #[1 2 3]; fold [acc k v -> "%s%s" acc k] "" iter #{"x" 1 "y" 2}"##), Gives("(R -> R i64 str)", "['xy', 6]", "")),
        (p(&[LIST], r##"\keys [c -> if done c [nil] [next c | {k v r -> cons k keys r}]]; keys iter #{3 "c" 1 "a" 2 "b"}"##), Gives("(R -> R (list i64))", "[(cons 1 (cons 2 (cons 3 nil)))]", "")),
        (p(&[], r##"\m #{1 "a"}; \c iter m; \m2 m.put 0 "z"; next c; next iter m2"##), Gives("(R -> R (cursor i64 str) str i64 (cursor i64 str) str i64)", "[0, 'z', <cursor 1 #{0 'z' 1 'a'}>, 1, 'a', <cursor 1 #{1 'a'}>]", "")),
        // ---- cursors are values: one is where it is whatever is made from it, and they compare
        (p(&[], r##"= iter #[1] iter #[1]; = iter #[1] iter #[2]; = iter #[1 2] (next iter #[1 2] | {k v r -> r})"##), Gives("(R -> R bool bool bool)", "[0, 0, 1]", "")),
        (p(&[], r##"\c : (cursor i64 str) iter #["a"]; \d : (cursor i64 str) iter #{0 "a"}; = c d; #{d 2 c 1}"##), Gives("(R -> R bool (map (cursor i64 str) i64))", "[#{<cursor 0 #['a']> 1 <cursor 0 #{0 'a'}> 2}, 0]", "")),
        (p(&[], r##"#{iter #[1] "a" (next iter #[1] | {k v r -> r}) "b"}"##), Gives("(R -> R (map (cursor i64 i64) str))", "[#{<cursor 0 #[1]> 'a' <cursor 1 #[1]> 'b'}]", "")),
        (p(&[], r##"[c : (cursor i64) -> c]"##), Fails("Type error: The type cursor takes 2 arguments, and is given 1")),
        // ---- the type cursor, and other things of the same names
        (p(&[], r##"[c : cursor -> c]"##), Fails("Type error: The type cursor takes 2 arguments, and is given 0")),
        (p(&[], r##"#type cursor {c}; 1"##), Fails("Type error: cursor cannot be declared as a type")),
        (p(&[], r##"\cursor 5; cursor"##), Gives("(R -> R i64)", "[5]", "")),
        (p(&[], r##"\iter [9]; \done 7; \next [+ 1]; next iter done"##), Gives("(R -> R i64 i64)", "[10, 7]", "")),
        (p(&[], r##"#type p {next : i64}; #type q {iter : str done : bool}; next p 4; iter q "s" #t; done q "s" #f"##), Gives("(R -> R i64 str bool)", "[0, 's', 4]", "")),
        (p(&[], r##"#type p {iter : i64}; #type q {iter : str}; iter p 4; iter q "s"; [x -> iter x]"##), Fails("Type error: Cannot tell which type the field iter is taken from (p and q have one); declare the type of the value")),
        (p(&[], r##"#type p {iter : i64}; #type q {iter : str}; iter #[1]"##), Fails("Type error: (vec i64) has no field iter")),
        (p(&[], r##"\f [c : (cursor 'k 'v) -> done c]; f iter #[1]; f iter #{"a" 1}"##), Gives("(R -> R bool bool)", "[0, 0]", "")),
        (p(&[], r##"#[iter #[1] iter #[2 3]].at 1 | next"##), Gives("(R -> R (cursor i64 i64) i64 i64)", "[0, 2, <cursor 1 #[2 3]>]", "")),
        (p(&[], r##"iter #[[x -> x]] | next | {k f r -> call f 5}"##), Gives("(R -> R i64)", "[5]", "")),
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
fn cursor_cases() {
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

/// The compiled form: one instruction for each word, after the pop that
/// brings its operand to a register; `next` leaves its three results
/// itself, as `/%` leaves its two.
#[test]
fn compiled_form() {
    let text = compile("\\c iter #[7];\ndone c; next c").unwrap().serialize();
    let code: Vec<&str> = text.lines().collect();
    #[rustfmt::skip]
    let expected = [
        "0", "q 3 0 0", "n = mark", "s = mov #7", "s = vec",
        "r0 = pop", "s = iter r0", "r2 = pop",
        "s = mov r2", "r0 = pop", "s = done r0",
        "s = mov r2", "r0 = pop", "n = next r0",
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
    let tuple = "n = mark\ns = mov #7\ns = tup\nr0 = pop\n";
    assert_eq!(run(&format!("{}s = iter r0", vector)), Ok("[<cursor 0 #[7]>]".to_string()));
    assert_eq!(run(&format!("{}r1 = iter r0\nn = next r1", map)), Ok("[1, 7, <cursor 1 #{1 7}>]".to_string()));
    assert_eq!(run(&format!("{}r1 = iter r0\ns = done r1", map)), Ok("[0]".to_string()));
    assert_eq!(run(&format!("{}s = iter r0", tuple)), Err("expected a vector or a map, found a tuple".to_string()));
    assert_eq!(run("s = iter #5"), Err("expected a vector or a map, found 5".to_string()));
    assert_eq!(run(&format!("{}s = done r0", vector)), Err("expected a cursor, found #[7]".to_string()));
    assert_eq!(run("n = next #5"), Err("expected a cursor, found 5".to_string()));
    assert_eq!(run("n = next r1"), Err("expected a cursor, found None".to_string()));
}

/// A map of 20,000 keys put in in no order is gone through in the order of
/// its keys, each key once, and a vector in the order of its positions; a
/// cursor kept from before goes on from where it was.
#[test]
fn goes_through_in_order() {
    let stack = |src: &str| outcome(src).unwrap().1;
    let src = r"\key [i -> % (* i 7919) 20011];
        \fill [m i n -> if < i n [fill (m.put (key i) i) + i 1 n] [m]];
        \all fill #{} 0 20000;
        #; (how many keys, whether each is above the one before, and whether each stands for what it was put in with)
        \walk [c n last ok -> if done c [n ok] [
            next c | {k v r -> walk r (+ n 1) k and ok and > k last = k key v}]];
        walk iter all 0 -1 #t;
        \skip [c n -> if = n 0 [c] [next c | {k v r -> skip r - n 1}]];
        \mid skip iter all 10000;
        walk mid 0 -1 #t;
        \more all.put (key 20000) 20000;
        walk mid 0 -1 #t; walk iter more 0 -1 #t";
    assert_eq!(stack(src), "[20001, 1, 10000, 1, 10000, 1, 20000, 1]");
    let items: String = (0..3000).map(|i| format!("{} ", i * 3)).collect();
    let src = format!(
        r"\walk [c n ok -> if done c [n ok] [next c | {{k v r -> walk r (+ n 1) and ok and = k n = v * 3 k}}]];
        walk iter #[{}] 0 #t",
        items
    );
    assert_eq!(stack(&src), "[3000, 1]");
}

/// Cursors inside what cursors go through, 100,000 deep, are compared, put
/// in order and freed without recursion.
#[test]
fn deep_cursors() {
    let stack = |src: &str| outcome(src).unwrap().1;
    let deep = r"#type t {leaf | node (cursor i64 t)};
        \grow [x i -> if = i 0 [x] [grow (node iter #[x]) - i 1]];
        \a grow leaf 100000;
        = a (grow leaf 100000);
        = a (grow leaf 99999);
        (#{}.put a 1).has (grow leaf 100000)";
    assert_eq!(stack(deep), "[1, 0, 1]");
}
