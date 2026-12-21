//! Foreign words: C functions that a program calls (`ffi-design.md`, Part 2).
//!
//! ```text
//! #library "m";
//! #foreign pow : (A f64 f64 -> A f64);
//! #foreign c-write "write" : (A u64 str i32 -> A i64);
//! #foreign printf : (A f64 ... str -> A i32);
//! ```
//!
//! A foreign word is a word with a declared type and no body.  Its type is
//! written as every type is, the top of the stack last, and C's first
//! parameter is the top of the stack: `double ldexp(double x, int exp)` is
//! `(A i32 f64 -> A f64)`, called `ldexp x exp`.  `...` stands between the
//! parameters that C names (after it) and one shape of the rest (before
//! it).
//!
//! Here, before anything else is done with the tokens of a file (`expand`),
//! the statement becomes the definition of a word whose body is one word of
//! the compiler's own, which says all there is to say of the function
//! (`WORD`):
//!
//! ```text
//! \pow : (A f64 f64 -> A f64) [:c pow - f64 f64 f64]
//! ```
//!
//! So a foreign word is in scope, belongs to a module, is exported and is
//! one of several words of a name exactly as a definition is.  The type
//! checker gives the word inside the type that it says (`effect`); the code
//! generator makes it an instruction, `ccall`, whose argument is the same
//! text until the program is whole, and then the number of a line of the
//! program's table of foreign functions (`number`).
//!
//! `#library` becomes a word too, which is a statement of its own at the
//! start of the file's tokens and does nothing (`LIBRARY`); the libraries
//! of a program are the ones found in its tree (`libraries`).
//!
//! How a call is made by the machine is in `vm/ffi.rs`, and by a compiled
//! program in `llvm.rs` (`foreign`).

use crate::ast::Node;
use crate::parser::Tok;
use crate::program::{Arg, Op, Quotation};
use crate::types::{FuncType, StackType, Type};
use crate::ast::Lit;
use crate::Error;

/// What the word that is the body of a foreign word begins with.  After it,
/// with a space between: the C name, how many of the parameters C names
/// (`-` if it names them all), the type of the result (`-` if there is
/// none), and the types of the arguments, C's first parameter first.
pub const WORD: &str = ":c ";

/// What the word that is the body of the word of a field of a struct of
/// C's begins with (see `structure`).  After it, the number of the field,
/// from 0; and when the types are known and the struct is laid out, `FAR`
/// and how many bytes in the field is.
pub const FIELD: &str = ":f ";
pub const FAR: &str = ":f=";

/// What the word that a `#library` becomes begins with.  After it, a letter
/// (`d` a library that the linker looks for, `s` one that must be its
/// archive, `f` a file) and the name.
pub const LIBRARY: &str = ":l ";

/// A C function, as a program calls it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Func {
    pub symbol: String,
    /// with `...`: how many parameters C names
    pub fixed: Option<usize>,
    pub result: Option<String>,
    /// the types of the arguments, C's first parameter first
    pub args: Vec<String>,
}

/// The foreign functions of a program, by number, and its libraries: the
/// kind of each (see `LIBRARY`) and its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub funcs: Vec<Func>,
    pub libs: Vec<(char, String)>,
    /// What the compiler was told of how a program of the system is to be
    /// linked (`parlesc -L`, `-static`): the directories to look for
    /// libraries in first, and whether the program is to have no shared
    /// library in it.  The machine has no use for either.
    pub search: Vec<String>,
    pub fixed: bool,
}

impl Func {
    /// The function that a word says (without `WORD`), or a line of a
    /// program (without its `f `).
    pub fn parse(text: &str) -> Option<Func> {
        let mut parts = text.split(' ');
        let symbol = parts.next()?.to_string();
        let fixed = match parts.next()? {
            "-" => None,
            n => Some(n.parse().ok()?),
        };
        let result = match parts.next()? {
            "-" => None,
            ty => Some(ty.to_string()),
        };
        let args: Vec<String> = parts.map(str::to_string).collect();
        // (a function of the program that C calls says what it takes and
        // gives itself: `vm::ffi::Shape`)
        let known = |ty: &String| TYPES.contains(&ty.as_str()) || crate::vm::ffi::Shape::parse(ty).is_some();
        if symbol.is_empty() || !args.iter().all(known) || !result.iter().all(known) {
            return None;
        }
        Some(Func { symbol, fixed, result, args })
    }

    /// The same text again.
    pub fn text(&self) -> String {
        let mut out = format!(
            "{} {} {}",
            self.symbol,
            self.fixed.map_or("-".to_string(), |n| n.to_string()),
            self.result.as_deref().unwrap_or("-")
        );
        for arg in &self.args {
            out.push(' ');
            out.push_str(arg);
        }
        out
    }
}

impl Table {
    pub fn is_empty(&self) -> bool {
        self.funcs.is_empty() && self.libs.is_empty()
    }

    /// The library `name` is to be its archive, whether or not the program
    /// names it, and however it names it (`parlesc --static-library`).
    pub fn archive(&mut self, name: &str) {
        self.libs.retain(|(kind, known)| !(*kind == 'd' && known == name));
        self.libs.push(('s', name.to_string()));
        self.libs.sort();
        self.libs.dedup();
    }

    /// The lines of a program that say this, each with its end: the
    /// libraries (`l d m`), then the functions (`f pow - f64 f64 f64`).
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for (kind, name) in &self.libs {
            out.push_str(&format!("l {} {}\n", kind, name));
        }
        for func in &self.funcs {
            out.push_str(&format!("f {}\n", func.text()));
        }
        out
    }
}

/// The types that C has a type for, so far.
/// (`ptr` is a pointer, whatever it points to: `(ptr u8)` where the type of
/// a foreign word is written.)
pub const TYPES: [&str; 13] =
    ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "str", "ptr"];

/// The types that can be given where C names no parameter: C would make
/// anything smaller one of these.
const WIDE: [&str; 7] = ["i32", "i64", "u32", "u64", "f64", "str", "ptr"];

fn syntax<T>(message: String) -> Result<T, Error> {
    Err(Error::Syntax(message))
}

fn shown(tok: Option<&Tok>) -> String {
    tok.map_or("EOF".to_string(), |tok| tok.to_string())
}

/// Is it a name that C could have given a function?
fn c_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The tokens of a file with each `#foreign` made a definition and each
/// `#library` a word at the start (see the top of this file).  `path` is
/// the file, from which a library that is a file is looked for; empty if
/// the tokens are of no file.
pub(crate) fn expand(toks: Vec<Tok>, path: &str) -> Result<Vec<Tok>, Error> {
    let is = |tok: &Tok, word: &str| matches!(tok, Tok::Word(w) if w == word);
    if !toks.iter().any(|tok| is(tok, "#foreign") || is(tok, "#library")) {
        return Ok(toks);
    }
    let mut libs: Vec<Tok> = Vec::new();
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        if is(&toks[i], "#library") {
            i += 1;
            let fixed = toks.get(i).is_some_and(|tok| is(tok, "static"));
            if fixed {
                i += 1;
            }
            let name = match toks.get(i) {
                Some(Tok::Str(name)) => name.clone(),
                other => {
                    return syntax(format!("#library: expected the name of a library in quotes, saw '{}'", shown(other)))
                }
            };
            i += 1;
            if name.is_empty() || name.chars().any(|c| (c as u32) < 33 || c as u32 == 127) {
                return syntax(format!("#library: \"{}\" is not the name of a library", name));
            }
            let file = name.contains('/') || name.ends_with(".a") || name.ends_with(".so");
            let word = if file {
                format!("{}f {}", LIBRARY, crate::modules::file_path(path, &name))
            } else {
                format!("{}{} {}", LIBRARY, if fixed { 's' } else { 'd' }, name)
            };
            libs.push(Tok::Word(word));
            libs.push(Tok::Seq);
            // (the statement's own end goes with it)
            if toks.get(i) == Some(&Tok::Seq) {
                i += 1;
            }
            continue;
        }
        if !is(&toks[i], "#foreign") {
            out.push(toks[i].clone());
            i += 1;
            continue;
        }
        i += 1;
        if toks.get(i).is_some_and(|tok| is(tok, "#struct")) {
            i = structure(&toks, i + 1, &mut out)?;
            continue;
        }
        let name = match toks.get(i) {
            Some(Tok::Word(name)) if !name.starts_with('#') => name.clone(),
            other => return syntax(format!("#foreign: expected the name of a word, saw '{}'", shown(other))),
        };
        i += 1;
        let symbol = match toks.get(i) {
            Some(Tok::Str(symbol)) => {
                i += 1;
                symbol.clone()
            }
            _ => name.clone(),
        };
        if toks.get(i) != Some(&Tok::Type) || toks.get(i + 1) != Some(&Tok::OpenParen) {
            let saw = if toks.get(i) == Some(&Tok::Type) { toks.get(i + 1) } else { toks.get(i) };
            return syntax(format!(
                "#foreign {}: expected ':' and the type of the word in brackets, saw '{}'",
                name,
                shown(saw)
            ));
        }
        i += 2;
        // the type, up to its closing bracket; a pointer is a type in
        // brackets of its own
        let start = i;
        let mut depth = 0;
        while i < toks.len() && !(depth == 0 && toks[i] == Tok::CloseParen) {
            match toks[i] {
                Tok::OpenParen => depth += 1,
                Tok::CloseParen => depth -= 1,
                Tok::OpenQuote | Tok::OpenBlock | Tok::OpenTuple | Tok::OpenVector | Tok::OpenMap => {
                    return syntax(only_pointers(&name))
                }
                _ => {}
            }
            i += 1;
        }
        let inside = &toks[start..i.min(toks.len())];
        if i >= toks.len() {
            return syntax(format!("#foreign {}: the type of the word is not closed", name));
        }
        i += 1;
        if !c_name(&symbol) {
            return syntax(format!("#foreign {}: {} is not the name of a C function", name, symbol));
        }
        let (func, row, takes, leaves) = function(&name, &symbol, inside)?;
        // \name : (A args -> A result) [:c ...]
        out.extend([Tok::Lambda, Tok::Word(name), Tok::Type, Tok::OpenParen, Tok::Word(row.clone())]);
        out.extend(takes);
        out.extend([Tok::ArgArrow, Tok::Word(row)]);
        out.extend(leaves);
        out.extend([Tok::CloseParen, Tok::OpenQuote, Tok::Word(format!("{}{}", WORD, func.text())), Tok::CloseQuote]);
    }
    libs.extend(out);
    Ok(libs)
}

/// A struct of C's, from the token after `#foreign #struct`:
///
/// ```text
/// #foreign #struct timeval {tv_sec : i64  tv_usec : i64};
/// ```
///
/// becomes the declaration of a type that has no values (its one
/// constructor has a name that `data.rs` knows it by, and its fields no
/// names: they are what is laid out), and, for each field, the definition
/// of a word that takes a pointer to the struct and leaves a pointer to
/// the field (to the first item, of a field that is an array):
///
/// ```text
/// #type timeval {:s.timeval i64 i64};
/// \tv_sec [:f 0 : (A (ptr timeval) -> A (ptr i64))];
/// \tv_usec [:f 1 : (A (ptr timeval) -> A (ptr i64))]
/// ```
///
/// So the fields are words like any others: one name can be a field of
/// several structs, since the types tell them apart.  If the statement is
/// exported, all of them are.  Where the next token after the statement is.
fn structure(toks: &[Tok], mut i: usize, out: &mut Vec<Tok>) -> Result<usize, Error> {
    let exported = matches!(out.last(), Some(Tok::Word(w)) if w == "#export");
    let name = match toks.get(i) {
        Some(Tok::Word(name)) if !name.starts_with('#') => name.clone(),
        other => return syntax(format!("#foreign #struct: expected the name of the struct, saw '{}'", shown(other))),
    };
    i += 1;
    if toks.get(i) != Some(&Tok::OpenBlock) {
        return syntax(format!("#foreign #struct {}: expected '{{' and the fields, saw '{}'", name, shown(toks.get(i))));
    }
    i += 1;
    let field = |saw: Option<&Tok>| {
        syntax(format!("#foreign #struct {}: expected a field, as name : type, saw '{}'", name, shown(saw)))
    };
    // the fields: the name of each, the tokens of its type as the type
    // declaration has them, and those of the type that its word points to
    let mut fields: Vec<(String, Vec<Tok>, Vec<Tok>)> = Vec::new();
    while toks.get(i) != Some(&Tok::CloseBlock) {
        let word = match toks.get(i) {
            Some(Tok::Word(word)) if !word.starts_with('#') => word.clone(),
            other => return field(other),
        };
        if toks.get(i + 1) != Some(&Tok::Type) {
            return field(toks.get(i + 1));
        }
        if fields.iter().any(|(other, _, _)| *other == word) {
            return syntax(format!("#foreign #struct {}: the field {} is there twice", name, word));
        }
        i += 2;
        let ty = match toks.get(i) {
            Some(Tok::Word(_)) => &toks[i..i + 1],
            Some(Tok::OpenParen) => {
                let start = i;
                let mut depth = 0;
                loop {
                    match toks.get(i) {
                        Some(Tok::OpenParen) => depth += 1,
                        Some(Tok::CloseParen) => depth -= 1,
                        Some(Tok::Word(_) | Tok::Number(_) | Tok::ArgArrow) => {}
                        other => return field(other),
                    }
                    if depth == 0 {
                        break;
                    }
                    i += 1;
                }
                &toks[start..i + 1]
            }
            other => return field(other),
        };
        i += 1;
        // an array, (array type count): as many of the type, one after
        // another; the word of the field points to the first
        let (stored, pointed) = match ty {
            [Tok::OpenParen, Tok::Word(array), item @ .., count, Tok::CloseParen] if array == "array" => {
                let count = match count {
                    Tok::Number(count) if *count >= 0 => *count,
                    _ => -1,
                };
                let nested = matches!(item, [Tok::OpenParen, Tok::Word(array), ..] if array == "array");
                if count < 0 || item.is_empty() || nested || items(item).len() != 1 {
                    return syntax(format!(
                        "#foreign #struct {}: an array is written with the type of its items and how many there are, \
                         as (array u8 16)",
                        name
                    ));
                }
                let mut stored = vec![Tok::OpenParen, Tok::Word("array".to_string())];
                stored.extend(item.iter().cloned());
                stored.extend([Tok::Word(format!(":{}", count)), Tok::CloseParen]);
                (stored, item.to_vec())
            }
            _ => (ty.to_vec(), ty.to_vec()),
        };
        fields.push((word, stored, pointed));
    }
    i += 1;
    out.extend([
        Tok::Word("#type".to_string()),
        Tok::Word(name.clone()),
        Tok::OpenBlock,
        Tok::Word(format!("{}{}", crate::data::STRUCT, name)),
    ]);
    for (_, stored, _) in &fields {
        out.extend(stored.iter().cloned());
    }
    out.push(Tok::CloseBlock);
    for (at, (word, _, pointed)) in fields.into_iter().enumerate() {
        out.push(Tok::Seq);
        if exported {
            out.push(Tok::Word("#export".to_string()));
        }
        let row = || Tok::Word("A".to_string());
        let ptr = || Tok::Word("ptr".to_string());
        out.extend([Tok::Lambda, Tok::Word(word), Tok::OpenQuote, Tok::Word(format!("{}{}", FIELD, at))]);
        out.extend([Tok::Type, Tok::OpenParen, row()]);
        out.extend([Tok::OpenParen, ptr(), Tok::Word(name.clone()), Tok::CloseParen, Tok::ArgArrow, row()]);
        out.extend([Tok::OpenParen, ptr()]);
        out.extend(pointed);
        out.extend([Tok::CloseParen, Tok::CloseParen, Tok::CloseQuote]);
    }
    Ok(i)
}

fn only_pointers(name: &str) -> String {
    format!(
        "#foreign {}: a type in brackets is a pointer, as (ptr u8), or a function that C calls, as (A i32 -> A i32), \
         which a foreign word takes and does not give",
        name
    )
}

/// The types among the tokens of one side of a function type, after its
/// row: each is one token, or a bracket with all that is in it.
fn items(side: &[Tok]) -> Vec<&[Tok]> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < side.len() {
        let start = at;
        let mut depth = 0;
        loop {
            match side.get(at) {
                Some(Tok::OpenParen) => depth += 1,
                Some(Tok::CloseParen) => depth -= 1,
                _ => {}
            }
            at += 1;
            if depth <= 0 || at >= side.len() {
                break;
            }
        }
        found.push(&side[start..at]);
    }
    found
}

/// The function that the tokens of a foreign word's type, between its
/// brackets, say; its row; and the tokens of the types of what it takes,
/// the top last and without the dots, and of what it leaves.
fn function(name: &str, symbol: &str, inside: &[Tok]) -> Result<(Func, String, Vec<Tok>, Vec<Tok>), Error> {
    let shape = || {
        syntax(format!(
            "#foreign {}: the type of a foreign word is a function type on one stack, as (A i32 -> A i32)",
            name
        ))
    };
    // (an arrow inside a bracket is not the word's own)
    let mut depth = 0;
    let mut arrows = Vec::new();
    for (at, tok) in inside.iter().enumerate() {
        match tok {
            Tok::OpenParen => depth += 1,
            Tok::CloseParen => depth -= 1,
            Tok::ArgArrow if depth == 0 => arrows.push(at),
            _ => {}
        }
    }
    let [arrow] = arrows[..] else { return shape() };
    let (takes, leaves) = (&inside[..arrow], &inside[arrow + 1..]);
    let row = |side: &[Tok]| match side.first() {
        Some(Tok::Word(row)) if !TYPES.contains(&row.as_str()) => Some(row.clone()),
        _ => None,
    };
    let (Some(under), Some(left)) = (row(takes), row(leaves)) else { return shape() };
    let (takes, leaves) = (items(&takes[1..]), items(&leaves[1..]));
    if under != left || leaves.len() > 1 {
        return syntax(format!(
            "#foreign {}: a foreign word leaves the stack that it takes from, and at most one result on it",
            name
        ));
    }
    let known = |item: &[Tok]| match item {
        [Tok::Word(ty)] if ty != "ptr" && TYPES.contains(&ty.as_str()) => Ok(ty.clone()),
        [Tok::OpenParen, Tok::Word(ptr), ..] if ptr == "ptr" => Ok("ptr".to_string()),
        [Tok::OpenParen, ..] => syntax(only_pointers(name)),
        other => syntax(format!(
            "#foreign {}: C has no type {} (the types are {}, and pointers)",
            name,
            shown(other.first()),
            TYPES[..TYPES.len() - 1].join(" ")
        )),
    };
    let dot = |item: &[Tok]| item == [Tok::Method];
    let once = || syntax(format!("#foreign {}: ... is written once, among what the word takes", name));
    // A function of the program that C calls: a function type in brackets
    // of its own, on one stack, that takes and gives what C has types for
    // (a string only taken) and at most one thing.  What says it for the
    // machine: `&` (or `@` if C keeps it), the result or `-`, and the
    // arguments, C's first parameter first, with commas between.
    let calls = |item: &[Tok]| {
        matches!(item, [Tok::OpenParen, first, ..] if !matches!(first, Tok::Word(ptr) if ptr == "ptr"))
            && item[1..item.len() - 1].contains(&Tok::ArgArrow)
    };
    let called = |item: &[Tok], kept: bool| -> Result<String, Error> {
        let wrong = || {
            syntax(format!(
                "#foreign {}: a function that C calls is written as a function type on one stack, of numbers, pointers, \
                 bool and (taken only) str, with at most one result: (A i32 i32 -> A i32)",
                name
            ))
        };
        let inner = &item[1..item.len() - 1];
        let mut depth = 0;
        let mut arrows = Vec::new();
        for (at, tok) in inner.iter().enumerate() {
            match tok {
                Tok::OpenParen => depth += 1,
                Tok::CloseParen => depth -= 1,
                Tok::ArgArrow if depth == 0 => arrows.push(at),
                _ => {}
            }
        }
        let [arrow] = arrows[..] else { return wrong() };
        let (takes, leaves) = (&inner[..arrow], &inner[arrow + 1..]);
        let (Some(under), Some(left)) = (row(takes), row(leaves)) else { return wrong() };
        let (takes, leaves) = (items(&takes[1..]), items(&leaves[1..]));
        if under != left || leaves.len() > 1 {
            return wrong();
        }
        let simple = |item: &[Tok]| match item {
            [Tok::Word(ty)] if ty != "ptr" && TYPES.contains(&ty.as_str()) => Some(ty.clone()),
            [Tok::OpenParen, Tok::Word(ptr), ..] if ptr == "ptr" => Some("ptr".to_string()),
            _ => None,
        };
        let mut said = vec![match leaves.first() {
            None => "-".to_string(),
            Some(item) => match simple(item) {
                Some(ty) if ty != "str" => ty,
                _ => return wrong(),
            },
        }];
        for item in takes.iter().rev() {
            match simple(item) {
                Some(ty) => said.push(ty),
                None => return wrong(),
            }
        }
        Ok(format!("{}{}", if kept { '@' } else { '&' }, said.join(",")))
    };
    let keeps = |item: &[Tok]| matches!(item, [Tok::Word(kept)] if kept == "kept");
    // what it takes, the top last, and where the dots are
    let mut args: Vec<String> = Vec::new();
    let mut written: Vec<Tok> = Vec::new();
    let mut dots: Option<usize> = None;
    let mut at = 0;
    while at < takes.len() {
        if dot(takes[at]) {
            let three = takes.get(at + 1).is_some_and(|item| dot(item)) && takes.get(at + 2).is_some_and(|item| dot(item));
            if !three || dots.is_some() {
                return once();
            }
            dots = Some(args.len());
            at += 3;
        } else if keeps(takes[at]) {
            // (C keeps the function that is written next)
            match takes.get(at + 1) {
                Some(item) if calls(item) => {
                    args.push(called(item, true)?);
                    written.extend(item.iter().cloned());
                }
                _ => {
                    return syntax(format!(
                        "#foreign {}: kept is written before a function that C keeps, as kept (A i32 -> A)",
                        name
                    ))
                }
            }
            at += 2;
        } else if calls(takes[at]) {
            args.push(called(takes[at], false)?);
            written.extend(takes[at].iter().cloned());
            at += 1;
        } else {
            args.push(known(takes[at])?);
            written.extend(takes[at].iter().cloned());
            at += 1;
        }
    }
    if leaves.iter().any(|item| dot(item)) {
        return once();
    }
    let result = match leaves.first() {
        Some(item) => Some(known(item)?),
        None => None,
    };
    if let Some(dots) = dots {
        let wide = |ty: &&String| WIDE.contains(&ty.as_str()) || ty.starts_with(['&', '@']);
        if let Some(narrow) = args[..dots].iter().find(|ty| !wide(ty)) {
            return syntax(format!(
                "#foreign {}: where C names no parameter it takes no {} (the types there are {}, and pointers)",
                name,
                narrow,
                WIDE[..WIDE.len() - 1].join(" ")
            ));
        }
    }
    let fixed = dots.map(|dots| args.len() - dots);
    args.reverse();
    let left: Vec<Tok> = leaves.first().map(|item| item.to_vec()).unwrap_or_default();
    Ok((Func { symbol: symbol.to_string(), fixed, result, args }, under, written, left))
}

/// The type of the word that is the body of a foreign word, on the row
/// `row`.
///
/// (A pointer is one to anything, each with a variable of its own that
/// `fresh` makes: the type written for the foreign word says to what.)
///
/// A function that C calls is a function on a stack of its own, whatever
/// is under what it takes.
pub fn effect(word: &str, row: &str, fresh: &mut dyn FnMut() -> crate::types::Name) -> Option<FuncType> {
    let func = Func::parse(word.strip_prefix(WORD)?)?;
    fn plain(ty: &str, fresh: &mut dyn FnMut() -> crate::types::Name) -> Type {
        if ty == "ptr" {
            Type::app("ptr", vec![Type::Var(fresh())])
        } else {
            Type::atom(ty)
        }
    }
    let mut ty = |ty: &String| match crate::vm::ffi::Shape::parse(ty) {
        Some(shape) => {
            let under = fresh();
            let top: Vec<Type> = shape.args.iter().rev().map(|ty| plain(ty, fresh)).collect();
            let left: Vec<Type> = shape.result.iter().map(|ty| plain(ty, fresh)).collect();
            Type::func(FuncType { input: StackType::new(&under, top), output: StackType::new(&under, left) })
        }
        None => plain(ty, fresh),
    };
    let top: Vec<Type> = func.args.iter().rev().map(&mut ty).collect();
    let left: Vec<Type> = func.result.iter().map(&mut ty).collect();
    Some(FuncType { input: StackType::new(row, top), output: StackType::new(row, left) })
}

/// The libraries that a program asks for: each once, in the order of their
/// kinds and names.
pub fn libraries(node: Option<&Node>) -> Vec<(char, String)> {
    let mut found: Vec<(char, String)> = Vec::new();
    let mut work: Vec<&Node> = node.into_iter().collect();
    while let Some(node) = work.pop() {
        match node {
            Node::Word(w) => {
                if let Some((kind, name)) = w.val.strip_prefix(LIBRARY).and_then(|rest| rest.split_once(' ')) {
                    found.extend(kind.chars().next().map(|kind| (kind, name.to_string())));
                }
            }
            Node::Sequence(s) => work.extend([&*s.left, &*s.right]),
            Node::Scope(s) => work.extend(s.body.as_deref()),
            Node::Match(m) => work.extend(m.arms.iter().filter_map(|arm| arm.body.body.as_deref())),
            Node::Typed(t) => work.push(&t.node),
            Node::Literal(_) | Node::Build(_) => {}
        }
    }
    found.sort();
    found.dedup();
    found
}

/// Gives the foreign functions that the code calls their numbers, in the
/// order they are met in, and each call the number in place of the text.
pub fn number(prog: &mut [Quotation]) -> Result<Vec<Func>, Error> {
    let mut funcs: Vec<Func> = Vec::new();
    for quot in prog {
        for instr in &mut quot.instrs {
            if instr.op != Op::Ccall {
                continue;
            }
            let func = match &instr.arg1 {
                Arg::Const(Lit::Str(text)) => Func::parse(text),
                _ => None,
            };
            let func = func.ok_or_else(|| Error::Internal("a call of no C function".to_string()))?;
            let at = match funcs.iter().position(|known| *known == func) {
                Some(at) => at,
                None => {
                    funcs.push(func);
                    funcs.len() - 1
                }
            };
            instr.arg1 = Arg::Const(Lit::Num(at as i64));
        }
    }
    Ok(funcs)
}
