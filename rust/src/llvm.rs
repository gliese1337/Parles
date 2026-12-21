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
//! A `parlesc` that is built with the feature `native` gives the text to
//! the LLVM that it carries, and makes the program by itself (`parlesc -o`,
//! `native.rs`): the code is the same.  So does a program that uses the
//! word `native`, with what it is given to carry: the code of every program
//! says where that is (`@parles_payload`, which is eight bytes of 0 unless
//! the linker is given the bytes themselves under that name).
//!
//! A quotation is a function, which is given the environment of the
//! closure that is called:
//!
//! ```text
//! define internal tailcc void @q0(ptr %penv) noimplicitfloat {
//!   %r = alloca [2 x %V]             the registers
//!   %t = alloca %V                   a value on its way to the stack
//!   %k1 = alloca %V                  a number that is the first argument
//!   %k2 = alloca %V                  ... the second
//!   %pe = alloca ptr                 the environment of a closure to call
//!   store [2 x %V] zeroinitializer, ptr %r
//!   store %V zeroinitializer, ptr %t
//!   %env = call ptr @enter(ptr %penv, i64 0, ptr %r)
//!   br label %i0
//! i0:                                r0 = mov #1
//!   store %V { i64 1, i64 1, i64 0 }, ptr %k1
//!   %d0 = getelementptr %V, ptr %r, i64 0
//!   call void @mov(ptr %d0, ptr %k1, ptr null)
//!   br label %i1
//! i1:                                r1 = pop
//!   %d1 = getelementptr %V, ptr %r, i64 1
//!   call void @pop(ptr %d1, ptr null, ptr null)
//!   br label %i2
//! i2:                                s = add r0 r1
//!   %x2 = getelementptr %V, ptr %r, i64 0
//!   %y2 = getelementptr %V, ptr %r, i64 1
//!   %d2 = call ptr @slot()
//!   call void @add(ptr %d2, ptr %x2, ptr %y2)
//!   call void @pushed()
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
//! it is 0, and a number if it is 1, the number being the second.  An
//! operation of the machine is a function, which is given where the result
//! goes and where the arguments are:
//!
//! | where                | in the code                                     |
//! |----------------------|-------------------------------------------------|
//! | `s`                  | the place that `slot` gives, on the stack, which `pushed` then counts; or `%t`, which `push` then moves there |
//! | `n`                  | `%t`, which `clear` then empties                |
//! | `rN`                 | a place in `%r`                                 |
//! | `vN`, `[D]N`         | what `var` answers                              |
//! | `@N`                 | what `parles_object` answers                    |
//! | `#N`                 | `%k1` or `%k2`, where the number is stored      |
//! | a string             | a variable of the code, `@sQ.I.A`               |
//!
//! The functions whose names begin `parles_` are the library's (`vm::rt`).
//! The others are in the code itself, written out at the top of every
//! program (`INLINE`), and `clang` makes each of them part of the function
//! that calls it when it is asked to make the code fast (`-O1` and up; with
//! `-O0` they stay calls, and the program is made in a fraction of the
//! time).  They are the operations on the stack, on numbers and on
//! variables:
//!
//! * `slot`, `pushed`, `push` and `pop`: the stack is the library's
//!   (`parles_sp` is where the next value goes), and the code moves values
//!   on and off it by itself.  The result of an operation that leaves the
//!   stack alone is written straight into the stack's next place.
//! * `add`, `sub`, `mul`, `div`, `mod`, `dmod`, `lt`, `gt`, `eq`, `not`,
//!   `and`, `or`, and `zero` for `jz`: on numbers.
//! * `var`, which follows the links of the environments to a variable, and
//!   `enter`, the environment of a call that has no variables of its own.
//! * `mov`: a number or nothing is copied there and then; any other value
//!   is held elsewhere, and `copy`, which is called, counts one more use
//!   of it.
//!
//! Each does what is common and leaves the rest to the function of the
//! library that does all of it (`parles_op_add`, `parles_var`, ...):
//! whatever has to stop the program (an overflow, a division by zero, an
//! empty stack), so that the messages are the library's; an argument that
//! is not a number; more room for the stack; a new environment; and a
//! result that goes where a value is which has to be let go of.  They read
//! values and environments where the library has them, which `vm::rt`
//! checks when the program starts.  `noimplicitfloat` keeps a value from
//! being moved as two words at once and a third, which is slow when the
//! words were stored one by one just before.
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
//! and the last thing is the program itself: the form of the code (2: the
//! library runs no other), whether it is a fragment (0) or a program (1),
//! the quotation to start in, the last quotation, the last line, and a
//! function by which the library calls the code.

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
declare void @parles_clear(ptr)
declare i64 @parles_tag(ptr)
declare ptr @parles_callee(ptr, ptr)
declare void @parles_jump()
declare i32 @parles_run(ptr, i32, ptr)
";

/// The operations that are functions of the library, in the order of
/// `program::Op`.
const OPS: [&str; 58] = [
    "mov", "add", "sub", "mul", "div", "mod", "lt", "gt", "eq", "not", "dmod", "clos", "print", "pop",
    "and", "or", "fmt", "new", "get", "fld", "read", "file", "len", "char", "fail", "slice", "mark",
    "tup", "vec", "map", "at", "key", "has", "put", "size", "iter", "done", "next", "args", "exit",
    "keep", "kept", "native", "fit", "to", "flt", "ccall", "errno", "null", "alloc", "free", "load",
    "store", "offset", "pstr", "pstrn", "strp", "blen",
];

/// The operations that the code does by itself, each a function that
/// `clang` makes part of the functions which call it: those of `HERE`, and
/// what they are made of.  One that cannot do what is asked, or would have
/// to stop the program, leaves it to the library.
///
/// (The compiler in Parles prints the same lines: `tools/llinline.py`
/// writes them there from here.)
const INLINE: &str = "\
; The stack: where the next value goes, where the first is, where the room ends.
@parles_sp = external global ptr
@parles_base = external global ptr
@parles_limit = external global ptr
; Where the stack of calls may not go below.
@parles_floor = external global ptr
declare void @parles_grow()
declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)
declare { i64, i1 } @llvm.ssub.with.overflow.i64(i64, i64)
declare { i64, i1 } @llvm.smul.with.overflow.i64(i64, i64)
; The environment of a call: the closure's, unless the library has to make one.
define internal ptr @enter(ptr %penv, i64 %vsize, ptr %here) noimplicitfloat {
entry:
  %floor = load ptr, ptr @parles_floor
  %deep = icmp ult ptr %here, %floor
  %new = icmp ne i64 %vsize, 0
  %slow = or i1 %deep, %new
  br i1 %slow, label %lib, label %same
same:
  ret ptr %penv
lib:
  %env = call ptr @parles_enter(ptr %penv, i64 %vsize)
  ret ptr %env
}
; Where variable index of the environment so many links up is.
define internal ptr @var(ptr %env, i64 %links, i64 %index) noimplicitfloat {
entry:
  %own = icmp eq i64 %links, 0
  br i1 %own, label %found, label %far
far:
  %pdepth = getelementptr i64, ptr %env, i64 4
  %depth = load i64, ptr %pdepth
  %top = icmp eq i64 %links, %depth
  br i1 %top, label %global, label %walk
global:
  %pglobal = getelementptr ptr, ptr %env, i64 3
  %shared = load ptr, ptr %pglobal
  %genv = getelementptr i8, ptr %shared, i64 16
  %lone = icmp eq ptr %shared, null
  br i1 %lone, label %lib, label %found
walk:
  %at = phi ptr [ %env, %far ], [ %up, %step ]
  %left = phi i64 [ %links, %far ], [ %less, %step ]
  %pparent = getelementptr ptr, ptr %at, i64 2
  %parent = load ptr, ptr %pparent
  %short = icmp eq ptr %parent, null
  br i1 %short, label %lib, label %step
step:
  %up = getelementptr i8, ptr %parent, i64 16
  %less = sub i64 %left, 1
  %there = icmp eq i64 %less, 0
  br i1 %there, label %found, label %walk
found:
  %e = phi ptr [ %env, %entry ], [ %genv, %global ], [ %up, %step ]
  %pcount = getelementptr i64, ptr %e, i64 1
  %count = load i64, ptr %pcount
  %in = icmp ult i64 %index, %count
  br i1 %in, label %place, label %lib
place:
  %vars = load ptr, ptr %e
  %p = getelementptr %V, ptr %vars, i64 %index
  ret ptr %p
lib:
  %q = call ptr @parles_var(ptr %env, i64 %links, i64 %index)
  ret ptr %q
}
; The place on the stack for the next value, which holds none.
define internal ptr @slot() noimplicitfloat {
entry:
  %sp = load ptr, ptr @parles_sp
  %limit = load ptr, ptr @parles_limit
  %full = icmp eq ptr %sp, %limit
  br i1 %full, label %grow, label %room
grow:
  call void @parles_grow()
  %moved = load ptr, ptr @parles_sp
  ret ptr %moved
room:
  ret ptr %sp
}
; The place that slot gave now holds a value of the stack.
define internal void @pushed() noimplicitfloat {
  %sp = load ptr, ptr @parles_sp
  %next = getelementptr %V, ptr %sp, i64 1
  store ptr %next, ptr @parles_sp
  ret void
}
; Moves a value to the stack and leaves none where it was.
define internal void @push(ptr %from) noimplicitfloat {
  %to = call ptr @slot()
  %v = load %V, ptr %from
  store %V %v, ptr %to
  store i64 0, ptr %from
  call void @pushed()
  ret void
}
; Lets go of a value and leaves none.
define internal void @clear(ptr %at) noimplicitfloat {
entry:
  %tag = load i64, ptr %at
  %held = icmp ugt i64 %tag, 1
  br i1 %held, label %lib, label %plain
plain:
  store i64 0, ptr %at
  ret void
lib:
  call void @parles_clear(ptr %at)
  ret void
}
; d = pop
define internal void @pop(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %sp = load ptr, ptr @parles_sp
  %base = load ptr, ptr @parles_base
  %none = icmp eq ptr %sp, %base
  %old = load i64, ptr %d
  %held = icmp ugt i64 %old, 1
  %slow = or i1 %none, %held
  br i1 %slow, label %lib, label %fast
fast:
  %top = getelementptr %V, ptr %sp, i64 -1
  %v = load %V, ptr %top
  store %V %v, ptr %d
  store i64 0, ptr %top
  store ptr %top, ptr @parles_sp
  ret void
lib:
  call void @parles_op_pop(ptr %d, ptr %x, ptr %y)
  ret void
}
; d = mov x, for a value that is held elsewhere and has its uses counted.
define internal fastcc void @copy(ptr %d, ptr %x) noinline noimplicitfloat {
entry:
  %old = load i64, ptr %d
  %held = icmp ugt i64 %old, 1
  br i1 %held, label %lib, label %free
free:
  %v = load %V, ptr %x
  %tag = extractvalue %V %v, 0
  %one = extractvalue %V %v, 1
  %two = extractvalue %V %v, 2
  switch i64 %tag, label %lib [
    i64 0, label %plain
    i64 1, label %plain
    i64 2, label %first
    i64 3, label %plain
    i64 4, label %second
    i64 5, label %first
    i64 6, label %first
    i64 7, label %tree
    i64 8, label %first
  ]
tree:
  %leaf = icmp eq i64 %one, 0
  br i1 %leaf, label %plain, label %first
first:
  br label %used
second:
  br label %used
used:
  %word = phi i64 [ %one, %first ], [ %two, %second ]
  %uses = inttoptr i64 %word to ptr
  %n = load i64, ptr %uses
  %more = add i64 %n, 1
  store i64 %more, ptr %uses
  br label %plain
plain:
  store %V %v, ptr %d
  ret void
lib:
  call void @parles_op_mov(ptr %d, ptr %x, ptr null)
  ret void
}
; d = mov x
define internal void @mov(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %old = load i64, ptr %d
  %tag = load i64, ptr %x
  %either = or i64 %old, %tag
  %plain = icmp ule i64 %either, 1
  br i1 %plain, label %number, label %other
number:
  %n = call i64 @num(ptr %x)
  %at = getelementptr %V, ptr %d, i64 0, i32 1
  store i64 %tag, ptr %d
  store i64 %n, ptr %at
  ret void
other:
  call fastcc void @copy(ptr %d, ptr %x)
  ret void
}
; Are x and y numbers, and does d hold nothing that must be let go of?
define internal i1 @ints(ptr %d, ptr %x, ptr %y) noimplicitfloat {
  %old = load i64, ptr %d
  %a = load i64, ptr %x
  %b = load i64, ptr %y
  %free = icmp ule i64 %old, 1
  %first = icmp eq i64 %a, 1
  %second = icmp eq i64 %b, 1
  %both = and i1 %first, %second
  %all = and i1 %free, %both
  ret i1 %all
}
; The number that is at x.
define internal i64 @num(ptr %x) noimplicitfloat {
  %at = getelementptr %V, ptr %x, i64 0, i32 1
  %n = load i64, ptr %at
  ret i64 %n
}
; Stores a number at d.
define internal void @int(ptr %d, i64 %n) noimplicitfloat {
  %at = getelementptr %V, ptr %d, i64 0, i32 1
  store i64 1, ptr %d
  store i64 %n, ptr %at
  ret void
}
; Is the value at x the number 0?
define internal i64 @zero(ptr %x) noimplicitfloat {
  %tag = load i64, ptr %x
  %n = call i64 @num(ptr %x)
  %int = icmp eq i64 %tag, 1
  %nil = icmp eq i64 %n, 0
  %both = and i1 %int, %nil
  %z = zext i1 %both to i64
  ret i64 %z
}
; d = add x y, and so on: what cannot be done here is left to the library.
define internal void @add(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %r = call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 %a, i64 %b)
  %over = extractvalue { i64, i1 } %r, 1
  br i1 %over, label %lib, label %fits
fits:
  %n = extractvalue { i64, i1 } %r, 0
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_add(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @sub(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %r = call { i64, i1 } @llvm.ssub.with.overflow.i64(i64 %a, i64 %b)
  %over = extractvalue { i64, i1 } %r, 1
  br i1 %over, label %lib, label %fits
fits:
  %n = extractvalue { i64, i1 } %r, 0
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_sub(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @mul(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %r = call { i64, i1 } @llvm.smul.with.overflow.i64(i64 %a, i64 %b)
  %over = extractvalue { i64, i1 } %r, 1
  br i1 %over, label %lib, label %fits
fits:
  %n = extractvalue { i64, i1 } %r, 0
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_mul(ptr %d, ptr %x, ptr %y)
  ret void
}
; Can a be divided by b?
define internal i1 @divides(i64 %a, i64 %b) noimplicitfloat {
  %zero = icmp eq i64 %b, 0
  %least = icmp eq i64 %a, -9223372036854775808
  %minus = icmp eq i64 %b, -1
  %over = and i1 %least, %minus
  %bad = or i1 %zero, %over
  %ok = xor i1 %bad, true
  ret i1 %ok
}
; Is the quotient to be rounded down, the remainder being r?
define internal i1 @down(i64 %r, i64 %b) noimplicitfloat {
  %some = icmp ne i64 %r, 0
  %rneg = icmp slt i64 %r, 0
  %bneg = icmp slt i64 %b, 0
  %differ = xor i1 %rneg, %bneg
  %down = and i1 %some, %differ
  ret i1 %down
}
; a divided by b, rounded towards negative infinity.
define internal i64 @quotient(i64 %a, i64 %b) noimplicitfloat {
  %q = sdiv i64 %a, %b
  %r = srem i64 %a, %b
  %down = call i1 @down(i64 %r, i64 %b)
  %less = sub i64 %q, 1
  %n = select i1 %down, i64 %less, i64 %q
  ret i64 %n
}
; What is left of a then, which has the sign of b.
define internal i64 @remainder(i64 %a, i64 %b) noimplicitfloat {
  %r = srem i64 %a, %b
  %down = call i1 @down(i64 %r, i64 %b)
  %more = add i64 %r, %b
  %n = select i1 %down, i64 %more, i64 %r
  ret i64 %n
}
define internal void @div(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %ok = call i1 @divides(i64 %a, i64 %b)
  br i1 %ok, label %fits, label %lib
fits:
  %n = call i64 @quotient(i64 %a, i64 %b)
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_div(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @mod(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %ok = call i1 @divides(i64 %a, i64 %b)
  br i1 %ok, label %fits, label %lib
fits:
  %n = call i64 @remainder(i64 %a, i64 %b)
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_mod(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @dmod(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %ok = call i1 @divides(i64 %a, i64 %b)
  br i1 %ok, label %fits, label %lib
fits:
  %q = call i64 @quotient(i64 %a, i64 %b)
  %r = call i64 @remainder(i64 %a, i64 %b)
  %under = call ptr @slot()
  call void @int(ptr %under, i64 %r)
  call void @pushed()
  %over = call ptr @slot()
  call void @int(ptr %over, i64 %q)
  call void @pushed()
  store i64 0, ptr %d
  ret void
lib:
  call void @parles_op_dmod(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @lt(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %c = icmp slt i64 %a, %b
  %n = zext i1 %c to i64
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_lt(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @gt(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %c = icmp sgt i64 %a, %b
  %n = zext i1 %c to i64
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_gt(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @eq(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %c = icmp eq i64 %a, %b
  %n = zext i1 %c to i64
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_eq(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @and(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %p = icmp ne i64 %a, 0
  %q = icmp ne i64 %b, 0
  %c = and i1 %p, %q
  %n = zext i1 %c to i64
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_and(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @or(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %ints = call i1 @ints(ptr %d, ptr %x, ptr %y)
  br i1 %ints, label %both, label %lib
both:
  %a = call i64 @num(ptr %x)
  %b = call i64 @num(ptr %y)
  %either = or i64 %a, %b
  %c = icmp ne i64 %either, 0
  %n = zext i1 %c to i64
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_or(ptr %d, ptr %x, ptr %y)
  ret void
}
define internal void @not(ptr %d, ptr %x, ptr %y) noimplicitfloat {
entry:
  %old = load i64, ptr %d
  %held = icmp ugt i64 %old, 1
  br i1 %held, label %lib, label %free
free:
  %n = call i64 @zero(ptr %x)
  call void @int(ptr %d, i64 %n)
  ret void
lib:
  call void @parles_op_not(ptr %d, ptr %x, ptr %y)
  ret void
}
";

/// The operations that are functions of the code (`INLINE`) and not of the
/// library.
const HERE: [Op; 14] = [
    Op::Mov, Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Mod, Op::Lt, Op::Gt, Op::Eq, Op::Not, Op::Dmod, Op::Pop,
    Op::And, Op::Or,
];

/// Those of them that do nothing to the stack, so that the place for
/// their result can be the stack's.
fn in_place(op: Op) -> bool {
    HERE.contains(&op) && op != Op::Dmod && op != Op::Pop
}

/// What every program ends with, but for the program itself.
const TAIL: &str = "\
@parles_payload = weak constant i64 0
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
        // (the two kinds of number that are not the first: `vm::Value`)
        Arg::Const(Lit::Nat(n)) => {
            out.push(format!("  store %V {{ i64 9, i64 {}, i64 0 }}, ptr {}", n, k));
            k.to_string()
        }
        Arg::Const(Lit::Float(bits)) => {
            out.push(format!("  store %V {{ i64 10, i64 {}, i64 0 }}, ptr {}", bits, k));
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
            out.push(format!("  {} = call ptr @var(ptr %env, i64 {}, i64 {})", name, links, n));
            name.to_string()
        }
        Arg::Image(n) => {
            out.push(format!("  {} = call ptr @parles_object(i64 {})", name, n));
            name.to_string()
        }
    }
}

/// What the library does around a call of a C function (`vm/rt.rs`).
const FOREIGN: &str = "\
declare void @parles_c_begin()
declare i64 @parles_c_int()
declare double @parles_c_f64()
declare float @parles_c_f32()
declare ptr @parles_c_str()
declare void @parles_c_end()
declare void @parles_c_push(i64, i64)
declare void @parles_c_push_f64(double)
declare void @parles_c_push_f32(float)
declare void @parles_c_push_str(ptr)
declare ptr @parles_c_ptr()
declare void @parles_c_push_ptr(ptr)
declare ptr @parles_c_fn(ptr)
";

/// The type of the code that C has for a type of the language, and what is
/// said of an integer narrower than a register where it is handed over
/// (functions that a C compiler made count on it).
fn c_type(ty: &str) -> (&'static str, &'static str) {
    match ty {
        "i8" => ("i8", "signext "),
        "i16" => ("i16", "signext "),
        "i32" => ("i32", "signext "),
        "u8" => ("i8", "zeroext "),
        "u16" => ("i16", "zeroext "),
        "u32" => ("i32", "zeroext "),
        "bool" => ("i1", "zeroext "),
        "f32" => ("float", ""),
        "f64" => ("double", ""),
        "str" | "ptr" => ("ptr", ""),
        // (a function of the program that C calls)
        ty if ty.starts_with(['&', '@']) => ("ptr", ""),
        _ => ("i64", ""),
    }
}

/// The C functions that a program calls: each is declared once by its
/// name (whatever its type: the type is said where it is called, so that
/// one function can be called at several, and the name is as it is
/// written, whatever the code itself calls its own), and for each line of
/// the table there is a function `@cN` that takes the arguments from the
/// stack, C's first parameter first, calls the function, has `errno` noted
/// and leaves the result on the stack.
fn foreign(funcs: &[crate::foreign::Func], out: &mut Vec<String>) {
    if funcs.is_empty() {
        return;
    }
    out.extend(FOREIGN.lines().map(str::to_string));
    let mut declared: Vec<&str> = Vec::new();
    for func in funcs {
        if !declared.contains(&func.symbol.as_str()) {
            declared.push(&func.symbol);
            out.push(format!("declare void @\"\\01{}\"(...)", func.symbol));
        }
    }
    // what says each function of the program that C calls (`vm::ffi::Shape`)
    for (n, func) in funcs.iter().enumerate() {
        for (k, ty) in func.args.iter().enumerate().filter(|(_, ty)| ty.starts_with(['&', '@'])) {
            out.push(format!(
                "@f{}.{} = private constant [{} x i8] c\"{}\\00\"",
                n,
                k,
                ty.len() + 1,
                ty
            ));
        }
    }
    for (n, func) in funcs.iter().enumerate() {
        out.push(format!("define internal void @c{}() {{", n));
        out.push("  call void @parles_c_begin()".to_string());
        let mut given: Vec<String> = Vec::new();
        for (k, ty) in func.args.iter().enumerate() {
            let (c, said) = c_type(ty);
            match c {
                "double" => out.push(format!("  %a{} = call double @parles_c_f64()", k)),
                "float" => out.push(format!("  %a{} = call float @parles_c_f32()", k)),
                "ptr" if ty.starts_with(['&', '@']) => {
                    out.push(format!("  %a{} = call ptr @parles_c_fn(ptr @f{}.{})", k, n, k))
                }
                "ptr" if ty == "ptr" => out.push(format!("  %a{} = call ptr @parles_c_ptr()", k)),
                "ptr" => out.push(format!("  %a{} = call ptr @parles_c_str()", k)),
                "i64" => out.push(format!("  %a{} = call i64 @parles_c_int()", k)),
                _ => {
                    out.push(format!("  %v{} = call i64 @parles_c_int()", k));
                    out.push(format!("  %a{} = trunc i64 %v{} to {}", k, k, c));
                }
            }
            given.push(format!("{} {}%a{}", c, said, k));
        }
        // (where C names not all its parameters, the type of the function
        // is said: the ones it names, and dots)
        let shape = match func.fixed {
            Some(fixed) => {
                let mut named: Vec<&str> = func.args.iter().take(fixed).map(|ty| c_type(ty).0).collect();
                named.push("...");
                format!("({}) ", named.join(", "))
            }
            None => String::new(),
        };
        let call = |result: &str| {
            format!("call {} {}@\"\\01{}\"({})", result, shape, func.symbol, given.join(", "))
        };
        match func.result.as_deref() {
            None => {
                out.push(format!("  {}", call("void")));
                out.push("  call void @parles_c_end()".to_string());
            }
            Some(ty) => {
                let (c, said) = c_type(ty);
                let result = format!("{}{}", said, c);
                out.push(format!("  %r = {}", call(result.trim_end())));
                out.push("  call void @parles_c_end()".to_string());
                match c {
                    "double" => out.push("  call void @parles_c_push_f64(double %r)".to_string()),
                    "float" => out.push("  call void @parles_c_push_f32(float %r)".to_string()),
                    "ptr" if ty == "ptr" => out.push("  call void @parles_c_push_ptr(ptr %r)".to_string()),
                    "ptr" => out.push("  call void @parles_c_push_str(ptr %r)".to_string()),
                    _ => {
                        let code = if ty == "bool" { 0 } else { crate::types::code_of(ty).unwrap_or(4) };
                        if c == "i64" {
                            out.push(format!("  call void @parles_c_push(i64 %r, i64 {})", code));
                        } else {
                            let wider = if said == "signext " { "sext" } else { "zext" };
                            out.push(format!("  %w = {} {} %r to i64", wider, c));
                            out.push(format!("  call void @parles_c_push(i64 %w, i64 {})", code));
                        }
                    }
                }
            }
        }
        out.push("  ret void".to_string());
        out.push("}".to_string());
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
            out.push(format!("  %z{} = call i64 @zero(ptr {})", i, x));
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
        // (a C function: see `foreign`)
        Op::Ccall => {
            out.push(format!("  call void @c{}()", offset(arg1)?));
            out.push(format!("  br label %i{}", next));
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
        Dest::Stack if in_place(*op) => {
            out.push(format!("  %d{} = call ptr @slot()", i));
            (format!("%d{}", i), "  call void @pushed()")
        }
        Dest::Stack => ("%t".to_string(), "  call void @push(ptr %t)"),
        Dest::None => ("%t".to_string(), "  call void @clear(ptr %t)"),
        Dest::Reg(n) => {
            out.push(format!("  %d{} = getelementptr %V, ptr %r, i64 {}", i, n));
            (format!("%d{}", i), "")
        }
        Dest::Var(n) => {
            out.push(format!("  %d{} = call ptr @var(ptr %env, i64 0, i64 {})", i, n));
            (format!("%d{}", i), "")
        }
    };
    let library = if HERE.contains(op) { "" } else { "parles_op_" };
    out.push(format!("  call void @{}{}(ptr {}, ptr {}, ptr {})", library, op.name(), d, x, y));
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
    out.push(format!("define internal tailcc void @q{}(ptr %penv) noimplicitfloat {{", q));
    out.push(format!("  %r = alloca [{} x %V]", quot.rsize));
    out.push("  %t = alloca %V".to_string());
    out.push("  %k1 = alloca %V".to_string());
    out.push("  %k2 = alloca %V".to_string());
    out.push("  %pe = alloca ptr".to_string());
    out.push(format!("  store [{} x %V] zeroinitializer, ptr %r", quot.rsize));
    out.push("  store %V zeroinitializer, ptr %t".to_string());
    out.push(format!("  %env = call ptr @enter(ptr %penv, i64 {}, ptr %r)", quot.vsize));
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
    // the libraries, for whatever links the program (`native.rs` reads
    // these lines; with clang they are `-l` on its command line)
    for (kind, name) in &compiled.foreign.libs {
        out.push(match kind {
            's' => format!("; library static {}", name),
            'f' => format!("; library file {}", name),
            _ => format!("; library {}", name),
        });
    }
    // and how it is to be linked, if the compiler was told
    out.extend(compiled.foreign.search.iter().map(|dir| format!("; search {}", dir)));
    if compiled.foreign.fixed {
        out.push("; link static".to_string());
    }
    out.extend(HEAD.lines().map(str::to_string));
    for op in OPS {
        out.push(format!("declare void @parles_op_{}(ptr, ptr, ptr)", op));
    }
    out.extend(INLINE.lines().map(str::to_string));
    foreign(&compiled.foreign.funcs, &mut out);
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
        "@parles_program = constant {{ i64, i64, i64, ptr, ptr, ptr, ptr }} \
         {{ i64 3, i64 {}, i64 {}, ptr @d{}, ptr {}, ptr @parles_call, ptr @parles_payload }}",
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
