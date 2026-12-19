//! Declared types: `#type` declarations, constructors, fields, `#struct`
//! and `#match`.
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

const POINT: &str = "#type point {x : i64 y : i64}; ";
const SIZE: &str = "#type size {x : i64 y : i64}; ";
const BOX: &str = "#type box {x : str}; ";
const SHAPE: &str = "#type shape {circle r : i64 | rect w : i64 h : i64 | empty}; ";
const LIST: &str = "#type (list 'a) {nil | cons 'a (list 'a)}; ";
const OPT: &str = "#type (opt 'a) {none | some 'a}; ";
const PAIR: &str = "#type (pair 'a 'b) {fst : 'a snd : 'b}; ";

/// A program: declarations, then code.
fn p(decls: &[&str], code: &str) -> String {
    format!("{}{}", decls.concat(), code)
}

#[rustfmt::skip]
fn cases() -> Vec<(String, Want)> {
    vec![
        // ---- declarations and constructors
        (p(&[POINT], r##"point 1 2"##), Gives("(R -> R point)", "[(point 1 2)]", "")),
        (p(&[POINT], r##"[point]"##), Gives("(R -> R (forall S . S i64 i64 -> S point))", "[<closure>]", "")),
        (p(&[POINT], r##"point "a" 2"##), Fails("Type error: Cannot unify str with i64")),
        (p(&[POINT], r##"\mk [point]; mk 1 2"##), Gives("(R -> R point)", "[(point 1 2)]", "")),
        (p(&[SHAPE], r##"circle 1; rect 2 3; empty"##), Gives("(R -> R shape shape shape)", "[empty, (rect 2 3), (circle 1)]", "")),
        (p(&[SHAPE], r##"[circle]; [rect]; [empty]"##), Gives("(R -> R (forall S . S i64 -> S shape) (forall T . T i64 i64 -> T shape) (forall U . U -> U shape))", "[<closure>, <closure>, <closure>]", "")),
        (p(&[OPT], r##"some 1; some "s"; none"##), Gives("(R -> R (opt i64) (opt str) (opt 'a))", "[none, (some 's'), (some 1)]", "")),
        (p(&[OPT], r##"some some none"##), Gives("(R -> R (opt (opt (opt 'a))))", "[(some (some none))]", "")),
        (p(&[LIST], r##"cons 1 cons 2 nil"##), Gives("(R -> R (list i64))", "[(cons 1 (cons 2 nil))]", "")),
        (p(&[LIST], r##"cons 1 cons "s" nil"##), Fails("Type error: Cannot unify str with i64")),
        (p(&[LIST], r##"cons [+ 1] nil"##), Gives("(R -> R (list (S i64 -> S i64)))", "[(cons <closure> nil)]", "")),
        (p(&[PAIR], r##"pair 1 "s""##), Gives("(R -> R (pair i64 str))", "[(pair 1 's')]", "")),
        (p(&[PAIR], r##"\swap [p -> pair snd p fst p]; swap pair 1 "s""##), Gives("(R -> R (pair str i64))", "[(pair 's' 1)]", "")),
        (p(&[], r##"#type unit {unit}; unit"##), Gives("(R -> R unit)", "[unit]", "")),
        (p(&[], r##"#type wrap {wrap i64}; wrap 5"##), Gives("(R -> R wrap)", "[(wrap 5)]", "")),
        (p(&[], r##"#type wrap {i64}; i64"##), Gives("(R -> R wrap)", "[i64]", "")),
        (p(&[], r##"#type t {a | b i64 | c x : i64 str}; a; b 1; c 2 "s""##), Gives("(R -> R t t t)", "[(c 2 's'), (b 1), a]", "")),
        (p(&[], r##"#type tree {leaf | node tree i64 tree}; node node leaf 1 leaf 2 leaf"##), Gives("(R -> R tree)", "[(node (node leaf 1 leaf) 2 leaf)]", "")),
        (p(&[], r##"#type a {mka b}; #type b {mkb | more a}; mka more mka mkb"##), Gives("(R -> R a)", "[(mka (more (mka mkb)))]", "")),
        (p(&[], r##"#type + {+ i64}; + 1"##), Gives("(R -> R +)", "[(+ 1)]", "")),
        (p(&[], r##"#type p {x : i64} 7"##), Gives("(R -> R i64)", "[7]", "")),
        // ---- fields
        (p(&[POINT], r##"x point 1 2; y point 1 2"##), Gives("(R -> R i64 i64)", "[2, 1]", "")),
        (p(&[POINT], r##"\p point 1 2; p.x"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[POINT], r##"\p point 1 2; + (p.x) (p.y)"##), Gives("(R -> R i64)", "[3]", "")),
        (p(&[POINT], r##"\p point 1 2; + p.x p.y; print "%d,%d" p.x p.y"##), Gives("(R -> R i64)", "[3]", "1,2\n")),
        (p(&[POINT], r##"x (point 1 2) : point; (point 1 2) : i64"##), Fails("Type error: Cannot unify point with i64")),
        (p(&[POINT], r##"\p point 1 2; p.x : i64; p : point"##), Gives("(R -> R i64 point)", "[(point 1 2), 1]", "")),
        (p(&[POINT], r##"\p point 1 2; p.x : str"##), Fails("Type error: Cannot unify i64 with str")),
        (p(&[POINT], r##"point 3 4 | x"##), Gives("(R -> R i64)", "[3]", "")),
        (p(&[POINT], r##"[x]"##), Gives("(R -> R (forall S . S point -> S i64))", "[<closure>]", "")),
        (p(&[POINT], r##"x 5"##), Fails("Type error: Cannot unify i64 with point")),
        (p(&[POINT], r##"\x 9; x"##), Gives("(R -> R i64)", "[9]", "")),
        (p(&[POINT], r##"\p point 1 2; {x -> p.x} 5"##), Fails("Type error: Method calls must take at least one argument (the receiver)")),
        (p(&[PAIR], r##"fst pair 1 "s"; snd pair 1 "s""##), Gives("(R -> R i64 str)", "['s', 1]", "")),
        (p(&[PAIR], r##"\p pair pair 1 2 "s"; p.fst.snd"##), Gives("(R -> R i64)", "[2]", "")),
        (p(&[PAIR], r##"[fst]"##), Gives("(R -> R (forall S 'a 'b . S (pair 'a 'b) -> S 'a))", "[<closure>]", "")),
        (p(&[], r##"#type t {a x : i64 | b x : i64 y : str}; x a 1; x b 2 "s""##), Gives("(R -> R i64 i64)", "[2, 1]", "")),
        (p(&[], r##"#type t {a x : i64 | b x : i64 y : str}; y b 2 "s""##), Fails("Type error: Unbound word: y (a field of b, but not of every constructor of t with the same type; use #match)")),
        (p(&[], r##"#type t {a x : i64 | b x : str}; x a 1"##), Fails("Type error: Unbound word: x (a field of a, but not of every constructor of t with the same type; use #match)")),
        (p(&[], r##"#type f {run : (forall A . A i64 -> A i64)}; \v f [+ 1]; call run v 5"##), Gives("(R -> R i64)", "[6]", "")),
        (p(&[], r##"#type f {run : (forall A . A i64 -> A i64)}; \v f [+ 1]; \g run v; g 1"##), Gives("(R -> R i64 (S i64 -> S i64))", "[<closure>, 1]", "")),
        (p(&[], r##"#type f {run : (forall A . A i64 -> A i64)}; f [print]"##), Fails("Type error: (forall R . R str -> R) is not as polymorphic as (forall S . S i64 -> S i64)\n  (Cannot unify i64 with str)")),
        (p(&[], r##"#type f {run : (forall A 'x . A 'x -> A 'x 'x)}; \v f [dup]; call run v 1; call run v "s""##), Gives("(R -> R i64 i64 str str)", "['s', 's', 1, 1]", "")),
        // ---- fields that several types have
        (p(&[POINT, SIZE], r##"x point 1 2; x size 3 4; y size 3 4"##), Gives("(R -> R i64 i64 i64)", "[4, 3, 1]", "")),
        (p(&[POINT, SIZE, BOX], r##"x box "s"; x point 1 2"##), Gives("(R -> R str i64)", "[1, 's']", "")),
        (p(&[POINT, SIZE], r##"\p point 1 2; \s size 3 4; + (p.x) (s.y)"##), Gives("(R -> R i64)", "[5]", "")),
        (p(&[POINT, SIZE, BOX], r##"+ 1 x box "s""##), Fails("Type error: Cannot unify str with i64")),
        (p(&[POINT, SIZE], r##"x 5"##), Fails("Type error: i64 has no field x")),
        (p(&[POINT, SIZE], r##"x "s""##), Fails("Type error: str has no field x")),
        (p(&[POINT, SIZE], r##"[x]"##), Fails("Type error: Cannot tell which type the field x is taken from (point and size have one); declare the type of the value")),
        (p(&[POINT, SIZE], r##"[p -> x p]"##), Fails("Type error: Cannot tell which type the field x is taken from (point and size have one); declare the type of the value")),
        (p(&[POINT, SIZE], r##"[p : size -> x p]"##), Gives("(R -> R (forall S . S size -> S i64))", "[<closure>]", "")),
        (p(&[POINT, SIZE], r##"call [p -> x p] size 5 6"##), Gives("(R -> R i64)", "[5]", "")),
        (p(&[POINT, SIZE], r##"\getx [p -> x p]; getx point 1 2"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[POINT, SIZE], r##"\getx [p -> x p]; getx point 1 2; getx size 3 4"##), Fails("Type error: Cannot unify size with point")),
        (p(&[POINT, SIZE], r##"\getx [p -> x p]; 1"##), Fails("Type error: Cannot tell which type the field x is taken from (point and size have one); declare the type of the value")),
        (p(&[POINT, SIZE], r##"\getx [p : point -> x p]; getx point 1 2"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[POINT, SIZE], r##"\getx : (A size -> A i64) [x]; getx size 1 2"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[POINT, SIZE], r##"\getx : (A size -> A str) [x]; getx size 1 2"##), Fails("Type error: Cannot unify i64 with str")),
        (p(&[POINT, SIZE], r##"\getx : (A 'p -> A i64) [x]; getx size 1 2"##), Fails("Type error: (forall R . R 'a -> R i64) is not as polymorphic as (forall S 'b . S 'b -> S i64): its type is fixed by its surroundings.\n  (A polymorphic argument must be a quote literal, or a quote around a polymorphic word, passed directly.)")),
        (p(&[POINT, SIZE, BOX], r##"\f [p q -> + x p y q]; f point 1 2 size 3 4"##), Gives("(R -> R i64)", "[5]", "")),
        (p(&[POINT, SIZE, BOX], r##"\f [p -> + 1 x p]; f box "s""##), Fails("Type error: Cannot unify str with i64")),
        (p(&[POINT, SIZE], r##"\f [n p -> if = n 0 [x p] [f - n 1 p]]; f 3 point 7 8"##), Gives("(R -> R i64)", "[7]", "")),
        (p(&[POINT, SIZE], r##"\f [n p -> if = n 0 [y p] [g - n 1 p]]; \g [n p -> if = n 0 [x p] [f - n 1 p]]; f 2 size 1 2"##), Gives("(R -> R i64)", "[2]", "")),
        (p(&[POINT, SIZE], r##"\ap [g v -> call g v]; ap [x] point 1 2"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[POINT, SIZE], r##"\outer [n -> \inner [p -> + n x p]; inner point 1 2]; outer 5"##), Gives("(R -> R i64)", "[6]", "")),
        (p(&[POINT, SIZE, OPT], r##"\f [#match {none [0] | some [x]}]; f some size 5 6"##), Gives("(R -> R i64)", "[5]", "")),
        (p(&[POINT, SIZE, LIST], r##"\sum [#match {nil [0] | cons [h t -> + x h sum t]}]; sum cons point 1 2 cons point 3 4 nil"##), Gives("(R -> R i64)", "[4]", "")),
        (p(&[POINT, SIZE, LIST], r##"\sum [#match {nil [0] | cons [h t -> + x h sum t]}]; sum cons point 1 2 cons size 3 4 nil"##), Fails("Type error: Cannot unify size with point")),
        (p(&[], r##"#type (cell 'a) {x : 'a}; #type box {x : str}; x x cell cell 3; x x cell box "s""##), Gives("(R -> R i64 str)", "['s', 3]", "")),
        (p(&[], r##"#type (cell 'a) {x : 'a}; #type box {x : str}; \f [p -> x x p]; f cell box "s""##), Gives("(R -> R str)", "['s']", "")),
        (p(&[], r##"#type (cell 'a) {x : 'a}; #type box {x : str}; \tw [g : (forall A 'q . A (cell 'q) -> A 'q) -> g cell 1 g cell "s"]; tw [x]"##), Fails("Type error: (forall R . R (cell 'a) -> R 'a) is not as polymorphic as (forall S 'b . S (cell 'b) -> S 'b): its type is fixed by its surroundings.\n  (A polymorphic argument must be a quote literal, or a quote around a polymorphic word, passed directly.)")),
        (p(&[], r##"#type a {x : i64}; #type b {mk1 x : i64 | mk2 x : i64}; #type c {c1 x : i64 | c2}; x mk2 5; x a 6"##), Gives("(R -> R i64 i64)", "[6, 5]", "")),
        (p(&[], r##"#type a {x : i64}; #type b {mk1 x : i64 | mk2 x : i64}; #type c {c1 x : i64 | c2}; x c1 5"##), Fails("Type error: c has no field x")),
        (p(&[], r##"#type a {drop : i64}; #type b {drop : str}; drop a 1; drop b "s""##), Gives("(R -> R i64 str)", "['s', 1]", "")),
        // ---- #struct
        (p(&[POINT], r##"#struct point {x : 1 y : 2}"##), Gives("(R -> R point)", "[(point 1 2)]", "")),
        (p(&[POINT], r##"#struct point {y : 2 x : 1}"##), Gives("(R -> R point)", "[(point 1 2)]", "")),
        (p(&[POINT], r##"#struct point {y : print "y"; 2 x : print "x"; 1}"##), Gives("(R -> R point)", "[(point 1 2)]", "x\ny\n")),
        (p(&[POINT], r##"#struct point {x : + 1 2 y : * 3 4}"##), Gives("(R -> R point)", "[(point 3 12)]", "")),
        (p(&[POINT], r##"#struct point {x : \v 5; + v 1 y : 1 | + 1}"##), Gives("(R -> R point)", "[(point 6 2)]", "")),
        (p(&[POINT], r##"\p point 1 2; #struct point {x : p.y y : p.x}"##), Gives("(R -> R point)", "[(point 2 1)]", "")),
        (p(&[POINT], r##"x #struct point {x : 7 y : 8}"##), Gives("(R -> R i64)", "[7]", "")),
        (p(&[POINT], r##"#struct point {x : 7 y : 8}.x"##), Gives("(R -> R i64)", "[7]", "")),
        (p(&[POINT], r##"#struct point {x : (x #struct point {x : 7 y : 8}) y : 0}"##), Gives("(R -> R point)", "[(point 7 0)]", "")),
        (p(&[POINT], r##"\mk [a -> #struct point {x : a y : a}]; mk 3"##), Gives("(R -> R point)", "[(point 3 3)]", "")),
        (p(&[SHAPE], r##"#struct rect {h : 2 w : 1}; #struct circle {r : 5}; #struct empty {}"##), Gives("(R -> R shape shape shape)", "[empty, (circle 5), (rect 1 2)]", "")),
        (p(&[PAIR], r##"#struct pair {snd : "s" fst : [1]}"##), Gives("(R -> R (pair (S -> S i64) str))", "[(pair <closure> 's')]", "")),
        (p(&[POINT], r##"#struct point {x : 1}"##), Fails("Type error: #struct: the field y of point is not given")),
        (p(&[POINT], r##"#struct point {x : 1 y : 2 x : 3}"##), Fails("Type error: #struct: the field x is given twice")),
        (p(&[POINT], r##"#struct point {x : 1 z : 2 y : 3}"##), Fails("Type error: #struct: point has no field z")),
        (p(&[POINT], r##"#struct size {x : 1 y : 2}"##), Fails("Type error: #struct: size is not a constructor")),
        (p(&[POINT], r##"#struct point {x : "s" y : 2}"##), Fails("Type error: Cannot unify str with i64")),
        (p(&[POINT], r##"#struct point {x : + y : 2} 1"##), Fails("Type error: #struct: the value of a field cannot take arguments from outside it")),
        (p(&[POINT], r##"#struct point {x : 1 2 y : 2}"##), Fails("Type error: #struct: the value of a field must be exactly one value")),
        (p(&[POINT], r##"#struct point {x : y : 2}"##), Fails("Syntax error: Missing value for the field x")),
        (p(&[POINT], r##"#struct point {x : 1 y : }"##), Fails("Syntax error: Missing value for the field y")),
        (p(&[POINT], r##"[#struct point {x : 1 y : +}]"##), Fails("Type error: #struct: the value of a field cannot take arguments from outside it")),
        // (a value takes nothing from outside it, not through a bracket that runs first in it either)
        (p(&[POINT], r##"#struct point {x : {a -> a} y : 2} 7"##), Fails("Type error: #struct: the value of a field cannot take arguments from outside it")),
        (p(&[POINT], r##"#struct point {x : 1 y : {a -> a}} 7"##), Fails("Type error: #struct: the value of a field cannot take arguments from outside it")),
        (p(&[POINT], r##"\f [#struct point {x : {a -> a} y : 2}]; f 7"##), Fails("Type error: #struct: the value of a field cannot take arguments from outside it")),
        (p(&[POINT], r##"#struct point {x : ({a -> a}) y : 2} 7"##), Fails("Type error: Paren bodies cannot require arguments")),
        (p(&[POINT], r##"#struct point {x : (+ 1) y : 2} 7"##), Fails("Type error: Paren bodies cannot require arguments")),
        (p(&[POINT], r##"#struct point {x : {a b -> a} y : 2} 7 8"##), Fails("Type error: #struct: the value of a field cannot take arguments from outside it")),
        (p(&[POINT], r##"#struct point {x : {a -> a} 5 y : {+ 1 2}}"##), Gives("(R -> R point)", "[(point 5 3)]", "")),
        (p(&[POINT], r##"#struct point {x : ({a -> a} 5) y : {b -> b} 2}"##), Gives("(R -> R point)", "[(point 5 2)]", "")),
        (p(&[POINT], r##"#struct point {x : (1) y : {{2}}}"##), Gives("(R -> R point)", "[(point 1 2)]", "")),
        (p(&[POINT], r##"\mk [a -> #struct point {x : {b -> b} a y : (a)}]; mk 3"##), Gives("(R -> R point)", "[(point 3 3)]", "")),
        (p(&[POINT], r##"#struct point {x : 1 y : 2 ]"##), Fails("Syntax error: Expected '}', saw ']'")),
        (p(&[POINT], r##"#struct point {x 1}"##), Fails("Syntax error: Expected ':' after the field x, saw '1'")),
        (p(&[POINT], r##"#struct point"##), Fails("Syntax error: Expected '{' after #struct point, saw 'EOF'")),
        (p(&[POINT], r##"#struct {x : 1}"##), Fails("Syntax error: Expected the name of a constructor, saw '{'")),
        (p(&[OPT], r##"#struct some {x : 1}"##), Fails("Type error: #struct: some has a field without a name, so its fields can only be given in order: some ...")),
        (p(&[POINT], r##"\point 5; #struct point {x : point y : point}"##), Gives("(R -> R point)", "[(point 5 5)]", "")),
        // ---- #match
        (p(&[SHAPE], r##"\area [#match {circle [r -> * 3 * r r] | rect [*] | empty [0]}]; area circle 2; area rect 3 4; area empty"##), Gives("(R -> R i64 i64 i64)", "[0, 12, 12]", "")),
        (p(&[SHAPE], r##"#match {circle [r -> r] | rect [w h -> + w h] | empty [0]} rect 3 4"##), Gives("(R -> R i64)", "[7]", "")),
        (p(&[SHAPE], r##"#match {circle [] | rect [+] | empty [0]} circle 9"##), Gives("(R -> R i64)", "[9]", "")),
        (p(&[SHAPE], r##"rect 3 4 | #match {circle [] | rect [+] | empty [0]}"##), Gives("(R -> R i64)", "[7]", "")),
        (p(&[SHAPE], r##"[#match {circle [] | rect [+] | empty [0]}]"##), Gives("(R -> R (forall S . S shape -> S i64))", "[<closure>]", "")),
        (p(&[SHAPE], r##"#match {circle [r -> "c"] | #else [s -> "other"]} empty"##), Gives("(R -> R str)", "['other']", "")),
        (p(&[SHAPE], r##"#match {circle [r -> circle + r 1] | #else []} circle 1; #match {circle [r -> circle + r 1] | #else []} empty"##), Gives("(R -> R shape shape)", "[empty, (circle 2)]", "")),
        (p(&[SHAPE], r##"#match {rect [w h -> w] | #else [s -> 0]} circle 1"##), Gives("(R -> R i64)", "[0]", "")),
        (p(&[SHAPE], r##"#match {circle [r -> r] | rect [w h -> w]} empty"##), Fails("Type error: #match: no arm for empty of the type shape (add one, or an #else arm)")),
        (p(&[SHAPE], r##"#match {circle [r -> r] | rect [w h -> w] | empty ["s"]} empty"##), Fails("Type error: Cannot unify str with i64")),
        (p(&[SHAPE], r##"#match {circle [r -> r] | circle [r -> 1] | #else [s -> 0]} empty"##), Fails("Type error: #match: there are two arms for circle")),
        (p(&[SHAPE], r##"#match {circle [r -> r] | rect [w -> w] | empty [0]} empty"##), Fails("Type error: Stack depth mismatch: R i64 would have to contain itself")),
        (p(&[SHAPE], r##"#match {circle [r -> r] | rect [w h -> w] | empty [0]} 5"##), Fails("Type error: Cannot unify i64 with shape")),
        (p(&[SHAPE, OPT], r##"#match {circle [r -> r] | none [0]} empty"##), Fails("Type error: #match: circle is a constructor of shape, and none of opt")),
        (p(&[SHAPE], r##"#match {circle [r -> r] | square [0]} empty"##), Fails("Type error: #match: square is not a constructor")),
        (p(&[SHAPE], r##"#match {#else [s -> 0]} empty"##), Fails("Type error: #match: at least one arm must be for a constructor")),
        (p(&[SHAPE], r##"#match {circle [r : str -> r] | #else [s -> "s"]} empty"##), Fails("Type error: Cannot unify i64 with str")),
        (p(&[SHAPE], r##"#match {circle [r : i64 -> r] | rect [w : i64 h : i64 -> w] | empty [0] | #else [s -> 1]} empty"##), Gives("(R -> R i64)", "[0]", "")),
        (p(&[SHAPE], r##"10 | {n -> #match {circle [r -> + n r] | #else [s -> n]} circle 1}"##), Gives("(R -> R i64)", "[11]", "")),
        (p(&[SHAPE], r##"\f [n -> [s -> #match {circle [r -> + n r] | #else [o -> n]} s]]; call f 10 circle 5"##), Gives("(R -> R i64)", "[15]", "")),
        (p(&[SHAPE], r##"\f [#match {circle [r -> [+ r]] | #else [o -> [+ 0]]}]; call f circle 5 1"##), Gives("(R -> R i64)", "[6]", "")),
        (p(&[SHAPE], r##"\f [#match {circle [r -> \sq [* r r]; sq] | #else [o -> \g [h]; \h [7]; g]}]; f circle 3; f empty"##), Gives("(R -> R i64 i64)", "[7, 9]", "")),
        (p(&[OPT], r##"\get [d -> #match {none [d] | some []}]; get 0 some 5; get 0 none; get "x" none"##), Gives("(R -> R i64 i64 str)", "['x', 0, 5]", "")),
        (p(&[OPT], r##"#match {none [0] | some [#match {none [1] | some [x -> x]}]} some some 7"##), Gives("(R -> R i64)", "[7]", "")),
        (p(&[OPT], r##"#match {some [x -> x] | none [0]} some "s""##), Fails("Type error: Cannot unify str with i64")),
        (p(&[OPT], r##"\f : (A 'x (opt 'x) -> A 'x) [#match {none [] | some [v d -> v]}]; f some 1 2; f none "d""##), Gives("(R -> R i64 str)", "['d', 1]", "")),
        (p(&[LIST], r##"\len [#match {nil [0] | cons [h t -> + 1 len t]}]; len cons 1 cons 2 nil; len nil"##), Gives("(R -> R i64 i64)", "[0, 2]", "")),
        (p(&[LIST], r##"\map [f l -> #match {nil [nil] | cons [h t -> cons call f h map f t]} l]; map [* 2] cons 1 cons 2 nil"##), Gives("(R -> R (list i64))", "[(cons 2 (cons 4 nil))]", "")),
        (p(&[LIST], r##"\rev [acc -> #match {nil [acc] | cons [h t -> rev cons h acc t]}]; rev nil cons 1 cons 2 cons 3 nil"##), Gives("(R -> R (list i64))", "[(cons 3 (cons 2 (cons 1 nil)))]", "")),
        (p(&[LIST], r##"\count [n -> if = n 0 [nil] [cons n count - n 1]]; \sum [acc -> #match {nil [acc] | cons [h t -> sum + acc h t]}]; sum 0 count 100000"##), Gives("(R -> R i64)", "[5000050000]", "")),
        (p(&[POINT], r##"#match {point [x y -> + x y]} point 3 4"##), Gives("(R -> R i64)", "[7]", "")),
        (p(&[POINT], r##"#match {point [-]} point 3 4"##), Gives("(R -> R i64)", "[-1]", "")),
        (p(&[POINT], r##"\x 5; #match {point [x y -> x]} point 3 4; x"##), Gives("(R -> R i64 i64)", "[5, 3]", "")),
        (p(&[], r##"#type e {a | b | c | d}; \n [#match {a [1] | b [2] | c [3] | d [4]}]; n a; n b; n c; n d"##), Gives("(R -> R i64 i64 i64 i64)", "[4, 3, 2, 1]", "")),
        (p(&[], r##"#type e {a | b | c | d}; \n [#match {c [3] | a [1] | #else [x -> 0]}]; n a; n b; n c; n d"##), Gives("(R -> R i64 i64 i64 i64)", "[0, 3, 0, 1]", "")),
        (p(&[], r##"#type e {a | b | c | d}; \n [#match {d [4] | c [3] | b [2] | a [1]}]; n a; n b; n c; n d"##), Gives("(R -> R i64 i64 i64 i64)", "[4, 3, 2, 1]", "")),
        // ---- types in declarations
        (p(&[OPT], r##"\x : (opt i64) some 1; x"##), Gives("(R -> R (opt i64))", "[(some 1)]", "")),
        (p(&[OPT], r##"\x : (opt str) some 1; x"##), Fails("Type error: Cannot unify i64 with str")),
        (p(&[OPT], r##"\x : opt some 1; x"##), Fails("Type error: The type opt takes 1 argument, and is given 0")),
        (p(&[OPT], r##"\x : (opt i64 i64) some 1; x"##), Fails("Type error: The type opt takes 1 argument, and is given 2")),
        (p(&[OPT], r##"\x : (opt (opt i64)) some none; x"##), Gives("(R -> R (opt (opt i64)))", "[(some none)]", "")),
        (p(&[OPT], r##"\f : (A (opt 'x) -> A bool) [#match {none [#f] | some [v -> #t]}]; f some 1; f none"##), Gives("(R -> R bool bool)", "[0, 1]", "")),
        (p(&[OPT], r##"[o : (opt i64) -> o]"##), Gives("(R -> R (forall S . S (opt i64) -> S (opt i64)))", "[<closure>]", "")),
        (p(&[POINT], r##"\p : point point 1 2; p"##), Gives("(R -> R point)", "[(point 1 2)]", "")),
        (p(&[POINT], r##"\p : (point) point 1 2; p"##), Gives("(R -> R point)", "[(point 1 2)]", "")),
        (p(&[POINT], r##"\p : (point i64) point 1 2; p"##), Fails("Type error: The type point takes no arguments, and is given 1")),
        (p(&[POINT], r##"\p : (i64) 1; p"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[POINT], r##"\p : (i64 str) 1; p"##), Fails("Type error: The type i64 takes no arguments, and is given 1")),
        (p(&[POINT], r##"5 : point"##), Fails("Type error: Cannot unify i64 with point")),
        (p(&[], r##"\x : foo 5; x"##), Fails("Type error: Unknown type: foo")),
        (p(&[], r##"[x : foo -> x]"##), Fails("Type error: Unknown type: foo")),
        (p(&[], r##"5 : foo"##), Fails("Type error: Unknown type: foo")),
        // the types of integers: a number written must be one of its type
        (p(&[], r##"\x 300 : u8; x"##), Fails("Type error: The number 300 is not a u8: 0 to 255")),
        (p(&[], r##"\x -129 : i8; \y 70000 : i16; 1"##), Fails("Type error: The number -129 is not an i8: -128 to 127")),
        (p(&[], r##"+ (1 : u8) (2 : i8)"##), Fails("Type error: Cannot unify i8 with u8")),
        (p(&[], r##"\double [x -> + x x]; double (5 : u8); double (7 : i16)"##), Fails("Type error: Cannot unify i16 with u8")),
        // u64, and the types of numbers with a fraction
        (p(&[], r##"\x 18446744073709551615; x"##), Fails("Type error: The number 18446744073709551615 is not an i64: -9223372036854775808 to 9223372036854775807")),
        (p(&[], r##"\x 18446744073709551615 : u64; - x 1u64"##), Gives("(R -> R u64)", "[18446744073709551614]", "")),
        (p(&[], r##"\x -1 : u64; x"##), Fails("Type error: The number -1 is not a u64: 0 to 18446744073709551615")),
        (p(&[], r##"300u8"##), Fails("Type error: The number 300 is not a u8: 0 to 255")),
        (p(&[], r##"1.5 2.5e-1 1e3 -0.5 1_000.25 7f32"##), Gives("(R -> R f32 f64 f64 f64 f64 f64)", "[1.5, 0.25, 1e+03, -0.5, 1000.25, 7.0]", "")),
        (p(&[], r##"0.1f32 1e40f32 1e999 1.5e300"##), Gives("(R -> R f64 f64 f32 f32)", "[0.10000000149011612, inf, inf, 1.5e+300]", "")),
        (p(&[], r##"+ 1 1.5"##), Fails("Type error: Cannot unify f64 with i64")),
        (p(&[], r##"\x 5 : f64; x"##), Fails("Type error: Cannot unify i64 with f64")),
        (p(&[], r##"\x 1.5 : u8; x"##), Fails("Type error: Cannot unify f64 with u8")),
        (p(&[], r##"+ 1.5 "a""##), Fails("Type error: Cannot unify str with f64")),
        (p(&[], r##"/% 7.5 2.0"##), Fails("Type error: Cannot unify f64 with i64")),
        (p(&[], r##"+ (1.5 : f32) (2.5 : f64)"##), Fails("Type error: Cannot unify f64 with f32")),
        (p(&[], r##"\double [x -> + x x]; double 1.5; double 2"##), Fails("Type error: Cannot unify i64 with f64")),
        (p(&[], r##"\double [x -> + x x]; double 1.5f64 double 0.1f32"##), Fails("Type error: Cannot unify f64 with f32")),
        (p(&[], r##"\double [x -> + x x]; double 0.1f32"##), Gives("(R -> R f32)", "[0.20000000298023224]", "")),
        (p(&[], r##""%d" 1.5"##), Fails("Type error: Cannot unify f64 with i64")),
        (p(&[], r##""%f" 1"##), Fails("Type error: Cannot unify i64 with f64")),
        (p(&[], r##""%.2f %e %g %g" 2.675 1234.5 0.0001 1e-5"##), Gives("(R -> R str)", "['2.67 1.234500e+03 0.0001 1e-05']", "")),
        (p(&[], r##"f64 7 f32 7u8 u64 7.9 i8 -7.9 f64 0.5f32"##), Gives("(R -> R f64 i8 u64 f32 f64)", "[7.0, 7.0, 7, -7, 0.5]", "")),
        (p(&[], r##"u8 300.5"##), Gives("(R -> R u8)", "VM: u8: 300.5 is not one (0 to 255)", "")),
        (p(&[], r##"- 1u64 2"##), Gives("(R -> R u64)", "VM: integer overflow", "")),
        (p(&[], r##"= 0.0 -0.0 = (/ 0.0 0.0) / 0.0 0.0 < 1.5 2.5"##), Gives("(R -> R bool bool bool)", "[1, 0, 1]", "")),
        (p(&[], r##"% 5.5 2.0 % -5.5 2.0 / 1.0 0.0"##), Gives("(R -> R f64 f64 f64)", "[1.5, 0.5, inf]", "")),
        (p(&[], r##"#{1.5 "a" -0.0 "b" 0.0 "c"}"##), Gives("(R -> R (map f64 str))", "[#{-0.0 'b' 0.0 'c' 1.5 'a'}]", "")),
        (p(&[], r##"str-f64 "2.5" str-f64 "x" f64-bits 1.0 bits-f64 4611686018427387904"##), Gives("(R -> R f64 u64 f64 bool f64 bool)", "[1, 2.5, 0, 0.0, 4607182418800017408, 2.0]", "")),
        // pointers: the words that read, write and measure what one points
        // to need to know what that is, where they are used
        (p(&[], r##"null"##), Gives("(R -> R (ptr 'a))", "[<null>]", "")),
        (p(&[], r##"\b (alloc 3) : (ptr i16); b.store -5; (b.offset 2).store 7; + b.load (b.offset 2).load (b.offset 1).load item-size b"##), Gives("(R -> R i64 i16 i16)", "[2, 0, 2]", "")),
        (p(&[], r##"\b alloc 1; b.store 300u8; b.load"##), Fails("Type error: The number 300 is not a u8: 0 to 255")),
        (p(&[], r##"\b alloc 1; b.store 1.5f64; b.store 2.5f32"##), Fails("Type error: Cannot unify f32 with f64")),
        (p(&[], r##"\b alloc 1; + 1 b.load"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[], r##"\get [p -> load p]; 1"##), Fails("Type error: load: the type of what the pointer points to is not known here; say it, as in (alloc 16) : (ptr u8)")),
        (p(&[], r##"\get [p : (ptr u8) -> load p]; get str-ptr "A""##), Gives("(R -> R u8)", "[65]", "")),
        (p(&[], r##"alloc 4; 1"##), Fails("Type error: alloc: the type of what the pointer points to is not known here; say it, as in (alloc 16) : (ptr u8)")),
        (p(&[], r##"\b (alloc 1) : (ptr str); 1"##), Fails("Type error: alloc: what a pointer points to is a number or a pointer, for the words that read, write and measure it")),
        (p(&[], r##"(null : (ptr u8)).load"##), Gives("(R -> R u8)", "VM: load: a null pointer", "")),
        (p(&[], r##"(null : (ptr u8)).store 1"##), Gives("(R -> R)", "VM: store: a null pointer", "")),
        (p(&[], r##"ptr-str null"##), Gives("(R -> R str)", "VM: ptr-str: a null pointer", "")),
        (p(&[], r##"\b (alloc -1) : (ptr u8); 1"##), Gives("(R -> R i64)", "VM: alloc: -1 is not a number of items", "")),
        (p(&[], r##"\b (alloc 1) : (ptr u8); \c (alloc 1) : (ptr i16); = b c"##), Fails("Type error: Cannot unify u8 with i16")),
        (p(&[], r##"\s str-ptr "héllo"; (s.offset 3).store 0; ptr-str s s.ptr-str-n 3 byte-length "héllo" = s pointer address s"##), Gives("(R -> R bool i64 str str)", "['hé', 'hé', 6, 1]", "")),
        (p(&[], r##"\s str-ptr "ab"; (s.offset 1).store 255; ptr-str s"##), Gives("(R -> R str)", "VM: ptr-str: the bytes are not UTF-8", "")),
        (p(&[], r##"\load [x : str -> x]; \b (alloc 1) : (ptr u8); load "s" load b"##), Gives("(R -> R u8 str)", "['s', 0]", "")),
        // a dot between digits is part of a number; any other calls a word
        (p(&[], r##"\neg [x -> - 0 x]; 5.neg #[1 2].at 1 #(1.5 2).#0"##), Gives("(R -> R f64 i64 i64)", "[-5, 2, 1.5]", "")),
        (p(&[], r##"1.5u8"##), Fails("Syntax error: A number with a fraction cannot be a u8: 1.5u8")),
        (p(&[], r##"99999999999999999999"##), Fails("Syntax error: Number out of range: 99999999999999999999")),
        // a number type that a use inside words kept from an earlier pass
        // settles is the type of the arithmetic in them
        (
            p(&[], r##"\a [w -> \b [x -> \c [y -> \d [z -> if > z 250 [+ z 10] [d + z 100]]; if < y 1 [d u8 100] [c - y 1]]; if < x 1 [c 0] [b - x 1]]; if < w 1 [b 0] [a - w 1]]; a 0"##),
            Gives("(R -> R u8)", "VM: integer overflow", ""),
        ),
        // what the type of numbers was called
        (
            p(&[], r##"5 : num"##),
            Fails("Type error: Unknown type: num (the type that was num is i64: tools/numtypes.py rewrites a program)"),
        ),
        (p(&[], r##"\x 1; x : foo"##), Fails("Type error: Unknown type: foo")),
        (p(&[], r##"\f : (A foo -> A) [drop]; 1"##), Fails("Type error: Unknown type: foo")),
        (p(&[], r##"\f : (A (foo i64) -> A) [drop]; 1"##), Fails("Type error: Unknown type: foo")),
        (p(&[], r##"\f : (A B -> A) [drop]; 1"##), Fails("Type error: Unknown type: B")),
        (p(&[], r##"\x : i64 5; \s : str "s"; \b : bool #t; [a : any b : 'x -> a b]; x"##), Gives("(R -> R (forall S 'a 'b . S 'a 'b -> S 'a 'b) i64)", "[5, <closure>]", "")),
        // ---- declarations that are not well formed
        (p(&[], r##"#type p {x : i64}; #type p {y : i64}; 1"##), Fails("Type error: Type declared twice: p")),
        (p(&[], r##"#type p {x : i64}; #type q {p}; 1"##), Fails("Type error: Constructor declared twice: p")),
        (p(&[], r##"#type q {a | a}; 1"##), Fails("Type error: Constructor declared twice: a")),
        (p(&[], r##"#type i64 {x : i64}; 1"##), Fails("Type error: i64 cannot be declared as a type")),
        (p(&[], r##"#type any {x : i64}; 1"##), Fails("Type error: any cannot be declared as a type")),
        (p(&[], r##"#type p {x : foo}; 1"##), Fails("Type error: Unknown type: foo")),
        (p(&[], r##"#type p {x : 'a}; 1"##), Fails("Type error: Unknown type variable 'a in the declaration of p")),
        (p(&[], r##"#type (p 'a 'a) {x : 'a}; 1"##), Fails("Type error: Type parameter written twice in the declaration of p: 'a")),
        (p(&[], r##"#type (p 'a) {x : (q 'a)}; #type q {y : i64}; 1"##), Fails("Type error: The type q takes no arguments, and is given 1")),
        (p(&[], r##"#type p {f : (A i64 -> A i64)}; 1"##), Fails("Type error: The row variable A in the declaration of p must be bound: write (forall A . ...)")),
        (p(&[], r##"#type p {x : any}; 1"##), Fails("Type error: any cannot be written in the declaration of p")),
        (p(&[], r##"#type p {x : i64 x : str}; 1"##), Fails("Type error: Field declared twice in p: x")),
        (p(&[], r##"#type p {a x : i64 | x}; 1"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[], r##"#type p {}; 1"##), Fails("Syntax error: Invalid #type declaration: a constructor of p is missing")),
        (p(&[], r##"#type p {a | }; 1"##), Fails("Syntax error: Invalid #type declaration: a constructor of p is missing")),
        (p(&[], r##"#type p {a | x : i64}; 1"##), Fails("Syntax error: Invalid #type declaration: each constructor of p needs a name")),
        (p(&[], r##"#type p {x : i64 | b}; 1"##), Fails("Syntax error: Invalid #type declaration: each constructor of p needs a name")),
        (p(&[], r##"#type p; 1"##), Fails("Syntax error: Invalid #type declaration: expected '{' after p, saw ';'")),
        (p(&[], r##"#type {x : i64}; 1"##), Fails("Syntax error: Expected the name of a type, saw '{'")),
        (p(&[], r##"#type (p a) {x : i64}; 1"##), Fails("Syntax error: Invalid #type declaration: expected a type parameter (written 'name) or ')', saw 'a'")),
        (p(&[], r##"#type 'p {x : i64}; 1"##), Fails("Syntax error: 'p is a type variable and cannot be the name of a type")),
        (p(&[], r##"#type #match {x : i64}; 1"##), Fails("Syntax error: #match is a reserved word and cannot be the name of a type")),
        (p(&[], r##"#type p {#else}; 1"##), Fails("Syntax error: #else is a reserved word and cannot be the name of a constructor")),
        (p(&[], r##"#type p {x : i64 ]; 1"##), Fails("Syntax error: Invalid #type declaration: ']'")),
        (p(&[], r##"#type p {x : }; 1"##), Fails("Syntax error: Invalid type declaration: }")),
        (p(&[], r##"[#type p {x : i64}]"##), Fails("Syntax error: A #type declaration must be a statement of its own, outside all brackets")),
        (p(&[], r##"1 #type p {x : i64}"##), Fails("Syntax error: A #type declaration must be a statement of its own, outside all brackets")),
        (p(&[], r##"\v #type p {x : i64}; 1"##), Fails("Syntax error: A #type declaration must be a statement of its own, outside all brackets")),
        (p(&[], r##"1; #type p {x : i64}; p 2"##), Gives("(R -> R i64 p)", "[(p 2), 1]", "")),
        (p(&[], r##"p 2; #type p {x : i64}"##), Gives("(R -> R p)", "[(p 2)]", "")),
        // ---- reserved words and comments
        (p(&[], r##"\#type 5"##), Fails("Syntax error: #type is a reserved word and cannot be bound")),
        (p(&[], r##"\#struct 5"##), Fails("Syntax error: #struct is a reserved word and cannot be bound")),
        (p(&[], r##"[#match -> 1]"##), Fails("Syntax error: Expected '{' after #match, saw '->'")),
        (p(&[], r##"[x #else -> 1]"##), Fails("Syntax error: #else can only begin the last arm of a #match")),
        (p(&[], r##"#else"##), Fails("Syntax error: #else can only begin the last arm of a #match")),
        (p(&[], r##"1.#match"##), Fails("Syntax error: #match is a reserved word and cannot be called")),
        (p(&[], r##"#match"##), Fails("Syntax error: Expected '{' after #match, saw 'EOF'")),
        (p(&[], r##"#match {}"##), Fails("Syntax error: A #match needs at least one arm")),
        (p(&[], r##"#match {a}"##), Fails("Syntax error: Expected '[' after a in a #match, saw '}'")),
        (p(&[], r##"#match {a [1] b [2]}"##), Fails("Syntax error: Expected '|' or '}' after an arm of a #match, saw 'b'")),
        (p(&[], r##"#match {#else [1] | a [2]}"##), Fails("Syntax error: #else must be the last arm of a #match")),
        (p(&[], r##"#match {a [1] | }"##), Fails("Syntax error: Expected the name of a constructor, saw '}'")),
        (p(&[], r##"#match {a [1] ]"##), Fails("Syntax error: Expected '|' or '}' after an arm of a #match, saw ']'")),
        (p(&[], r##"#match {a (1)}"##), Fails("Syntax error: Expected '[' after a in a #match, saw '('")),
        (p(&[POINT], r##"1 #; #struct point {x : 1 y : 2} 7"##), Gives("(R -> R i64 i64)", "[1, 7]", "")),
        (p(&[], r##"#; #type p {x : i64}; 1"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[POINT], r##"#; #match {point [+]} point 3 4"##), Gives("(R -> R point)", "[(point 3 4)]", "")),
        (p(&[POINT], r##"#; #struct point {x : 1 y : 2} : (A -> A) 4"##), Gives("(R -> R i64)", "[4]", "")),
        (p(&[POINT], r##"#struct point {x : 1 #; y : 2 y : 3}"##), Fails("Syntax error: Invalid type declaration in a comment")),
        (p(&[POINT], r##"#struct point {x : 1 #; 5 y : 3}"##), Gives("(R -> R point)", "[(point 1 3)]", "")),
        (p(&[POINT], r##"#match {#; foo point [+]} point 3 4"##), Gives("(R -> R i64)", "[7]", "")),
        (p(&[], r##"#type p {a i64 #; str | #; b c}; a 1; c"##), Gives("(R -> R p p)", "[c, (a 1)]", "")),
        (p(&[], r##"#; #type 1"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[], r##"#; #struct 1"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[], r##"#; #match 1"##), Gives("(R -> R i64)", "[1]", "")),
        (p(&[], r##"#t #f"##), Gives("(R -> R bool bool)", "[1, 0]", "")),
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
fn data_cases() {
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

/// The compiled form of a program with declared types: the constructors
/// are listed first, a `#match` is a jump table in the function it is
/// written in, and the fields that an arm names go straight to its
/// variables.
#[test]
fn compiled_form() {
    let src = "#type shape {circle r : i64 | rect w : i64 h : i64 | empty};\n\
               \\area [#match {circle [r -> * r r] | rect [*] | empty [0]}];\n\
               area rect 3 4";
    let text = compile(src).unwrap().serialize();
    let expected = "\
1\n\
                    d circle 0 0\n\
                    d rect 1 1 2\n\
                    d empty 2\n\
                    q 3 0 0\n\
                    r0 = pop\n\
                    n = jtag r0\n\
                    n = jmp #2\n\
                    n = jmp #7\n\
                    n = jmp #12\n\
                    r2 = fld r0 #0\n\
                    s = mov r2\n\
                    r0 = mov r2\n\
                    r1 = pop\n\
                    s = mul r0 r1\n\
                    n = jmp #7\n\
                    s = fld r0 #1\n\
                    s = fld r0 #0\n\
                    r0 = pop\n\
                    r1 = pop\n\
                    s = mul r0 r1\n\
                    n = jmp #1\n\
                    s = mov #0\n\
                    q 3 0 0\n\
                    s = clos [0]0\n\
                    r2 = pop\n\
                    s = mov #4\n\
                    s = mov #3\n\
                    s = new #1\n\
                    n = call r2";
    assert_eq!(text, expected);
}

/// A program without declarations is serialized as it always was.
#[test]
fn nothing_declared() {
    let compiled = compile("+ 1 2").unwrap();
    assert!(compiled.ctors.is_empty());
    assert_eq!(compiled.serialize(), parles::serialize(&compiled.prog, compiled.entry));
}

/// A call that ends an arm of a `#match`, or a branch of `if`, in a function
/// that ends there, does not keep the function's frame: a loop of a million
/// rounds, and a list as long, run in constant space on the frame stack.
/// (Checked by the result only; `tests/deep.rs` has the lists.)
#[test]
fn loops() {
    let src = "#type (list 'a) {nil | cons 'a (list 'a)};\n\
               \\upto [acc n -> if > n 0 [upto cons n acc - n 1] [acc]];\n\
               \\sum [acc -> #match {nil [acc] | cons [h t -> sum + acc h t]}];\n\
               sum 0 upto nil 1000000";
    assert_eq!(outcome(src).unwrap().1, "[500000500000]");
}
