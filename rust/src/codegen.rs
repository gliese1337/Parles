//! Code generation: from the flattened program to quotations.
//!
//! Display levels
//!
//! At run time every frame has an environment chain (see the VM): the global
//! environment, which holds the quotations, sits at depth 0, and each
//! quotation that owns captured variables adds one environment below the one
//! it was closed over.  A quotation without captured variables adds none and
//! runs directly in the environment it was closed over.
//!
//! In this module `depth` is always the depth of the environment of the frame
//! whose code is being generated, and a captured variable's `level` is the
//! depth of the environment that holds it.  A captured variable is therefore
//! `depth - level` links up the chain, and the global environment `depth`
//! links up.

use crate::ast::{Flat, Func, Lit, Usage, Word};
use crate::builtins;
use crate::program::{Arg, Dest, Instr, Op, Quotation};
use crate::types::Type;
use crate::Error;
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug)]
struct VarRecord {
    level: usize,
    index: usize,
    /// is the variable a word, to be called when referenced?
    word: bool,
    captured: bool,
}

/// The variables that the code being generated can see.
///
/// They are kept in one table that is added to on entering a function and
/// put back on leaving it, so that looking a name up takes the same time
/// however many functions are open.
#[derive(Default)]
struct SymTable<'f> {
    /// for each name, the variables that have it, innermost last
    table: HashMap<&'f str, Vec<VarRecord>>,
    /// the names added so far, in order
    trail: Vec<&'f str>,
}

impl<'f> SymTable<'f> {
    fn get(&self, name: &str) -> Option<&VarRecord> {
        self.table.get(name)?.last()
    }

    fn add(&mut self, name: &'f str, record: VarRecord) {
        self.table.entry(name).or_default().push(record);
        self.trail.push(name);
    }

    /// Takes out everything added since the trail was `mark` long.
    fn leave(&mut self, mark: usize) {
        while self.trail.len() > mark {
            let name = self.trail.pop().expect("the trail is longer than the mark");
            if let Some(records) = self.table.get_mut(name) {
                records.pop();
                if records.is_empty() {
                    self.table.remove(name);
                }
            }
        }
    }
}

/// How the frame at `depth` reaches a variable.
fn var_arg(record: &VarRecord, depth: usize) -> Result<Arg> {
    if !record.captured {
        return Ok(Arg::Reg(record.index));
    }
    match depth.checked_sub(record.level) {
        Some(links) => Ok(Arg::Display(links, record.index)),
        None => Err(Error::Internal("variable below the frame that uses it".to_string())),
    }
}

fn genword(val: &str, depth: usize, symtable: &SymTable) -> Result<Vec<Instr>> {
    if let Some(record) = symtable.get(val) {
        let arg = var_arg(record, depth)?;
        return Ok(vec![if record.word {
            Instr::new(Dest::None, Op::Call, arg, Arg::Unused) // call function
        } else {
            Instr::new(Dest::Stack, Op::Mov, arg, Arg::Unused) // push value
        }]);
    }
    // built-in operator
    builtins::ops(val).ok_or_else(|| Error::Internal(format!("no code for the word {}", val)))
}

/// Splits the variables a function binds into those used only by its own
/// code and those used by the functions nested in it.
fn capanalysis(func: &Func) -> (Vec<&Word>, Vec<&Word>) {
    let of = |usage: Usage| {
        let vars = func.vars.iter().zip(&func.usage);
        vars.filter(move |(_, u)| **u == usage).map(|(a, _)| a).collect()
    };
    (of(Usage::Local), of(Usage::Captured))
}

fn is_word(arg: &Word) -> bool {
    matches!(arg.ty, Some(Type::Func(_)))
}

/// Assigns a home to each variable of a function and adds them to the
/// symbol table.  `level` is the depth of the environment that will hold the
/// function's captured variables, if it turns out to have any.  Returns the
/// number of locals and the number of captured variables.
fn gensymtable<'f>(func: &'f Func, level: usize, symtable: &mut SymTable<'f>) -> (usize, usize) {
    // variable capture analysis
    let (locals, captured) = capanalysis(func);

    // assign display variable indices
    for (i, a) in captured.iter().enumerate() {
        symtable.add(&a.val, VarRecord { level, index: i, word: is_word(a), captured: true });
    }
    // assign local variable indices; registers 0 and 1 are scratch
    for (i, a) in locals.iter().enumerate() {
        symtable.add(&a.val, VarRecord { level, index: i + 2, word: is_word(a), captured: false });
    }
    (locals.len(), captured.len())
}

/// Replace a push that is immediately popped with a direct move.
fn optimize(instrs: Vec<Instr>) -> Vec<Instr> {
    let mut out: Vec<Instr> = Vec::with_capacity(instrs.len());
    for instr in instrs {
        if instr.op == Op::Pop {
            if let Some(prev) = out.last() {
                if prev.op == Op::Mov && prev.dest == Dest::Stack {
                    let prev = out.pop().unwrap();
                    if instr.dest != Dest::None {
                        out.push(Instr::new(instr.dest, Op::Mov, prev.arg1, prev.arg2));
                    }
                    continue;
                }
            }
        }
        out.push(instr);
    }
    out
}

/// A function whose code is being generated.
struct Open<'f> {
    body: &'f [Flat],
    /// the next step of the body to generate code for
    next: usize,
    code: Vec<Instr>,
    /// the variables of this frame that have not been stored yet
    unset: HashSet<&'f String>,
    /// the depth of the environment of the frame that runs this code
    depth: usize,
    /// the depth of the environment that holds its captured variables, if
    /// it has any
    level: usize,
    /// how long the symbol table's trail was before the function's variables
    mark: usize,
    id: usize,
    rsize: usize,
    vsize: usize,
    dskip: usize,
}

impl<'f> Open<'f> {
    fn new(func: &'f Func, depth: usize, mark: usize, id: usize) -> Open<'f> {
        let unset = func
            .body
            .iter()
            .filter_map(|n| match n {
                Flat::Pop(arg) => Some(&arg.val),
                _ => None,
            })
            .collect();
        Open {
            body: &func.body,
            next: 0,
            code: Vec::new(),
            unset,
            depth,
            level: 1,
            mark,
            id,
            rsize: 0,
            vsize: 0,
            dskip: 0,
        }
    }
}

/// Opens the quotation for a function that code at `depth` makes a closure
/// of.  `accesslevel` is the depth of the deepest environment from which the
/// function captures variables; the closure is made over that environment.
fn genquot<'f>(
    func: &'f Func,
    depth: usize,
    accesslevel: usize,
    id: usize,
    symtable: &mut SymTable<'f>,
) -> Result<Open<'f>> {
    // add the function's variables to the symbol table and get local
    // allocation sizes; our own captured variables, if any, live one level
    // below the access link
    let mark = symtable.trail.len();
    let (lsize, csize) = gensymtable(func, accesslevel + 1, symtable);
    let ndepth = if csize == 0 { accesslevel } else { accesslevel + 1 };
    let skip = depth
        .checked_sub(accesslevel)
        .ok_or_else(|| Error::Internal("closure over a deeper environment".to_string()))?;
    let mut open = Open::new(func, ndepth, mark, id);
    (open.level, open.rsize, open.vsize, open.dskip) = (accesslevel + 1, lsize + 2, csize, skip);
    Ok(open)
}

/// The code for a step that is not a function to make a closure of.
fn gennode(
    node: &Flat,
    depth: usize,
    symtable: &SymTable,
    unset: &HashSet<&String>,
) -> Result<Option<Vec<Instr>>> {
    Ok(Some(match node {
        // format the values on the stack
        Flat::Literal(Lit::Fmt(format)) => vec![Instr::new(
            Dest::Stack,
            Op::Fmt,
            Arg::Const(Lit::Str(format.clone())),
            Arg::Unused,
        )],
        // push value
        Flat::Literal(val) => {
            vec![Instr::new(Dest::Stack, Op::Mov, Arg::Const(val.clone()), Arg::Unused)]
        }
        Flat::Word(val) => genword(val, depth, symtable)?,
        Flat::Pop(arg) => {
            // since mutation is not implemented, we don't need to check
            // the level: this is guaranteed to always be local
            let dest = match symtable.get(&arg.val) {
                None => Dest::None, // unused variable == drop
                // move to the captured variable display or registers
                Some(record) if record.captured => Dest::Var(record.index),
                Some(record) => Dest::Reg(record.index),
            };
            vec![Instr::new(dest, Op::Pop, Arg::Unused, Arg::Unused)]
        }
        Flat::Func(func) => {
            // check special cases- re-use known quotations
            if func.vars.is_empty() && func.body.len() == 1 {
                // check if we need to unwrap and push a quoted function
                // (unless the function is this quote itself or a later
                // word of its group, whose variable is not set yet)
                if let Flat::Word(val) = &func.body[0] {
                    if let Some(record) = symtable.get(val) {
                        if record.word && !unset.contains(val) {
                            let arg = var_arg(record, depth)?;
                            return Ok(Some(vec![Instr::new(
                                Dest::Stack,
                                Op::Mov,
                                arg,
                                Arg::Unused,
                            )]));
                        }
                    }
                }
            }
            // a new quotation
            return Ok(None);
        }
    }))
}

/// Generates the quotations of a program.  The main program has id 0 and
/// comes last; every other quotation comes after the ones nested in it.
///
/// Functions nest as deep as the quotes of the source, so the ones being
/// generated are kept in a list and not on the call stack.
pub fn codegen(main: &Func) -> Result<Vec<Quotation>> {
    let mut qid = 0;
    // finished quotations, innermost first
    let mut quots: Vec<Quotation> = Vec::new();
    let mut symtable = SymTable::default();
    // main is closed over the global environment (depth 0)
    let (lsize, csize) = gensymtable(main, 1, &mut symtable);
    let mut open = Open::new(main, if csize == 0 { 0 } else { 1 }, 0, 0);
    (open.rsize, open.vsize) = (lsize + 2, csize);
    // the functions that the one being generated is nested in
    let mut outer: Vec<Open> = Vec::new();
    loop {
        if let Some(node) = open.body.get(open.next) {
            open.next += 1;
            if let Flat::Pop(arg) = node {
                open.unset.remove(&arg.val);
            }
            match (gennode(node, open.depth, &symtable, &open.unset)?, node) {
                (Some(code), _) => open.code.extend(code),
                (None, Flat::Func(func)) => {
                    qid += 1;
                    // the variables of the innermost function it captures
                    // from are the deepest (that function captures from the
                    // others)
                    let accesslevel = match func.access {
                        None => 0,
                        Some(n) => outer.get(n).unwrap_or(&open).level,
                    };
                    let inner = genquot(func, open.depth, accesslevel, qid, &mut symtable)?;
                    outer.push(std::mem::replace(&mut open, inner));
                }
                (None, _) => unreachable!("only a function is left to the caller"),
            }
            continue;
        }
        // the function is complete
        symtable.leave(open.mark);
        let Open { code, id, rsize, vsize, dskip, .. } = open;
        open = match outer.pop() {
            Some(parent) => parent,
            None => {
                quots.push(Quotation { id, rsize, vsize, instrs: code, dskip });
                return Ok(quots);
            }
        };
        quots.push(Quotation { id, rsize, vsize, instrs: optimize(code), dskip });
        // quotations live in the global environment, `depth` links up
        let depth = open.depth;
        open.code.push(Instr::new(Dest::Stack, Op::Clos, Arg::Display(depth, id), Arg::Unused));
    }
}
