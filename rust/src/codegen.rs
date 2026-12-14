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

use crate::ast::{Flat, Func, Lit, Word};
use crate::builtins;
use crate::program::{Arg, Dest, Instr, Op, Quotation};
use crate::types::Type;
use crate::Error;
use std::collections::{BTreeSet, HashMap, HashSet};

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug)]
struct VarRecord {
    level: usize,
    index: usize,
    /// is the variable a word, to be called when referenced?
    word: bool,
    captured: bool,
}

#[derive(Default)]
struct SymTable<'p> {
    parent: Option<&'p SymTable<'p>>,
    table: HashMap<String, VarRecord>,
}

impl<'p> SymTable<'p> {
    fn get(&self, name: &str) -> Option<&VarRecord> {
        let mut table = Some(self);
        while let Some(t) = table {
            if let Some(record) = t.table.get(name) {
                return Some(record);
            }
            table = t.parent;
        }
        None
    }

    fn extend(&'p self, table: HashMap<String, VarRecord>) -> SymTable<'p> {
        SymTable { parent: Some(self), table }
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
    let mut cused: BTreeSet<&String> = BTreeSet::new();
    for node in &func.body {
        if let Flat::Func(f) = node {
            cused.extend(&f.used);
        }
    }
    let locals =
        func.vars.iter().filter(|a| func.used.contains(&a.val) && !cused.contains(&a.val));
    let captured = func.vars.iter().filter(|a| cused.contains(&a.val));
    (locals.collect(), captured.collect())
}

fn is_word(arg: &Word) -> bool {
    matches!(arg.ty, Some(Type::Func(_)))
}

/// Assigns a home to each variable of a function.  `level` is the depth of
/// the environment that will hold the function's captured variables, if it
/// turns out to have any.  Returns the number of locals, the number of
/// captured variables and the new symbol table.
fn gensymtable<'p>(
    func: &Func,
    level: usize,
    symtable: &'p SymTable<'p>,
) -> (usize, usize, SymTable<'p>) {
    // variable capture analysis
    let (locals, captured) = capanalysis(func);

    let mut vtable = HashMap::new();
    // assign display variable indices
    for (i, a) in captured.iter().enumerate() {
        vtable.insert(
            a.val.clone(),
            VarRecord { level, index: i, word: is_word(a), captured: true },
        );
    }
    // assign local variable indices; registers 0 and 1 are scratch
    for (i, a) in locals.iter().enumerate() {
        vtable.insert(
            a.val.clone(),
            VarRecord { level, index: i + 2, word: is_word(a), captured: false },
        );
    }
    (locals.len(), captured.len(), symtable.extend(vtable))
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

struct Generator {
    qid: usize,
    /// finished quotations, innermost first
    quots: Vec<Quotation>,
}

impl Generator {
    fn genquot(&mut self, func: &Func, depth: usize, symtable: &SymTable) -> Result<Vec<Instr>> {
        // find the deepest environment from which we are capturing variables;
        // the closure is made over that environment
        let accesslevel = func
            .used
            .iter()
            .filter_map(|v| symtable.get(v))
            .filter(|record| record.captured)
            .map(|record| record.level)
            .max()
            .unwrap_or(0);

        // generate new symtable and get local allocation sizes
        // our own captured variables, if any, live one level below the access
        // link
        let (lsize, csize, nsymtable) = gensymtable(func, accesslevel + 1, symtable);
        let ndepth = if csize == 0 { accesslevel } else { accesslevel + 1 };
        let skip = depth
            .checked_sub(accesslevel)
            .ok_or_else(|| Error::Internal("closure over a deeper environment".to_string()))?;

        self.qid += 1;
        let id = self.qid;
        let instrs = optimize(self.genbody(&func.body, ndepth, &nsymtable)?);
        self.quots.push(Quotation { id, rsize: lsize + 2, vsize: csize, instrs, dskip: skip });
        // quotations live in the global environment, `depth` links up
        Ok(vec![Instr::new(Dest::Stack, Op::Clos, Arg::Display(depth, id), Arg::Unused)])
    }

    /// `unset`: the variables of this frame that have not been stored yet
    fn gennode(
        &mut self,
        node: &Flat,
        depth: usize,
        symtable: &SymTable,
        unset: &HashSet<&String>,
    ) -> Result<Vec<Instr>> {
        match node {
            // format the values on the stack
            Flat::Literal(Lit::Fmt(format)) => Ok(vec![Instr::new(
                Dest::Stack,
                Op::Fmt,
                Arg::Const(Lit::Str(format.clone())),
                Arg::Unused,
            )]),
            // push value
            Flat::Literal(val) => {
                Ok(vec![Instr::new(Dest::Stack, Op::Mov, Arg::Const(val.clone()), Arg::Unused)])
            }
            Flat::Word(val) => genword(val, depth, symtable),
            Flat::Pop(arg) => {
                // since mutation is not implemented, we don't need to check
                // the level: this is guaranteed to always be local
                let dest = match symtable.get(&arg.val) {
                    None => Dest::None, // unused variable == drop
                    // move to the captured variable display or registers
                    Some(record) if record.captured => Dest::Var(record.index),
                    Some(record) => Dest::Reg(record.index),
                };
                Ok(vec![Instr::new(dest, Op::Pop, Arg::Unused, Arg::Unused)])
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
                                return Ok(vec![Instr::new(
                                    Dest::Stack,
                                    Op::Mov,
                                    arg,
                                    Arg::Unused,
                                )]);
                            }
                        }
                    }
                }
                // generate a new quotation
                self.genquot(func, depth, symtable)
            }
        }
    }

    fn genbody(&mut self, nlist: &[Flat], depth: usize, symtable: &SymTable) -> Result<Vec<Instr>> {
        let mut code = Vec::new();
        let mut unset: HashSet<&String> = nlist
            .iter()
            .filter_map(|n| match n {
                Flat::Pop(arg) => Some(&arg.val),
                _ => None,
            })
            .collect();
        for n in nlist {
            if let Flat::Pop(arg) = n {
                unset.remove(&arg.val);
            }
            code.extend(self.gennode(n, depth, symtable, &unset)?);
        }
        Ok(code)
    }
}

/// Generates the quotations of a program.  The main program has id 0 and
/// comes last; every other quotation comes after the ones nested in it.
pub fn codegen(main: &Func) -> Result<Vec<Quotation>> {
    let mut generator = Generator { qid: 0, quots: Vec::new() };
    // main is closed over the global environment (depth 0)
    let top = SymTable::default();
    let (lsize, csize, symtable) = gensymtable(main, 1, &top);
    let depth = if csize == 0 { 0 } else { 1 };
    let instrs = generator.genbody(&main.body, depth, &symtable)?;
    let mut quots = generator.quots;
    quots.push(Quotation { id: 0, rsize: lsize + 2, vsize: csize, instrs, dskip: 0 });
    Ok(quots)
}
