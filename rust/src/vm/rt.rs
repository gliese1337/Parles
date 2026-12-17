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
}

/// The form that this module is for.
const VERSION: u64 = 1;

const _: () = assert!(std::mem::size_of::<Value>() == 24);

struct Runtime {
    stack: Vec<Value>,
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
    /// the format strings met so far, parsed
    formats: HashMap<usize, (Rc<Text>, Vec<Piece>)>,
    /// where the stack of calls may not go below
    floor: usize,
    /// what an argument that is nowhere is
    none: Value,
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

fn pop(rt: &mut Runtime) -> Result<Value, String> {
    rt.stack.pop().ok_or_else(|| "stack underflow".to_string())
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
    let genv = Rc::new(Env {
        parent: None,
        global: None,
        depth: 0,
        id: 0,
        vars: RefCell::new((0..quots.len()).map(Value::Quot).collect()),
    });
    let (objects, made) = match restore(image, quots.len(), &ctors, &genv) {
        Ok(restored) => restored,
        Err(message) => invalid(message),
    };
    let fragment = desc.mode == 0;
    let code = quots[entry].0;
    RT = Box::into_raw(Box::new(Runtime {
        stack: Vec::new(),
        marks: Vec::new(),
        objects,
        ctors,
        quots,
        made,
        args,
        fragment,
        init: !fragment,
        out: BufWriter::new(std::io::stdout()),
        formats: HashMap::new(),
        floor,
        none: Value::None,
    }));
    (desc.call)(code, Rc::into_raw(genv));
    let rt = rt();
    if fragment {
        let mut stack = std::mem::take(&mut rt.stack);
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
    if (&here as *const u8 as usize) < rt.floor {
        fault("the stack of calls is full (PARLES_STACK is its size in megabytes)");
    }
    if vsize == 0 {
        return penv;
    }
    let penv = Rc::from_raw(penv);
    let global = Some(penv.global.clone().unwrap_or_else(|| penv.clone()));
    let depth = penv.depth + 1;
    let vars = RefCell::new(vec![Value::None; vsize as usize]);
    rt.made += 1;
    Rc::into_raw(Rc::new(Env { parent: Some(penv), global, depth, id: rt.made, vars }))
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

/// Puts the value at `from` on the stack and leaves nothing there.
#[no_mangle]
pub unsafe extern "C" fn parles_push(from: *mut Value) {
    rt().stack.push(std::mem::replace(&mut *from, Value::None));
}

/// Lets go of the value at `at`.
#[no_mangle]
pub unsafe extern "C" fn parles_clear(at: *mut Value) {
    *at = Value::None;
}

/// Is the value the number 0?  (1 if it is.)
#[no_mangle]
pub unsafe extern "C" fn parles_zero(at: *const Value) -> u64 {
    matches!(arg(at), Value::Int(0)) as u64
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
op!(parles_op_add, |rt, a, b| Value::Int(int(a)?.checked_add(int(b)?).ok_or("integer overflow")?));
op!(parles_op_sub, |rt, a, b| Value::Int(int(a)?.checked_sub(int(b)?).ok_or("integer overflow")?));
op!(parles_op_mul, |rt, a, b| Value::Int(int(a)?.checked_mul(int(b)?).ok_or("integer overflow")?));
op!(parles_op_div, |rt, a, b| Value::Int(divmod(int(a)?, int(b)?)?.0));
op!(parles_op_mod, |rt, a, b| Value::Int(divmod(int(a)?, int(b)?)?.1));
op!(parles_op_lt, |rt, a, b| truth(int(a)? < int(b)?));
op!(parles_op_gt, |rt, a, b| truth(int(a)? > int(b)?));
op!(parles_op_eq, |rt, a, b| truth(equal(a, b)));
op!(parles_op_not, |rt, a, b| truth(matches!(a, Value::Int(0))));
op!(parles_op_and, |rt, a, b| truth(int(a)? != 0 && int(b)? != 0));
op!(parles_op_or, |rt, a, b| truth(int(a)? != 0 || int(b)? != 0));
op!(parles_op_dmod, |rt, a, b| {
    let (q, r) = divmod(int(a)?, int(b)?)?;
    rt.stack.push(Value::Int(r));
    rt.stack.push(Value::Int(q));
    Value::None
});
op!(parles_op_pop, |rt, a, b| pop(rt)?);
op!(parles_op_print, |rt, a, b| {
    if rt.init {
        return Err(initialising("print"));
    }
    writeln!(rt.out, "{}", a).map_err(|e| e.to_string())?;
    Value::None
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
    let to = int(&pop(rt)?)?;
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
            Piece::Arg(spec) => match (rt.stack.pop().ok_or("stack underflow")?, spec.arg()) {
                (Value::Int(n), ArgType::Num) => text.push_str(&spec.num(n)?),
                (Value::Str(s), ArgType::Str) => text.push_str(&spec.text(&s)),
                (v, ArgType::Num) => return Err(format!("expected a number to format, found {}", v)),
                (v, ArgType::Str) => return Err(format!("expected a string to format, found {}", v)),
            },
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
        fields.push(pop(rt)?);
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
    rt.marks.push(rt.stack.len());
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
    let value = pop(rt)?;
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
    rt.stack.push(Value::Cursor(Rc::new(after)));
    rt.stack.push(value);
    rt.stack.push(key);
    Value::None
});
op!(parles_op_args, |rt, a, b| {
    if rt.fragment {
        return Err("args: a fragment has no arguments".to_string());
    }
    rt.init = false;
    rt.stack.push(Value::Int(rt.args.len() as i64));
    let items = rt.args.iter().map(|arg| Value::Str(Text::new(arg.as_str()))).collect();
    rt.stack.push(Value::Group(Rc::new(Group { shape: Shape::Vector, items })));
    Value::None
});
op!(parles_op_exit, |rt, a, b| finish(int(a)? as i32));

/// The items of the literal that ends here, the first written first.
fn literal(rt: &mut Runtime) -> Result<Vec<Value>, String> {
    let at = rt.marks.pop().ok_or("the end of a literal that was not begun")?;
    if at > rt.stack.len() {
        return Err("stack underflow".to_string());
    }
    // the top of the stack is the first item
    let mut items = rt.stack.split_off(at);
    items.reverse();
    Ok(items)
}
