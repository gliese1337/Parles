//! What a program that was compiled to LLVM code runs on (see `llvm`).
//!
//! Such a program is the code of its quotations, each a function, and this
//! is everything else: the values, the stack, the environments, and each
//! operation of the machine as a function that the code calls.  The values
//! are the machine's (`Value`), and so are the maps, the cursors, the
//! formats and the messages: a compiled program does what the machine does
//! with the program text, and says the same when it stops.
//!
//! The library that the crate builds (`libparles.a`, `parles.lib`) is this
//! module, to link with the code:
//!
//! ```text
//! parlesc --llvm program.par > program.ll
//! clang -O1 program.ll target/release/libparles.a -o program
//! ```
//!
//! A value in the code is three words (`%V`), which is a `Value` here.  An
//! operation is given where its result goes and where its two arguments
//! are, each of which may be nowhere:
//!
//! ```text
//! call void @parles_op_add(ptr %d, ptr %x, ptr %y)
//! ```
//!
//! The code does some of this by itself and calls the function here for the
//! rest (see `llvm`): it pushes and pops values, adds and compares
//! numbers, finds variables and copies values, and comes here when that
//! would stop the program, when the stack needs more room, and when a
//! value has to be let go of.  So the stack is in the open (`parles_sp`),
//! an environment begins with where its variables are (`Env`), and the
//! code reads values where they are: `laid_out` checks, before the program
//! starts, that they are where the code looks.
//!
//! The registers of a call are in its frame on the processor's stack, and
//! this is told when the call ends (`parles_leave`), so that what they hold
//! is let go of.  Calls are the processor's calls: a program runs on a
//! stack of its own, of 1024 megabytes or as many as the environment
//! variable PARLES_STACK says, and stops when that is full.
//!
//! The program is given its arguments as the machine gives them: the first
//! is its own name, and the second is the name of the file that `read`
//! reads (`-`, or none at all, for the standard input).  The file is opened
//! when the program first reads.

use super::*;
use std::ffi::{c_char, c_int, CStr};
use std::io::BufWriter;

/// The code of a quotation: a function of the code's own calling
/// convention, which only the code calls.
type Code = *const u8;

/// A quotation, as the code lists them: each points to the one before.
#[repr(C)]
pub struct QuotDesc {
    code: Code,
    dskip: u64,
    before: *const QuotDesc,
}

/// A line of the program text that the code brings along: one for each
/// constructor, environment and object, as `program` describes them.  The
/// characters follow the length.
#[repr(C)]
pub struct LineDesc {
    before: *const LineDesc,
    len: u64,
}

/// A string that is written in the code: the value, which is made the first
/// time it is used, the length and after that the characters.
#[repr(C)]
pub struct TextDesc {
    value: Value,
    len: u64,
}

/// The program, as the code describes it.
#[repr(C)]
pub struct ProgramDesc {
    /// which form of all this the code was made for
    version: u64,
    /// 0 for a fragment, 1 for a program
    mode: u64,
    /// the index of the quotation to start in
    entry: u64,
    /// the last quotation
    quots: *const QuotDesc,
    /// the last line
    lines: *const LineDesc,
    /// calls a quotation: the code and the environment
    call: unsafe extern "C" fn(Code, *const Env),
    /// what the program makes programs with, if it makes any (`native`):
    /// how many bytes there are, which is the first eight of them, or 0
    payload: *const u64,
}

/// The form that this module is for.
const VERSION: u64 = 3;

// What the code takes for granted, since it reads values and environments
// itself: where the parts of each are.  (`laid_out` looks at the rest of
// it, which cannot be told before the program runs.)
const _: () = assert!(std::mem::size_of::<Value>() == 24);
const _: () = assert!(std::mem::offset_of!(Env, at) == 0);
const _: () = assert!(std::mem::offset_of!(Env, count) == 8);
const _: () = assert!(std::mem::offset_of!(Env, parent) == 16);
const _: () = assert!(std::mem::offset_of!(Env, global) == 24);
const _: () = assert!(std::mem::offset_of!(Env, depth) == 32);
const _: () = assert!(std::mem::size_of::<Option<Rc<Env>>>() == 8);
const _: () = assert!(std::mem::size_of::<Tree>() == 8);

// The stack, which the code pushes on and pops off by itself.  It is the
// values from `parles_base` up to `parles_sp`, the top being the last, in
// room that ends at `parles_limit`; every place from `parles_sp` up to
// there holds none.  The code asks for more room when it is full
// (`parles_grow`), and leaves a pop that finds nothing to `parles_op_pop`.

/// Where the next value that is pushed goes.
#[no_mangle]
#[allow(non_upper_case_globals)]
pub static mut parles_sp: *mut Value = std::ptr::null_mut();
/// Where the first value is.
#[no_mangle]
#[allow(non_upper_case_globals)]
pub static mut parles_base: *mut Value = std::ptr::null_mut();
/// Where the room for the stack ends.
#[no_mangle]
#[allow(non_upper_case_globals)]
pub static mut parles_limit: *mut Value = std::ptr::null_mut();
/// Where the stack of calls may not go below.
#[no_mangle]
#[allow(non_upper_case_globals)]
pub static mut parles_floor: usize = 0;

/// Makes the room for the stack twice what it is.
#[no_mangle]
#[cold]
pub extern "C" fn parles_grow() {
    use std::alloc::{alloc_zeroed, dealloc, handle_alloc_error, Layout};
    unsafe {
        let height = parles_sp.offset_from(parles_base) as usize;
        let room = parles_limit.offset_from(parles_base) as usize;
        let more = (room * 2).max(1024);
        let layout = match Layout::array::<Value>(more) {
            Ok(layout) => layout,
            Err(_) => fault("the stack is too high"),
        };
        // (all zeros: none in every place)
        let base = alloc_zeroed(layout) as *mut Value;
        if base.is_null() {
            handle_alloc_error(layout);
        }
        if room > 0 {
            std::ptr::copy_nonoverlapping(parles_base, base, height);
            dealloc(parles_base as *mut u8, Layout::array::<Value>(room).unwrap());
        }
        parles_base = base;
        parles_sp = base.add(height);
        parles_limit = base.add(more);
    }
}

#[inline(always)]
unsafe fn push(value: Value) {
    if parles_sp == parles_limit {
        parles_grow();
    }
    parles_sp.write(value);
    parles_sp = parles_sp.add(1);
}

#[inline(always)]
unsafe fn pop() -> Result<Value, String> {
    if parles_sp == parles_base {
        return Err("stack underflow".to_string());
    }
    parles_sp = parles_sp.sub(1);
    let value = parles_sp.read();
    parles_sp.write(Value::None);
    Ok(value)
}

/// How many values are on the stack.
unsafe fn height() -> usize {
    parles_sp.offset_from(parles_base) as usize
}

/// Takes the values from `at` up off the stack: the top is the last.
unsafe fn split_off(at: usize) -> Vec<Value> {
    let mut values = Vec::with_capacity(height() - at);
    let from = parles_base.add(at);
    let mut place = from;
    while place < parles_sp {
        values.push(place.read());
        place.write(Value::None);
        place = place.add(1);
    }
    parles_sp = from;
    values
}

/// Are values, and what counts the uses of one, where the code looks for
/// them?  A value that is held somewhere else is a pointer to the count of
/// its uses, which is one more for each place that it is in; an
/// environment is two words after its count.  (The library that Rust comes
/// with says nothing about this, so it is looked at: with another Rust it
/// could be otherwise, and then the code may not run.)
fn laid_out() -> bool {
    unsafe fn words(value: &Value) -> [usize; 3] {
        *(value as *const Value as *const [usize; 3])
    }
    unsafe {
        let text = Text::new("");
        let env = Rc::new(Env::new(None, None, 0, 0, Vec::new()));
        let data = Rc::new(Data {
            ctor: Rc::new(CtorDef { name: String::new(), tag: 0, fields: Vec::new() }),
            fields: Vec::new(),
        });
        let group = Rc::new(Group { shape: Shape::Tuple, items: Vec::new() });
        let mut tree: Tree = None;
        insert(&mut tree, Value::Int(0), Value::Int(0));
        let cursor = Rc::new(Cursor { over: Value::None, at: 0 });
        // each held twice
        let values = [
            (2, 1, Value::Str(text.clone())),
            (4, 2, Value::Clos(0, env.clone())),
            (5, 1, Value::Data(data.clone())),
            (6, 1, Value::Group(group.clone())),
            (7, 1, Value::Map(tree.clone())),
            (8, 1, Value::Cursor(cursor.clone())),
        ];
        let counted = values.iter().all(|(tag, at, value)| {
            let words = words(value);
            words[0] == *tag && *(words[*at] as *const usize) == 2
        });
        counted
            && words(&Value::None)[0] == 0
            && words(&Value::Int(7))[..2] == [1, 7]
            && words(&Value::Quot(7))[..2] == [3, 7]
            && words(&Value::Map(None))[..2] == [7, 0]
            && words(&values[1].2)[2] + 16 == Rc::as_ptr(&env) as usize
            && *(&env.parent as *const Option<Rc<Env>> as *const usize) == 0
    }
}

struct Runtime {
    /// how high the stack was at the start of each literal under way
    marks: Vec<usize>,
    /// the initialised values
    objects: Vec<Value>,
    ctors: Vec<Rc<CtorDef>>,
    /// the code of each quotation and how many links its closures skip
    quots: Vec<(Code, usize)>,
    /// how many environments have been made
    made: u64,
    args: Vec<String>,
    fragment: bool,
    /// a program is being initialised until it comes to its `args`
    init: bool,
    out: BufWriter<std::io::Stdout>,
    /// what the program has printed since it said `capture`
    kept: Option<Vec<u8>>,
    /// the format strings met so far, parsed
    formats: HashMap<usize, (Rc<Text>, Vec<Piece>)>,
    /// what an argument that is nowhere is
    none: Value,
    /// the C side: `errno` as the last call left it, whether C has been
    /// called since the program last printed, and the strings that the
    /// call under way is given
    c: super::ffi::State,
    strings: Vec<std::ffi::CString>,
    /// the functions of the program that C was given for the calls under
    /// way, and for each call under way how many strings and how many
    /// functions there were when it began
    functions: Vec<*mut super::ffi::Entry>,
    calls: Vec<(usize, usize)>,
    /// calls a quotation: the code and the environment
    call: unsafe extern "C" fn(Code, *const Env),
}

static mut RT: *mut Runtime = std::ptr::null_mut();

#[inline(always)]
unsafe fn rt() -> &'static mut Runtime {
    &mut *RT
}

#[inline(always)]
unsafe fn arg(at: *const Value) -> &'static Value {
    if at.is_null() {
        &(*RT).none
    } else {
        &*at
    }
}

/// Ends the run: the machine could not go on.
#[cold]
fn fault(message: &str) -> ! {
    unsafe {
        if !RT.is_null() {
            let _ = rt().out.flush();
        }
    }
    eprintln!("Run-time error: {}", message);
    std::process::exit(1)
}

/// Ends the run with a status.
fn finish(status: i32) -> ! {
    unsafe {
        if rt().out.flush().is_err() {
            std::process::exit(1);
        }
    }
    std::process::exit(status)
}

fn initialising(what: &str) -> String {
    format!("{} during initialisation: only main, and what it calls, can {}", what, what)
}

/// Runs the program that the code describes, with the arguments of the
/// process.  Does not return: the process ends with the program's status.
///
/// # Safety
/// `desc` is the description that `llvm` wrote, in a program that it wrote.
#[no_mangle]
pub unsafe extern "C" fn parles_run(desc: *const ProgramDesc, argc: c_int, argv: *const *const c_char) -> c_int {
    // (elsewhere than on Windows the arguments are those that `main` was
    // given: the library is not what started the process)
    let args: Vec<String> = if cfg!(windows) || argv.is_null() {
        std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()).collect()
    } else {
        (0..argc as usize)
            .map(|i| CStr::from_ptr(*argv.add(i)).to_string_lossy().into_owned())
            .collect()
    };
    let megabytes = match std::env::var("PARLES_STACK") {
        Ok(text) => match text.trim().parse::<usize>() {
            Ok(n) if n > 0 => n,
            _ => {
                eprintln!("Run-time error: PARLES_STACK is a number of megabytes, not {}", text);
                return 1;
            }
        },
        Err(_) => 1024,
    };
    let size = megabytes.saturating_mul(1 << 20);
    let desc = desc as usize;
    let thread = std::thread::Builder::new().stack_size(size).spawn(move || {
        let here = 0u8;
        // (what is left under the floor is for the operations themselves)
        let floor = (&here as *const u8 as usize).saturating_sub(size) + size / 16 + (1 << 18);
        start(&*(desc as *const ProgramDesc), args, floor)
    });
    match thread.map(|thread| thread.join()) {
        Ok(_) => 1,
        Err(e) => {
            eprintln!("Run-time error: no stack of {} megabytes for the program: {}", megabytes, e);
            1
        }
    }
}

unsafe fn start(desc: &ProgramDesc, args: Vec<String>, floor: usize) -> ! {
    let invalid = |message: String| -> ! {
        eprintln!("Run-time error: invalid program: {}", message);
        std::process::exit(1)
    };
    if desc.version != VERSION {
        invalid(format!(
            "the code is of form {} and this library is for form {}",
            desc.version, VERSION
        ));
    }
    // a program that makes programs has with it what it makes them with
    if !desc.payload.is_null() {
        let length = desc.payload.read_unaligned() as usize;
        if length > 0 {
            crate::native::carry(std::slice::from_raw_parts(desc.payload as *const u8, length));
        }
    }
    let mut quots: Vec<(Code, usize)> = Vec::new();
    let mut at = desc.quots;
    while !at.is_null() {
        quots.push(((*at).code, (*at).dskip as usize));
        at = (*at).before;
    }
    quots.reverse();
    let mut lines: Vec<&str> = Vec::new();
    let mut at = desc.lines;
    while !at.is_null() {
        let bytes = std::slice::from_raw_parts((at as *const u8).add(16), (*at).len as usize);
        match std::str::from_utf8(bytes) {
            Ok(line) => lines.push(line),
            Err(_) => invalid("a line is not UTF-8".to_string()),
        }
        at = (*at).before;
    }
    lines.reverse();
    let mut ctors: Vec<CtorDef> = Vec::new();
    let mut image = Image::default();
    for line in lines {
        let read = if line.starts_with("d ") {
            parse_ctor(line).map(|ctor| ctors.push(ctor))
        } else if line.starts_with("e ") {
            parse_env(line).map(|env| image.envs.push(env))
        } else if line.starts_with("o ") {
            parse_object(line).map(|object| image.objects.push(object))
        } else {
            Err(format!("invalid line: {}", line))
        };
        if let Err(message) = read {
            invalid(message);
        }
    }
    let entry = desc.entry as usize;
    if entry >= quots.len() {
        invalid(format!("no quotation {} to start in", entry));
    }
    let ctors: Vec<Rc<CtorDef>> = ctors.into_iter().map(Rc::new).collect();
    if !laid_out() {
        invalid("this library was built with a Rust whose values are not where the code looks for them".to_string());
    }
    let genv = Rc::new(Env::new(None, None, 0, 0, (0..quots.len()).map(Value::Quot).collect()));
    let (objects, made) = match restore(image, quots.len(), &ctors, &genv) {
        Ok(restored) => restored,
        Err(message) => invalid(message),
    };
    let fragment = desc.mode == 0;
    let code = quots[entry].0;
    parles_floor = floor;
    parles_grow();
    RT = Box::into_raw(Box::new(Runtime {
        marks: Vec::new(),
        objects,
        ctors,
        quots,
        made,
        args,
        fragment,
        init: !fragment,
        out: BufWriter::new(std::io::stdout()),
        kept: None,
        formats: HashMap::new(),
        none: Value::None,
        c: super::ffi::State::default(),
        strings: Vec::new(),
        functions: Vec::new(),
        calls: Vec::new(),
        call: desc.call,
    }));
    // (the functions of the program that C calls are run here: see `run_for_c`)
    super::ffi::runner(Some(super::ffi::Runner { with: std::ptr::null_mut(), run: run_for_c, stop: stop_for_c }));
    (desc.call)(code, Rc::into_raw(genv));
    let rt = rt();
    if fragment {
        let mut stack = split_off(0);
        stack.reverse();
        if writeln!(rt.out, "Final Stack: {}", format_stack(&stack)).is_err() {
            std::process::exit(1);
        }
    }
    finish(0)
}

// ------------------------------------------------------------------ calls

/// The start of a call: the environment that the call runs in, which is
/// the closure's, or a new one linked to it if the quotation has `vsize`
/// variables that closures capture.  The call owns it.
///
/// # Safety
/// `penv` is an environment that the caller owned.
#[no_mangle]
pub unsafe extern "C" fn parles_enter(penv: *const Env, vsize: u64) -> *const Env {
    let rt = rt();
    let here = 0u8;
    if (&here as *const u8 as usize) < parles_floor {
        fault("the stack of calls is full (PARLES_STACK is its size in megabytes)");
    }
    if vsize == 0 {
        return penv;
    }
    let penv = Rc::from_raw(penv);
    let global = Some(penv.global.clone().unwrap_or_else(|| penv.clone()));
    let depth = penv.depth + 1;
    rt.made += 1;
    Rc::into_raw(Rc::new(Env::new(Some(penv), global, depth, rt.made, nones(vsize as usize))))
}

/// The end of a call: its registers and its environment are let go of.
///
/// # Safety
/// `regs` are the `count` registers of the call and `env` is what
/// `parles_enter` gave it.
#[no_mangle]
pub unsafe extern "C" fn parles_leave(regs: *mut Value, count: u64, env: *const Env) {
    for i in 0..count as usize {
        let reg = &mut *regs.add(i);
        if !matches!(reg, Value::None | Value::Int(_)) {
            *reg = Value::None;
        }
    }
    drop(Rc::from_raw(env));
}

/// Where variable `index` of the environment `links` up from `env` is.
///
/// # Safety
/// `env` is the environment of the call.
#[no_mangle]
pub unsafe extern "C" fn parles_var(env: *const Env, links: u64, index: u64) -> *mut Value {
    let mut env = &*env;
    if links as usize == env.depth {
        if let Some(global) = &env.global {
            env = global;
        }
    } else {
        for _ in 0..links {
            match &env.parent {
                Some(parent) => env = parent,
                None => fault("environment chain too short"),
            }
        }
    }
    let vars = &mut *env.vars.as_ptr();
    match vars.get_mut(index as usize) {
        Some(var) => var,
        None => fault(&format!("no variable [{}]{}", links, index)),
    }
}

/// Where object `n` of the initialised values is.
#[no_mangle]
pub unsafe extern "C" fn parles_object(n: u64) -> *const Value {
    match rt().objects.get(n as usize) {
        Some(object) => object,
        None => fault(&format!("no object @{}", n)),
    }
}

/// Makes the value of a string that is written in the code, unless it is
/// made.
///
/// # Safety
/// `desc` is a string of the code.
#[no_mangle]
pub unsafe extern "C" fn parles_text(desc: *mut TextDesc) {
    if let Value::None = (*desc).value {
        let bytes = std::slice::from_raw_parts((desc as *const u8).add(32), (*desc).len as usize);
        match std::str::from_utf8(bytes) {
            Ok(text) => (*desc).value = Value::Str(Text::new(text)),
            Err(_) => fault("string is not UTF-8"),
        }
    }
}

/// Lets go of the value at `at`.
#[no_mangle]
pub unsafe extern "C" fn parles_clear(at: *mut Value) {
    *at = Value::None;
}

/// The place of the value's constructor in its type.
#[no_mangle]
pub unsafe extern "C" fn parles_tag(at: *const Value) -> u64 {
    match data(arg(at)) {
        Ok(data) => data.ctor.tag as u64,
        Err(message) => fault(&message),
    }
}

/// A jump to nowhere in the quotation.
#[no_mangle]
pub extern "C" fn parles_jump() {
    fault("jump out of the quotation")
}

/// The code of the closure at `at`, to call; the environment to call it
/// with, which the call will own, is stored at `env`.
#[no_mangle]
pub unsafe extern "C" fn parles_callee(at: *const Value, env: *mut *const Env) -> Code {
    match arg(at) {
        Value::Clos(quot, penv) => match rt().quots.get(*quot) {
            Some((code, _)) => {
                *env = Rc::into_raw(penv.clone());
                *code
            }
            None => fault(&format!("no quotation {}", quot)),
        },
        Value::None => fault("a word was called before its definition was reached"),
        v => fault(&format!("expected a closure, found {}", v)),
    }
}

// ------------------------------------------------------------- operations

/// An operation of the machine: `d` is where the result goes, and the two
/// arguments are at `a` and `b`, or nowhere.
macro_rules! op {
    ($name:ident, |$rt:ident, $a:ident, $b:ident| $body:expr) => {
        /// # Safety
        /// The three are places of values in the code, or null.
        #[no_mangle]
        pub unsafe extern "C" fn $name(d: *mut Value, a: *const Value, b: *const Value) {
            #[allow(unused_variables)]
            let ($rt, $a, $b) = (rt(), arg(a), arg(b));
            #[allow(clippy::redundant_closure_call, unreachable_code)]
            let out: Result<Value, String> = (|| Ok($body))();
            match out {
                Ok(value) => *d = value,
                Err(message) => fault(&message),
            }
        }
    };
}

op!(parles_op_mov, |rt, a, b| a.clone());
op!(parles_op_add, |rt, a, b| arith(Op::Add, a, b)?);
op!(parles_op_sub, |rt, a, b| arith(Op::Sub, a, b)?);
op!(parles_op_mul, |rt, a, b| arith(Op::Mul, a, b)?);
op!(parles_op_div, |rt, a, b| arith(Op::Div, a, b)?);
op!(parles_op_mod, |rt, a, b| arith(Op::Mod, a, b)?);
op!(parles_op_lt, |rt, a, b| truth(less(a, b)?));
op!(parles_op_gt, |rt, a, b| truth(less(b, a)?));
op!(parles_op_eq, |rt, a, b| truth(equal(a, b)));
op!(parles_op_not, |rt, a, b| truth(matches!(a, Value::Int(0))));
op!(parles_op_and, |rt, a, b| truth(int(a)? != 0 && int(b)? != 0));
op!(parles_op_or, |rt, a, b| truth(int(a)? != 0 || int(b)? != 0));
op!(parles_op_dmod, |rt, a, b| {
    let (q, r) = quotient(a, b)?;
    push(r);
    push(q);
    Value::None
});
op!(parles_op_pop, |rt, a, b| pop()?);
op!(parles_op_print, |rt, a, b| {
    if rt.init {
        return Err(initialising("print"));
    }
    if rt.c.called {
        // (what C printed before this comes before it)
        rt.c.called = false;
        super::ffi::flush_c();
    }
    match &mut rt.kept {
        Some(kept) => writeln!(kept, "{}", a),
        None => writeln!(rt.out, "{}", a),
    }
    .map_err(|e| e.to_string())?;
    Value::None
});
op!(parles_op_keep, |rt, a, b| {
    if rt.init {
        return Err(initialising("capture"));
    }
    rt.kept.get_or_insert_with(Vec::new);
    Value::None
});
op!(parles_op_kept, |rt, a, b| {
    if rt.init {
        return Err(initialising("captured"));
    }
    Value::Str(Text::new(text_of(rt.kept.take().unwrap_or_default())))
});
op!(parles_op_native, |rt, a, b| {
    if rt.init {
        return Err(initialising("native"));
    }
    let (name, level, linked) = (pop()?, pop()?, pop()?);
    native(a, b, &name, &level, &linked)?
});
op!(parles_op_read, |rt, a, b| {
    if rt.init {
        return Err(initialising("read"));
    }
    let mut bytes = Vec::new();
    let name = rt.args.get(1).map_or("-", |name| name.as_str());
    let read = if name == "-" {
        std::io::stdin().read_to_end(&mut bytes)
    } else {
        match std::fs::File::open(name) {
            Ok(mut file) => file.read_to_end(&mut bytes),
            Err(e) => return Err(format!("cannot read the input {}: {}", name, e)),
        }
    };
    read.map_err(|e| format!("cannot read the input: {}", e))?;
    Value::Str(Text::new(String::from_utf8(bytes).map_err(|_| "the input is not UTF-8")?))
});
op!(parles_op_file, |rt, a, b| {
    if rt.init {
        return Err(initialising("read-file"));
    }
    let name = text(a)?.to_string();
    match std::fs::read(&name).map(String::from_utf8) {
        Ok(Ok(contents)) => Value::Str(Text::new(contents)),
        Ok(Err(_)) => return Err(format!("read-file: the file {} is not UTF-8", name)),
        Err(_) => return Err(format!("read-file: the file {} cannot be read", name)),
    }
});
op!(parles_op_len, |rt, a, b| Value::Int(text(a)?.length() as i64));
op!(parles_op_char, |rt, a, b| {
    let (text, position) = (text(a)?, int(b)?);
    match usize::try_from(position).ok().and_then(|at| text.char_at(at)) {
        Some(c) => Value::Int(c as i64),
        None => {
            return Err(format!(
                "char-at: no position {} in a string of {} characters",
                position,
                text.length()
            ))
        }
    }
});
op!(parles_op_slice, |rt, a, b| {
    let (text, from) = (text(a)?, int(b)?);
    let to = int(&pop()?)?;
    let part = match (usize::try_from(from), usize::try_from(to)) {
        (Ok(from), Ok(to)) => text.slice(from, to),
        _ => None,
    };
    match part {
        Some(part) => Value::Str(Text::new(part)),
        None => {
            return Err(format!(
                "slice: no part from {} to {} in a string of {} characters",
                from,
                to,
                text.length()
            ))
        }
    }
});
op!(parles_op_fail, |rt, a, b| {
    let message = text(a)?.to_string();
    let _ = rt.out.flush();
    eprintln!("{}", message);
    std::process::exit(1)
});
op!(parles_op_fmt, |rt, a, b| {
    let format = match a {
        Value::Str(s) => s,
        v => return Err(format!("expected a format string, found {}", v)),
    };
    // (the string is kept with what was read in it, so that no other is
    // ever where it is)
    let key = Rc::as_ptr(format) as usize;
    if !rt.formats.contains_key(&key) {
        rt.formats.insert(key, (format.clone(), format::parse(format)?));
    }
    let mut text = String::new();
    for piece in &rt.formats[&key].1 {
        match piece {
            Piece::Text(t) => text.push_str(t),
            Piece::Arg(spec) => text.push_str(&formatted(spec, pop()?)?),
        }
    }
    Value::Str(Text::new(text))
});
/// A closure of the quotation at `a`, made by a call whose environment is
/// `env`.
///
/// # Safety
/// `d` and `a` are places of values in the code and `env` is the
/// environment of the call.
#[no_mangle]
pub unsafe extern "C" fn parles_op_clos(d: *mut Value, a: *const Value, env: *const Env) {
    let quot = match arg(a) {
        Value::Quot(quot) => *quot,
        v => fault(&format!("expected a quotation, found {}", v)),
    };
    let dskip = match rt().quots.get(quot) {
        Some((_, dskip)) => *dskip,
        None => fault(&format!("no quotation {}", quot)),
    };
    // (the call goes on owning its environment)
    let env = std::mem::ManuallyDrop::new(Rc::from_raw(env));
    // compute the access link
    match ancestor(&env, dskip) {
        Ok(link) => *d = Value::Clos(quot, link.clone()),
        Err(message) => fault(&message),
    }
}
op!(parles_op_new, |rt, a, b| {
    let ctor = usize::try_from(int(a)?).ok().and_then(|id| rt.ctors.get(id));
    let ctor = ctor.ok_or_else(|| format!("no constructor {}", a))?.clone();
    let mut fields = Vec::with_capacity(ctor.fields.len());
    for _ in 0..ctor.fields.len() {
        fields.push(pop()?);
    }
    Value::Data(Rc::new(Data { ctor, fields }))
});
op!(parles_op_get, |rt, a, b| {
    let value = data(a)?;
    let name = usize::try_from(int(b)?).ok();
    let at = value.ctor.fields.iter().position(|field| name.is_some() && *field == name);
    match at.and_then(|at| value.fields.get(at)) {
        Some(field) => field.clone(),
        None => return Err(format!("{} has no field number {}", value.ctor.name, b)),
    }
});
op!(parles_op_fld, |rt, a, b| {
    let value = data(a)?;
    let at = usize::try_from(int(b)?).ok();
    match at.and_then(|at| value.fields.get(at)) {
        Some(field) => field.clone(),
        None => return Err(format!("{} has no field at {}", value.ctor.name, b)),
    }
});
op!(parles_op_mark, |rt, a, b| {
    rt.marks.push(height());
    Value::None
});
op!(parles_op_tup, |rt, a, b| Value::Group(Rc::new(Group { shape: Shape::Tuple, items: literal(rt)? })));
op!(parles_op_vec, |rt, a, b| Value::Group(Rc::new(Group { shape: Shape::Vector, items: literal(rt)? })));
op!(parles_op_map, |rt, a, b| Value::Map(map_of(literal(rt)?)?));
op!(parles_op_at, |rt, a, b| {
    let (group, position) = (group(a)?, int(b)?);
    match usize::try_from(position).ok().and_then(|at| group.items.get(at)) {
        Some(item) => item.clone(),
        None => {
            let n = group.items.len();
            return Err(format!(
                "at: no item {} in a {} of {} item{}",
                position,
                if group.shape == Shape::Tuple { "tuple" } else { "vector" },
                n,
                if n == 1 { "" } else { "s" }
            ));
        }
    }
});
op!(parles_op_key, |rt, a, b| match lookup(map(a)?, b) {
    Some(value) => value.clone(),
    None => return Err(format!("get: the map has no key {}", shown(b))),
});
op!(parles_op_has, |rt, a, b| truth(lookup(map(a)?, b).is_some()));
op!(parles_op_put, |rt, a, b| {
    let value = pop()?;
    let mut tree = map(a)?.clone();
    insert(&mut tree, b.clone(), value);
    Value::Map(tree)
});
op!(parles_op_size, |rt, a, b| match a {
    Value::Group(group) => Value::Int(group.items.len() as i64),
    Value::Map(tree) => Value::Int(count(tree) as i64),
    v => return Err(format!("expected a tuple, a vector or a map, found {}", v)),
});
op!(parles_op_iter, |rt, a, b| match a {
    Value::Group(group) if group.shape == Shape::Tuple => {
        return Err("expected a vector or a map, found a tuple".to_string())
    }
    Value::Group(_) | Value::Map(_) => Value::Cursor(Rc::new(Cursor { over: a.clone(), at: 0 })),
    v => return Err(format!("expected a vector or a map, found {}", v)),
});
op!(parles_op_done, |rt, a, b| {
    let cursor = cursor(a)?;
    truth(cursor.at >= cursor.length())
});
op!(parles_op_next, |rt, a, b| {
    let cursor = cursor(a)?;
    let (key, value) = match &cursor.over {
        Value::Group(group) => (Value::Int(cursor.at as i64), group.items.get(cursor.at).cloned()),
        Value::Map(tree) => match nth(tree, cursor.at) {
            Some(node) => (node.key.clone(), Some(node.value.clone())),
            None => (Value::None, None),
        },
        _ => (Value::None, None),
    };
    let value = value.ok_or("next: the cursor is at the end")?;
    let after = Cursor { over: cursor.over.clone(), at: cursor.at + 1 };
    push(Value::Cursor(Rc::new(after)));
    push(value);
    push(key);
    Value::None
});
op!(parles_op_args, |rt, a, b| {
    if rt.fragment {
        return Err("args: a fragment has no arguments".to_string());
    }
    rt.init = false;
    push(Value::Int(rt.args.len() as i64));
    let items = rt.args.iter().map(|arg| Value::Str(Text::new(arg.as_str()))).collect();
    push(Value::Group(Rc::new(Group { shape: Shape::Vector, items })));
    Value::None
});
op!(parles_op_exit, |rt, a, b| finish(int(a)? as i32));
op!(parles_op_fit, |rt, a, b| fit(a, int(b)?, false)?);
op!(parles_op_to, |rt, a, b| fit(a, int(b)?, true)?);
op!(parles_op_errno, |rt, a, b| Value::Int(rt.c.errno as i64));
op!(parles_op_null, |rt, a, b| Value::Ptr(0));
op!(parles_op_alloc, |rt, a, b| super::ffi::alloc(a, int(b)?)?);
op!(parles_op_free, |rt, a, b| {
    super::ffi::release(a)?;
    Value::None
});
op!(parles_op_load, |rt, a, b| super::ffi::load(a, int(b)?)?);
op!(parles_op_store, |rt, a, b| {
    let value = pop()?;
    super::ffi::store(a, int(b)?, &value)?;
    Value::None
});
op!(parles_op_offset, |rt, a, b| super::ffi::offset(a, b)?);
op!(parles_op_pstr, |rt, a, b| super::ffi::text(a)?);
op!(parles_op_pstrn, |rt, a, b| super::ffi::text_of(a, b)?);
op!(parles_op_strp, |rt, a, b| super::ffi::copy(text(a)?)?);
op!(parles_op_blen, |rt, a, b| Value::Int(text(a)?.len() as i64));

/// The pointer on top of the stack.
///
/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_ptr() -> usize {
    match pop() {
        Ok(Value::Ptr(at)) => at,
        Ok(v) => fault(&format!("expected a pointer to give to a C function, found {}", v)),
        Err(message) => fault(&message),
    }
}

/// The pointer that C gave goes on the stack.
///
/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_push_ptr(at: usize) {
    push(Value::Ptr(at));
}
// (a compiled program calls C by itself: see below)
op!(parles_op_ccall, |rt, a, b| return Err("a call of no C function".to_string()));

// What the code of a compiled program does around a call of a C function
// (`llvm.rs`, `foreign`): it takes each argument from the stack as what C
// is given, calls the function, and hands over what the function gave.

/// Before the arguments are taken: what the program printed is written.
///
/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_begin() {
    let rt = rt();
    if rt.init {
        fault(&initialising("call C functions"));
    }
    if rt.out.flush().is_err() {
        fault("cannot write what the program printed");
    }
    rt.calls.push((rt.strings.len(), rt.functions.len()));
}

/// Runs a function of the program for C (`ffi::Runner`): the arguments go
/// on the stack, the last parameter first, the closure is called as any
/// is, and what it leaves on top is what C is given.
unsafe fn run_for_c(_: *mut (), closure: &Value, args: Vec<Value>, gives: bool) -> Option<Value> {
    for arg in args {
        push(arg);
    }
    let mut env: *const Env = std::ptr::null();
    let code = parles_callee(closure, &mut env);
    (rt().call)(code, env);
    if !gives {
        return None;
    }
    match pop() {
        Ok(value) => Some(value),
        Err(message) => fault(&message),
    }
}

unsafe fn stop_for_c(_: *mut (), message: String) {
    fault(&message)
}

/// The closure on top of the stack as a function that C can call, which
/// `shape` says the type of (`ffi::Shape`, as a string of C's).
///
/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_fn(shape: *const c_char) -> usize {
    let shape = CStr::from_ptr(shape).to_string_lossy();
    let made = match pop() {
        Ok(closure) => super::ffi::function(&closure, &shape),
        Err(message) => Err(message),
    };
    match made {
        Ok((address, entry)) => {
            rt().functions.extend(entry);
            address
        }
        Err(message) => fault(&message),
    }
}

/// The integer or the boolean on top of the stack.
///
/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_int() -> u64 {
    match pop() {
        Ok(Value::Int(n)) => n as u64,
        Ok(Value::Nat(n)) => n,
        Ok(v) => fault(&format!("expected a number to give to a C function, found {}", v)),
        Err(message) => fault(&message),
    }
}

/// The number with a fraction on top of the stack.
///
/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_f64() -> f64 {
    match pop() {
        Ok(Value::Float(x)) => x,
        Ok(v) => fault(&format!("expected a number to give to a C function, found {}", v)),
        Err(message) => fault(&message),
    }
}

/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_f32() -> f32 {
    parles_c_f64() as f32
}

/// The string on top of the stack as C has strings; it is there until the
/// call is over.
///
/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_str() -> *const c_char {
    let made = match pop() {
        Ok(Value::Str(s)) => super::ffi::c_string(&s),
        Ok(v) => Err(format!("expected a string to give to a C function, found {}", v)),
        Err(message) => Err(message),
    };
    match made {
        Ok(text) => {
            let rt = rt();
            rt.strings.push(text);
            rt.strings.last().expect("it was put there").as_ptr()
        }
        Err(message) => fault(&message),
    }
}

/// Straight after the call: C's `errno` is noted.
///
/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_end() {
    let errno = super::ffi::errno();
    let rt = rt();
    rt.c.errno = errno;
    rt.c.called = true;
    // (what this call was given, and not what the calls around it were:
    // a function of the program that C called may have called C)
    let (strings, functions) = rt.calls.pop().unwrap_or((0, 0));
    rt.strings.truncate(strings);
    for entry in rt.functions.split_off(functions.min(rt.functions.len())) {
        super::ffi::forget(entry);
    }
}

/// The integer that C gave, of the type whose number is `code` (0: a
/// boolean), goes on the stack.
///
/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_push(n: u64, code: i64) {
    let ty = if code == 0 { "bool" } else { crate::types::coded(code).unwrap_or("i64") };
    push(super::ffi::integer(ty, n));
}

/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_push_f64(x: f64) {
    push(Value::Float(x));
}

/// # Safety
/// The program is running.
#[no_mangle]
pub unsafe extern "C" fn parles_c_push_f32(x: f32) {
    push(Value::Float(x as f64));
}

/// The string that C gave, copied, goes on the stack.
///
/// # Safety
/// The program is running, and `at` is null or where a C string is.
#[no_mangle]
pub unsafe extern "C" fn parles_c_push_str(at: *const c_char) {
    match super::ffi::string(at) {
        Ok(value) => push(value),
        Err(message) => fault(&message),
    }
}

op!(parles_op_flt, |rt, a, b| {
    let (number, found) = float_of(text(a)?);
    push(number);
    push(found);
    Value::None
});

/// The items of the literal that ends here, the first written first.
fn literal(rt: &mut Runtime) -> Result<Vec<Value>, String> {
    let at = rt.marks.pop().ok_or("the end of a literal that was not begun")?;
    if at > unsafe { height() } {
        return Err("stack underflow".to_string());
    }
    // the top of the stack is the first item
    let mut items = unsafe { split_off(at) };
    items.reverse();
    Ok(items)
}

#[cfg(test)]
mod tests {
    #[test]
    fn values_are_where_the_code_looks_for_them() {
        assert!(super::laid_out());
    }
}
