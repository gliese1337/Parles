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

    /// Calls the function of the number `at` with the arguments `args`, C's
    /// first parameter first.  What it gave, if it gives anything.
    pub fn call(&mut self, table: &Table, at: usize, args: &[Value]) -> Result<Option<Value>, String> {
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
        let mut strings = Vec::new();
        let mut bits = Vec::with_capacity(args.len());
        for (ty, value) in func.args.iter().zip(args) {
            bits.push(argument(ty, value, &mut strings)?);
        }
        let (result, errno) = unsafe { invoke(func, address, &bits)? };
        self.errno = errno;
        self.called = true;
        drop(strings);
        Ok(match func.result.as_deref() {
            None => None,
            Some("f64") => Some(Value::Float(f64::from_bits(result))),
            Some("f32") => Some(Value::Float(f32::from_bits(result as u32) as f64)),
            Some("str") => Some(unsafe { string(result as *const c_char)? }),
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
