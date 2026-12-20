//! Compiled programs: quotations made of register-machine instructions, and
//! their text form.
//!
//! ```text
//! 2                    index of the entry quotation
//! q 3 1 0              a quotation: registers, captured variables, links to skip
//! r0 = pop             instructions: destination = operation arguments
//! s = add r0 #1
//! ```
//!
//! A destination is `s` (push on the stack), `rN` (a register of the frame),
//! `vN` (a captured variable of the frame's own environment) or `n` (none).
//! An argument is `#N` (an integer), `#Nu` (a `u64`), `#fX` (a number with a
//! fraction: the 64 bits of an `f64`, as 16 hexadecimal digits), `"...` (a
//! string, base64), `rN` (a
//! register), `[D]N` (variable N of the environment D links up the chain) or
//! `@N` (object N of the program's initialised values, see below).
//!
//! Most operations take their operands from their arguments.  `pop` takes
//! the top of the stack, `dmod` pushes two results itself, and `fmt` pops one
//! value for each directive of the format string that is its argument.
//! `eq` compares any two values of one type.  `read` is the rest of the
//! machine's input as a string, `len rN` the number of characters in a
//! string, `char rN rM` the code point of the character at a position,
//! `slice rN rM` the part of a string from a position up to another, which
//! it pops from the stack, and `fail rN` ends the run with the string as the
//! message.
//!
//! `mark` begins a literal and `tup`, `vec` or `map` ends it: the second
//! makes one value of everything that was pushed since the first and is
//! still on the stack, the top of the stack being the first item:
//!
//! ```text
//! n = mark
//! s = mov #2
//! s = mov #1
//! s = vec              #[1 2]
//! ```
//!
//! Literals nest, so the machine keeps a list of marks.  For `map` the items
//! are keys and what they stand for, by turns.
//!
//! `at rN rM` is the item of the vector or the tuple in the first register
//! at the position in the second argument, counting from 0, `key rN rM` what
//! the key in the second stands for in the map in the first, `has rN rM`
//! whether the map has that key, and `size rN` the number of items of a
//! tuple or a vector, or of keys of a map.  `put rN rM` is the map in the
//! first with the key in the second standing for a value that it pops from
//! the stack.
//!
//! `iter rN` is a cursor at the start of the vector or the map in the
//! register, `done rN` whether the cursor in the register has come to the
//! end, and `next rN` pushes three results itself: a cursor at the place
//! after the one in the register, then the value at the cursor's place and
//! then its key, which for a vector is the position.
//!
//! The code that the compiler makes of a program ends by calling its
//! `main`, if it has one:
//!
//! ```text
//! n = args             push the number of arguments, then the arguments
//! n = call r3          main
//! r0 = pop
//! n = exit r0          the exit status
//! ```
//!
//! Everything before `args` is the program's initialisation, during which
//! the machine refuses `print` and `read`.  `exit rN` ends the run.
//!
//! That code is not what the compiler writes, though.  It runs the
//! initialisation itself (`vm::initialise`), and what it writes is what the
//! initialisation made, the program's _initialised values_, with the
//! quotations that can still be called and one more to start in, which
//! calls `main`:
//!
//! ```text
//! 2                    index of the entry quotation
//! e 1 0 #10 @0 @1      an environment: number, access link, variables
//! o v #1 #4 #9         object 0: a vector
//! o c 0 1              object 1: a closure of quotation 0 in environment 1
//! o c 1 1              object 2
//! q ...                quotations 0 and 1
//! q 1 0 0              the entry quotation
//! n = args
//! n = call @2
//! r0 = pop
//! n = exit r0
//! ```
//!
//! The objects are numbered from 0 in the order of their lines, and each
//! refers only to objects before it.  What an object or a variable holds is
//! written `#N`, `#Nu` or `#fX` (a number, as in an instruction), `#0p` (the
//! null pointer), `"...` (a
//! string, base64), `@N` (an object) or
//! `-` (nothing: a variable that was never bound).  The objects are
//!
//! ```text
//! o c Q E              a closure of quotation Q whose access link is environment E
//! o d C items          a value of constructor number C and its fields
//! o t items            a tuple
//! o v items            a vector
//! o m items            a map: keys and what they stand for, by turns, in the order of the keys
//! o p N item           a cursor that is N places through a vector or a map
//! ```
//!
//! A program that calls C functions (`foreign.rs`) has, after the lines of
//! its constructors, a line for each library that it names and a line for
//! each function that its code still calls:
//!
//! ```text
//! l d m                    a library that is looked for (s: as an archive; f: a file)
//! f pow - f64 f64 f64      function 0: the C name, how many parameters C names
//! f printf 1 i32 str f64     (- for all), the result (- for none), the arguments
//! ```
//!
//! An argument that is a function of the program, which C calls, is
//! written as what the function gives (`-` for nothing) and takes, with
//! commas between, after `&`, or after `@` if C keeps it: `&i32,ptr,ptr`.
//!
//! and `n = ccall #N` calls function N: it pops the arguments, C's first
//! parameter first, and pushes the result if there is one.  `s = errno` is
//! C's `errno` as the last such call left it.
//!
//! Pointers (addresses of C's) have instructions of their own: `null`;
//! `alloc rN #S` (room for as many items as the register says, of S bytes
//! each); `free rN`; `load rN #T` and `store rN #T` (what is at the
//! pointer, read or written as a number of the type whose number is T, 11
//! for a pointer; `store` pops what it writes); `offset rN rM` (so many
//! bytes on); `pstr rN`, `pstrn rN rM` and `strp rN` (a string of C's read,
//! so many bytes read, a string copied for C); `blen rN` (the bytes of a
//! string).  `to` with 13 and 14 is the address as a number, and back.
//!
//! An environment is the variables that a call left for the closures made
//! during it.  Its number says when it was made: the machine numbers
//! environments as it makes them, the global one being 0, and the functions
//! that are keys of a map are in the order of those numbers.  The lines are
//! in that order, so an access link is 0 or the number of a line before.
//! Two objects are never equal: a value that the initialisation made twice
//! is one object.  A program without a `main` has nothing to call and no
//! values: it is one empty quotation.
//!
//! A program that declares types lists their constructors after the first
//! line, in the order of their numbers:
//!
//! ```text
//! d cons 1 - -         a constructor: name, place in its type, fields
//! d point 0 0 1
//! ```
//!
//! Each field is the number of its name, or `-` if it has none.  `new #C`
//! makes a value of constructor number C from as many values as it has
//! fields, popped from the stack, the first field first.  `get rN #F` is the
//! field whose name has the number F, wherever the constructor of the value
//! in the register keeps it, and `fld rN #I` is field I by position.  `jtag
//! rN` skips as many instructions as the place of the value's constructor in
//! its type: it is followed by a jump for each constructor of the type.

use crate::ast::Lit;
use crate::base64;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dest {
    Stack,
    Reg(usize),
    Var(usize),
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    Unused,
    Const(Lit),
    Reg(usize),
    /// (links up the environment chain, index in that environment)
    Display(usize, usize),
    /// an object of the program's initialised values, by number
    Image(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Mov,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Lt,
    Gt,
    Eq,
    Not,
    Dmod,
    Jz,
    Jmp,
    Clos,
    Print,
    Call,
    Pop,
    And,
    Or,
    /// Format: the first argument is the format string; an argument for each
    /// of its directives is popped from the stack, the first directive's
    /// first.
    Fmt,
    /// Make a value of a declared type: the first argument is the number of
    /// the constructor; its fields are popped from the stack, the first
    /// field first.
    New,
    /// The field of the value in the first argument whose name has the
    /// number in the second.
    Get,
    /// The field of the value in the first argument at the position in the
    /// second.
    Fld,
    /// Skip as many instructions as the place of the constructor of the
    /// value in the first argument among the constructors of its type.
    Jtag,
    /// What is left of the input, as a string.
    Read,
    /// What is in the file named by the string in the first argument, as a
    /// string.
    File,
    /// The number of characters in the string in the first argument.
    Len,
    /// The code point of the character of the string in the first argument
    /// at the position in the second, counting from 0.
    Char,
    /// Stop the program: the first argument is the message.
    Fail,
    /// The part of the string in the first argument that starts at the
    /// position in the second and ends before the position that is popped
    /// from the stack.
    Slice,
    /// The start of a literal: note how high the stack is.
    Mark,
    /// Make a tuple, a vector or a map of everything put on the stack since
    /// the last mark that is still noted, which is then forgotten.  The top
    /// of the stack is the first item; for a map the items are keys and
    /// what they stand for, by turns.
    Tup,
    Vec,
    Map,
    /// The item of the vector or the tuple in the first argument at the
    /// position in the second, counting from 0.
    At,
    /// What the key in the second argument stands for in the map in the
    /// first.
    Key,
    /// Whether the map in the first argument has the key in the second.
    Has,
    /// A map like the one in the first argument, but in which the key in
    /// the second stands for the value that is popped from the stack.
    Put,
    /// How many items the tuple or the vector in the first argument has, or
    /// how many keys the map.
    Size,
    /// A cursor at the start of the vector or the map in the first
    /// argument.
    Iter,
    /// Whether the cursor in the first argument has come to the end.
    Done,
    /// Pushes a cursor at the place after the one in the first argument,
    /// then the value at that cursor's place, then its key.
    Next,
    /// Pushes the number of the program's arguments and then the arguments,
    /// a vector of strings.  This is where a program's `main` starts: what
    /// ran before it was the initialisation, which may not print or read.
    Args,
    /// Ends the program; the number in the first argument is its exit
    /// status.
    Exit,
    /// From here on what the program prints is kept, and not written.
    Keep,
    /// What was kept, as a string: every line with its end.  What the
    /// program prints from here on is written again.
    Kept,
    /// The number in the first argument, if it is a number of the integer
    /// type whose number (`types::code_of`) is the second; the program is
    /// stopped if it is not.  This is what follows arithmetic on a type
    /// narrower than the machine's numbers: the result overflowed.
    Fit,
    /// The same, for a number that is converted to the type: the program is
    /// stopped with the number and the type.
    To,
    /// The number with a fraction that the string in the argument is
    /// written as, pushed under whether it is one at all (and 0 is pushed
    /// if not).
    Flt,
    /// Calls the C function whose number in the program's table of foreign
    /// functions is the argument (until the program is whole the argument
    /// is what the function is: `foreign::number`).  The arguments are
    /// popped from the stack, C's first parameter first, and the result, if
    /// there is one, is pushed.
    Ccall,
    /// C's `errno` as the last `ccall` left it.
    Errno,
    /// The null pointer.
    Null,
    /// A pointer to room for as many items as the first argument says, of
    /// as many bytes each as the second, all zero: from C's `malloc`.
    Alloc,
    /// C's `free` of the pointer in the argument.
    Free,
    /// What is at the pointer in the first argument: a number of the type
    /// whose number is the second (`types::pointee`), or a pointer.
    Load,
    /// Pops a value and writes it at the pointer in the first argument, as
    /// one of the type whose number is the second.
    Store,
    /// The pointer in the first argument moved on by as many bytes as the
    /// second says.
    Offset,
    /// The string of C's at the pointer in the argument, up to its 0 byte,
    /// copied.
    Pstr,
    /// The same, for as many bytes as the second argument says.
    Pstrn,
    /// A pointer to a copy of the string in the argument as C has strings
    /// (with a 0 byte after it), from C's `malloc`.
    Strp,
    /// How many bytes the string in the argument is.
    Blen,
    /// Makes a program of the system, or an object file: the first argument
    /// is the name of the file to write and the second the LLVM code.
    /// Popped from the stack are the name that the code goes by, how fast
    /// the program is to be (0 to 3) and whether the file is the program
    /// (or else the object file).  The result is a string: empty, or why
    /// the file was not made.  (`native.rs`.)
    Native,
}

const OPS: [(Op, &str); 62] = [
    (Op::Mov, "mov"),
    (Op::Add, "add"),
    (Op::Sub, "sub"),
    (Op::Mul, "mul"),
    (Op::Div, "div"),
    (Op::Mod, "mod"),
    (Op::Lt, "lt"),
    (Op::Gt, "gt"),
    (Op::Eq, "eq"),
    (Op::Not, "not"),
    (Op::Dmod, "dmod"),
    (Op::Jz, "jz"),
    (Op::Jmp, "jmp"),
    (Op::Clos, "clos"),
    (Op::Print, "print"),
    (Op::Call, "call"),
    (Op::Pop, "pop"),
    (Op::And, "and"),
    (Op::Or, "or"),
    (Op::Fmt, "fmt"),
    (Op::New, "new"),
    (Op::Get, "get"),
    (Op::Fld, "fld"),
    (Op::Jtag, "jtag"),
    (Op::Read, "read"),
    (Op::File, "file"),
    (Op::Len, "len"),
    (Op::Char, "char"),
    (Op::Fail, "fail"),
    (Op::Slice, "slice"),
    (Op::Mark, "mark"),
    (Op::Tup, "tup"),
    (Op::Vec, "vec"),
    (Op::Map, "map"),
    (Op::At, "at"),
    (Op::Key, "key"),
    (Op::Has, "has"),
    (Op::Put, "put"),
    (Op::Size, "size"),
    (Op::Iter, "iter"),
    (Op::Done, "done"),
    (Op::Next, "next"),
    (Op::Args, "args"),
    (Op::Exit, "exit"),
    (Op::Keep, "keep"),
    (Op::Kept, "kept"),
    (Op::Native, "native"),
    (Op::Fit, "fit"),
    (Op::To, "to"),
    (Op::Flt, "flt"),
    (Op::Ccall, "ccall"),
    (Op::Errno, "errno"),
    (Op::Null, "null"),
    (Op::Alloc, "alloc"),
    (Op::Free, "free"),
    (Op::Load, "load"),
    (Op::Store, "store"),
    (Op::Offset, "offset"),
    (Op::Pstr, "pstr"),
    (Op::Pstrn, "pstrn"),
    (Op::Strp, "strp"),
    (Op::Blen, "blen"),
];

impl Op {
    pub fn name(self) -> &'static str {
        OPS.iter().find(|(op, _)| *op == self).map(|(_, name)| *name).unwrap()
    }

    pub fn from_name(name: &str) -> Option<Op> {
        OPS.iter().find(|(_, n)| *n == name).map(|(op, _)| *op)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instr {
    pub dest: Dest,
    pub op: Op,
    pub arg1: Arg,
    pub arg2: Arg,
}

impl Instr {
    pub fn new(dest: Dest, op: Op, arg1: Arg, arg2: Arg) -> Instr {
        Instr { dest, op, arg1, arg2 }
    }
}

impl fmt::Display for Arg {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Arg::Unused => Ok(()),
            Arg::Const(Lit::Str(s)) | Arg::Const(Lit::Fmt(s)) => {
                write!(f, "\"{}", base64::encode(s.as_bytes()))
            }
            Arg::Const(Lit::Num(n)) => write!(f, "#{}", n),
            Arg::Const(Lit::Nat(n)) => write!(f, "#{}u", n),
            Arg::Const(Lit::Float(bits)) => write!(f, "#f{:016x}", bits),
            Arg::Reg(n) => write!(f, "r{}", n),
            Arg::Display(depth, index) => write!(f, "[{}]{}", depth, index),
            Arg::Image(n) => write!(f, "@{}", n),
        }
    }
}

impl fmt::Display for Instr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.dest {
            Dest::Stack => write!(f, "s")?,
            Dest::Reg(n) => write!(f, "r{}", n)?,
            Dest::Var(n) => write!(f, "v{}", n)?,
            Dest::None => write!(f, "n")?,
        }
        write!(f, " = {}", self.op.name())?;
        for arg in [&self.arg1, &self.arg2] {
            if *arg != Arg::Unused {
                write!(f, " {}", arg)?;
            }
        }
        Ok(())
    }
}

/// A function body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quotation {
    /// The number the code generator gave it; 0 is the main program.  Not
    /// part of the serialized form.
    pub id: usize,
    /// size of the register file
    pub rsize: usize,
    /// number of captured variables: the size of the environment that each
    /// call creates, or 0 if a call creates none
    pub vsize: usize,
    pub instrs: Vec<Instr>,
    /// how many links up from the environment of the frame that makes a
    /// closure of this quotation the closure's own environment is
    pub dskip: usize,
}

impl Quotation {
    pub fn serialize(&self) -> String {
        let mut out = format!("q {} {} {}\n", self.rsize, self.vsize, self.dskip);
        let lines: Vec<String> = self.instrs.iter().map(|i| i.to_string()).collect();
        out.push_str(&lines.join("\n"));
        out
    }
}

/// A constructor of a declared type, as the program lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CtorDef {
    pub name: String,
    /// its place among the constructors of its type
    pub tag: usize,
    /// for each field, the number of its name, if it has one
    pub fields: Vec<Option<usize>>,
}

impl CtorDef {
    pub fn serialize(&self) -> String {
        let mut out = format!("d {} {}", self.name, self.tag);
        for field in &self.fields {
            match field {
                Some(id) => out.push_str(&format!(" {}", id)),
                None => out.push_str(" -"),
            }
        }
        out
    }
}

/// What an object or a variable of the initialised values holds.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ref {
    /// nothing: a variable that was never bound
    None,
    Num(i64),
    /// a `u64`
    Nat(u64),
    /// an `f32` or an `f64`, as the 64 bits of the second
    Float(u64),
    /// the null pointer (no other pointer is there before `main`)
    Null,
    Str(String),
    /// an object, by number
    Obj(usize),
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Ref::None => write!(f, "-"),
            Ref::Num(n) => write!(f, "#{}", n),
            Ref::Nat(n) => write!(f, "#{}u", n),
            Ref::Float(bits) => write!(f, "#f{:016x}", bits),
            Ref::Null => write!(f, "#0p"),
            Ref::Str(s) => write!(f, "\"{}", base64::encode(s.as_bytes())),
            Ref::Obj(n) => write!(f, "@{}", n),
        }
    }
}

/// An object of the initialised values.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    /// a quotation, by its index in the program, and the number of the
    /// environment that is its access link
    Clos(usize, u64),
    /// a constructor, by number, and the fields
    Data(usize, Vec<Ref>),
    Tuple(Vec<Ref>),
    Vector(Vec<Ref>),
    /// keys and what they stand for, by turns, in the order of the keys
    Map(Vec<Ref>),
    /// how many places are behind, and the vector or the map
    Cursor(usize, Ref),
}

impl fmt::Display for Object {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (kind, items) = match self {
            Object::Clos(quot, env) => return write!(f, "o c {} {}", quot, env),
            Object::Cursor(at, over) => return write!(f, "o p {} {}", at, over),
            Object::Data(ctor, fields) => {
                write!(f, "o d {}", ctor)?;
                ("", fields)
            }
            Object::Tuple(items) => ("o t", items),
            Object::Vector(items) => ("o v", items),
            Object::Map(items) => ("o m", items),
        };
        write!(f, "{}", kind)?;
        for item in items {
            write!(f, " {}", item)?;
        }
        Ok(())
    }
}

/// An environment of the initialised values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvDef {
    /// its number: environments are numbered as the machine makes them
    pub id: u64,
    /// the number of its access link; 0 is the global environment
    pub parent: u64,
    pub vars: Vec<Ref>,
}

impl fmt::Display for EnvDef {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "e {} {}", self.id, self.parent)?;
        for var in &self.vars {
            write!(f, " {}", var)?;
        }
        Ok(())
    }
}

/// What the initialisation of a program made, as far as its `main` can
/// reach it: the environments in the order of their numbers, and the
/// objects, each of which refers only to objects before it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    pub envs: Vec<EnvDef>,
    pub objects: Vec<Object>,
}

impl Image {
    pub fn is_empty(&self) -> bool {
        self.envs.is_empty() && self.objects.is_empty()
    }

    /// The lines of the text form, each with its end.
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for env in &self.envs {
            out.push_str(&env.to_string());
            out.push('\n');
        }
        for object in &self.objects {
            out.push_str(&object.to_string());
            out.push('\n');
        }
        out
    }
}
