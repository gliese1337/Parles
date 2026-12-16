//! The virtual machine.
//!
//! A program is a list of quotations and the index of the one to start in.
//! The machine has a value stack, a stack of frames, and for each frame a
//! register file and an environment chain.
//!
//! The global environment holds the quotations.  A closure is a quotation
//! together with the environment it was made in (its access link).  Calling a
//! closure makes a frame whose environment is the closure's, with one more
//! environment below it if the quotation owns captured variables.
//!
//! Environments are reference counted.  A word that refers to itself is a
//! closure stored in the environment it closes over, a cycle that reference
//! counting never frees: the environment of each scope that defines a
//! recursive word lives until the machine exits.
//!
//! A value of a declared type is its constructor and its fields.  Such
//! values cannot be changed, so they never form a cycle.
//!
//! A tuple, a vector and a map are each a list of values (`Group`), which
//! cannot be changed either.  A map's list is its keys, each followed by
//! what it stands for, in the order of the keys (see `order`), each key
//! once: so two maps that are equal are equal item by item, and a key is
//! found by halving.

use crate::ast::Lit;
use crate::base64;
use crate::format::{self, ArgType, Piece};
use crate::program::{Arg, CtorDef, Dest, Instr, Op, Quotation};
use std::cell::{OnceCell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Write};
use std::ops::Deref;
use std::rc::Rc;

/// A string.
///
/// A program counts a string's characters (code points) and asks for them by
/// position, and the text is UTF-8, where a position is not an offset.  So
/// the first time either is asked of a string that is not all ASCII, the
/// offset of each of its characters is noted, and after that both take the
/// same time whatever the length of the string.
pub struct Text {
    text: Box<str>,
    /// the offset of each character; `None` if every character is one byte
    starts: OnceCell<Option<Box<[usize]>>>,
}

impl Text {
    pub fn new(text: impl Into<Box<str>>) -> Rc<Text> {
        Rc::new(Text { text: text.into(), starts: OnceCell::new() })
    }

    fn starts(&self) -> Option<&[usize]> {
        self.starts
            .get_or_init(|| {
                if self.text.is_ascii() {
                    None
                } else {
                    Some(self.text.char_indices().map(|(at, _)| at).collect())
                }
            })
            .as_deref()
    }

    /// The number of characters.
    pub fn length(&self) -> usize {
        self.starts().map_or(self.text.len(), |starts| starts.len())
    }

    /// The character at a position, counting from 0.
    pub fn char_at(&self, position: usize) -> Option<char> {
        match self.starts() {
            None => self.text.as_bytes().get(position).map(|b| *b as char),
            Some(starts) => self.text[*starts.get(position)?..].chars().next(),
        }
    }
}

impl Text {
    /// The characters from the position `from` up to the position `to`, if
    /// those are positions in the string, or its end, in that order.
    pub fn slice(&self, from: usize, to: usize) -> Option<&str> {
        if from > to {
            return None;
        }
        match self.starts() {
            None => self.text.get(from..to),
            Some(starts) => {
                let at = |position: usize| match position.cmp(&starts.len()) {
                    Ordering::Less => Some(starts[position]),
                    Ordering::Equal => Some(self.text.len()),
                    Ordering::Greater => None,
                };
                self.text.get(at(from)?..at(to)?)
            }
        }
    }
}

impl Deref for Text {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

/// Variables that live as long as some closure can reach them.
pub struct Env {
    /// access link
    parent: Option<Rc<Env>>,
    /// the global environment, at the far end of the access links, and how
    /// many links away it is; `None` and 0 in the global environment itself
    global: Option<Rc<Env>>,
    depth: usize,
    vars: RefCell<Vec<Value>>,
}

/// A value of a declared type.
pub struct Data {
    ctor: Rc<CtorDef>,
    fields: Vec<Value>,
}

/// What a `Group` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shape {
    Tuple,
    Vector,
    Map,
}

impl Shape {
    fn open(self) -> &'static str {
        match self {
            Shape::Tuple => "#(",
            Shape::Vector => "#[",
            Shape::Map => "#{",
        }
    }

    fn close(self) -> &'static str {
        match self {
            Shape::Tuple => ")",
            Shape::Vector => "]",
            Shape::Map => "}",
        }
    }
}

/// A tuple, a vector or a map: its items in the order they are written in
/// (for a map, in the order of its keys, each followed by its value).
pub struct Group {
    shape: Shape,
    items: Vec<Value>,
}

impl Group {
    /// Makes a value of the items of a literal, the first written first.
    fn new(shape: Shape, items: Vec<Value>) -> Result<Group, String> {
        if shape != Shape::Map {
            return Ok(Group { shape, items });
        }
        if items.len() % 2 != 0 {
            return Err("map: a key has no value".to_string());
        }
        let mut pairs: Vec<(Value, Value)> = Vec::with_capacity(items.len() / 2);
        let mut items = items.into_iter();
        while let (Some(key), Some(value)) = (items.next(), items.next()) {
            pairs.push((key, value));
        }
        // in the order of the keys; of two that are equal the one written
        // first, which was worked out last, stays
        pairs.sort_by(|a, b| order(&a.0, &b.0));
        pairs.dedup_by(|later, first| order(&later.0, &first.0) == Ordering::Equal);
        let mut items = Vec::with_capacity(pairs.len() * 2);
        for (key, value) in pairs {
            items.push(key);
            items.push(value);
        }
        Ok(Group { shape, items })
    }
}

impl Group {
    /// What a key stands for in a map, if the map has it.  The keys are in
    /// order, so the key is looked for by halves.
    fn value(&self, key: &Value) -> Result<Option<&Value>, String> {
        if self.shape != Shape::Map {
            let found = if self.shape == Shape::Tuple { "tuple" } else { "vector" };
            return Err(format!("expected a map, found a {}", found));
        }
        let (mut from, mut to) = (0, self.items.len() / 2);
        while from < to {
            let middle = from + (to - from) / 2;
            match order(&self.items[2 * middle], key) {
                Ordering::Less => from = middle + 1,
                Ordering::Greater => to = middle,
                Ordering::Equal => return Ok(Some(&self.items[2 * middle + 1])),
            }
        }
        Ok(None)
    }
}

// Environments form chains as long as closures are nested, values of
// declared types hold each other as deep as the program builds them (a list
// is as deep as it is long), tuples, vectors and maps likewise, and each
// can hold the others.  So what is no longer reachable is taken apart from
// a work list and not by recursion.

/// Something that nothing may refer to any more.
enum Garbage {
    Env(Rc<Env>),
    Data(Rc<Data>),
    Group(Rc<Group>),
}

/// Moves what `value` holds to the work list, if freeing it here would free
/// more in turn.
fn detach(value: &mut Value, work: &mut Vec<Garbage>) {
    let last = match value {
        Value::Clos(_, env) => Rc::strong_count(env) == 1,
        Value::Data(data) => Rc::strong_count(data) == 1 && !data.fields.is_empty(),
        Value::Group(group) => Rc::strong_count(group) == 1 && !group.items.is_empty(),
        _ => false,
    };
    if last {
        match std::mem::replace(value, Value::None) {
            Value::Clos(_, env) => work.push(Garbage::Env(env)),
            Value::Data(data) => work.push(Garbage::Data(data)),
            Value::Group(group) => work.push(Garbage::Group(group)),
            _ => {}
        }
    }
}

fn detach_env(env: &mut Env, work: &mut Vec<Garbage>) {
    if env.parent.as_ref().map_or(false, |e| Rc::strong_count(e) == 1) {
        work.extend(env.parent.take().map(Garbage::Env));
    }
    for value in env.vars.get_mut().iter_mut() {
        detach(value, work);
    }
}

fn dismantle(mut work: Vec<Garbage>) {
    while let Some(garbage) = work.pop() {
        match garbage {
            Garbage::Env(env) => {
                if let Ok(mut env) = Rc::try_unwrap(env) {
                    detach_env(&mut env, &mut work);
                }
            }
            Garbage::Data(data) => {
                if let Ok(mut data) = Rc::try_unwrap(data) {
                    for value in &mut data.fields {
                        detach(value, &mut work);
                    }
                }
            }
            Garbage::Group(group) => {
                if let Ok(mut group) = Rc::try_unwrap(group) {
                    for value in &mut group.items {
                        detach(value, &mut work);
                    }
                }
            }
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        let mut work = Vec::new();
        for value in &mut self.items {
            detach(value, &mut work);
        }
        dismantle(work);
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let mut work = Vec::new();
        detach_env(self, &mut work);
        dismantle(work);
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        let mut work = Vec::new();
        for value in &mut self.fields {
            detach(value, &mut work);
        }
        dismantle(work);
    }
}

#[derive(Clone)]
pub enum Value {
    /// what a register or variable holds before anything is stored in it
    None,
    Int(i64),
    Str(Rc<Text>),
    /// a quotation, by its index in the program
    Quot(usize),
    /// a quotation and its access link
    Clos(usize, Rc<Env>),
    /// a value of a declared type
    Data(Rc<Data>),
    /// a tuple, a vector or a map
    Group(Rc<Group>),
}

/// Values print as Python prints them, which is the format of the tests'
/// expected output.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::None => write!(f, "None"),
            Value::Int(n) => write!(f, "{}", n),
            Value::Str(s) => write!(f, "{}", &***s),
            Value::Quot(_) => write!(f, "<quotation>"),
            Value::Clos(..) => write!(f, "<closure>"),
            Value::Data(_) | Value::Group(_) => write!(f, "{}", shown(self)),
        }
    }
}

/// A value as the final stack shows it: a string quoted, and a value of a
/// declared type as its constructor followed by its fields, in brackets if
/// it has any: `(cons 1 (cons 2 nil))`.  A tuple, a vector and a map are
/// shown as they are written, `#(1 'a')`, `#[1 2 3]`, `#{'a' 1 'b' 2}`, a
/// map in the order of its keys.  (Without recursion: a value can be as deep
/// as the program made it.)
fn shown(value: &Value) -> String {
    enum Piece<'a> {
        Value(&'a Value),
        Text(&'static str),
    }
    let mut out = String::new();
    let mut work = vec![Piece::Value(value)];
    while let Some(piece) = work.pop() {
        match piece {
            Piece::Text(text) => out.push_str(text),
            Piece::Value(Value::Str(s)) => out.push_str(&quoted(s)),
            Piece::Value(Value::Data(data)) if data.fields.is_empty() => {
                out.push_str(&data.ctor.name)
            }
            Piece::Value(Value::Data(data)) => {
                out.push('(');
                out.push_str(&data.ctor.name);
                work.push(Piece::Text(")"));
                for field in data.fields.iter().rev() {
                    work.push(Piece::Value(field));
                    work.push(Piece::Text(" "));
                }
            }
            Piece::Value(Value::Group(group)) => {
                out.push_str(group.shape.open());
                work.push(Piece::Text(group.shape.close()));
                for (i, item) in group.items.iter().enumerate().rev() {
                    work.push(Piece::Value(item));
                    if i > 0 {
                        work.push(Piece::Text(" "));
                    }
                }
            }
            Piece::Value(value) => out.push_str(&value.to_string()),
        }
    }
    out
}

/// A string as a Python literal.
fn quoted(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7f..0xa0).contains(&(c as u32)) || c == '\u{ad}' => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// A stack as a Python list, strings quoted.
pub fn format_stack(stack: &[Value]) -> String {
    let items: Vec<String> = stack.iter().map(shown).collect();
    format!("[{}]", items.join(", "))
}

/// An activation record.
struct Frame {
    /// index of the quotation being run
    quot: usize,
    env: Rc<Env>,
    rfile: Vec<Value>,
    /// where the caller resumes
    r_ip: usize,
}

impl Frame {
    fn new(prog: &[Quotation], quot: usize, penv: Rc<Env>, r_ip: usize) -> Result<Frame, String> {
        let q = prog.get(quot).ok_or_else(|| format!("no quotation {}", quot))?;
        // insert an extra display link if this quotation creates captured
        // variables
        let env = if q.vsize == 0 {
            penv
        } else {
            let global = Some(penv.global.clone().unwrap_or_else(|| penv.clone()));
            let depth = penv.depth + 1;
            let vars = RefCell::new(vec![Value::None; q.vsize]);
            Rc::new(Env { parent: Some(penv), global, depth, vars })
        };
        Ok(Frame { quot, env, rfile: vec![Value::None; q.rsize], r_ip })
    }
}

/// The environment `links` steps up the chain from `env`.
fn ancestor(env: &Rc<Env>, links: usize) -> Result<&Rc<Env>, String> {
    // the global environment, where the quotations are, is reached from
    // everywhere, however long the chain: straight to it
    if links == env.depth {
        return Ok(env.global.as_ref().unwrap_or(env));
    }
    let mut env = env;
    for _ in 0..links {
        env = env.parent.as_ref().ok_or("environment chain too short")?;
    }
    Ok(env)
}

fn getv(arg: &Arg, frame: &Frame) -> Result<Value, String> {
    Ok(match arg {
        Arg::Unused => Value::None,
        Arg::Const(Lit::Num(n)) => Value::Int(*n),
        Arg::Const(Lit::Str(s)) | Arg::Const(Lit::Fmt(s)) => Value::Str(Text::new(s.as_str())),
        Arg::Reg(n) => frame.rfile.get(*n).ok_or_else(|| format!("no register r{}", n))?.clone(),
        Arg::Display(links, n) => {
            let env = ancestor(&frame.env, *links)?;
            let vars = env.vars.borrow();
            vars.get(*n).ok_or_else(|| format!("no variable [{}]{}", links, n))?.clone()
        }
    })
}

fn int(v: &Value) -> Result<i64, String> {
    match v {
        Value::Int(n) => Ok(*n),
        v => Err(format!("expected a number, found {}", v)),
    }
}

fn data(v: &Value) -> Result<&Data, String> {
    match v {
        Value::Data(data) => Ok(data),
        v => Err(format!("expected a value of a declared type, found {}", v)),
    }
}

fn group(v: &Value) -> Result<&Group, String> {
    match v {
        Value::Group(group) => Ok(group),
        v => Err(format!("expected a tuple, a vector or a map, found {}", v)),
    }
}

fn text(v: &Value) -> Result<&Text, String> {
    match v {
        Value::Str(text) => Ok(text),
        v => Err(format!("expected a string, found {}", v)),
    }
}

/// Are two values of one type equal?  Numbers, booleans and strings are if
/// they are the same; values of a declared type if they were made by the
/// same constructor from equal fields; functions only if they are one and
/// the same closure.  (Without recursion: a value can be as deep as the
/// program made it.)
fn equal(a: &Value, b: &Value) -> bool {
    let mut work = vec![(a, b)];
    while let Some(pair) = work.pop() {
        let same = match pair {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Str(a), Value::Str(b)) => a.text == b.text,
            (Value::Data(a), Value::Data(b)) => {
                if Rc::ptr_eq(a, b) {
                    true
                } else if Rc::ptr_eq(&a.ctor, &b.ctor) {
                    work.extend(a.fields.iter().zip(&b.fields));
                    true
                } else {
                    false
                }
            }
            (Value::Group(a), Value::Group(b)) => {
                if Rc::ptr_eq(a, b) {
                    true
                } else if a.shape == b.shape && a.items.len() == b.items.len() {
                    // (the items of a map are in the order of its keys)
                    work.extend(a.items.iter().zip(&b.items));
                    true
                } else {
                    false
                }
            }
            (Value::Clos(a, aenv), Value::Clos(b, benv)) => a == b && Rc::ptr_eq(aenv, benv),
            (Value::Quot(a), Value::Quot(b)) => a == b,
            (Value::None, Value::None) => true,
            _ => false,
        };
        if !same {
            return false;
        }
    }
    true
}

/// The order of two values of one type, which is the order of the keys of a
/// map.  Two values are `Equal` here exactly if `equal` says they are.
///
/// Numbers are in their own order (so false is before true), strings in the
/// order of their characters' code points, values of a declared type in the
/// order of their constructors in the declaration and then of their fields,
/// the first field first; tuples, vectors and maps are in the order of their
/// lengths and then of their items.  Functions are in an order that holds
/// for one run of a program and means nothing.  (Without recursion: a value
/// can be as deep as the program made it.)
fn order(a: &Value, b: &Value) -> Ordering {
    /// Values of different kinds, which a program that passed the type
    /// checker never compares.
    fn rank(value: &Value) -> u8 {
        match value {
            Value::None => 0,
            Value::Int(_) => 1,
            Value::Str(_) => 2,
            Value::Quot(_) => 3,
            Value::Clos(..) => 4,
            Value::Data(_) => 5,
            Value::Group(_) => 6,
        }
    }
    // the pairs still to compare, the next one last
    let mut work = vec![(a, b)];
    while let Some(pair) = work.pop() {
        let found = match pair {
            (Value::Int(a), Value::Int(b)) => a.cmp(b),
            (Value::Str(a), Value::Str(b)) => a.text.cmp(&b.text),
            (Value::Data(a), Value::Data(b)) => {
                if Rc::ptr_eq(a, b) {
                    Ordering::Equal
                } else if Rc::ptr_eq(&a.ctor, &b.ctor) {
                    work.extend(a.fields.iter().zip(&b.fields).rev());
                    Ordering::Equal
                } else {
                    (a.ctor.tag, &a.ctor.name).cmp(&(b.ctor.tag, &b.ctor.name))
                }
            }
            (Value::Group(a), Value::Group(b)) => {
                if Rc::ptr_eq(a, b) {
                    Ordering::Equal
                } else {
                    let first = (a.shape, a.items.len()).cmp(&(b.shape, b.items.len()));
                    if first == Ordering::Equal {
                        work.extend(a.items.iter().zip(&b.items).rev());
                    }
                    first
                }
            }
            (Value::Clos(a, aenv), Value::Clos(b, benv)) => {
                (a, Rc::as_ptr(aenv)).cmp(&(b, Rc::as_ptr(benv)))
            }
            (Value::Quot(a), Value::Quot(b)) => a.cmp(b),
            (a, b) => rank(a).cmp(&rank(b)),
        };
        if found != Ordering::Equal {
            return found;
        }
    }
    Ordering::Equal
}

fn truth(b: bool) -> Value {
    Value::Int(b as i64)
}

/// Division rounding towards negative infinity, and the remainder that goes
/// with it (which has the sign of the divisor).
fn divmod(a: i64, b: i64) -> Result<(i64, i64), String> {
    if b == 0 {
        return Err("division by zero".to_string());
    }
    let (q, r) = (a.checked_div(b).ok_or("integer overflow")?, a.wrapping_rem(b));
    Ok(if r != 0 && (r < 0) != (b < 0) { (q - 1, r + b) } else { (q, r) })
}

/// A compiled program, as loaded.
pub struct Program {
    pub quots: Vec<Quotation>,
    /// the index of the quotation to start in
    pub entry: usize,
    /// the constructors of the declared types, by number
    pub ctors: Vec<CtorDef>,
}

/// For each instruction of a quotation, and for the place after the last:
/// does going on from there end the quotation with nothing else done?  It
/// does at the end, and at a jump to somewhere it does.  A call made just
/// before such a place needs nothing of its frame afterwards.
fn endings(instrs: &[Instr]) -> Vec<bool> {
    let n = instrs.len();
    let mut ends = vec![false; n + 1];
    ends[n] = true;
    for i in (0..n).rev() {
        if let (Op::Jmp, Arg::Const(Lit::Num(offset))) = (instrs[i].op, &instrs[i].arg1) {
            // (a jump backwards is left alone: where it leads is not known
            // yet, and the compiler makes none)
            let to = usize::try_from(i as i64 + 1 + offset).ok().filter(|to| *to > i && *to <= n);
            ends[i] = to.map_or(false, |to| ends[to]);
        }
    }
    ends
}

/// Runs a program that declares no types, with no input.  What it prints
/// goes to `out`.  Returns the final stack, top first.
pub fn run<W: Write>(prog: &[Quotation], entry: usize, out: &mut W) -> Result<Vec<Value>, String> {
    execute(prog, entry, &[], &mut std::io::empty(), out, &mut false)
}

/// Runs a program with no input.  What it prints goes to `out`.  Returns the
/// final stack, top first.
pub fn run_program<W: Write>(program: &Program, out: &mut W) -> Result<Vec<Value>, String> {
    execute(&program.quots, program.entry, &program.ctors, &mut std::io::empty(), out, &mut false)
}

/// Why a run ended without a final stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The program ran `fail`; this is its message.
    Failed(String),
    /// The machine could not go on.
    Fault(String),
}

/// Runs a program.  What it reads comes from `input` and what it prints goes
/// to `out`.  Returns the final stack, top first.
pub fn run_with<R: Read, W: Write>(
    program: &Program,
    input: &mut R,
    out: &mut W,
) -> Result<Vec<Value>, Stop> {
    let mut failed = false;
    execute(&program.quots, program.entry, &program.ctors, input, out, &mut failed)
        .map_err(|message| if failed { Stop::Failed(message) } else { Stop::Fault(message) })
}

/// `failed` is set if the error returned is the message of the program's
/// own `fail`.
fn execute<W: Write>(
    prog: &[Quotation],
    entry: usize,
    ctors: &[CtorDef],
    input: &mut dyn Read,
    out: &mut W,
    failed: &mut bool,
) -> Result<Vec<Value>, String> {
    let ctors: Vec<Rc<CtorDef>> = ctors.iter().cloned().map(Rc::new).collect();
    let ends: Vec<Vec<bool>> = prog.iter().map(|q| endings(&q.instrs)).collect();
    // set up the global environment
    let genv = Rc::new(Env {
        parent: None,
        global: None,
        depth: 0,
        vars: RefCell::new((0..prog.len()).map(Value::Quot).collect()),
    });
    // start up the main function
    let mut frames = vec![Frame::new(prog, entry, genv, 0)?];
    let mut ip: usize = 0;
    let mut stack: Vec<Value> = Vec::new();
    // how high the stack was at the start of each literal under way
    let mut marks: Vec<usize> = Vec::new();
    // the format strings met so far, parsed, by quotation and instruction
    let mut formats: HashMap<(usize, usize), Vec<Piece>> = HashMap::new();

    while let Some(frame) = frames.last_mut() {
        let instrs = &prog[frame.quot].instrs;
        // implicit return
        if ip >= instrs.len() {
            ip = frame.r_ip;
            frames.pop();
            continue;
        }

        // decode
        let Instr { dest, op, arg1, arg2 } = &instrs[ip];
        let v1 = getv(arg1, frame)?;
        let v2 = getv(arg2, frame)?;

        // execute
        ip += 1;
        let output = match op {
            Op::Mov => v1,
            Op::Add => Value::Int(int(&v1)?.checked_add(int(&v2)?).ok_or("integer overflow")?),
            Op::Sub => Value::Int(int(&v1)?.checked_sub(int(&v2)?).ok_or("integer overflow")?),
            Op::Mul => Value::Int(int(&v1)?.checked_mul(int(&v2)?).ok_or("integer overflow")?),
            Op::Div => Value::Int(divmod(int(&v1)?, int(&v2)?)?.0),
            Op::Mod => Value::Int(divmod(int(&v1)?, int(&v2)?)?.1),
            Op::Lt => truth(int(&v1)? < int(&v2)?),
            Op::Gt => truth(int(&v1)? > int(&v2)?),
            Op::Eq => truth(equal(&v1, &v2)),
            Op::Read => {
                let mut bytes = Vec::new();
                input.read_to_end(&mut bytes).map_err(|e| format!("cannot read the input: {}", e))?;
                Value::Str(Text::new(String::from_utf8(bytes).map_err(|_| "the input is not UTF-8")?))
            }
            Op::Len => Value::Int(text(&v1)?.length() as i64),
            Op::Char => {
                let (text, position) = (text(&v1)?, int(&v2)?);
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
            }
            Op::Slice => {
                let (text, from) = (text(&v1)?, int(&v2)?);
                let to = int(&stack.pop().ok_or("stack underflow")?)?;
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
            }
            Op::Fail => {
                *failed = true;
                return Err(text(&v1)?.to_string());
            }
            Op::Not => truth(matches!(v1, Value::Int(0))),
            Op::And => truth(int(&v1)? != 0 && int(&v2)? != 0),
            Op::Or => truth(int(&v1)? != 0 || int(&v2)? != 0),
            Op::Fmt => {
                let key = (frame.quot, ip - 1);
                if !formats.contains_key(&key) {
                    let text = match &v1 {
                        Value::Str(s) => s,
                        v => return Err(format!("expected a format string, found {}", v)),
                    };
                    formats.insert(key, format::parse(text)?);
                }
                let mut text = String::new();
                for piece in &formats[&key] {
                    match piece {
                        Piece::Text(t) => text.push_str(t),
                        Piece::Arg(spec) => match (stack.pop().ok_or("stack underflow")?, spec.arg()) {
                            (Value::Int(n), ArgType::Num) => text.push_str(&spec.num(n)?),
                            (Value::Str(s), ArgType::Str) => text.push_str(&spec.text(&s)),
                            (v, ArgType::Num) => {
                                return Err(format!("expected a number to format, found {}", v))
                            }
                            (v, ArgType::Str) => {
                                return Err(format!("expected a string to format, found {}", v))
                            }
                        },
                    }
                }
                Value::Str(Text::new(text))
            }
            Op::Dmod => {
                let (q, r) = divmod(int(&v1)?, int(&v2)?)?;
                stack.push(Value::Int(r));
                stack.push(Value::Int(q));
                Value::None
            }
            Op::Jz => {
                if matches!(v1, Value::Int(0)) {
                    ip = jump(ip, int(&v2)?)?;
                }
                Value::None
            }
            Op::Jmp => {
                ip = jump(ip, int(&v1)?)?;
                Value::None
            }
            Op::Clos => {
                let quot = match v1 {
                    Value::Quot(q) => q,
                    v => return Err(format!("expected a quotation, found {}", v)),
                };
                let dskip = prog.get(quot).ok_or_else(|| format!("no quotation {}", quot))?.dskip;
                // compute the access link
                Value::Clos(quot, ancestor(&frame.env, dskip)?.clone())
            }
            Op::Print => {
                writeln!(out, "{}", v1).map_err(|e| e.to_string())?;
                Value::None
            }
            Op::Call => {
                let (quot, penv) = match v1 {
                    Value::Clos(quot, penv) => (quot, penv),
                    v => return Err(format!("expected a closure, found {}", v)),
                };
                if ends[frame.quot][ip] {
                    // tail call- don't save the current frame
                    *frame = Frame::new(prog, quot, penv, frame.r_ip)?;
                } else {
                    frames.push(Frame::new(prog, quot, penv, ip)?);
                }
                ip = 0;
                // (nothing is stored: the destination of a call is `n`)
                continue;
            }
            Op::Pop => stack.pop().ok_or("stack underflow")?,
            Op::New => {
                let ctor = usize::try_from(int(&v1)?).ok().and_then(|id| ctors.get(id));
                let ctor = ctor.ok_or_else(|| format!("no constructor {}", v1))?;
                let mut fields = Vec::with_capacity(ctor.fields.len());
                for _ in 0..ctor.fields.len() {
                    fields.push(stack.pop().ok_or("stack underflow")?);
                }
                Value::Data(Rc::new(Data { ctor: ctor.clone(), fields }))
            }
            Op::Get => {
                let value = data(&v1)?;
                let name = usize::try_from(int(&v2)?).ok();
                let at = value.ctor.fields.iter().position(|field| name.is_some() && *field == name);
                match at.and_then(|at| value.fields.get(at)) {
                    Some(field) => field.clone(),
                    None => return Err(format!("{} has no field number {}", value.ctor.name, v2)),
                }
            }
            Op::Fld => {
                let value = data(&v1)?;
                let at = usize::try_from(int(&v2)?).ok();
                match at.and_then(|at| value.fields.get(at)) {
                    Some(field) => field.clone(),
                    None => return Err(format!("{} has no field at {}", value.ctor.name, v2)),
                }
            }
            Op::Jtag => {
                ip = jump(ip, data(&v1)?.ctor.tag as i64)?;
                Value::None
            }
            Op::Mark => {
                marks.push(stack.len());
                Value::None
            }
            Op::At => {
                let (group, position) = (group(&v1)?, int(&v2)?);
                if group.shape == Shape::Map {
                    return Err(format!("expected a vector or a tuple, found {}", v1));
                }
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
            }
            Op::Key => match group(&v1)?.value(&v2)? {
                Some(value) => value.clone(),
                None => return Err(format!("get: the map has no key {}", shown(&v2))),
            },
            Op::Has => truth(group(&v1)?.value(&v2)?.is_some()),
            Op::Size => {
                let group = group(&v1)?;
                let n = group.items.len();
                Value::Int(if group.shape == Shape::Map { n / 2 } else { n } as i64)
            }
            Op::Tup | Op::Vec | Op::Map => {
                let at = marks.pop().ok_or("the end of a literal that was not begun")?;
                if at > stack.len() {
                    return Err("stack underflow".to_string());
                }
                // the top of the stack is the first item
                let mut items = stack.split_off(at);
                items.reverse();
                let shape = match op {
                    Op::Tup => Shape::Tuple,
                    Op::Vec => Shape::Vector,
                    _ => Shape::Map,
                };
                Value::Group(Rc::new(Group::new(shape, items)?))
            }
        };

        // store
        match dest {
            Dest::Stack => stack.push(output),
            Dest::Reg(n) => {
                *frame.rfile.get_mut(*n).ok_or_else(|| format!("no register r{}", n))? = output
            }
            Dest::Var(n) => {
                let mut vars = frame.env.vars.borrow_mut();
                *vars.get_mut(*n).ok_or_else(|| format!("no variable v{}", n))? = output
            }
            Dest::None => {}
        }
    }

    stack.reverse();
    Ok(stack)
}

fn jump(ip: usize, offset: i64) -> Result<usize, String> {
    usize::try_from(ip as i64 + offset).map_err(|_| "jump out of the quotation".to_string())
}

// ---------------------------------------------------------------- loading

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// There is nothing to load.
    NoProgram,
    Invalid(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            LoadError::NoProgram => write!(f, "No Program"),
            LoadError::Invalid(m) => write!(f, "{}", m),
        }
    }
}

fn number<T: std::str::FromStr>(text: &str) -> Result<T, String> {
    text.parse().map_err(|_| format!("invalid number: {}", text))
}

fn parse_arg(arg: &str) -> Result<Arg, String> {
    let rest = arg.get(1..).ok_or("empty argument")?;
    Ok(match arg.as_bytes()[0] {
        b'#' => Arg::Const(Lit::Num(number(rest)?)),
        b'"' => {
            let bytes = base64::decode(rest)?;
            Arg::Const(Lit::Str(String::from_utf8(bytes).map_err(|_| "string is not UTF-8")?))
        }
        b'r' => Arg::Reg(number(rest)?),
        b'[' => {
            let (links, index) =
                rest.split_once(']').ok_or_else(|| format!("invalid argument: {}", arg))?;
            Arg::Display(number(links)?, number(index)?)
        }
        _ => return Err(format!("invalid argument: {}", arg)),
    })
}

fn parse_instr(line: &str) -> Result<Instr, String> {
    let fields: Vec<&str> = line.split(' ').collect();
    if fields.len() < 3 || fields.len() > 5 || fields[1] != "=" {
        return Err(format!("invalid instruction: {}", line));
    }
    let sdest = fields[0];
    let dest = match sdest.as_bytes().first() {
        Some(b's') if sdest.len() == 1 => Dest::Stack,
        Some(b'n') if sdest.len() == 1 => Dest::None,
        Some(b'r') => Dest::Reg(number(&sdest[1..])?),
        Some(b'v') => Dest::Var(number(&sdest[1..])?),
        _ => return Err(format!("invalid destination: {}", sdest)),
    };
    let op = Op::from_name(fields[2]).ok_or_else(|| format!("unknown operation: {}", fields[2]))?;
    let arg1 = if fields.len() > 3 { parse_arg(fields[3])? } else { Arg::Unused };
    let arg2 = if fields.len() > 4 { parse_arg(fields[4])? } else { Arg::Unused };
    Ok(Instr { dest, op, arg1, arg2 })
}

/// A line that lists a constructor: `d name place field...`.
fn parse_ctor(line: &str) -> Result<CtorDef, String> {
    let mut parts = line.split(' ').skip(1);
    let name = parts.next().filter(|name| !name.is_empty());
    let name = name.ok_or_else(|| format!("invalid constructor: {}", line))?.to_string();
    let tag = number(parts.next().ok_or_else(|| format!("invalid constructor: {}", line))?)?;
    let fields: Result<Vec<Option<usize>>, String> =
        parts.map(|field| if field == "-" { Ok(None) } else { number(field).map(Some) }).collect();
    Ok(CtorDef { name, tag, fields: fields? })
}

/// Reads a serialized program that declares no types: its quotations and its
/// entry point.
pub fn load(text: &str) -> Result<(Vec<Quotation>, usize), LoadError> {
    let program = load_program(text)?;
    Ok((program.quots, program.entry))
}

/// Reads a serialized program.
pub fn load_program(text: &str) -> Result<Program, LoadError> {
    let mut lines = text.lines();
    let first = lines.next().ok_or(LoadError::NoProgram)?;
    let invalid = |n: usize, m: String| LoadError::Invalid(format!("line {}: {}", n, m));
    let entry: usize = number(first.trim()).map_err(|m| invalid(1, m))?;
    let mut quots: Vec<Quotation> = Vec::new();
    let mut ctors: Vec<CtorDef> = Vec::new();
    for (i, line) in lines.enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("d ") {
            ctors.push(parse_ctor(line).map_err(|m| invalid(i + 2, m))?);
        } else if line.starts_with('q') {
            let sizes: Result<Vec<usize>, String> = line.split(' ').skip(1).map(number).collect();
            match sizes.map_err(|m| invalid(i + 2, m))?[..] {
                [rsize, vsize, dskip] => quots.push(Quotation {
                    id: quots.len(),
                    rsize,
                    vsize,
                    instrs: Vec::new(),
                    dskip,
                }),
                _ => return Err(invalid(i + 2, format!("invalid quotation header: {}", line))),
            }
        } else {
            let instr = parse_instr(line).map_err(|m| invalid(i + 2, m))?;
            match quots.last_mut() {
                Some(q) => q.instrs.push(instr),
                None => return Err(invalid(i + 2, "instruction outside a quotation".to_string())),
            }
        }
    }
    if entry >= quots.len() {
        return Err(LoadError::Invalid(format!("no quotation {} to start in", entry)));
    }
    Ok(Program { quots, entry, ctors })
}
