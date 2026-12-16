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
//! An argument is `#N` (an integer), `"...` (a string, base64), `rN` (a
//! register) or `[D]N` (variable N of the environment D links up the chain).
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
//! A program ends by calling its `main`, if it has one:
//!
//! ```text
//! n = args             push the number of arguments, then the arguments
//! n = call [0]7        main
//! r0 = pop
//! n = exit r0          the exit status
//! ```
//!
//! Everything before `args` is the program's initialisation, during which
//! the machine refuses `print` and `read`.  `exit rN` ends the run.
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
}

const OPS: [(Op, &str); 43] = [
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
            Arg::Reg(n) => write!(f, "r{}", n),
            Arg::Display(depth, index) => write!(f, "[{}]{}", depth, index),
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
