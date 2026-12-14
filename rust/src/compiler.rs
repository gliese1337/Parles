//! The compiler as a whole: source text to a linked program.

use crate::builtins::typetable;
use crate::codegen::codegen;
use crate::parser::parse;
use crate::program::{Arg, Op, Quotation};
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

pub fn compile(source: &str) -> Result<Compiled, Error> {
    let mut timer = Timer::new();
    let parsed = parse(source)?;
    timer.pass("parse");
    let mut ast = match parsed {
        Some(node) => {
            let renamed = alphavary(&node)?;
            drop(node);
            timer.pass("alphavary");
            let merged = merge(renamed);
            timer.pass("merge");
            Some(merged)
        }
        None => None,
    };
    let ty = typecheck(&mut ast, &builtin_env(typetable()))?;
    timer.pass("typecheck");
    let func = flatten(ast.as_ref());
    timer.pass("flatten");
    let quots = codegen(&func)?;
    timer.pass("codegen");
    let (prog, entry) = link(quots)?;
    timer.pass("link");
    Ok(Compiled { ty, prog, entry })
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

/// The text form of a program, which is what the VM loads.
pub fn serialize(prog: &[Quotation], entry: usize) -> String {
    let quots: Vec<String> = prog.iter().map(|q| q.serialize()).collect();
    format!("{}\n{}", entry, quots.join("\n"))
}
