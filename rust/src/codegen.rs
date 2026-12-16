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
//!
//! Declared types
//!
//! A constructor is the instruction `new`, and a field word is `get`, which
//! finds the field by the number of its name.  A `#match` is code of the
//! function it is written in:
//!
//! ```text
//! r0 = pop              the value
//! n = jtag r0           skip as many instructions as its constructor's place
//! n = jmp #..           to the arm for the first constructor of the type
//! n = jmp #..           to the arm for the second, and so on
//! r2 = fld r0 #0        an arm: the fields its arguments name go straight
//! s = fld r0 #1         to them, the others on the stack
//! ...
//! n = jmp #..           to the end (not after the last arm)
//! ```
//!
//! With a single arm there is nothing to choose and no table.  The `#else`
//! arm gets the value itself in place of fields.

use crate::ast::{Flat, FlatArm, Func, Lit, ScopeKind, Usage, Word};
use crate::builtins;
use crate::data::Data;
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

fn number(n: usize) -> Arg {
    Arg::Const(Lit::Num(n as i64))
}

fn genword(val: &str, depth: usize, symtable: &SymTable, data: &Data) -> Result<Vec<Instr>> {
    if let Some(record) = symtable.get(val) {
        let arg = var_arg(record, depth)?;
        return Ok(vec![if record.word {
            Instr::new(Dest::None, Op::Call, arg, Arg::Unused) // call function
        } else {
            Instr::new(Dest::Stack, Op::Mov, arg, Arg::Unused) // push value
        }]);
    }
    // a constructor: make a value from the fields on the stack
    if let Some(id) = data.ctor_id(val) {
        return Ok(vec![Instr::new(Dest::Stack, Op::New, number(id), Arg::Unused)]);
    }
    // a field: take it from the value on the stack
    if data.accessor(val).is_some() {
        let field = data
            .field_id(val)
            .ok_or_else(|| Error::Internal(format!("the field {} has no number", val)))?;
        return Ok(vec![
            Instr::new(Dest::Reg(0), Op::Pop, Arg::Unused, Arg::Unused),
            Instr::new(Dest::Stack, Op::Get, Arg::Reg(0), number(field)),
        ]);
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

/// How far a jump instruction jumps, counted from the instruction after it.
fn offset(instr: &Instr) -> Option<i64> {
    match (instr.op, &instr.arg1, &instr.arg2) {
        (Op::Jmp, Arg::Const(Lit::Num(n)), _) | (Op::Jz, _, Arg::Const(Lit::Num(n))) => Some(*n),
        _ => None,
    }
}

fn set_offset(instr: &mut Instr, n: i64) {
    let arg = if instr.op == Op::Jmp { &mut instr.arg1 } else { &mut instr.arg2 };
    *arg = Arg::Const(Lit::Num(n));
}

/// Replace a push that is immediately popped with a direct move.
///
/// A pop that a jump leads to is left alone: the push before it is not the
/// only thing that can come before it.  The jumps over a place where two
/// instructions became one or none are shortened to match.
fn optimize(instrs: Vec<Instr>) -> Vec<Instr> {
    let n = instrs.len();
    let land = |i: usize, instr: &Instr| {
        let to = i as i64 + 1 + offset(instr)?;
        usize::try_from(to).ok().filter(|to| *to <= n)
    };
    // the instructions that jumps lead to
    let mut target = vec![false; n + 1];
    for (i, instr) in instrs.iter().enumerate() {
        if let Some(to) = land(i, instr) {
            target[to] = true;
        }
    }
    let mut out: Vec<Instr> = Vec::with_capacity(n);
    // where each instruction went; for one that is gone, where the next went
    let mut place = vec![0; n + 1];
    let mut shorter = false;
    for (i, instr) in instrs.iter().enumerate() {
        if instr.op == Op::Pop && !target[i] {
            if let Some(prev) = out.last() {
                if prev.op == Op::Mov && prev.dest == Dest::Stack {
                    let prev = out.pop().unwrap();
                    if instr.dest != Dest::None {
                        out.push(Instr::new(instr.dest, Op::Mov, prev.arg1, prev.arg2));
                    }
                    place[i] = out.len();
                    shorter = true;
                    continue;
                }
            }
        }
        place[i] = out.len();
        out.push(instr.clone());
    }
    place[n] = out.len();
    if shorter {
        for (i, instr) in instrs.iter().enumerate() {
            if let Some(to) = land(i, instr) {
                let at = place[i];
                set_offset(&mut out[at], place[to] as i64 - (at as i64 + 1));
            }
        }
    }
    out
}

/// The code around a `#match` whose arms are being generated.
struct Block<'f> {
    /// the code the `#match` is in, and the step after it
    body: &'f [Flat],
    next: usize,
    arms: &'f [FlatArm],
    /// the arm being generated
    arm: usize,
    /// where the table of jumps starts, if there is one
    table: Option<usize>,
    /// for each constructor of the type, the arm that is for it
    handler: Vec<usize>,
    /// the jumps to the end
    exits: Vec<usize>,
}

/// A function whose code is being generated.
struct Open<'f> {
    body: &'f [Flat],
    /// the next step of the body to generate code for
    next: usize,
    code: Vec<Instr>,
    /// the `#match`es that the code being generated is in arms of
    blocks: Vec<Block<'f>>,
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
        let mut unset = HashSet::new();
        // (the arms of a `#match` are code of the function too)
        let mut bodies: Vec<&[Flat]> = vec![&func.body];
        while let Some(body) = bodies.pop() {
            for node in body {
                match node {
                    Flat::Pop(arg) => {
                        unset.insert(&arg.val);
                    }
                    Flat::Match(arms) => bodies.extend(arms.iter().map(|arm| &arm.body[..])),
                    _ => {}
                }
            }
        }
        Open {
            body: &func.body,
            next: 0,
            code: Vec::new(),
            blocks: Vec::new(),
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

/// Where the variable that a step pops is kept.
fn pop_dest(arg: &Word, symtable: &SymTable) -> Dest {
    // since mutation is not implemented, we don't need to check the level:
    // this is guaranteed to always be local
    match symtable.get(&arg.val) {
        None => Dest::None, // unused variable == drop
        // move to the captured variable display or registers
        Some(record) if record.captured => Dest::Var(record.index),
        Some(record) => Dest::Reg(record.index),
    }
}

/// Starts on the code of a `#match`: takes the value off the stack and, if
/// there is more than one arm, jumps to the one for its constructor.
fn start_match<'f>(open: &mut Open<'f>, arms: &'f [FlatArm], data: &Data) -> Result<()> {
    let internal = |msg: &str| Error::Internal(format!("#match: {}", msg));
    let ty = arms
        .iter()
        .find_map(|arm| data.ctor(arm.ctor.as_ref()?))
        .ok_or_else(|| internal("no arm names a constructor"))?
        .ty;
    let other = arms.iter().position(|arm| arm.ctor.is_none());
    let mut handler = Vec::new();
    for &id in &data.types[ty].ctors {
        let name = Some(&data.ctors[id].name);
        let arm = arms.iter().position(|arm| arm.ctor.as_ref() == name).or(other);
        handler.push(arm.ok_or_else(|| internal("a constructor has no arm"))?);
    }
    open.code.push(Instr::new(Dest::Reg(0), Op::Pop, Arg::Unused, Arg::Unused));
    let mut table = None;
    if arms.len() > 1 {
        open.code.push(Instr::new(Dest::None, Op::Jtag, Arg::Reg(0), Arg::Unused));
        table = Some(open.code.len());
        for _ in &handler {
            open.code.push(Instr::new(Dest::None, Op::Jmp, number(0), Arg::Unused));
        }
    }
    let block =
        Block { body: open.body, next: open.next, arms, arm: 0, table, handler, exits: Vec::new() };
    open.blocks.push(block);
    Ok(())
}

/// Starts on the arm that the innermost `#match` has come to: the jumps for
/// its constructors lead here, and its fields go where the arm wants them.
fn start_arm<'f>(open: &mut Open<'f>, symtable: &SymTable, data: &Data) -> Result<()> {
    let block = open.blocks.last().expect("a #match is under way");
    let arm = &block.arms[block.arm];
    let here = open.code.len();
    if let Some(table) = block.table {
        for (tag, handler) in block.handler.iter().enumerate() {
            if *handler == block.arm {
                let at = table + tag;
                set_offset(&mut open.code[at], here as i64 - (at as i64 + 1));
            }
        }
    }
    // what the arm gets: the fields of the value, by position, or (#else)
    // the value itself
    let fields = match &arm.ctor {
        Some(name) => {
            let ctor = data.ctor(name).ok_or_else(|| {
                Error::Internal(format!("#match: {} is not a constructor", name))
            })?;
            Some(ctor.fields.len())
        }
        None => None,
    };
    let part = |dest: Dest, i: usize| match fields {
        Some(_) => Instr::new(dest, Op::Fld, Arg::Reg(0), number(i)),
        None => Instr::new(dest, Op::Mov, Arg::Reg(0), Arg::Unused),
    };
    let count = fields.unwrap_or(1);
    // the ones that the arm starts by taking off the stack go straight to
    // where it keeps them
    let mut taken = 0;
    while taken < count {
        let arg = match arm.body.get(taken) {
            Some(Flat::Pop(arg)) => arg,
            _ => break,
        };
        open.unset.remove(&arg.val);
        let dest = pop_dest(arg, symtable);
        if dest != Dest::None {
            open.code.push(part(dest, taken));
        }
        taken += 1;
    }
    // the rest go on the stack, the first of them on top
    for i in (taken..count).rev() {
        open.code.push(part(Dest::Stack, i));
    }
    open.body = &arm.body;
    open.next = taken;
    Ok(())
}

/// Ends the arm that has just been generated.  Returns false if that ended
/// the `#match`; otherwise the next arm is still to be started.
fn end_arm(open: &mut Open) -> bool {
    let block = open.blocks.last_mut().expect("a #match is under way");
    if block.arm + 1 < block.arms.len() {
        // over the arms that follow
        block.exits.push(open.code.len());
        open.code.push(Instr::new(Dest::None, Op::Jmp, number(0), Arg::Unused));
        block.arm += 1;
        return true;
    }
    let block = open.blocks.pop().expect("a #match is under way");
    let end = open.code.len();
    for at in block.exits {
        set_offset(&mut open.code[at], end as i64 - (at as i64 + 1));
    }
    open.body = block.body;
    open.next = block.next;
    false
}

/// The code for a step that is neither a function to make a closure of nor
/// a `#match`.
fn gennode(
    node: &Flat,
    depth: usize,
    symtable: &SymTable,
    unset: &HashSet<&String>,
    data: &Data,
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
        Flat::Word(val) => genword(val, depth, symtable, data)?,
        Flat::Pop(arg) => {
            vec![Instr::new(pop_dest(arg, symtable), Op::Pop, Arg::Unused, Arg::Unused)]
        }
        Flat::Match(_) => return Ok(None),
        // a literal: note where the stack stands, and afterwards make one
        // value of what has been put on it since
        Flat::Mark => vec![Instr::new(Dest::None, Op::Mark, Arg::Unused, Arg::Unused)],
        Flat::Collect(kind) => {
            let op = match kind {
                ScopeKind::Tuple => Op::Tup,
                ScopeKind::Vector => Op::Vec,
                ScopeKind::Map => Op::Map,
                _ => return Err(Error::Internal("not a literal".to_string())),
            };
            vec![Instr::new(Dest::Stack, op, Arg::Unused, Arg::Unused)]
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
pub fn codegen(main: &Func, data: &Data) -> Result<Vec<Quotation>> {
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
            match (gennode(node, open.depth, &symtable, &open.unset, data)?, node) {
                (Some(code), _) => open.code.extend(code),
                (None, Flat::Match(arms)) => {
                    start_match(&mut open, arms, data)?;
                    start_arm(&mut open, &symtable, data)?;
                }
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
                (None, _) => unreachable!("only a function or a #match is left to the caller"),
            }
            continue;
        }
        if !open.blocks.is_empty() {
            // the end of an arm
            if end_arm(&mut open) {
                start_arm(&mut open, &symtable, data)?;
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
