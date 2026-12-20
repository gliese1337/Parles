//! How the machine calls a C function (`ffi-design.md`, "How a call is
//! made"; `crate::foreign` for what a program says of one).
//!
//! The libraries that the program names are loaded at its first call, with
//! `dlopen`, and a function is found with `dlsym`: in those libraries, then
//! in what the machine itself is linked with (the C library), then in
//! `libm`.  A library `NAME` is looked for as `libNAME.so` and then as
//! `libNAME.so.*`, in the directories of `PARLES_LIBRARY_PATH` and of
//! `LD_LIBRARY_PATH` and in the system's (the first alone fails where the
//! package that the C compiler needs is not installed, and for `libm`,
//! where that name is a text for the linker).
//!
//! The machine does not know the type of the function when it is built, so
//! it calls every function through one type, which on x86-64 with the
//! System V conventions fits them all: six integers, eight numbers with a
//! fraction, and then the arguments that find no register, which go on the
//! stack in their order.  Each argument is put where C would put one of its
//! type, and the result is cut to the width of its type.  A function that
//! needs more than 16 places on the stack is not called: the machine says
//! so.  On other machines it says that it cannot call C.

use super::{Text, Value};
use crate::foreign::{Func, Table};
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::rc::Rc;

/// How many arguments can go on the stack.
const STACK: usize = 16;

/// What the machine knows of the C side of a program while it runs.
#[derive(Default)]
pub struct State {
    /// were the libraries looked for?
    loaded: bool,
    handles: Vec<*mut c_void>,
    /// the functions found, by their numbers
    found: HashMap<usize, *mut c_void>,
    /// C's `errno` as the last call left it
    pub errno: i32,
    /// has C been called since the program last printed?  (Then what C
    /// printed is written out before what the program prints next.)
    pub called: bool,
}

#[cfg(unix)]
extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn fflush(stream: *mut c_void) -> c_int;
}

/// Writes out what C has printed and not written yet.
pub fn flush_c() {
    #[cfg(unix)]
    unsafe {
        fflush(std::ptr::null_mut());
    }
}

/// C's `errno`.
pub fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// A call of a C function that is ready to be made (`State::prepare`): where
/// the function is, what it is given (the bits of each argument, and
/// whether it is a number with a fraction), and what has to be there until
/// it returns: the strings, and the functions of the program that it is
/// given for this call.
pub struct Call {
    address: *mut c_void,
    bits: Vec<(u64, bool)>,
    strings: Vec<CString>,
    functions: Vec<*mut Entry>,
}

/// Makes a call that is ready.  The bits of what the function gave, and
/// C's `errno` as it left it.  (Nothing of the machine is in use while C
/// runs: C may call a function of the program, which the machine runs.)
///
/// # Safety
/// The function is one of the type that `func` says.
pub unsafe fn make(func: &Func, call: &Call) -> Result<(u64, i32), String> {
    invoke(func, call.address, &call.bits)
}

/// An argument as the bits that C is given, and whether it is a number
/// with a fraction; a string is kept in `strings` until the call is done.
pub fn argument(ty: &str, value: &Value, strings: &mut Vec<CString>) -> Result<(u64, bool), String> {
    Ok(match (ty, value) {
        ("f64", Value::Float(x)) => (x.to_bits(), true),
        ("f32", Value::Float(x)) => ((*x as f32).to_bits() as u64, true),
        ("str", Value::Str(s)) => {
            strings.push(c_string(s)?);
            (strings.last().expect("it was put there").as_ptr() as u64, false)
        }
        ("ptr", Value::Ptr(at)) => (*at as u64, false),
        (_, Value::Int(n)) => (*n as u64, false),
        (_, Value::Nat(n)) => (*n, false),
        (_, v) => return Err(format!("expected a value to give to a C function, found {}", v)),
    })
}

/// A string as C has strings.
pub fn c_string(s: &Text) -> Result<CString, String> {
    CString::new(&**s).map_err(|_| "a string with a 0 character in it cannot be given to a C function".to_string())
}

/// The string that C gave, copied.
///
/// # Safety
/// `at` is null or where a C string is.
pub unsafe fn string(at: *const c_char) -> Result<Value, String> {
    if at.is_null() {
        return Err("a C function gave no string: a null pointer".to_string());
    }
    match CStr::from_ptr(at).to_str() {
        Ok(text) => Ok(Value::Str(Text::new(text))),
        Err(_) => Err("a C function gave a string that is not UTF-8".to_string()),
    }
}

/// An integer that C gave, cut to its type (`bool`: whether its low byte is
/// not 0).
pub fn integer(ty: &str, bits: u64) -> Value {
    match ty {
        "i8" => Value::Int(bits as i8 as i64),
        "i16" => Value::Int(bits as i16 as i64),
        "i32" => Value::Int(bits as i32 as i64),
        "u8" => Value::Int(bits as u8 as i64),
        "u16" => Value::Int(bits as u16 as i64),
        "u32" => Value::Int(bits as u32 as i64),
        "u64" => Value::Nat(bits),
        "bool" => Value::Int((bits as u8 != 0) as i64),
        _ => Value::Int(bits as i64),
    }
}

impl State {
    /// Looks for the libraries of the program, once.
    fn load(&mut self, table: &Table) -> Result<(), String> {
        if self.loaded {
            return Ok(());
        }
        self.loaded = true;
        for (kind, name) in &table.libs {
            self.handles.push(library(*kind, name)?);
        }
        Ok(())
    }

    /// Makes ready the call of the function of the number `at` with the
    /// arguments `args`, C's first parameter first: finds the function,
    /// and makes of each argument what C is given.
    pub fn prepare(&mut self, table: &Table, at: usize, args: &[Value]) -> Result<Call, String> {
        let func = table.funcs.get(at).ok_or_else(|| format!("no C function {}", at))?;
        if args.len() != func.args.len() {
            return Err(format!("{} is given {} arguments and takes {}", func.symbol, args.len(), func.args.len()));
        }
        self.load(table)?;
        let address = match self.found.get(&at) {
            Some(address) => *address,
            None => {
                let address = self.find(&func.symbol)?;
                self.found.insert(at, address);
                address
            }
        };
        let mut call = Call { address, bits: Vec::with_capacity(args.len()), strings: Vec::new(), functions: Vec::new() };
        for (ty, value) in func.args.iter().zip(args) {
            if ty.starts_with(['&', '@']) {
                // a function of the program: C is given the address of
                // code that calls it
                let (address, entry) = function(value, ty)?;
                call.functions.extend(entry);
                call.bits.push((address as u64, false));
            } else {
                call.bits.push(argument(ty, value, &mut call.strings)?);
            }
        }
        Ok(call)
    }

    /// The call is over: C's `errno` is noted, the functions that it was
    /// given for this call are let go of, and what it gave is a value.
    pub fn finish(&mut self, table: &Table, at: usize, call: Call, given: (u64, i32)) -> Result<Option<Value>, String> {
        let (result, errno) = given;
        self.errno = errno;
        self.called = true;
        for entry in &call.functions {
            forget(*entry);
        }
        drop(call);
        let func = table.funcs.get(at).ok_or_else(|| format!("no C function {}", at))?;
        Ok(match func.result.as_deref() {
            None => None,
            Some("f64") => Some(Value::Float(f64::from_bits(result))),
            Some("f32") => Some(Value::Float(f32::from_bits(result as u32) as f64)),
            Some("str") => Some(unsafe { string(result as *const c_char)? }),
            Some("ptr") => Some(Value::Ptr(result as usize)),
            Some(ty) => Some(integer(ty, result)),
        })
    }

    #[cfg(unix)]
    fn find(&mut self, symbol: &str) -> Result<*mut c_void, String> {
        let name = CString::new(symbol).map_err(|_| format!("no C function {}", symbol))?;
        // (no library: what the machine itself is linked with)
        let places = self.handles.iter().copied().chain([std::ptr::null_mut()]);
        for handle in places {
            let at = unsafe { dlsym(handle, name.as_ptr()) };
            if !at.is_null() {
                return Ok(at);
            }
        }
        // (the C library's other half, which C programs get without asking)
        if let Ok(handle) = library('d', "m") {
            self.handles.push(handle);
            let at = unsafe { dlsym(handle, name.as_ptr()) };
            if !at.is_null() {
                return Ok(at);
            }
        }
        Err(format!("the C function {} is not in the program's libraries", symbol))
    }

    #[cfg(not(unix))]
    fn find(&mut self, _: &str) -> Result<*mut c_void, String> {
        Err(CANNOT.to_string())
    }
}

#[allow(dead_code)]
const CANNOT: &str = "the machine cannot call C functions on this system (a compiled program can)";

/// The directories that a library is looked for in, when the system's own
/// way of looking does not find it.
#[cfg(unix)]
fn directories() -> Vec<String> {
    let mut dirs: Vec<String> = Vec::new();
    for name in ["PARLES_LIBRARY_PATH", "LD_LIBRARY_PATH"] {
        if let Ok(list) = std::env::var(name) {
            dirs.extend(list.split(':').filter(|dir| !dir.is_empty()).map(str::to_string));
        }
    }
    let arch = std::env::consts::ARCH;
    dirs.extend([
        format!("/lib/{}-linux-gnu", arch),
        format!("/usr/lib/{}-linux-gnu", arch),
        "/lib64".to_string(),
        "/usr/lib64".to_string(),
        "/lib".to_string(),
        "/usr/lib".to_string(),
        "/usr/local/lib".to_string(),
    ]);
    dirs
}

/// Loads a library: one that is a file (`f`), or one that is looked for by
/// its name; for one that the program wants as an archive (`s`) the shared
/// one is taken, and that is said once.
#[cfg(unix)]
fn library(kind: char, name: &str) -> Result<*mut c_void, String> {
    const RTLD_NOW: c_int = 2;
    const RTLD_GLOBAL: c_int = 0x100;
    let open = |file: &str| -> *mut c_void {
        match CString::new(file) {
            Ok(file) => unsafe { dlopen(file.as_ptr(), RTLD_NOW | RTLD_GLOBAL) },
            Err(_) => std::ptr::null_mut(),
        }
    };
    if kind == 'f' {
        if name.ends_with(".a") {
            return Err(format!(
                "the library {} is an archive, which the machine cannot call into: it needs a shared library (.so)",
                name
            ));
        }
        // (a name without a directory would be looked for as a library is)
        let file = if name.contains('/') { name.to_string() } else { format!("./{}", name) };
        let handle = open(&file);
        return if handle.is_null() { Err(format!("the library {} cannot be loaded", name)) } else { Ok(handle) };
    }
    let plain = format!("lib{}.so", name);
    let mut handle: *mut c_void = std::ptr::null_mut();
    let dirs = directories();
    // where the program says to look, before anywhere else
    if let Ok(list) = std::env::var("PARLES_LIBRARY_PATH") {
        for dir in list.split(':').filter(|dir| !dir.is_empty()) {
            if handle.is_null() {
                handle = open(&format!("{}/{}", dir, plain));
            }
        }
    }
    if handle.is_null() {
        handle = open(&plain);
    }
    if handle.is_null() {
        // libNAME.so.N: the first of them in the first directory that has one
        let prefix = format!("{}.", plain);
        for dir in &dirs {
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                .filter(|file| file.starts_with(&prefix))
                .collect();
            names.sort();
            for file in names {
                if handle.is_null() {
                    handle = open(&format!("{}/{}", dir, file));
                }
            }
            if !handle.is_null() {
                break;
            }
        }
    }
    if handle.is_null() {
        return Err(format!(
            "the library {} was not found: there is no lib{}.so and no lib{}.so.* where libraries are looked for \
             (PARLES_LIBRARY_PATH adds a directory)",
            name, name, name
        ));
    }
    if kind == 's' {
        eprintln!("parlesvm: the library {} is asked for as an archive; the machine uses the shared library", name);
    }
    Ok(handle)
}

#[cfg(not(unix))]
fn library(_: char, _: &str) -> Result<*mut c_void, String> {
    Err(CANNOT.to_string())
}

/// Calls the function at `address` with the arguments, each its bits and
/// whether it is a number with a fraction.  The bits of what it gave, and
/// C's `errno` as it left it.
///
/// # Safety
/// The function is one of the type that `func` says.
#[cfg(all(target_arch = "x86_64", unix))]
unsafe fn invoke(func: &Func, address: *mut c_void, args: &[(u64, bool)]) -> Result<(u64, i32), String> {
    let mut ints = [0u64; 6];
    let mut floats = [0f64; 8];
    let mut stack = [0u64; STACK];
    let (mut ni, mut nf, mut ns) = (0, 0, 0);
    for (bits, float) in args {
        if *float && nf < floats.len() {
            floats[nf] = f64::from_bits(*bits);
            nf += 1;
        } else if !*float && ni < ints.len() {
            ints[ni] = *bits;
            ni += 1;
        } else if ns < stack.len() {
            stack[ns] = *bits;
            ns += 1;
        } else {
            return Err(format!(
                "the machine gives a C function 6 integers and 8 numbers with a fraction in registers and {} \
                 arguments more: {} takes more",
                STACK, func.symbol
            ));
        }
    }
    type Whole = unsafe extern "C" fn(u64, u64, u64, u64, u64, u64, f64, f64, f64, f64, f64, f64, f64, f64, ...) -> u64;
    type Double = unsafe extern "C" fn(u64, u64, u64, u64, u64, u64, f64, f64, f64, f64, f64, f64, f64, f64, ...) -> f64;
    type Single = unsafe extern "C" fn(u64, u64, u64, u64, u64, u64, f64, f64, f64, f64, f64, f64, f64, f64, ...) -> f32;
    macro_rules! call {
        ($ty:ty) => {
            std::mem::transmute::<*mut c_void, $ty>(address)(
                ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], floats[0], floats[1], floats[2], floats[3],
                floats[4], floats[5], floats[6], floats[7], stack[0], stack[1], stack[2], stack[3], stack[4], stack[5],
                stack[6], stack[7], stack[8], stack[9], stack[10], stack[11], stack[12], stack[13], stack[14],
                stack[15],
            )
        };
    }
    let result = match func.result.as_deref() {
        Some("f64") => {
            let x = call!(Double);
            (x.to_bits(), errno())
        }
        Some("f32") => {
            let x = call!(Single);
            (x.to_bits() as u64, errno())
        }
        _ => {
            let n = call!(Whole);
            (n, errno())
        }
    };
    Ok(result)
}

#[cfg(not(all(target_arch = "x86_64", unix)))]
unsafe fn invoke(_: &Func, _: *mut c_void, _: &[(u64, bool)]) -> Result<(u64, i32), String> {
    let _ = STACK;
    Err(CANNOT.to_string())
}

// Memory: what the words on pointers do (`ffi-design.md`, Part 3).  All of
// it is as unsafe as it is in C: a pointer is an address, and nothing is
// known of what is there.  A null pointer, at least, is not read or written.

extern "C" {
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn malloc(size: usize) -> *mut c_void;
    fn free(at: *mut c_void);
}

fn address(word: &str, value: &Value) -> Result<usize, String> {
    match value {
        Value::Ptr(0) => Err(format!("{}: a null pointer", word)),
        Value::Ptr(at) => Ok(*at),
        v => Err(format!("expected a pointer, found {}", v)),
    }
}

/// Room for `count` items of `size` bytes each, all zero.
pub fn alloc(count: &Value, size: i64) -> Result<Value, String> {
    let count = match count {
        Value::Int(n) => *n,
        v => return Err(format!("expected a number, found {}", v)),
    };
    let bytes = usize::try_from(count).ok().and_then(|n| n.checked_mul(size as usize));
    let Some(bytes) = bytes else { return Err(format!("alloc: {} is not a number of items", count)) };
    // (room for nothing is still somewhere)
    let at = unsafe { calloc(bytes.max(1), 1) };
    if at.is_null() {
        return Err(format!("alloc: there is no room for {} bytes", bytes));
    }
    Ok(Value::Ptr(at as usize))
}

/// C's `free`.
pub fn release(pointer: &Value) -> Result<(), String> {
    match pointer {
        Value::Ptr(at) => {
            unsafe { free(*at as *mut c_void) };
            Ok(())
        }
        v => Err(format!("expected a pointer, found {}", v)),
    }
}

/// What is at a pointer, as one of the type that the machine knows by
/// `code` (`types::pointee`).
pub fn load(pointer: &Value, code: i64) -> Result<Value, String> {
    let at = address("load", pointer)?;
    unsafe {
        Ok(match crate::types::coded(code) {
            Some("i8") => Value::Int((at as *const i8).read_unaligned() as i64),
            Some("i16") => Value::Int((at as *const i16).read_unaligned() as i64),
            Some("i32") => Value::Int((at as *const i32).read_unaligned() as i64),
            Some("i64") => Value::Int((at as *const i64).read_unaligned()),
            Some("u8") => Value::Int((at as *const u8).read_unaligned() as i64),
            Some("u16") => Value::Int((at as *const u16).read_unaligned() as i64),
            Some("u32") => Value::Int((at as *const u32).read_unaligned() as i64),
            Some("u64") => Value::Nat((at as *const u64).read_unaligned()),
            Some("f32") => Value::Float((at as *const f32).read_unaligned() as f64),
            Some("f64") => Value::Float((at as *const f64).read_unaligned()),
            _ if code == crate::types::POINTER => Value::Ptr((at as *const usize).read_unaligned()),
            _ => return Err(format!("load: no type {}", code)),
        })
    }
}

/// Writes a value at a pointer, as one of the type that the machine knows
/// by `code`.
pub fn store(pointer: &Value, code: i64, value: &Value) -> Result<(), String> {
    let at = address("store", pointer)?;
    let wrong = || format!("store: {} is not what the pointer points to", value);
    unsafe {
        match (crate::types::coded(code), value) {
            (Some("i8" | "u8"), Value::Int(n)) => (at as *mut u8).write_unaligned(*n as u8),
            (Some("i16" | "u16"), Value::Int(n)) => (at as *mut u16).write_unaligned(*n as u16),
            (Some("i32" | "u32"), Value::Int(n)) => (at as *mut u32).write_unaligned(*n as u32),
            (Some("i64"), Value::Int(n)) => (at as *mut i64).write_unaligned(*n),
            (Some("u64"), Value::Nat(n)) => (at as *mut u64).write_unaligned(*n),
            (Some("f32"), Value::Float(x)) => (at as *mut f32).write_unaligned(*x as f32),
            (Some("f64"), Value::Float(x)) => (at as *mut f64).write_unaligned(*x),
            (None, Value::Ptr(to)) if code == crate::types::POINTER => (at as *mut usize).write_unaligned(*to),
            _ => return Err(wrong()),
        }
    }
    Ok(())
}

/// A pointer so many bytes on.
pub fn offset(pointer: &Value, bytes: &Value) -> Result<Value, String> {
    match (pointer, bytes) {
        (Value::Ptr(at), Value::Int(n)) => Ok(Value::Ptr(at.wrapping_add(*n as usize))),
        (Value::Ptr(_), v) => Err(format!("expected a number, found {}", v)),
        (v, _) => Err(format!("expected a pointer, found {}", v)),
    }
}

fn utf8(word: &str, bytes: &[u8]) -> Result<Value, String> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(Value::Str(Text::new(text))),
        Err(_) => Err(format!("{}: the bytes are not UTF-8", word)),
    }
}

/// The string of C's at a pointer, copied.
pub fn text(pointer: &Value) -> Result<Value, String> {
    let at = address("ptr-str", pointer)?;
    utf8("ptr-str", unsafe { CStr::from_ptr(at as *const c_char) }.to_bytes())
}

/// The string that so many bytes at a pointer are, copied.
pub fn text_of(pointer: &Value, count: &Value) -> Result<Value, String> {
    let count = match count {
        Value::Int(n) => *n,
        v => return Err(format!("expected a number, found {}", v)),
    };
    let Ok(count) = usize::try_from(count) else {
        return Err(format!("ptr-str-n: {} is not a number of bytes", count));
    };
    if count == 0 {
        // (nothing is read: the pointer may be any)
        return Ok(Value::Str(Text::new("")));
    }
    let at = address("ptr-str-n", pointer)?;
    utf8("ptr-str-n", unsafe { std::slice::from_raw_parts(at as *const u8, count) })
}

/// A pointer to a copy of a string with a 0 byte after it, which C's
/// `free` gives back.
pub fn copy(text: &Text) -> Result<Value, String> {
    let bytes = text.as_bytes();
    let at = unsafe { malloc(bytes.len() + 1) } as *mut u8;
    if at.is_null() {
        return Err(format!("str-ptr: there is no room for {} bytes", bytes.len() + 1));
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
        *at.add(bytes.len()) = 0;
    }
    Ok(Value::Ptr(at as usize))
}

// Callbacks: a function of the program that C calls.
//
// Where a foreign word takes a function, C is given the address of a few
// bytes of code that are made for the closure when the word is called (a
// _thunk_): they load the place of the closure's entry in a table and jump
// to one piece of code that every thunk shares (`parles_callback_entry`),
// which puts the registers that C's arguments are in where `parles_callback`
// can read them.  That finds what the function takes from the types that
// the foreign word declares for it, hands the arguments to the machine
// that is running (or to the library of a compiled program), which runs
// the closure, and gives C back what the closure left.
//
// The thunks are in pages of memory that can be run, got from the system
// as they are needed: there is no limit on how many functions C holds.
// One that was given for a call only is let go of when the call returns
// (its thunk then says so if C calls it all the same, until another
// function is given its place: the places are used again oldest first);
// one that C keeps (`kept`) stays for good, and the same closure kept
// again has the same thunk.
//
// All of this is for x86-64 with the System V conventions, as the
// machine's own calls are.

/// What a function that C calls takes and gives, as the foreign word's
/// type says it: `&i32,ptr,ptr` is one that gives an `i32` and takes two
/// pointers, C's first parameter first, for a call only; `@-,i32` one that
/// gives nothing and that C keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub kept: bool,
    pub result: Option<String>,
    pub args: Vec<String>,
}

impl Shape {
    pub fn parse(text: &str) -> Option<Shape> {
        let kept = match text.as_bytes().first()? {
            b'&' => false,
            b'@' => true,
            _ => return None,
        };
        let mut parts = text[1..].split(',');
        let result = match parts.next()? {
            "-" => None,
            ty => Some(ty.to_string()),
        };
        Some(Shape { kept, result, args: parts.map(str::to_string).collect() })
    }
}

/// A place in the table of the functions that C can call.
pub struct Entry {
    /// the closure, while C may call it
    closure: Option<Value>,
    shape: Shape,
    /// where its thunk is
    thunk: usize,
}

/// How the functions of the program are run for C: by the machine that is
/// in a call of a C function now, or by the library of a compiled program.
/// `run` is given the closure and the arguments, the last parameter first
/// (as they go on the stack), and whether something is given back; `stop`
/// is given what stops the program, and may come back (the machine goes
/// on until C returns to it).
#[derive(Clone, Copy)]
pub struct Runner {
    pub with: *mut (),
    pub run: unsafe fn(*mut (), &Value, Vec<Value>, bool) -> Option<Value>,
    pub stop: unsafe fn(*mut (), String),
}

#[derive(Default)]
struct Table2 {
    /// the entries that are free, the one let go of first first
    free: std::collections::VecDeque<*mut Entry>,
    /// the entries that C keeps, by the closure (its quotation and where
    /// its environment is) and what kind of function it is
    kept: HashMap<(usize, usize, String), *mut Entry>,
    /// where the next thunk goes, and where the page ends
    next: usize,
    end: usize,
}

thread_local! {
    static ENTRIES: std::cell::RefCell<Table2> = std::cell::RefCell::new(Table2::default());
    static RUNNER: std::cell::Cell<Option<Runner>> = const { std::cell::Cell::new(None) };
}

/// Says who runs the functions that C calls from here on; who did before.
pub fn runner(new: Option<Runner>) -> Option<Runner> {
    RUNNER.with(|runner| runner.replace(new))
}


/// The address that C is given for a closure of the program, to call it
/// by; and the entry, if it is to be let go of when the call is over.
pub fn function(closure: &Value, shape: &str) -> Result<(usize, Option<*mut Entry>), String> {
    let Value::Clos(quot, env) = closure else {
        return Err(format!("expected a function to give to a C function, found {}", closure));
    };
    let said = shape;
    let shape = Shape::parse(shape).ok_or_else(|| format!("no function that C can call: {}", shape))?;
    // (a kept closure keeps its environment, so no other is ever where it is)
    let key = (*quot, Rc::as_ptr(env) as usize, said.to_string());
    ENTRIES.with(|entries| {
        let mut entries = entries.borrow_mut();
        if shape.kept {
            // (the same closure, kept before as the same kind of function)
            if let Some(entry) = entries.kept.get(&key) {
                return Ok((unsafe { (**entry).thunk }, None));
            }
        }
        let entry = match entries.free.pop_front() {
            Some(entry) => entry,
            None => {
                let entry = Box::into_raw(Box::new(Entry { closure: None, shape: shape.clone(), thunk: 0 }));
                unsafe { (*entry).thunk = thunk(&mut entries, entry)? };
                entry
            }
        };
        unsafe {
            (*entry).closure = Some(closure.clone());
            (*entry).shape = shape;
            if (*entry).shape.kept {
                entries.kept.insert(key, entry);
                Ok(((*entry).thunk, None))
            } else {
                Ok(((*entry).thunk, Some(entry)))
            }
        }
    })
}

/// The call that a function was given for is over: C has no use for it
/// any more.
pub fn forget(entry: *mut Entry) {
    // (the closure is let go of when the table is not in use: letting go
    // of it can run no code of the program's, but it is as well)
    let closure = unsafe { (*entry).closure.take() };
    ENTRIES.with(|entries| entries.borrow_mut().free.push_back(entry));
    drop(closure);
}

#[repr(C)]
pub struct Given {
    whole: u64,
    fraction: f64,
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
mod made {
    use super::*;

    extern "C" {
        fn mmap(at: *mut c_void, length: usize, protection: c_int, flags: c_int, file: c_int, offset: i64) -> *mut c_void;
        fn parles_callback_entry();
    }

    // What every thunk jumps to, with the place of its entry in r10: the
    // six registers of integers and the eight of numbers with a fraction
    // are put in a row, and `parles_callback` is given the entry, the row
    // and where the arguments are that found no register.  What it gives
    // back is in rax and in xmm0, where C looks for either kind.
    std::arch::global_asm!(
        ".text",
        ".globl parles_callback_entry",
        ".type parles_callback_entry,@function",
        "parles_callback_entry:",
        "push rbp",
        "mov rbp, rsp",
        "sub rsp, 112",
        "mov [rsp], rdi",
        "mov [rsp + 8], rsi",
        "mov [rsp + 16], rdx",
        "mov [rsp + 24], rcx",
        "mov [rsp + 32], r8",
        "mov [rsp + 40], r9",
        "movsd [rsp + 48], xmm0",
        "movsd [rsp + 56], xmm1",
        "movsd [rsp + 64], xmm2",
        "movsd [rsp + 72], xmm3",
        "movsd [rsp + 80], xmm4",
        "movsd [rsp + 88], xmm5",
        "movsd [rsp + 96], xmm6",
        "movsd [rsp + 104], xmm7",
        "mov rdi, r10",
        "mov rsi, rsp",
        "lea rdx, [rbp + 16]",
        "call {handler}",
        "leave",
        "ret",
        ".size parles_callback_entry, . - parles_callback_entry",
        handler = sym parles_callback,
    );

    /// How many bytes a thunk is.
    const THUNK: usize = 24;
    const PAGE: usize = 1 << 16;

    /// Makes the thunk of an entry: `mov r10, entry; mov r11, shared; jmp r11`.
    pub(super) unsafe fn thunk(entries: &mut Table2, entry: *mut Entry) -> Result<usize, String> {
        if entries.next + THUNK > entries.end {
            // memory that can be written and run: PROT_READ | PROT_WRITE |
            // PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS
            let page = mmap(std::ptr::null_mut(), PAGE, 1 | 2 | 4, 0x02 | 0x20, -1, 0);
            if page as isize == -1 || page.is_null() {
                return Err("the system gives no memory that can be both written and run, which a function that C \
                            calls needs"
                    .to_string());
            }
            entries.next = page as usize;
            entries.end = page as usize + PAGE;
        }
        let at = entries.next as *mut u8;
        entries.next += THUNK;
        let mut code = [0x90u8; THUNK];
        code[0..2].copy_from_slice(&[0x49, 0xBA]);
        code[2..10].copy_from_slice(&(entry as u64).to_le_bytes());
        code[10..12].copy_from_slice(&[0x49, 0xBB]);
        code[12..20].copy_from_slice(&(parles_callback_entry as *const () as usize as u64).to_le_bytes());
        code[20..23].copy_from_slice(&[0x41, 0xFF, 0xE3]);
        std::ptr::copy_nonoverlapping(code.as_ptr(), at, THUNK);
        Ok(at as usize)
    }

    /// What C's call of a thunk comes to: `ints` are the registers of
    /// integers and then those of numbers with a fraction, `stack` the
    /// arguments after them.
    ///
    /// # Safety
    /// Called by `parles_callback_entry` alone.
    #[no_mangle]
    pub unsafe extern "C" fn parles_callback(entry: *mut Entry, row: *const u64, stack: *const u64) -> Given {
        let nothing = Given { whole: 0, fraction: 0.0 };
        let Some(runner) = RUNNER.with(|runner| runner.get()) else {
            // (nothing of the program is running that could say so itself)
            eprintln!("A C function called a function of the program when the program was not in a call of a C function");
            std::process::abort();
        };
        let (closure, shape) = match &(*entry).closure {
            Some(closure) => (closure.clone(), (*entry).shape.clone()),
            None => {
                (runner.stop)(
                    runner.with,
                    "a C function called a function of the program that it was given for one call only, after that call \
                     (the type of the foreign word says kept before a function that C keeps)"
                        .to_string(),
                );
                return nothing;
            }
        };
        // each argument is where C puts one of its type
        let (mut ni, mut nf, mut ns) = (0, 0, 0);
        let mut args: Vec<Value> = Vec::with_capacity(shape.args.len());
        for ty in &shape.args {
            let float = matches!(ty.as_str(), "f32" | "f64");
            let bits = if float && nf < 8 {
                nf += 1;
                *row.add(6 + nf - 1)
            } else if !float && ni < 6 {
                ni += 1;
                *row.add(ni - 1)
            } else {
                ns += 1;
                *stack.add(ns - 1)
            };
            args.push(match ty.as_str() {
                "f64" => Value::Float(f64::from_bits(bits)),
                "f32" => Value::Float(f32::from_bits(bits as u32) as f64),
                "ptr" => Value::Ptr(bits as usize),
                "str" => match string(bits as *const c_char) {
                    Ok(text) => text,
                    Err(message) => {
                        (runner.stop)(runner.with, message);
                        return nothing;
                    }
                },
                ty => integer(ty, bits),
            });
        }
        // (the first parameter is the top of the stack: it goes on last)
        args.reverse();
        let given = (runner.run)(runner.with, &closure, args, shape.result.is_some());
        match (shape.result.as_deref(), given) {
            (Some("f64"), Some(Value::Float(x))) => Given { whole: 0, fraction: x },
            (Some("f32"), Some(Value::Float(x))) => {
                Given { whole: 0, fraction: f64::from_bits((x as f32).to_bits() as u64) }
            }
            (Some(_), Some(Value::Int(n))) => Given { whole: n as u64, fraction: 0.0 },
            (Some(_), Some(Value::Nat(n))) => Given { whole: n, fraction: 0.0 },
            (Some(_), Some(Value::Ptr(at))) => Given { whole: at as u64, fraction: 0.0 },
            _ => nothing,
        }
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
use made::thunk;

#[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
unsafe fn thunk(_: &mut Table2, _: *mut Entry) -> Result<usize, String> {
    Err("a function of the program cannot be given to C on this system".to_string())
}
