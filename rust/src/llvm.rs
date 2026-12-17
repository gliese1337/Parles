//! Compiled programs as LLVM code.
//!
//! ```text
//! parlesc --llvm program.par > program.ll
//! clang -O1 program.ll target/release/libparles.a -o program
//! ```
//!
//! What is written is the text form of LLVM's code (LLVM 18 or later reads
//! it), made from the program that the machine would be given (`program`):
//! the same quotations, when the compiler has run the program's
//! initialisation, and the same initialised values.  It names no processor
//! and no system: `clang` compiles it for the one it runs on.
//!
//! A quotation is a function, which is given the environment of the
//! closure that is called:
//!
//! ```text
//! define internal tailcc void @q0(ptr %penv) {
//!   %r = alloca [2 x %V]             the registers
//!   %t = alloca %V                   a value on its way to the stack
//!   %k1 = alloca %V                  a number that is the first argument
//!   %k2 = alloca %V                  ... the second
//!   %pe = alloca ptr                 the environment of a closure to call
//!   store [2 x %V] zeroinitializer, ptr %r
//!   store %V zeroinitializer, ptr %t
//!   %env = call ptr @parles_enter(ptr %penv, i64 0)
//!   br label %i0
//! i0:                                r0 = mov #1
//!   store %V { i64 1, i64 1, i64 0 }, ptr %k1
//!   %d0 = getelementptr %V, ptr %r, i64 0
//!   call void @parles_op_mov(ptr %d0, ptr %k1, ptr null)
//!   br label %i1
//! i1:                                r1 = pop
//!   %d1 = getelementptr %V, ptr %r, i64 1
//!   call void @parles_op_pop(ptr %d1, ptr null, ptr null)
//!   br label %i2
//! i2:                                s = add r0 r1
//!   %x2 = getelementptr %V, ptr %r, i64 0
//!   %y2 = getelementptr %V, ptr %r, i64 1
//!   call void @parles_op_add(ptr %t, ptr %x2, ptr %y2)
//!   call void @parles_push(ptr %t)
//!   br label %i3
//! i3:
//!   call void @parles_leave(ptr %r, i64 2, ptr %env)
//!   ret void
//! bad:
//!   call void @parles_jump()
//!   unreachable
//! }
//! ```
//!
//! Each instruction is a block of its own, named after its place, so a jump
//! is a branch to a block; the last block is the end of the quotation.  A
//! value is three words (`%V`), of which the first says what it is: none if
//! all three are 0, and a number if it is 1, the number being the second.
//! An operation of the machine is a function of the library (`vm::rt`),
//! which is given where the result goes and where the arguments are:
//!
//! | where                | in the code                                     |
//! |----------------------|-------------------------------------------------|
//! | `s`                  | `%t`, which `parles_push` then empties          |
//! | `n`                  | `%t`, which `parles_clear` then empties         |
//! | `rN`                 | a place in `%r`                                 |
//! | `vN`, `[D]N`         | what `parles_var` answers                       |
//! | `@N`                 | what `parles_object` answers                    |
//! | `#N`                 | `%k1` or `%k2`, where the number is stored      |
//! | a string             | a variable of the code, `@sQ.I.A`               |
//!
//! The string that is argument A of instruction I of quotation Q is made a
//! value the first time the instruction runs (`parles_text`).
//!
//! The instructions that say where to go on are code and not calls: `jmp`
//! and `jz` are branches, `jtag` is a `switch` with a case for each jump
//! that follows it, and `call` calls the function of the closure,
//!
//! ```text
//!   %f4 = call ptr @parles_callee(ptr %x4, ptr %pe)
//!   %e4 = load ptr, ptr %pe
//!   call tailcc void %f4(ptr %e4)
//! ```
//!
//! or, where nothing but the end of the quotation follows, leaves for it:
//!
//! ```text
//!   call void @parles_leave(ptr %r, i64 2, ptr %env)
//!   musttail call tailcc void %f4(ptr %e4)
//!   ret void
//! ```
//!
//! so that a word which ends by calling another, or itself, takes no room
//! for it, as on the machine.
//!
//! After each function comes its entry in the list of the quotations, which
//! is linked backwards, and its strings:
//!
//! ```text
//! @d3 = private constant { ptr, i64, ptr } { ptr @q3, i64 0, ptr @d2 }
//! @s3.7.1 = internal global { %V, i64, [2 x i8] } { %V zeroinitializer, i64 2, [2 x i8] c"hi" }
//! ```
//!
//! The constructors and the initialised values are the lines of the
//! program text, `d`, `e` and `o`, as they are there, each a constant that
//! is linked to the one before; the library reads them when the program
//! starts, as the machine does:
//!
//! ```text
//! @l0 = private constant { ptr, i64, [7 x i8] } { ptr null, i64 7, [7 x i8] c"d nil 0" }
//! ```
//!
//! and the last thing is the program itself: whether it is a fragment (0)
//! or a program (1), the quotation to start in, the last quotation, the
//! last line, and a function by which the library calls the code.

use crate::ast::Lit;
use crate::compiler::Compiled;
use crate::program::{Arg, Dest, Instr, Op, Quotation};
use crate::Error;

/// What every program begins with: the type of a value and the functions
/// of the library.
const HEAD: &str = "\
; A Parles program as LLVM code: to be linked with the Parles library.
%V = type { i64, i64, i64 }
declare ptr @parles_enter(ptr, i64)
declare void @parles_leave(ptr, i64, ptr)
declare ptr @parles_var(ptr, i64, i64)
declare ptr @parles_object(i64)
declare void @parles_text(ptr)
declare void @parles_push(ptr)
declare void @parles_clear(ptr)
declare i64 @parles_zero(ptr)
declare i64 @parles_tag(ptr)
declare ptr @parles_callee(ptr, ptr)
declare void @parles_jump()
declare i32 @parles_run(ptr, i32, ptr)
";

/// The operations that are functions of the library, in the order of
/// `program::Op`.
const OPS: [&str; 40] = [
    "mov", "add", "sub", "mul", "div", "mod", "lt", "gt", "eq", "not", "dmod", "clos", "print", "pop",
    "and", "or", "fmt", "new", "get", "fld", "read", "file", "len", "char", "fail", "slice", "mark",
    "tup", "vec", "map", "at", "key", "has", "put", "size", "iter", "done", "next", "args", "exit",
];

/// What every program ends with, but for the program itself.
const TAIL: &str = "\
define void @parles_call(ptr %f, ptr %env) {
  call tailcc void %f(ptr %env)
  ret void
}
define i32 @main(i32 %argc, ptr %argv) {
  %status = call i32 @parles_run(ptr @parles_program, i32 %argc, ptr %argv)
  ret i32 %status
}
";

/// The characters of a string constant of the code.
fn escaped(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for b in bytes {
        match b {
            b'"' | b'\\' => out.push_str(&format!("\\{:02X}", b)),
            0x20..=0x7e => out.push(*b as char),
            _ => out.push_str(&format!("\\{:02X}", b)),
        }
    }
    out
}

/// The name of the block that instruction `to` of a quotation of `len`
/// instructions is, the end of the quotation being one more.
fn block(to: i64, len: usize) -> String {
    if to >= 0 && to as usize <= len {
        format!("i{}", to)
    } else {
        "bad".to_string()
    }
}

/// Does going on from instruction `at` end the quotation with nothing else
/// done?  (As the machine sees it: `vm::endings`.)
fn ends(instrs: &[Instr], at: usize) -> bool {
    let mut at = at;
    loop {
        match instrs.get(at) {
            None => return at == instrs.len(),
            Some(Instr { op: Op::Jmp, arg1: Arg::Const(Lit::Num(offset)), .. }) => {
                match (at as i64 + 1).checked_add(*offset).map(usize::try_from) {
                    Some(Ok(to)) if to > at && to <= instrs.len() => at = to,
                    _ => return false,
                }
            }
            Some(_) => return false,
        }
    }
}

/// An argument: the lines that find it and where it is then.  `name` is
/// what a place that the lines find is called, `k` the place for a number,
/// and `s` the string's variable.
fn argument(arg: &Arg, name: &str, k: &str, s: &str, out: &mut Vec<String>) -> String {
    match arg {
        Arg::Unused => "null".to_string(),
        Arg::Const(Lit::Num(n)) => {
            out.push(format!("  store %V {{ i64 1, i64 {}, i64 0 }}, ptr {}", n, k));
            k.to_string()
        }
        Arg::Const(Lit::Str(_)) | Arg::Const(Lit::Fmt(_)) => {
            out.push(format!("  call void @parles_text(ptr {})", s));
            s.to_string()
        }
        Arg::Reg(n) => {
            out.push(format!("  {} = getelementptr %V, ptr %r, i64 {}", name, n));
            name.to_string()
        }
        Arg::Display(links, n) => {
            out.push(format!("  {} = call ptr @parles_var(ptr %env, i64 {}, i64 {})", name, links, n));
            name.to_string()
        }
        Arg::Image(n) => {
            out.push(format!("  {} = call ptr @parles_object(i64 {})", name, n));
            name.to_string()
        }
    }
}

/// The offset of a jump, which the compiler always writes as a number.
fn offset(arg: &Arg) -> Result<i64, Error> {
    match arg {
        Arg::Const(Lit::Num(n)) => Ok(*n),
        _ => Err(Error::Internal("a jump whose offset is not a number".to_string())),
    }
}

/// The block of instruction `i` of quotation `q`.
fn instruction(q: usize, i: usize, quot: &Quotation, out: &mut Vec<String>) -> Result<(), Error> {
    let instrs = &quot.instrs;
    let Instr { dest, op, arg1, arg2 } = &instrs[i];
    let len = instrs.len();
    let next = i as i64 + 1;
    out.push(format!("i{}:", i));
    match op {
        Op::Jmp => {
            out.push(format!("  br label %{}", block(next.saturating_add(offset(arg1)?), len)));
            return Ok(());
        }
        Op::Jz => {
            let to = block(next.saturating_add(offset(arg2)?), len);
            let x = argument(arg1, &format!("%x{}", i), "%k1", &format!("@s{}.{}.1", q, i), out);
            out.push(format!("  %z{} = call i64 @parles_zero(ptr {})", i, x));
            out.push(format!("  %c{} = icmp ne i64 %z{}, 0", i, i));
            out.push(format!("  br i1 %c{}, label %{}, label %i{}", i, to, next));
            return Ok(());
        }
        Op::Jtag => {
            let x = argument(arg1, &format!("%x{}", i), "%k1", &format!("@s{}.{}.1", q, i), out);
            out.push(format!("  %g{} = call i64 @parles_tag(ptr {})", i, x));
            out.push(format!("  switch i64 %g{}, label %bad [", i));
            // a case for each jump that follows
            for (tag, instr) in instrs[i + 1..].iter().enumerate() {
                if instr.op != Op::Jmp {
                    break;
                }
                out.push(format!("    i64 {}, label %i{}", tag, i + 1 + tag));
            }
            out.push("  ]".to_string());
            return Ok(());
        }
        Op::Call => {
            let x = argument(arg1, &format!("%x{}", i), "%k1", &format!("@s{}.{}.1", q, i), out);
            out.push(format!("  %f{} = call ptr @parles_callee(ptr {}, ptr %pe)", i, x));
            out.push(format!("  %e{} = load ptr, ptr %pe", i));
            if ends(instrs, i + 1) {
                out.push(format!("  call void @parles_leave(ptr %r, i64 {}, ptr %env)", quot.rsize));
                out.push(format!("  musttail call tailcc void %f{}(ptr %e{})", i, i));
                out.push("  ret void".to_string());
            } else {
                out.push(format!("  call tailcc void %f{}(ptr %e{})", i, i));
                out.push(format!("  br label %i{}", next));
            }
            return Ok(());
        }
        _ => {}
    }
    let x = argument(arg1, &format!("%x{}", i), "%k1", &format!("@s{}.{}.1", q, i), out);
    let y = match op {
        // (what makes a closure is given the environment it is made in)
        Op::Clos => "%env".to_string(),
        _ => argument(arg2, &format!("%y{}", i), "%k2", &format!("@s{}.{}.2", q, i), out),
    };
    let (d, after) = match dest {
        Dest::Stack => ("%t".to_string(), "  call void @parles_push(ptr %t)"),
        Dest::None => ("%t".to_string(), "  call void @parles_clear(ptr %t)"),
        Dest::Reg(n) => {
            out.push(format!("  %d{} = getelementptr %V, ptr %r, i64 {}", i, n));
            (format!("%d{}", i), "")
        }
        Dest::Var(n) => {
            out.push(format!("  %d{} = call ptr @parles_var(ptr %env, i64 0, i64 {})", i, n));
            (format!("%d{}", i), "")
        }
    };
    out.push(format!("  call void @parles_op_{}(ptr {}, ptr {}, ptr {})", op.name(), d, x, y));
    if !after.is_empty() {
        out.push(after.to_string());
    }
    out.push(format!("  br label %i{}", next));
    Ok(())
}

/// The function that quotation `q` is, its entry in the list of the
/// quotations and its strings.
fn quotation(q: usize, quot: &Quotation, out: &mut Vec<String>) -> Result<(), Error> {
    let len = quot.instrs.len();
    out.push(format!("define internal tailcc void @q{}(ptr %penv) {{", q));
    out.push(format!("  %r = alloca [{} x %V]", quot.rsize));
    out.push("  %t = alloca %V".to_string());
    out.push("  %k1 = alloca %V".to_string());
    out.push("  %k2 = alloca %V".to_string());
    out.push("  %pe = alloca ptr".to_string());
    out.push(format!("  store [{} x %V] zeroinitializer, ptr %r", quot.rsize));
    out.push("  store %V zeroinitializer, ptr %t".to_string());
    out.push(format!("  %env = call ptr @parles_enter(ptr %penv, i64 {})", quot.vsize));
    out.push("  br label %i0".to_string());
    for i in 0..len {
        instruction(q, i, quot, out)?;
    }
    out.push(format!("i{}:", len));
    out.push(format!("  call void @parles_leave(ptr %r, i64 {}, ptr %env)", quot.rsize));
    out.push("  ret void".to_string());
    out.push("bad:".to_string());
    out.push("  call void @parles_jump()".to_string());
    out.push("  unreachable".to_string());
    out.push("}".to_string());
    let before = if q == 0 { "null".to_string() } else { format!("@d{}", q - 1) };
    out.push(format!(
        "@d{} = private constant {{ ptr, i64, ptr }} {{ ptr @q{}, i64 {}, ptr {} }}",
        q, q, quot.dskip, before
    ));
    for (i, instr) in quot.instrs.iter().enumerate() {
        for (a, arg) in [(1, &instr.arg1), (2, &instr.arg2)] {
            if let Arg::Const(Lit::Str(s)) | Arg::Const(Lit::Fmt(s)) = arg {
                let n = s.len();
                out.push(format!(
                    "@s{}.{}.{} = internal global {{ %V, i64, [{} x i8] }} \
                     {{ %V zeroinitializer, i64 {}, [{} x i8] c\"{}\" }}",
                    q,
                    i,
                    a,
                    n,
                    n,
                    n,
                    escaped(s.as_bytes())
                ));
            }
        }
    }
    Ok(())
}

/// The name of line `n`, or of none.
fn line_name(n: usize) -> String {
    if n == 0 {
        "null".to_string()
    } else {
        format!("@l{}", n - 1)
    }
}

/// The LLVM code of a compiled program, or of a fragment: every line with
/// its end.
pub fn llvm(compiled: &Compiled, fragment: bool) -> Result<String, Error> {
    let mut out: Vec<String> = Vec::new();
    out.extend(HEAD.lines().map(str::to_string));
    for op in OPS {
        out.push(format!("declare void @parles_op_{}(ptr, ptr, ptr)", op));
    }
    // the lines of the constructors and of the initialised values
    let mut lines: Vec<String> = compiled.ctors.iter().map(|ctor| ctor.serialize()).collect();
    lines.extend(compiled.image.envs.iter().map(|env| env.to_string()));
    lines.extend(compiled.image.objects.iter().map(|object| object.to_string()));
    for (n, line) in lines.iter().enumerate() {
        let len = line.len();
        out.push(format!(
            "@l{} = private constant {{ ptr, i64, [{} x i8] }} {{ ptr {}, i64 {}, [{} x i8] c\"{}\" }}",
            n,
            len,
            line_name(n),
            len,
            len,
            escaped(line.as_bytes())
        ));
    }
    for (q, quot) in compiled.prog.iter().enumerate() {
        quotation(q, quot, &mut out)?;
    }
    out.push(format!(
        "@parles_program = constant {{ i64, i64, i64, ptr, ptr, ptr }} \
         {{ i64 1, i64 {}, i64 {}, ptr @d{}, ptr {}, ptr @parles_call }}",
        if fragment { 0 } else { 1 },
        compiled.entry,
        compiled.prog.len().saturating_sub(1),
        line_name(lines.len())
    ));
    out.extend(TAIL.lines().map(str::to_string));
    let mut text = out.join("\n");
    text.push('\n');
    Ok(text)
}
