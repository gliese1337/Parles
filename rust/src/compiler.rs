//! The compiler as a whole: source text to a linked program.

use crate::builtins::typetable;
use crate::codegen::codegen;
use crate::data::Data;
use crate::parser::{parse_file, Mode};
use crate::program::{Arg, CtorDef, Dest, Image, Instr, Object, Op, Quotation};
use crate::alphavary::alphavary;
use crate::simplify::{flatten, merge};
use crate::typechecker::{builtin_env, typecheck};
use crate::types::FuncType;
use crate::vm::{initialise, Stop};
use crate::Error;
use std::collections::{BTreeSet, HashMap};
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
    /// What the initialisation of a program made (nothing, for a fragment
    /// and for a program without a `main`).
    pub image: Image,
    /// the C functions that the code calls, by number, and the libraries
    /// that the program names
    pub foreign: crate::foreign::Table,
}

impl Compiled {
    /// The text form of the program, which is what the VM loads.
    pub fn serialize(&self) -> String {
        let mut out = format!("{}\n", self.entry);
        for ctor in &self.ctors {
            out.push_str(&ctor.serialize());
            out.push('\n');
        }
        out.push_str(&self.foreign.serialize());
        out.push_str(&self.image.serialize());
        let quots: Vec<String> = self.prog.iter().map(|q| q.serialize()).collect();
        out.push_str(&quots.join("\n"));
        out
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
/// arguments and the arguments and leaves a number on top (see the README).
///
/// It is the compiler that runs those statements (`initialised`).  What is
/// compiled is what they made, and the call of `main`; a program that
/// cannot be initialised, because it prints or reads or fails or goes wrong
/// on the way, is rejected (`Error::Init`, `Error::Failed`), and one whose
/// initialisation does not end is never compiled.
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
    compile_file(source, mode, "", &mut crate::modules::no_files)
}

/// Compiles the program or fragment that is the file at `path` (empty if
/// it is not a file).  The files it imports are looked for from there, and
/// read by `loader`, which is given the path of each.
pub fn compile_file(
    source: &str,
    mode: Mode,
    path: &str,
    loader: &mut crate::modules::Loader,
) -> Result<Compiled, Error> {
    let mut timer = Timer::new();
    let parsed = parse_file(source, mode, path, loader)?;
    let data = Data::new(&parsed.types)?;
    timer.pass("parse");
    let mut forward = Vec::new();
    let mut overloads = HashMap::new();
    let mut origins = HashMap::new();
    let mut ast = match parsed.code {
        Some(node) => {
            let (renamed, found) =
                alphavary(&node, &data, &parsed.words, parsed.modular, &parsed.imports)?;
            forward = found.forward;
            overloads = found.overloads;
            origins = found.origins;
            drop(node);
            timer.pass("alphavary");
            // (a program of modules may be marks and nothing else)
            let merged = renamed.map(merge);
            timer.pass("merge");
            merged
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
    let libs = crate::foreign::libraries(ast.as_ref());
    let (ty, main) = typecheck(
        &mut ast,
        &builtin_env(typetable()),
        &data,
        &forward,
        overloads,
        origins,
        &parsed.imports,
    )?;
    timer.pass("typecheck");
    let func = flatten(ast.as_ref());
    timer.pass("flatten");
    let quots = codegen(&func, &data)?;
    timer.pass("codegen");
    let (mut prog, entry) = link(quots)?;
    timer.pass("link");
    let ctors = data.defs();
    if mode == Mode::Fragment {
        let foreign = crate::foreign::Table { funcs: crate::foreign::number(&mut prog)?, libs, ..Default::default() };
        return Ok(Compiled { ty, prog, entry, ctors, main, image: Image::default(), foreign });
    }
    let (mut prog, entry, image) = initialised(prog, entry, &ctors)?;
    timer.pass("initialise");
    // (the C functions that what is left of the code calls)
    let foreign = crate::foreign::Table { funcs: crate::foreign::number(&mut prog)?, libs, ..Default::default() };
    Ok(Compiled { ty, prog, entry, ctors, main, image, foreign })
}

/// Runs the initialisation of a program.  Returns the program that begins
/// where the initialisation ended: the quotations that can still be called,
/// which are those that the values `main` can reach are closures of and
/// those that these make closures of in turn, in the order they were in;
/// after them a quotation that calls `main`, which is the one to start in;
/// and the values.
///
/// A program without a `main` is one quotation that does nothing.
fn initialised(
    prog: Vec<Quotation>,
    entry: usize,
    ctors: &[CtorDef],
) -> Result<(Vec<Quotation>, usize, Image), Error> {
    let found = initialise(&prog, entry, ctors).map_err(|stop| match stop {
        Stop::Failed(message) => Error::Failed(message),
        Stop::Fault(message) => Error::Init(message),
    })?;
    let nothing = |instrs| Quotation { id: 0, rsize: 0, vsize: 0, instrs, dskip: 0 };
    let Some((mut image, main)) = found else {
        return Ok((vec![nothing(Vec::new())], 0, Image::default()));
    };
    // the quotations that can be called, and those still to be looked through
    let mut live: BTreeSet<usize> = BTreeSet::new();
    let mut work: Vec<usize> = Vec::new();
    for object in &image.objects {
        if let Object::Clos(quot, _) = object {
            if live.insert(*quot) {
                work.push(*quot);
            }
        }
    }
    let made = |instr: &Instr| match (instr.op, &instr.arg1) {
        (Op::Clos, Arg::Display(_, quot)) => Some(*quot),
        _ => None,
    };
    while let Some(quot) = work.pop() {
        let quot = prog.get(quot).ok_or_else(|| Error::Internal(format!("no quotation {}", quot)))?;
        for quot in quot.instrs.iter().filter_map(made) {
            if live.insert(quot) {
                work.push(quot);
            }
        }
    }
    // their new places
    let places: HashMap<usize, usize> = live.iter().enumerate().map(|(to, from)| (*from, to)).collect();
    let mut kept: Vec<Quotation> = Vec::with_capacity(live.len() + 1);
    for (at, mut quot) in prog.into_iter().enumerate() {
        if !live.contains(&at) {
            continue;
        }
        for instr in &mut quot.instrs {
            if let (Op::Clos, Arg::Display(depth, quot)) = (instr.op, &instr.arg1) {
                instr.arg1 = Arg::Display(*depth, places[quot]);
            }
        }
        quot.id = kept.len();
        kept.push(quot);
    }
    for object in &mut image.objects {
        if let Object::Clos(quot, _) = object {
            *quot = places[quot];
        }
    }
    let mut start = nothing(vec![
        Instr::new(Dest::None, Op::Args, Arg::Unused, Arg::Unused),
        Instr::new(Dest::None, Op::Call, Arg::Image(main), Arg::Unused),
        Instr::new(Dest::Reg(0), Op::Pop, Arg::Unused, Arg::Unused),
        Instr::new(Dest::None, Op::Exit, Arg::Reg(0), Arg::Unused),
    ]);
    start.rsize = 1;
    let entry = kept.len();
    start.id = entry;
    kept.push(start);
    Ok((kept, entry, image))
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
