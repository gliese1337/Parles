//! The built-in words: the code each one expands to and its type.

use crate::ast::{Lit, ARGS, EXIT};
use crate::program::{Arg, Dest, Instr, Op};
use crate::types::{FuncType, StackType, Type};

fn pop(dest: Dest) -> Instr {
    Instr::new(dest, Op::Pop, Arg::Unused, Arg::Unused)
}

fn unary(dest: Dest, op: Op, reg: usize) -> Instr {
    Instr::new(dest, op, Arg::Reg(reg), Arg::Unused)
}

fn binary(dest: Dest, op: Op) -> Vec<Instr> {
    vec![
        pop(Dest::Reg(0)),
        pop(Dest::Reg(1)),
        Instr::new(dest, op, Arg::Reg(0), Arg::Reg(1)),
    ]
}

fn offset(n: i64) -> Arg {
    Arg::Const(Lit::Num(n))
}

/// The words of arithmetic whose result may not fit the type of what they
/// are given: the type checker says which type that is (`+:u8`, `*:f32`)
/// where it is not one of the machine's own (`types::narrow`).
pub const ARITHMETIC: [&str; 6] = ["+", "-", "*", "/", "%", "/%"];

/// The words on a pointer that need to know what it points to: the type
/// checker says which type that is (`load:u8`, `store:ptr`), always, and
/// refuses a use where it is not known.
pub const POINTED: [&str; 5] = ["load", "store", "alloc", "offset", "item-size"];

/// The instructions a built-in word expands to, if `name` is one.
pub fn ops(name: &str) -> Option<Vec<Instr>> {
    // arithmetic on a narrow type: the machine's, and then the result must
    // be a number of the type
    let narrow = name.rsplit_once(':').filter(|(word, _)| ARITHMETIC.contains(word));
    if let Some((word, ty)) = narrow {
        let fit = Instr::new(Dest::Stack, Op::Fit, Arg::Reg(0), offset(crate::types::code_of(ty)?));
        return Some(if word == "/%" {
            // (the remainder always fits; the quotient is on top)
            let mut code = ops(word)?;
            code.extend([pop(Dest::Reg(0)), fit]);
            code
        } else {
            let op = match ops(word)?.pop()?.op {
                op @ (Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Mod) => op,
                _ => return None,
            };
            vec![pop(Dest::Reg(0)), pop(Dest::Reg(1)), Instr::new(Dest::Reg(0), op, Arg::Reg(0), Arg::Reg(1)), fit]
        });
    }
    // a word on a pointer to something of a known type: how the machine
    // knows the type, or how many bytes it is, is in the instruction
    let pointed = name.rsplit_once(':').filter(|(word, _)| POINTED.contains(word));
    if let Some((word, ty)) = pointed {
        // (a struct of C's is so many bytes: it is made room for, passed
        // over and measured, and not read or written as one thing)
        let (code, size) = match ty.parse::<i64>() {
            Ok(size) if !matches!(word, "load" | "store") => (0, size),
            Ok(_) => return None,
            Err(_) => crate::types::pointee(ty)?,
        };
        return Some(match word {
            "load" => vec![pop(Dest::Reg(0)), Instr::new(Dest::Stack, Op::Load, Arg::Reg(0), offset(code))],
            // (what is stored is taken from the stack by the instruction)
            "store" => vec![pop(Dest::Reg(0)), Instr::new(Dest::None, Op::Store, Arg::Reg(0), offset(code))],
            "alloc" => vec![pop(Dest::Reg(0)), Instr::new(Dest::Stack, Op::Alloc, Arg::Reg(0), offset(size))],
            // the pointer, then how many items: so many bytes on
            "offset" => vec![
                pop(Dest::Reg(0)),
                pop(Dest::Reg(1)),
                Instr::new(Dest::Reg(1), Op::Mul, Arg::Reg(1), offset(size)),
                Instr::new(Dest::Stack, Op::Offset, Arg::Reg(0), Arg::Reg(1)),
            ],
            _ => vec![pop(Dest::None), Instr::new(Dest::Stack, Op::Mov, offset(size), Arg::Unused)],
        });
    }
    // the name of a number type is the word that converts to it, and the
    // bits of a number are had as a conversion is
    let to = match name {
        "f64-bits" => Some(crate::types::BITS),
        "bits-f64" => Some(crate::types::UNBITS),
        // (and an address is the number that it is in the same way)
        "address" => Some(crate::types::ADDRESS),
        "pointer" => Some(crate::types::AT_ADDRESS),
        _ => crate::types::code_of(name),
    };
    if let Some(code) = to {
        return Some(vec![pop(Dest::Reg(0)), Instr::new(Dest::Stack, Op::To, Arg::Reg(0), offset(code))]);
    }
    // the field of a struct of C's: the pointer, so many bytes on
    if let Some(far) = name.strip_prefix(crate::foreign::FAR) {
        return Some(match far.parse::<i64>().ok()? {
            0 => vec![],
            far => vec![pop(Dest::Reg(0)), Instr::new(Dest::Stack, Op::Offset, Arg::Reg(0), offset(far))],
        });
    }
    // a C function: the instruction takes its arguments from the stack and
    // leaves its result there itself
    if let Some(function) = name.strip_prefix(crate::foreign::WORD) {
        let said = Arg::Const(Lit::Str(function.to_string()));
        return Some(vec![Instr::new(Dest::None, Op::Ccall, said, Arg::Unused)]);
    }
    Some(match name {
        "errno" => vec![Instr::new(Dest::Stack, Op::Errno, Arg::Unused, Arg::Unused)],
        "null" => vec![Instr::new(Dest::Stack, Op::Null, Arg::Unused, Arg::Unused)],
        "free" => vec![pop(Dest::Reg(0)), unary(Dest::None, Op::Free, 0)],
        // the same address as a pointer to something else: nothing to do
        "cast" => vec![],
        "ptr-str" => vec![pop(Dest::Reg(0)), unary(Dest::Stack, Op::Pstr, 0)],
        // the pointer, then how many bytes
        "ptr-str-n" => binary(Dest::Stack, Op::Pstrn),
        "str-ptr" => vec![pop(Dest::Reg(0)), unary(Dest::Stack, Op::Strp, 0)],
        "byte-length" => vec![pop(Dest::Reg(0)), unary(Dest::Stack, Op::Blen, 0)],
        "+" => binary(Dest::Stack, Op::Add),
        "-" => binary(Dest::Stack, Op::Sub),
        "*" => binary(Dest::Stack, Op::Mul),
        "/" => binary(Dest::Stack, Op::Div),
        "%" => binary(Dest::Stack, Op::Mod),
        "/%" => binary(Dest::None, Op::Dmod),
        "<" => binary(Dest::Stack, Op::Lt),
        ">" => binary(Dest::Stack, Op::Gt),
        "=" => binary(Dest::Stack, Op::Eq),
        "not" => vec![pop(Dest::Reg(0)), unary(Dest::Stack, Op::Not, 0)],
        "and" => binary(Dest::Stack, Op::And),
        "or" => binary(Dest::Stack, Op::Or),
        // booleans are the numbers 1 and 0 at run time
        "#t" => vec![Instr::new(Dest::Stack, Op::Mov, offset(1), Arg::Unused)],
        "#f" => vec![Instr::new(Dest::Stack, Op::Mov, offset(0), Arg::Unused)],
        "if" => vec![
            pop(Dest::Reg(0)), // retrieve the boolean
            pop(Dest::Reg(1)), // retrieve the "if" closure
            // check the boolean, skipping to the "else" block if necessary
            Instr::new(Dest::None, Op::Jz, Arg::Reg(0), offset(3)),
            pop(Dest::None),                    // discard the "else" closure
            unary(Dest::None, Op::Call, 1),     // call the "if" closure
            Instr::new(Dest::None, Op::Jmp, offset(2), Arg::Unused), // jump past "else" block
            pop(Dest::Reg(1)),                  // retrieve the "else" closure
            unary(Dest::None, Op::Call, 1),     // call the "else" closure
        ],
        "swap" => vec![
            pop(Dest::Reg(0)),
            pop(Dest::Reg(1)),
            unary(Dest::Stack, Op::Mov, 0),
            unary(Dest::Stack, Op::Mov, 1),
        ],
        "dup" => vec![
            pop(Dest::Reg(0)),
            unary(Dest::Stack, Op::Mov, 0),
            unary(Dest::Stack, Op::Mov, 0),
        ],
        "drop" => vec![pop(Dest::None)],
        "call" => vec![
            pop(Dest::Reg(0)),              // retrieve the closure
            unary(Dest::None, Op::Call, 0), // call it
        ],
        "print" => vec![pop(Dest::Reg(0)), unary(Dest::None, Op::Print, 0)],
        "read" => vec![Instr::new(Dest::Stack, Op::Read, Arg::Unused, Arg::Unused)],
        "read-file" => vec![pop(Dest::Reg(0)), unary(Dest::Stack, Op::File, 0)],
        "length" => vec![pop(Dest::Reg(0)), unary(Dest::Stack, Op::Len, 0)],
        // the instruction leaves the number and whether it is one itself
        "str-f64" => vec![pop(Dest::Reg(0)), unary(Dest::None, Op::Flt, 0)],
        "char-at" => binary(Dest::Stack, Op::Char),
        "fail" => vec![pop(Dest::Reg(0)), unary(Dest::None, Op::Fail, 0)],
        "capture" => vec![Instr::new(Dest::None, Op::Keep, Arg::Unused, Arg::Unused)],
        "captured" => vec![Instr::new(Dest::Stack, Op::Kept, Arg::Unused, Arg::Unused)],
        // the name of the file and the code; the name of the code, how fast
        // and whether to link are taken from the stack by the instruction
        "native" => binary(Dest::Stack, Op::Native),
        // the string and where the part starts; where it ends is taken
        // from the stack by the instruction
        "slice" => binary(Dest::Stack, Op::Slice),
        // the vector or the map, then the position or the key
        "at" => binary(Dest::Stack, Op::At),
        "get" => binary(Dest::Stack, Op::Key),
        "has" => binary(Dest::Stack, Op::Has),
        // the map and the key; what the key is to stand for is taken from
        // the stack by the instruction
        "put" => binary(Dest::Stack, Op::Put),
        SIZE => vec![pop(Dest::Reg(0)), unary(Dest::Stack, Op::Size, 0)],
        ITER => vec![pop(Dest::Reg(0)), unary(Dest::Stack, Op::Iter, 0)],
        "done" => vec![pop(Dest::Reg(0)), unary(Dest::Stack, Op::Done, 0)],
        // the instruction leaves the cursor, the value and the key itself
        "next" => vec![pop(Dest::Reg(0)), unary(Dest::None, Op::Next, 0)],
        // the call of `main` (see `ast::ENTRY`): the instruction pushes the
        // number of arguments and the arguments itself
        ARGS => vec![Instr::new(Dest::None, Op::Args, Arg::Unused, Arg::Unused)],
        EXIT => vec![pop(Dest::Reg(0)), unary(Dest::None, Op::Exit, 0)],
        _ => {
            let at = item_word(name)?;
            let position = offset(at as i64);
            vec![pop(Dest::Reg(0)), Instr::new(Dest::Stack, Op::At, Arg::Reg(0), position)]
        }
    })
}

/// The word for the number of items of a tuple or a vector, or of keys of
/// a map.  It has no one type: see "Words for tuples, vectors and maps" in
/// the type checker.
pub const SIZE: &str = "size";

/// The word for a cursor at the start of a vector or a map.  It has no one
/// type either.
pub const ITER: &str = "iter";

/// The position that the word `name` takes from a tuple, if it is such a
/// word: `#0` is the first item of a tuple, `#1` the second, and so on.
/// (The number is written as numbers are: `#01` is not such a word.)
pub fn item_word(name: &str) -> Option<usize> {
    let digits = name.strip_prefix('#')?;
    let plain = digits.bytes().all(|b| b.is_ascii_digit());
    if digits.is_empty() || !plain || (digits != "0" && digits.starts_with('0')) {
        return None;
    }
    // (no tuple has more items than a program can have)
    digits.parse::<u32>().ok().map(|at| at as usize)
}

fn func(inrow: &str, intop: Vec<Type>, outrow: &str, outtop: Vec<Type>) -> FuncType {
    FuncType { input: StackType::new(inrow, intop), output: StackType::new(outrow, outtop) }
}

/// The types of the built-in words.  Stacks are bottom first.
pub fn typetable() -> Vec<(&'static str, FuncType)> {
    let num = || Type::atom("i64");
    let boolean = || Type::atom("bool");
    // the two numbers of arithmetic are of one type, whichever it is (the
    // name of the variable says that it is a number's: `types::kind_of`)
    let any = || Type::var("%n");
    let integer = || Type::var("$n");
    let to = |ty: &str| func("a", vec![any()], "a", vec![Type::atom(ty)]);
    let ptr = |of: &str| Type::app("ptr", vec![Type::var(of)]);
    let bytes = || Type::app("ptr", vec![Type::atom("u8")]);
    let arith = || func("a", vec![any(), any()], "a", vec![any()]);
    let compare = || func("a", vec![any(), any()], "a", vec![boolean()]);
    let branch = || Type::func(func("a", vec![], "b", vec![]));
    let vector = |of: Type| Type::app("vec", vec![of]);
    let map = || Type::app("map", vec![Type::var("b"), Type::var("c")]);
    let cursor = || Type::app("cursor", vec![Type::var("b"), Type::var("c")]);
    vec![
        ("+", arith()),
        ("-", arith()),
        ("*", arith()),
        ("/", arith()),
        ("%", arith()),
        ("/%", func("a", vec![integer(), integer()], "a", vec![integer(), integer()])),
        // the name of a number type converts a number of any type to it
        ("i8", to("i8")),
        ("i16", to("i16")),
        ("i32", to("i32")),
        ("i64", to("i64")),
        ("u8", to("u8")),
        ("u16", to("u16")),
        ("u32", to("u32")),
        ("u64", to("u64")),
        ("f32", to("f32")),
        ("f64", to("f64")),
        // the number that a string is written as, under whether it is one;
        // the 64 bits of a number, and the number of 64 bits
        // Pointers: addresses of what C has.  `p.load`, `p.store 5`,
        // `p.offset 2`: the pointer is on top
        ("null", func("a", vec![], "a", vec![ptr("b")])),
        ("alloc", func("a", vec![num()], "a", vec![ptr("b")])),
        ("free", func("a", vec![ptr("b")], "a", vec![])),
        ("load", func("a", vec![ptr("b")], "a", vec![Type::var("b")])),
        ("store", func("a", vec![Type::var("b"), ptr("b")], "a", vec![])),
        ("offset", func("a", vec![num(), ptr("b")], "a", vec![ptr("b")])),
        ("cast", func("a", vec![ptr("b")], "a", vec![ptr("c")])),
        ("address", func("a", vec![ptr("b")], "a", vec![Type::atom("u64")])),
        ("pointer", func("a", vec![Type::atom("u64")], "a", vec![ptr("b")])),
        ("item-size", func("a", vec![ptr("b")], "a", vec![num()])),
        // a string of C's, copied; the same for so many bytes; a copy of a
        // string as C has strings, to be freed; how many bytes a string is
        ("ptr-str", func("a", vec![bytes()], "a", vec![Type::atom("str")])),
        ("ptr-str-n", func("a", vec![num(), bytes()], "a", vec![Type::atom("str")])),
        ("str-ptr", func("a", vec![Type::atom("str")], "a", vec![bytes()])),
        ("byte-length", func("a", vec![Type::atom("str")], "a", vec![num()])),
        // C's errno as the last call of a C function left it
        ("errno", func("a", vec![], "a", vec![Type::atom("i32")])),
        ("str-f64", func("a", vec![Type::atom("str")], "a", vec![Type::atom("f64"), boolean()])),
        ("f64-bits", func("a", vec![Type::atom("f64")], "a", vec![Type::atom("u64")])),
        ("bits-f64", func("a", vec![Type::atom("u64")], "a", vec![Type::atom("f64")])),
        ("<", compare()),
        (">", compare()),
        // any two values of one type can be compared
        ("=", func("a", vec![Type::var("b"), Type::var("b")], "a", vec![boolean()])),
        ("not", func("a", vec![boolean()], "a", vec![boolean()])),
        ("and", func("a", vec![boolean(), boolean()], "a", vec![boolean()])),
        ("or", func("a", vec![boolean(), boolean()], "a", vec![boolean()])),
        ("#t", func("a", vec![], "a", vec![boolean()])),
        ("#f", func("a", vec![], "a", vec![boolean()])),
        ("if", func("a", vec![branch(), branch(), boolean()], "b", vec![])),
        (
            "swap",
            func("a", vec![Type::var("b"), Type::var("c")], "a", vec![Type::var("c"), Type::var("b")]),
        ),
        ("dup", func("a", vec![Type::var("b")], "a", vec![Type::var("b"), Type::var("b")])),
        ("call", func("a", vec![branch()], "b", vec![])),
        ("drop", func("a", vec![Type::var("b")], "a", vec![])),
        ("print", func("a", vec![Type::atom("str")], "a", vec![])),
        ("read", func("a", vec![], "a", vec![Type::atom("str")])),
        // the name of a file, and what is in it
        ("read-file", func("a", vec![Type::atom("str")], "a", vec![Type::atom("str")])),
        ("length", func("a", vec![Type::atom("str")], "a", vec![num()])),
        // the position is under the string: `char-at s i`, `s.char-at i`
        ("char-at", func("a", vec![num(), Type::atom("str")], "a", vec![num()])),
        // the string on top, then where the part starts and where it ends:
        // `slice s from to`, `s.slice from to`
        ("slice", func("a", vec![num(), num(), Type::atom("str")], "a", vec![Type::atom("str")])),
        // what is printed after `capture` is not written: `captured` is all
        // of it
        ("capture", func("a", vec![], "a", vec![])),
        ("captured", func("a", vec![], "a", vec![Type::atom("str")])),
        // the file on top, then the LLVM code, the name that the code goes
        // by, how fast the program is to be and whether it is the program
        // that is wanted or the object file: `native file code name 1 #t`.
        // What it leaves is empty, or says why the file was not made
        (
            "native",
            func(
                "a",
                vec![boolean(), num(), Type::atom("str"), Type::atom("str"), Type::atom("str")],
                "a",
                vec![Type::atom("str")],
            ),
        ),
        // never returns, so what it leaves can be whatever is wanted
        ("fail", func("a", vec![Type::atom("str")], "b", vec![])),
        // the position is under the vector, the key under the map:
        // `at v i`, `v.at i`, `get m k`, `m.get k`
        ("at", func("a", vec![num(), vector(Type::var("b"))], "a", vec![Type::var("b")])),
        ("get", func("a", vec![Type::var("b"), map()], "a", vec![Type::var("c")])),
        ("has", func("a", vec![Type::var("b"), map()], "a", vec![boolean()])),
        // the map on top, then the key and what it is to stand for:
        // `put m k v`, `m.put k v`
        ("put", func("a", vec![Type::var("c"), Type::var("b"), map()], "a", vec![map()])),
        // whether a cursor has come to the end, and the key and the value
        // it is at, the key on top, over a cursor at the place after
        ("done", func("a", vec![cursor()], "a", vec![boolean()])),
        ("next", func("a", vec![cursor()], "a", vec![cursor(), Type::var("c"), Type::var("b")])),
    ]
}
