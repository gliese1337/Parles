//! The compiler as a whole: source text to a linked program.

use crate::builtins::typetable;
use crate::codegen::codegen;
use crate::data::Data;
use crate::parser::{parse_as, Mode};
use crate::program::{Arg, CtorDef, Op, Quotation};
use crate::alphavary::alphavary;
use crate::simplify::{flatten, merge};
use crate::typechecker::{builtin_env, typecheck};
use crate::types::FuncType;
use crate::Error;
use std::collections::HashMap;
use std::time::Instant;

pub struct Compiled {
    /// The stack effect of the whole program.
    pub ty: FuncType,
    pub prog: Vec<Quotation>,
    /// The index in `prog` of the main program.
    pub entry: usize,
    /// The constructors of the types the program declares, by number.
    pub ctors: Vec<CtorDef>,
    /// Does the program end by calling its `main`?
    pub main: bool,
}

impl Compiled {
    /// The text form of the program, which is what the VM loads.
    pub fn serialize(&self) -> String {
        if self.ctors.is_empty() {
            return serialize(&self.prog, self.entry);
        }
        let ctors: Vec<String> = self.ctors.iter().map(|c| c.serialize()).collect();
        let quots: Vec<String> = self.prog.iter().map(|q| q.serialize()).collect();
        format!("{}\n{}\n{}", self.entry, ctors.join("\n"), quots.join("\n"))
    }
}

/// Reports how long each pass of the compiler took, on standard error, when
/// the environment variable PARLES_TIME is set.
struct Timer {
    on: bool,
    last: Instant,
}

impl Timer {
    fn new() -> Timer {
        Timer { on: std::env::var_os("PARLES_TIME").is_some(), last: Instant::now() }
    }

    fn pass(&mut self, name: &str) {
        if self.on {
            let now = Instant::now();
            eprintln!("{:<10} {:>9.3} ms", name, (now - self.last).as_secs_f64() * 1000.0);
            self.last = now;
        }
    }
}

/// Compiles a program.
///
/// The statements of a program that are outside all brackets take nothing
/// from the stack and leave nothing on it: they bind names.  When they have
/// run, the word `main` is called, if there is one that takes the number of
/// arguments and the arguments and leaves a number (see the README).
pub fn compile(source: &str) -> Result<Compiled, Error> {
    compile_as(source, Mode::Program)
}

/// Compiles a fragment: code that may leave things on the stack, as the
/// contents of a bracket may.  Nothing is called when it has run; the VM
/// returns the stack it leaves.  (This is what a program was before it had
/// a `main`; the tests of the language and the tools in `tools/fuzz` work
/// on fragments.)
pub fn compile_fragment(source: &str) -> Result<Compiled, Error> {
    compile_as(source, Mode::Fragment)
}

pub fn compile_as(source: &str, mode: Mode) -> Result<Compiled, Error> {
    let mut timer = Timer::new();
    let parsed = parse_as(source, mode)?;
    let data = Data::new(&parsed.types)?;
    timer.pass("parse");
    let mut forward = Vec::new();
    let mut overloads = HashMap::new();
    let mut ast = match parsed.code {
        Some(node) => {
            let (renamed, declared, found) = alphavary(&node, &data, &parsed.words)?;
            forward = declared;
            overloads = found;
            drop(node);
            timer.pass("alphavary");
            let merged = merge(renamed);
            timer.pass("merge");
            Some(merged)
        }
        None => {
            // (a fragment with no code: nothing defines a declared word)
            if let Some(word) = parsed.words.first() {
                return Err(Error::Type(format!(
                    "The word {} has a declared type but no definition outside all brackets",
                    word.name
                )));
            }
            None
        }
    };
    let (ty, main) = typecheck(&mut ast, &builtin_env(typetable()), &data, &forward, overloads)?;
    timer.pass("typecheck");
    let func = flatten(ast.as_ref());
    timer.pass("flatten");
    let quots = codegen(&func, &data)?;
    timer.pass("codegen");
    let (prog, entry) = link(quots)?;
    timer.pass("link");
    Ok(Compiled { ty, prog, entry, ctors: data.defs(), main })
}

/// Replaces the quotation ids in `clos` instructions with positions in the
/// program.
fn link(mut quots: Vec<Quotation>) -> Result<(Vec<Quotation>, usize), Error> {
    let imap: HashMap<usize, usize> = quots.iter().enumerate().map(|(i, q)| (q.id, i)).collect();
    let find = |id: usize| {
        imap.get(&id).copied().ok_or_else(|| Error::Internal(format!("no quotation {}", id)))
    };
    for q in &mut quots {
        for instr in &mut q.instrs {
            if instr.op == Op::Clos {
                if let Arg::Display(depth, id) = instr.arg1 {
                    instr.arg1 = Arg::Display(depth, find(id)?);
                }
            }
        }
    }
    let entry = find(0)?;
    Ok((quots, entry))
}

/// The text form of a program that declares no types.
pub fn serialize(prog: &[Quotation], entry: usize) -> String {
    let quots: Vec<String> = prog.iter().map(|q| q.serialize()).collect();
    format!("{}\n{}", entry, quots.join("\n"))
}
