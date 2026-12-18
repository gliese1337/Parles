//! Modules: `#mod`, `#export`, `#import` and the names written
//! `module::name` (see `src/modules.rs`, and "Modules" in the top-level
//! README).  Each program with what it prints and its status, how it is
//! stopped, or the compiler's message.  The programs are the file
//! `main.par`; the files they import are the ones of `FILES`.

use parles::parser::Mode;
use parles::vm::{load_program, run_main, Stop};
use parles::{compile, compile_file, compile_fragment};

/// What a program should do.
enum Want {
    /// It is not compiled: the message.
    Reject(&'static str),
    /// It prints these lines and ends with this status.
    Run(&'static str, i64),
    /// Its statements outside all brackets, which the compiler runs, are
    /// stopped: the message.
    Stop(&'static str),
}
use Want::{Reject, Run, Stop as Stopped};

/// The files that there are to import, by their paths from where
/// `main.par` is.
#[rustfmt::skip]
const FILES: &[(&str, &str)] = &[
    ("geom.par", r#"#export #type shape {circle r : i64 | rect w : i64 h : i64}; \pi100 314; #export \area [s -> #match {circle [r -> / (* pi100 * r r) 100] | rect [h w -> * w h]} s]; #export #mod fmt {#export \show [s -> "area %d" area s]}; \main [argv argc -> print "geom's own main"; 7]"#),
    ("lib/text.par", r#"#import "../geom.par" as g; #export \show [n : i64 -> "i64 %d" n]; #export \describe [s -> "shape with %s" g::fmt::show s]; #export g::area g"#),
    ("lm.par", r#"#export \main [argv argc -> print "lib main"; 3]"#),
    ("ca.par", r"#import cb; #export \a 1"),
    ("cb.par", r"#import ca; #export \b 2"),
    ("one.par", r#"#export \n 1; #export \show [x : i64 -> "one"]"#),
    ("two.par", r#"#import one; #export \m + n 1; #export \show [x : i64 -> "two"]"#),
    ("dir/up.par", r#"#import "../one.par" as o; #import "./sub/../down.par"; #export \up + o::n d"#),
    ("dir/down.par", r"#export \d 10"),
    ("uses.par", r"#export \u secret"),
];

#[rustfmt::skip]
fn cases() -> Vec<(&'static str, Want)> {
    vec![
        // ---- a module keeps what it binds to itself, but for what it exports
        (r#"#mod m {\a 1; #export \b [+ a]}; \main [argv argc -> print "%d" m::b 2; 0]"#, Run("3\n", 0)),
        (r"#mod m {\a 1; #export \b [+ a]}; \main [argv argc -> m::a]", Reject("Unbound word: m::a")),
        (r"#mod m {\a 1; #export \b [+ a]}; \main [argv argc -> b 2]", Reject("Unbound word: b")),
        (r"#mod m {\a 1; #export \b [+ a]}; \main [argv argc -> a]", Reject("Unbound word: a")),
        (r#"#mod m {#export \a \b /% 17 5; \c \d /% 9 2}; \main [argv argc -> print "%d %d" m::b m::a; 0]"#, Run("3 2\n", 0)),
        (r"#mod m {#export \a \b /% 17 5; \c \d /% 9 2}; \main [argv argc -> m::c]", Reject("Unbound word: m::c")),
        (r"#mod m {}; \main [argv argc -> 5]", Run("", 5)),
        (r"#mod m {#export \x 1;}; #mod n {;; #export \y 2;;}; \main [argv argc -> + m::x n::y]", Run("", 3)),
        // ---- it sees the names around it; a file does not
        (r"\k 10; #mod m {#export \b [+ k]}; \main [argv argc -> m::b 2]", Run("", 12)),
        (r"\k 3; #mod m {#export \f [+ k]; \k 10; #export \g [+ k]}; \main [argv argc -> + m::f 0 m::g 0]", Run("", 13)),
        (r"#mod o {\k 2; #export #mod i {#export \dbl [* k]}; #export \quad [n -> i::dbl i::dbl n]}; \main [argv argc -> o::quad o::i::dbl 1]", Run("", 8)),
        (r"\n 5; #import one; \main [argv argc -> n]", Run("", 1)),
        (r#"\secret 5; #import "uses.par"; \main [argv argc -> 0]"#, Reject("Unbound word: secret")),
        // ---- modules in modules: an exported one is outer::inner outside
        (r"#mod o {#export #mod i {#export \w [n -> * n 2]}; #mod h {#export \z 1}}; \main [argv argc -> o::i::w 4]", Run("", 8)),
        (r"#mod o {#export #mod i {#export \w [n -> * n 2]}; #mod h {#export \z 1}}; \main [argv argc -> o::h::z]", Reject("Unbound word: o::h::z")),
        (r"#mod o {#mod h {#export \z 1}; #export \y h::z}; \main [argv argc -> o::y]", Run("", 1)),
        (r"#mod a {#export #mod b {#export #mod c {#export \x 7}}}; \main [argv argc -> a::b::c::x]", Run("", 7)),
        // ---- #import brings what a module exports into scope, as it is or under a name
        (r"#mod m {\a 1; #export \b [+ a]}; #import m; \main [argv argc -> b 2]", Run("", 3)),
        (r"#mod m {\a 1; #export \b [+ a]}; #import m as q; \main [argv argc -> + q::b 2 m::b 3]", Run("", 7)),
        (r"#mod m {\a 1; #export \b [+ a]}; #import m as q; \main [argv argc -> b 2]", Reject("Unbound word: b")),
        (r"#mod m {#export \b 1}; \main [argv argc -> b]; #import m", Reject("Unbound word: b")),
        (r"#mod a {#export #mod b {#export #mod c {#export \x 7}}}; #import a::b; #import a::b::c as d; \main [argv argc -> + c::x d::x]", Run("", 14)),
        (r"#mod a {#export #mod b {#export \x 7}}; #import a; \main [argv argc -> b::x]", Run("", 7)),
        (r"#mod a {#export \x 1}; #mod b {#import a; #export \y + x 1}; \main [argv argc -> + b::y 10]", Run("", 12)),
        (r"#mod a {#export \x 1}; #mod b {#import a; #export \y + x 1}; \main [argv argc -> b::x]", Reject("Unbound word: b::x")),
        // ---- some of it only
        (r"#mod m {#export \a 1; #export \b 2; #export #mod i {#export \c 3}}; #import m {a i}; \main [argv argc -> + a i::c]", Run("", 4)),
        (r"#mod m {#export \a 1; #export \b 2}; #import m {a}; \main [argv argc -> b]", Reject("Unbound word: b")),
        (r"#mod m {#export \a 1; #export \b 2}; #import m {a} as n; \main [argv argc -> n::a]", Run("", 1)),
        (r"#mod m {#export \a 1; #export \b 2}; #import m {a} as n; \main [argv argc -> n::b]", Reject("Unbound word: n::b")),
        (r"#mod m {#export \a 1; #export \b 2}; #import m {a} as n; #import n; \main [argv argc -> a]", Run("", 1)),
        (r"#mod m {#export \a 1; #export \b 2}; #import m {a} as n; #import n {b}; \main [argv argc -> 0]", Reject("#import n: b was not imported there")),
        (r"#mod m {#export \a 1}; #import m {zz}; \main [argv argc -> 0]", Reject("#import m: the module exports nothing called zz")),
        (r"#mod m {#export \a 1}; #import m {}; \main [argv argc -> a]", Reject("Unbound word: a")),
        // ---- #export before an import passes it on; a list of names exports what they mean there
        (r"#mod a {#export \x 1}; #mod b {#export #import a}; #mod c {#export #import b as bb}; \main [argv argc -> + b::x c::bb::x]", Run("", 2)),
        (r"#mod a {#export \x 1; #export \y 2}; #mod b {#export #import a {x}}; \main [argv argc -> b::x]", Run("", 1)),
        (r"#mod a {#export \x 1; #export \y 2}; #mod b {#export #import a {x}}; \main [argv argc -> b::y]", Reject("Unbound word: b::y")),
        (r"#mod a {#export \x 1}; #mod b {#import a}; \main [argv argc -> b::x]", Reject("Unbound word: b::x")),
        (r"#mod m {\a 1; \b 2; #export a b}; \main [argv argc -> + m::a m::b]", Run("", 3)),
        (r"#mod a {#export \x 1; #export #mod i {#export \y 2}}; #mod b {#import a as q; #export q::x q::i q}; \main [argv argc -> + b::x + b::i::y b::q::i::y]", Run("", 5)),
        (r"\k 5; #mod m {#export k}; \main [argv argc -> m::k]", Run("", 5)),
        (r"#mod m {#export nope}; \main [argv argc -> 0]", Reject("#export: nothing called nope is in scope")),
        (r"#mod m {#export}; \main [argv argc -> 0]", Reject("#export is followed by a statement, or by the names to export: saw '}'")),
        (r"#mod m {#export 5}; \main [argv argc -> 0]", Reject("#export is followed by a statement, or by the names to export: saw '5'")),
        (r"#export \x 1; #export x; #export #mod m {#export \y 2}; \main [argv argc -> + x m::y]", Run("", 3)),
        // ---- what a name means where the module ends is what it exports under it
        (r"#mod m {#export \v 1; #export \v [+ 1]}; #import m; \main [argv argc -> + v 1 m::v 5]", Run("", 8)),
        (r"#mod m {#export \v [+ 1]; #export \v 7}; #import m; \main [argv argc -> v]", Run("", 7)),
        (r#"#mod m {#export \v [n : i64 -> 1]; \v 7; #export \v [s : str -> 2]}; \main [argv argc -> m::v "s"]"#, Run("", 2)),
        (r"#mod m {#export \v [n : i64 -> 1]; \v 7; #export \v [s : str -> 2]}; \main [argv argc -> m::v 5]", Reject("Cannot unify i64 with str")),
        (r#"#mod m {#export \f [n : i64 -> 1]; \f [s : str -> 2]; #export \g [f "s"]}; \main [argv argc -> + m::g m::f 1]"#, Run("", 3)),
        (r#"#mod m {#export \f [n : i64 -> 1]; \f [s : str -> 2]}; \main [argv argc -> m::f "s"]"#, Reject("Cannot unify str with i64")),
        // (a name bound again to the value that it means already is exported if it was or
        // is now: the same value imported twice, or coming back from a module inside.  A
        // value that hides something else, and a word that was hidden and comes in
        // again, are exported or not as they come in then)
        (r"#mod a {#export \v 3}; #mod b {#export #import a; #import a}; \main [argv argc -> b::v]", Run("", 3)),
        (r"#mod a {#export \v 3}; #mod b {#import a; #export #import a}; \main [argv argc -> b::v]", Run("", 3)),
        (r"#mod a {#export \v 3}; #mod b {#import a; #export v; #import a {v}}; \main [argv argc -> b::v]", Run("", 3)),
        (r"#mod b {\v 0; #export v; #mod a {#export v}; #import a}; \main [argv argc -> b::v]", Run("", 0)),
        (r"#mod b {#export \v 4; #mod a {#export v}; #import a}; \main [argv argc -> b::v]", Run("", 4)),
        (r"#mod b {\v 0; #mod a {#export v}; #import a}; \main [argv argc -> b::v]", Reject("Unbound word: b::v")),
        (r"#mod a {#export \v 3}; #mod b {#export #import a; \v 0; #import a}; \main [argv argc -> b::v]", Reject("Unbound word: b::v")),
        (r"#mod a {#export \v 3}; #mod c {#export \v [n : i64 -> 1]}; #mod b {#export #import a; #import c; #import a}; \main [argv argc -> b::v]", Run("", 3)),
        // ---- an import that is repeated has no effect: what the names mean is what it was
        (r"#mod a {#export \f [n : i64 -> 1]}; #import a; \f [n : i64 -> 2]; #import a; \main [argv argc -> f 0]", Run("", 2)),
        (r"#mod a {#export \v 3}; #import a; \v 0; #import a; \main [argv argc -> v]", Run("", 0)),
        (r"#mod a {#export \v 3; #export \f [n : i64 -> 1]}; #import a {v}; \f [n : i64 -> 2]; #import a; \main [argv argc -> + v f 0]", Run("", 4)),
        (r"#mod a {#export \v 3}; #import a as q; #import q; \v 0; #import a; \main [argv argc -> + v q::v]", Run("", 3)),
        (r"#mod a {#export \v 3; #export \v [n : i64 -> 1]}; #mod b {#export #import a; #import a}; \main [argv argc -> b::v 1]", Run("", 1)),
        (r"#mod a {#export #type t {c i64}}; #import a; #import a; \main [argv argc -> #match {c [n -> n]} c 5]", Run("", 5)),
        // (in another module it is another import)
        (r"#mod a {#export \f [n : i64 -> 1]}; #import a; \f [n : i64 -> 2]; #mod b {#import a; #export \g [f 0]}; \main [argv argc -> + b::g * 10 f 0]", Run("", 21)),
        // (but one that is exported exports what the first one brought, where the names
        // still mean that)
        (r"#mod a {#export \v 3; #export \f [n : i64 -> 1]}; #mod b {#import a; #export #import a}; \main [argv argc -> + b::v b::f 0]", Run("", 4)),
        (r"#mod a {#export #type t {c i64}}; #mod b {#import a; #export #import a}; \main [argv argc -> #match {b::c [n -> n]} b::c 5]", Run("", 5)),
        (r"#mod a {#export \f [n : i64 -> 1]}; #mod b {#import a; \f [n : i64 -> 2]; #export #import a; #export \g [f 0]}; \main [argv argc -> + b::g * 10 b::f 0]", Run("", 12)),
        (r"#mod a {#export \v 3}; #mod b {#import a; \v 0; #export #import a}; \main [argv argc -> b::v]", Reject("Unbound word: b::v")),
        (r"#mod a {#export \v [n : i64 -> 1]}; #mod b {#export #import a; #import a}; \main [argv argc -> b::v 5]", Run("", 1)),
        (r"#mod a {#export \v [n : i64 -> 1]}; #mod b {#export #import a; \v 0; #import a}; \main [argv argc -> b::v 5]", Reject("Unbound word: b::v")),
        (r"#mod a {#export \v [n : i64 -> 1]}; #mod b {#import a; #export v; \v 0; #import a}; \main [argv argc -> b::v 5]", Reject("Unbound word: b::v")),
        // (a word that the module's own statement bound and that comes in again from a
        // module inside it is exported if either says so)
        (r#"#mod a {#export \show [s : str -> 1]; #mod c {#export show}; #import c}; \main [argv argc -> a::show "s"]"#, Run("", 1)),
        (r#"#mod a {\show [s : str -> 1]; #export \show [n : i64 -> 2]; #mod c {#export show}; #import c}; \main [argv argc -> a::show "s"]"#, Reject("Cannot unify str with i64")),
        (r"#mod a {\show [s : str -> 1]; #export \show [n : i64 -> 2]; #mod c {#export show}; #import c}; \main [argv argc -> a::show 1]", Run("", 2)),
        (r#"#mod a {\show [s : str -> 1]; \show [n : i64 -> 2]; #mod c {#export show}; #export #import c}; \main [argv argc -> + a::show 1 a::show "s"]"#, Run("", 3)),
        // (of two words that take the same the one bound last is meant, in the module and
        // outside it: also when it was bound first and came in again from a module inside;
        // an import that is repeated binds nothing)
        (r"#mod a {#export \v [n : i64 -> 1]}; #mod b {#export #import a; #export \v [n : i64 -> 2]; #import a; #export \w [v 5]}; \main [argv argc -> + b::w * 10 b::v 5]", Run("", 22)),
        (r"#mod b {#export \v [n : i64 -> 1]; #mod d {#export v}; #export \v [n : i64 -> 2]; #import d}; \main [argv argc -> b::v 5]", Run("", 1)),
        (r"#mod b {#export \v [n : i64 -> 1]; #export \v [n : i64 -> 2]}; \main [argv argc -> b::v 5]", Run("", 2)),
        // (a list of names exports them as the imports brought them)
        (r"#mod a {#export \v 3; #export \v [n : i64 -> 1]}; #mod b {#import a; #export v; \v [n : i64 -> 8]; #mod d {#export v}; #export #import d; #export v}; \main [argv argc -> b::v 1]", Reject("Cannot tell which b::v is meant in main: #import a and #import d both bring in one of type (R i64 -> R i64); import one of them with 'as'")),
        // ---- imported words are words like the others of their names
        (r#"#mod a {#export \show [n : i64 -> "%d" n]}; #mod b {#export \show [s : str -> "<%s>" s]}; #import a; #import b; \main [argv argc -> print show 5; print show "x"; 0]"#, Run("5\n<x>\n", 0)),
        (r#"#mod a {#export \show [n : i64 -> "a%d" n]}; #import a; \show [n : i64 -> "mine%d" n]; \main [argv argc -> print show 5; 0]"#, Run("mine5\n", 0)),
        (r#"\show [n : i64 -> "mine%d" n]; #mod a {#export \show [n : i64 -> "a%d" n]}; #import a; \main [argv argc -> print show 5; 0]"#, Run("a5\n", 0)),
        (r#"#mod m {#export \size [s : str -> length s]}; #import m; \main [argv argc -> + size "abc" size #[1 2]]"#, Run("", 5)),
        (r"#mod a {#export \v 5}; #import a; \v [+ 1]; #import a as z; \main [argv argc -> v z::v]", Run("", 6)),
        (r"#mod a {#export \v 5}; \v [+ 1]; #import a; \main [argv argc -> v]", Run("", 5)),
        // ---- but two imports that bring words which take the same do not hide one another
        (r#"#mod a {#export \show [n : i64 -> "a%d" n]}; #mod b {#export \show [n : i64 -> "b%d" n]}; #import a; #import b; \main [argv argc -> print show 5; 0]"#, Reject("Cannot tell which show is meant in main: #import a and #import b both bring in one of type (R i64 -> R str); import one of them with 'as'")),
        (r#"#mod a {#export \show [n : i64 -> "a%d" n]}; #mod b {#export \show [n : i64 -> "b%d" n]}; #import a; #import b; \main [argv argc -> print a::show 5; print b::show 6; 0]"#, Run("a5\nb6\n", 0)),
        (r#"#mod a {#export \show [n : i64 -> "a%d" n]}; #mod b {#export \show [n : i64 -> "b%d" n]}; #import a; #import b; \main [argv argc -> 0]"#, Run("", 0)),
        (r#"#mod a {#export \show [n : i64 -> "a%d" n]}; #mod b {#export \show [n : i64 -> "b%d" n]}; #import a; #import b; \show [n : i64 -> "mine"]; \main [argv argc -> print show 5; 0]"#, Run("mine\n", 0)),
        (r#"#mod a {#export \show [n : i64 -> "a"]}; #mod b {#export \show [n : i64 -> "b"]; #export \show [s : str -> s]}; #import a; #import b; \main [argv argc -> print show "s"; 0]"#, Run("s\n", 0)),
        (r#"#mod a {#export \show [n : i64 -> "a"]}; #mod b {#export \show [n : i64 -> "b"]}; #mod c {#export #import a; #export #import b}; #import c; \main [argv argc -> print show 1; 0]"#, Reject("Cannot tell which show is meant in main: #import a and #import b both bring in one of type (R i64 -> R str); import one of them with 'as'")),
        (r#"#mod a {#export \show [n : i64 -> "a"]}; #import a; #import a as q; #import q; \main [argv argc -> print show 1; 0]"#, Run("a\n", 0)),
        (r#"#mod a {#export \show [n : i64 -> "a"]}; #mod b {#export \show [n : i64 -> "b"]}; #import a; #import b; \main [argv argc -> print show : (A i64 -> A str) 1; 0]"#, Reject("Cannot tell which show is meant in main: #import a and #import b both bring in one of type (R i64 -> R str); import one of them with 'as'")),
        (r"#import one; #import two; \main [argv argc -> print show 1; 0]", Reject("Cannot tell which show is meant in main: #import one and #import two both bring in one of type (R i64 -> R str); import one of them with 'as'")),
        // ---- types, constructors and fields belong to the module that declares them
        (r"#mod a {#export #type t {leaf i64}}; \main [argv argc -> \x : a::t a::leaf 1; #match {a::leaf [n -> n]} x]", Run("", 1)),
        (r"#mod a {#export #type t {leaf i64}}; #import a; \main [argv argc -> \x : t leaf 1; #match {leaf [n -> n]} x]", Run("", 1)),
        (r"#mod a {#export #type pt {x : i64 y : i64}}; \main [argv argc -> \p #struct a::pt {y : 2 x : 1}; + p.a::x * 10 p.a::y]", Run("", 21)),
        (r"#mod a {#export #type pt {x : i64 y : i64}}; #import a as q; \main [argv argc -> \p q::pt 1 2; p.q::y]", Run("", 2)),
        (r"#mod a {#export #type (box 'a) {box v : 'a}; #export \unbox [b -> b.v]}; #import a as q; \main [argv argc -> q::unbox q::box 3]", Run("", 3)),
        (r"#mod a {#type t {leaf i64}; #export \mk [leaf]; #export \un [#match {leaf [n -> n]}]}; \main [argv argc -> a::un a::mk 7]", Run("", 7)),
        (r"#mod a {#type t {leaf i64}; #export \mk [leaf]}; \main [argv argc -> \x a::leaf 1; 0]", Reject("Unbound word: a::leaf")),
        (r"#mod a {#type t {leaf i64}; #export \mk [leaf]}; \main [argv argc -> \x : a::t a::mk 1; 0]", Reject("Unknown type: a::t")),
        (r"#mod a {#type t {leaf i64}; #export \mk [leaf]}; \main [argv argc -> #match {a::leaf [n -> n]} a::mk 1]", Reject("#match: a::leaf is not a constructor")),
        (r"#mod a {#type t {leaf i64}; #export \mk [leaf]}; \main [argv argc -> #struct a::leaf {}; 0]", Reject("#struct: a::leaf is not a constructor")),
        (r#"#mod a {#export #type t {leaf i64}}; \main [argv argc -> \x : a::t a::leaf "s"; 0]"#, Reject("Cannot unify str with i64")),
        (r"#mod a {#export #type t {leaf i64}}; \f [x : t -> 1]; \main [argv argc -> 0]", Reject("Unknown type: t")),
        (r"#mod a {#export #type t {leaf i64}}; \main [argv argc -> leaf 1; 0]", Reject("Unbound word: leaf")),
        (r#"#mod m {#type t {a i64}}; #mod n {#type t {a str}; #export \f [a "s"]}; #type t {a bool}; \main [argv argc -> \x n::f; \y a #t; 0]"#, Run("", 0)),
        (r"#mod m {#export #type t {a | b}}; #type t {c | d}; \f [x : t -> 1]; \g [x : m::t -> 2]; \main [argv argc -> + f c g m::a]", Run("", 3)),
        (r"#mod m {#export \mk [t 1]; #export #type t {t n : i64 | u n : i64}}; \main [argv argc -> m::mk.m::n]", Run("", 1)),
        (r"#mod m {#export #type t {c1 n : i64 | c2}}; \main [argv argc -> (m::c1 1).m::n]", Reject("Unbound word: m::n (a field of m::c1, but not of every constructor of m::t with the same type; use #match)")),
        (r"#type m::t {a}; \main [argv argc -> 0]", Reject("m::t is a name in a module and cannot be the name of a type")),
        (r"#type t {m::a}; \main [argv argc -> 0]", Reject("m::a is a name in a module and cannot be the name of a constructor")),
        (r"#type t {a m::f : i64}; \main [argv argc -> 0]", Reject("m::f is a name in a module and cannot be the name of a field")),
        // ---- a type or a constructor of one name from two imports is an error where the second is; fields are words
        (r"#mod a {#export #type t {leaf i64}}; #mod b {#export #type u {leaf str}}; #import a; #import b; \main [argv argc -> 0]", Reject("#import a and #import b both bring in a constructor called leaf: import one of them with 'as'")),
        (r"#mod a {#export #type t {leaf i64}}; #mod b {#export #type t {node str}}; #import a; #import b; \main [argv argc -> 0]", Reject("#import a and #import b both bring in a type called t: import one of them with 'as'")),
        (r"#mod a {#export #type t {leaf i64}}; #type t {mine}; #import a; \main [argv argc -> 0]", Reject("#import a brings in a type called t, and the module declares one itself: import it with 'as'")),
        (r"#mod a {#export #type t {leaf i64}}; #type u {leaf}; #import a; \main [argv argc -> 0]", Reject("#import a brings in a constructor called leaf, and the module declares one itself: import it with 'as'")),
        (r#"#mod a {#export #type t {leaf i64}}; #mod b {#export #type t {node str}}; #import a; #import b as q; \main [argv argc -> \x : q::t q::node "s"; \y : t leaf 1; 0]"#, Run("", 0)),
        (r"#mod a {#export #type t {leaf i64}}; #import a; #import a; #mod b {#import a; #type t {own}}; \main [argv argc -> 0]", Reject("#import a brings in a type called t, and the module declares one itself: import it with 'as'")),
        (r#"#mod a {#export #type t {leaf n : i64}}; #mod b {#export #type u {node n : str}}; #import a; #import b; \main [argv argc -> print (node "s").n; (leaf 3).n]"#, Run("s\n", 3)),
        (r"#mod a {#export #type t {leaf n : i64}}; #import a {t}; \main [argv argc -> \f [x : t -> 1]; leaf 1]", Reject("Unbound word: leaf")),
        (r"#mod a {#export #type t {leaf n : i64}}; #import a {t leaf n}; \main [argv argc -> \x : t leaf 4; x.n]", Run("", 4)),
        // ---- a word whose type is declared is in scope in the whole of its module
        (r"#mod m {#type even : (A i64 -> A bool); #export \odd [n -> if = n 0 [#f] [even - n 1]]; \k 3; #export \even [n -> if = n 0 [#t] [odd - n 1]]}; \main [argv argc -> if m::even 10 [1] [0]]", Run("", 1)),
        (r"#type f : (A i64 -> A i64); #mod m {#export \g [f]}; \f [+ 1]; \main [argv argc -> m::g 1]", Run("", 2)),
        (r#"#mod m {#type f : (A i64 -> A i64); \f [+ 1]}; #type f : (A str -> A str); \f [s -> s]; \main [argv argc -> print f "ok"; 0]"#, Run("ok\n", 0)),
        (r#"#mod m {#type f : (A i64 -> A i64); #export \g [f]; #export \f [+ 1]}; #type f : (A str -> A str); \f [s -> s]; \main [argv argc -> print f "s"; m::g m::f 1]"#, Run("s\n", 3)),
        (r"#mod m {#type f : (A i64 -> A i64); #export \g f 1; \f [+ 1]}; \main [argv argc -> m::g]", Stopped("a word was called before its definition was reached")),
        (r"#mod m {#type f : (A i64 -> A i64)}; \f [+ 1]; \main [argv argc -> 0]", Reject("The word f has a declared type but no definition outside all brackets")),
        (r"#mod m {#type f : (A i64 -> A i64); #export \f [+ 1]; \f 3}; \main [argv argc -> 0]", Reject("The word f has a declared type: either all that is called f in its module is exported, or none of it")),
        (r"#mod m {#type f : (A t -> A i64); #type t {c}; \f [x -> 1]; #export \r f c}; \main [argv argc -> m::r]", Run("", 1)),
        // ---- a program has one main: what its own statements bind and its imports bring
        (r"#import lm", Run("lib main\n", 3)),
        (r"#import lm; \main [argv argc -> 1]", Reject("A program has one main: 2 words called main can be called with the number of arguments and the arguments")),
        (r#"#import lm as l; \main [argv argc -> print "mine"; 1]"#, Run("mine\n", 1)),
        (r"#import lm as l; \main [argv argc -> l::main argv argc]", Run("lib main\n", 3)),
        (r"#mod m {\main [argv argc -> 9]}; \main [argv argc -> 2]", Run("", 2)),
        (r"#mod m {#export \main [argv argc -> 9]}; #import m", Run("", 9)),
        (r"#mod m {#export \main [argv argc -> 9]}; #import m; \main [argv argc -> 2]", Reject("A program has one main: 2 words called main can be called with the number of arguments and the arguments")),
        (r"#mod m {#export \main [argv argc -> 9]}", Run("", 0)),
        (r"#import geom; \main [argv argc -> print fmt::show circle 2; area rect 2 3]", Run("area 12\n", 6)),
        // ---- files: each is read once, and its statements run before those of the file that imports it
        (r"#import geom as g; \main [argv argc -> print g::fmt::show g::circle 2; 0]", Run("area 12\n", 0)),
        (r#"#import "lib/text.par"; \main [argv argc -> print show 4; print describe g::circle 2; area g::rect 1 2]"#, Run("i64 4\nshape with area 12\n", 2)),
        (r#"#import "lib/text.par" as t; #import geom; \main [argv argc -> print t::describe circle 2; t::g::area rect 5 5]"#, Run("shape with area 12\n", 25)),
        (r"#import geom {area circle}; \main [argv argc -> area circle 1]", Run("", 3)),
        (r"#import geom {area}; \main [argv argc -> area circle 1]", Reject("Unbound word: circle")),
        (r"#import geom::fmt as f; #import geom {circle}; \main [argv argc -> print f::show circle 1; 0]", Run("area 3\n", 0)),
        (r"#import geom::nix; \main [argv argc -> 0]", Reject("#import geom::nix: the module geom exports no module nix")),
        (r#"#import geom; #import geom as g; #import "./geom.par" as h; \main [argv argc -> + area g::circle 1 h::area circle 2]"#, Run("", 15)),
        (r"#mod m {#export #import geom {area circle}}; \main [argv argc -> m::area m::circle 3]", Run("", 28)),
        (r"#mod m {#import geom}; \main [argv argc -> geom::area 1]", Reject("Unbound word: geom::area")),
        (r"#import two; #import one as o; \main [argv argc -> + m o::n]", Run("", 3)),
        (r#"#import "dir/up.par"; \main [argv argc -> up]"#, Run("", 11)),
        (r"#mod geom {#export \area 5}; #import geom; \main [argv argc -> area]", Run("", 5)),
        (r"#import nofile; \main [argv argc -> 0]", Reject("#import nofile: there is no module nofile in scope: the file nofile.par cannot be read")),
        (r#"#import "lib/none.par"; \main [argv argc -> 0]"#, Reject("#import \"lib/none.par\": the file lib/none.par cannot be read")),
        (r"#import ca; \main [argv argc -> 0]", Reject("#import ca: the files import each other: ca.par -> cb.par -> ca.par")),
        (r#"#import "main.par"; \main [argv argc -> 0]"#, Reject("#import \"main.par\": the files import each other: main.par -> main.par")),
        // ---- where the statements may stand, and how they are written
        (r"#mod m {\x 1} \y 2; \main [argv argc -> 0]", Reject("Expected ';' after the module m, saw '\\'")),
        (r"\q [#mod m {\x 1}; 1]; \main [argv argc -> 0]", Reject("#mod must begin a statement of its own, outside all brackets")),
        (r"\q 1 #mod m {\x 1}; \main [argv argc -> 0]", Reject("#mod must begin a statement of its own, outside all brackets")),
        (r"{#import m}; \main [argv argc -> 0]", Reject("#import must begin a statement of its own, outside all brackets")),
        (r"\x 1 #export \y 2; \main [argv argc -> 0]", Reject("#export must begin a statement of its own, outside all brackets")),
        (r"#mod m {\x 1 \main [argv argc -> 0]", Reject("Expected '}' to end the module m, saw 'EOF'")),
        (r"#mod m {\x 1}}; \main [argv argc -> 0]", Reject("Unmatched '}'")),
        (r"#mod {\x 1}; \main [argv argc -> 0]", Reject("Expected the name of a module after #mod, saw '{'")),
        (r"#mod a::b {\x 1}; \main [argv argc -> 0]", Reject("Expected the name of a module after #mod, saw 'a::b'")),
        (r"#mod m \x 1; \main [argv argc -> 0]", Reject("Expected '{' after #mod m, saw '\\'")),
        (r"#mod m {\x 1}; #mod m {\y 2}; \main [argv argc -> 0]", Reject("Two modules are called m in one scope")),
        (r"#mod m {\x 1}; #mod n {#export \y 2}; #import n as m; \main [argv argc -> 0]", Reject("Two modules are called m in one scope")),
        (r"#import; \main [argv argc -> 0]", Reject("#import: expected the name of a module, or of a file as a string, saw ';'")),
        (r"#mod m {}; #import m as; \main [argv argc -> 0]", Reject("#import m: expected a name for the module after 'as', saw ';'")),
        (r"#mod m {}; #import m {a::b}; \main [argv argc -> 0]", Reject("#import m: expected a name to import or '}', saw 'a::b'")),
        (r"#mod m {}; #import m {a \main [argv argc -> 0]", Reject("#import m: expected a name to import or '}', saw '\\'")),
        (r"#mod m {}; #import m x; \main [argv argc -> 0]", Reject("#import m: expected ';', saw 'x'")),
        (r"#mod m {#export \x 1}; \m::y 2; \main [argv argc -> 0]", Reject("m::y is a name in a module and cannot be bound")),
        (r"#mod m {#export \x 1}; \f [m::x -> 2]; \main [argv argc -> 0]", Reject("m::x is a name in a module and cannot be bound")),
        (r"#mod m {#export \x 1}; \main [argv argc -> m:: x]", Reject("Invalid type declaration: :")),
        (r"#mod m {#export \x 1}; \main [argv argc -> m::x : i64]", Run("", 1)),
        (r"#mod m {#export \x 1}; \m 5; \main [argv argc -> + m m::x]", Run("", 6)),
        (r"\as 1; #mod m {#export \as 2}; #import m as as; \main [argv argc -> + as as::as]", Run("", 3)),
        // ---- #; before the statements
        (r"#; #mod m {#export \x 1}; #mod n {#; #export \x 1; #export \y 2}; #; #import nofile {a b} as q; #; #export #mod z {\q 1}; \main [argv argc -> n::y]", Run("", 2)),
        (r"#mod n {#; #export \x 1; #export \y 2}; \main [argv argc -> n::x]", Reject("Unbound word: n::x")),
        (r"#mod n {#export \x 1}; #; #import n; \main [argv argc -> x]", Reject("Unbound word: x")),
    ]
}

fn load(path: &str) -> Result<String, String> {
    match FILES.iter().find(|(name, _)| *name == path) {
        Some((_, source)) => Ok(source.to_string()),
        None => Err("no such file".to_string()),
    }
}

/// What a program does: the lines it prints and its exit status, or the
/// lines and the message it is stopped with; or the message of the compiler.
fn outcome(src: &str) -> Result<(String, Result<i64, String>), String> {
    let compiled = compile_file(src, Mode::Program, "main.par", &mut load).map_err(|e| e.to_string())?;
    let program = load_program(&compiled.serialize()).map_err(|e| format!("does not load: {:?}", e))?;
    let args: Vec<String> = ["prog", "input", "one", "two"].iter().map(|s| s.to_string()).collect();
    let mut out = Vec::new();
    let ended = match run_main(&program, &args, &mut "".as_bytes(), &mut out) {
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
            (Stopped(message), Err(found)) => found.strip_prefix("Initialisation error: ") == Some(*message),
            _ => false,
        };
        if !ok {
            failed.push(format!("{}\n    {:?}", src, found));
        }
    }
    assert!(failed.is_empty(), "{} programs failed:\n{}", failed.len(), failed.join("\n"));
}

/// A program without files to import has none: an import of a file is an
/// error, and everything else is as it is with files.
#[test]
fn without_files() {
    let message = |src: &str| compile(src).map(|_| ()).map_err(|e| e.to_string());
    assert_eq!(
        message(r"#import geom; \main [argv argc -> 0]"),
        Err("Syntax error: #import geom: there is no module geom in scope: the file geom.par cannot be read".to_string())
    );
    assert_eq!(message(r"#mod geom {#export \x 1}; #import geom; \main [argv argc -> x]"), Ok(()));
}

/// Fragments have modules too; what a fragment leaves is what its
/// statements leave, those of its modules among them.
#[test]
fn fragments() {
    let stack = |src: &str| {
        let compiled = compile_fragment(src).map_err(|e| e.to_string())?;
        let program = parles::vm::load_program(&compiled.serialize()).map_err(|e| format!("{:?}", e))?;
        let mut out = Vec::new();
        let stack = parles::vm::run_with(&program, &mut "".as_bytes(), &mut out).map_err(|e| format!("{:?}", e))?;
        Ok::<String, String>(format!("{:?}", stack.iter().map(|v| v.to_string()).collect::<Vec<_>>()))
    };
    assert_eq!(stack(r"#mod m {#export \x 5}; + m::x 1"), Ok(r#"["6"]"#.to_string()));
    assert_eq!(stack(r"#mod m {#export \x 5; 7}; m::x"), Ok(r#"["5", "7"]"#.to_string()));
    assert_eq!(stack(r"#mod m {#export \x 5}"), Ok("[]".to_string()));
    assert_eq!(stack(r"#mod m {#export \x 5}; #import m; #export x"), Ok("[]".to_string()));
    assert_eq!(stack(r"#mod m {\x 5}; m::x").unwrap_err(), "Type error: Unbound word: m::x");
}

/// A program that has none of the three words is compiled as it was before
/// there were modules: to the same text.
#[test]
fn untouched() {
    let plain = r#"#type t {c n : i64}; \f [x -> x.n]; \main [argv argc -> f c 3]"#;
    let wrapped = format!("#mod unused {{}}; {}", plain);
    let (a, b) = (compile(plain).unwrap().serialize(), compile(&wrapped).unwrap().serialize());
    assert_eq!(a, b);
}

/// Many modules, one inside the other and one after the other, are no
/// deeper for the compiler than as many statements.
#[test]
fn many() {
    let run = |src: String| {
        std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || outcome(&src))
            .unwrap()
            .join()
            .unwrap()
    };
    let n = if cfg!(debug_assertions) { 300 } else { 2000 };
    let mut deep = String::new();
    for i in 0..n {
        deep.push_str(&format!("#export #mod m{} {{\n", i));
    }
    deep.push_str(r"#export \x 1;");
    deep.push_str(&"};".repeat(n));
    let path: Vec<String> = (0..n).map(|i| format!("m{}", i)).collect();
    deep.push_str(&format!("\n\\main [argv argc -> {}::x]", path.join("::")));
    assert_eq!(run(deep), Ok((String::new(), Ok(1))));
    let mut wide = String::new();
    for i in 0..n {
        wide.push_str(&format!("#mod m{} {{ #export \\f [n : i64 -> + n {}]; \\p 1 }};\n", i, i));
    }
    wide.push_str(&format!("\\main [argv argc -> m{}::f m0::f 1]", n - 1));
    assert_eq!(run(wide), Ok((String::new(), Ok(n as i64))));
}
