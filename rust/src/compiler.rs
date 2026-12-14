//! The compiler as a whole: source text to a linked program.

use crate::builtins::typetable;
use crate::codegen::codegen;
use crate::parser::parse;
use crate::program::{Arg, Op, Quotation};
use crate::simplify::{flatten, simplify};
use crate::typechecker::{builtin_env, typecheck};
use crate::types::FuncType;
use crate::Error;
use std::collections::HashMap;

pub struct Compiled {
    /// The stack effect of the whole program.
    pub ty: FuncType,
    pub prog: Vec<Quotation>,
    /// The index in `prog` of the main program.
    pub entry: usize,
}

pub fn compile(source: &str) -> Result<Compiled, Error> {
    let mut ast = simplify(parse(source)?)?;
    let ty = typecheck(&mut ast, &builtin_env(typetable()))?;
    let quots = codegen(&flatten(ast.as_ref()))?;
    let (prog, entry) = link(quots)?;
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
