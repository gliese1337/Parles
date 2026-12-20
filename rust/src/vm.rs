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
//! Environments are numbered as they are made, the global one being 0.  The
//! number is what puts two closures of one quotation in order (see `order`),
//! and it is how the initialised values of a program name an environment.
//!
//! Environments are reference counted.  A word that refers to itself is a
//! closure stored in the environment it closes over, a cycle that reference
//! counting never frees: the environment of each scope that defines a
//! recursive word lives until the machine exits.
//!
//! A value of a declared type is its constructor and its fields.  Such
//! values cannot be changed, so they never form a cycle.
//!
//! A tuple and a vector are each a list of values (`Group`), which cannot
//! be changed either.
//!
//! A map is a balanced search tree of its keys (`Node`), in the order of the
//! keys (see `order`), each key once, with what it stands for.  A tree
//! cannot be changed: `put` makes a map with one more key out of a new copy
//! of the nodes on the way to that key, and shares all the others with the
//! map it was given, which is still what it was.  So a key is found, and
//! one is added, in as many steps as the count of the keys has binary
//! digits, however many maps were made from one another.  Two maps that are
//! equal are equal key by key in order, whatever the shapes of their trees.
//!
//! A cursor is a vector or a map and how many of its items have been gone
//! past (`Cursor`).  It cannot be changed either: `next` makes another one.
//! Each node of a map's tree knows how many keys are under it, so the key
//! at a place in the order is found from the top of the tree in as many
//! steps as a key is looked up in.
//!
//! The compiler runs the initialisation of a program on this machine
//! (`initialise`): the run stops where `main` would be called, and what
//! `main` can reach from there is written down (`Shot`) as the program's
//! initialised values, a `program::Image`: of the variables in the
//! environments, those that the code which can still run refers to
//! (`reached`).  A machine that is given a
//! program with such values makes them before it starts (`restore`).

use crate::ast::Lit;
use crate::base64;
use crate::format::{self, ArgType, Piece};
use crate::program::{Arg, CtorDef, Dest, EnvDef, Image, Instr, Object, Op, Quotation, Ref};
use std::cell::{Cell, OnceCell, RefCell};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::io::{Read, Write};
use std::ops::Deref;
use std::rc::Rc;

pub mod ffi;
pub mod rt;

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
///
/// (The first five are where compiled code looks for them, which reads
/// them itself: see `llvm`.)
#[repr(C)]
pub struct Env {
    /// where the variables are, and how many there are: what `vars` holds
    at: Cell<*mut Value>,
    count: Cell<usize>,
    /// access link
    parent: Option<Rc<Env>>,
    /// the global environment, at the far end of the access links, and how
    /// many links away it is; `None` and 0 in the global environment itself
    global: Option<Rc<Env>>,
    depth: usize,
    /// when it was made: the global environment is 0, and each one made
    /// after it has the next number
    id: u64,
    vars: RefCell<Vec<Value>>,
}

/// So many places that hold nothing.
fn nones(count: usize) -> Vec<Value> {
    let mut places: Vec<Value> = Vec::with_capacity(count);
    // (all zeros is `Value::None`)
    unsafe {
        std::ptr::write_bytes(places.as_mut_ptr(), 0, count);
        places.set_len(count);
    }
    places
}

impl Env {
    fn new(parent: Option<Rc<Env>>, global: Option<Rc<Env>>, depth: usize, id: u64, vars: Vec<Value>) -> Env {
        let mut vars = vars;
        // (the variables stay where they are when `vars` is moved)
        let (at, count) = (Cell::new(vars.as_mut_ptr()), Cell::new(vars.len()));
        Env { at, count, parent, global, depth, id, vars: RefCell::new(vars) }
    }

    /// Gives the environment its variables, in place of those it has.
    fn fill(&self, vars: Vec<Value>) {
        let mut held = self.vars.borrow_mut();
        *held = vars;
        self.at.set(held.as_mut_ptr());
        self.count.set(held.len());
    }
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

/// A tuple or a vector: its items in the order they are written in.
pub struct Group {
    shape: Shape,
    items: Vec<Value>,
}

/// A place in a vector or a map that is gone through from the start.
pub struct Cursor {
    /// the vector or the map
    over: Value,
    /// how many of its items, or of its keys in their order, are behind
    at: usize,
}

impl Cursor {
    /// How many items or keys there are in all.
    fn length(&self) -> usize {
        match &self.over {
            Value::Group(group) => group.items.len(),
            Value::Map(tree) => count(tree),
            _ => 0,
        }
    }
}

/// A map: nothing, or the node of its search tree that all the others are
/// under.
pub type Tree = Option<Rc<Node>>;

/// A key of a map and what it stands for; the keys before it in order are
/// in the tree on its left and the keys after it in the one on its right.
/// The heights of the two differ by one at most (an AVL tree).
#[derive(Clone)]
pub struct Node {
    key: Value,
    value: Value,
    left: Tree,
    right: Tree,
    /// how many nodes there are from here to the farthest one below
    height: u8,
    /// how many keys the tree has from here down
    count: usize,
}

fn height(tree: &Tree) -> u8 {
    tree.as_ref().map_or(0, |node| node.height)
}

fn count(tree: &Tree) -> usize {
    tree.as_ref().map_or(0, |node| node.count)
}

impl Node {
    /// Notes the height and the count again, after a tree under the node
    /// was changed.
    fn measure(&mut self) {
        self.height = 1 + height(&self.left).max(height(&self.right));
        self.count = 1 + count(&self.left) + count(&self.right);
    }
}

/// The map of a literal, from its items, the first written first: keys and
/// what they stand for, by turns.
fn map_of(items: Vec<Value>) -> Result<Tree, String> {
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
    /// The tree of keys that are in order: the middle one, with the halves
    /// on either side (so the tree is no deeper than the count of the keys
    /// has binary digits).
    fn tree(pairs: &mut std::vec::IntoIter<(Value, Value)>, n: usize) -> Tree {
        if n == 0 {
            return None;
        }
        let left = tree(pairs, n / 2);
        let (key, value) = pairs.next().expect("as many keys as were counted");
        let right = tree(pairs, n - n / 2 - 1);
        let mut node = Node { key, value, left, right, height: 0, count: 0 };
        node.measure();
        Some(Rc::new(node))
    }
    let n = pairs.len();
    Ok(tree(&mut pairs.into_iter(), n))
}

/// What a key stands for in a map, if the map has it.
fn lookup<'a>(tree: &'a Tree, key: &Value) -> Option<&'a Value> {
    let mut tree = tree;
    while let Some(node) = tree {
        match order(key, &node.key) {
            Ordering::Less => tree = &node.left,
            Ordering::Greater => tree = &node.right,
            Ordering::Equal => return Some(&node.value),
        }
    }
    None
}

/// The node of the key that has `before` keys before it in order, if the
/// map has that many and one more.
fn nth(tree: &Tree, before: usize) -> Option<&Node> {
    let (mut tree, mut before) = (tree, before);
    while let Some(node) = tree {
        let left = count(&node.left);
        match before.cmp(&left) {
            Ordering::Less => tree = &node.left,
            Ordering::Equal => return Some(node),
            Ordering::Greater => {
                before -= left + 1;
                tree = &node.right;
            }
        }
    }
    None
}

/// Makes `tree` a tree in which the key stands for the value and all else
/// is as it was.  A node that another map shares is copied before it is
/// changed (`Rc::make_mut`), so only this tree is another one afterwards.
/// (The tree is as deep as the count of its keys has binary digits, half as
/// much again at most, so this is not deep.)
fn insert(tree: &mut Tree, key: Value, value: Value) {
    let Some(shared) = tree else {
        *tree = Some(Rc::new(Node { key, value, left: None, right: None, height: 1, count: 1 }));
        return;
    };
    let side = order(&key, &shared.key);
    let node = Rc::make_mut(shared);
    match side {
        Ordering::Less => insert(&mut node.left, key, value),
        Ordering::Greater => insert(&mut node.right, key, value),
        Ordering::Equal => {
            node.value = value;
            return;
        }
    }
    node.measure();
    // one side may be two higher than the other now
    let (left, right) = (height(&node.left), height(&node.right));
    if left > right + 1 {
        if node.left.as_ref().map_or(false, |l| height(&l.left) < height(&l.right)) {
            rotate(&mut node.left, false);
        }
        rotate(tree, true);
    } else if right > left + 1 {
        if node.right.as_ref().map_or(false, |r| height(&r.right) < height(&r.left)) {
            rotate(&mut node.right, true);
        }
        rotate(tree, false);
    }
}

/// Puts the node on the left of the top one in its place and the top one on
/// the right of it, or the other way round: the keys stay in order, and the
/// side that was higher is one lower.
fn rotate(tree: &mut Tree, rightwards: bool) {
    let Some(mut top) = tree.take() else { return };
    let node = Rc::make_mut(&mut top);
    let under = if rightwards { node.left.take() } else { node.right.take() };
    let Some(mut under) = under else {
        *tree = Some(top);
        return;
    };
    let new = Rc::make_mut(&mut under);
    if rightwards {
        node.left = new.right.take();
        node.measure();
        new.right = Some(top);
    } else {
        node.right = new.left.take();
        node.measure();
        new.left = Some(top);
    }
    new.measure();
    *tree = Some(under);
}

/// The keys of a map in order, each followed by what it stands for.
fn pairs(tree: &Tree) -> Vec<&Value> {
    let mut out = Vec::with_capacity(2 * count(tree));
    // the nodes whose key and right side are still to come
    let mut above: Vec<&Node> = Vec::new();
    let mut tree = tree;
    loop {
        while let Some(node) = tree {
            above.push(node);
            tree = &node.left;
        }
        let Some(node) = above.pop() else { break };
        out.push(&node.key);
        out.push(&node.value);
        tree = &node.right;
    }
    out
}

// Environments form chains as long as closures are nested, values of
// declared types hold each other as deep as the program builds them (a list
// is as deep as it is long), tuples, vectors and maps likewise (a map by
// way of the nodes of its tree), a cursor holds what it goes through, and
// each can hold the others.  So what is no longer reachable is taken apart
// from a work list and not by recursion.

/// Something that nothing may refer to any more.
enum Garbage {
    Env(Rc<Env>),
    Data(Rc<Data>),
    Group(Rc<Group>),
    Node(Rc<Node>),
    Cursor(Rc<Cursor>),
}

/// Moves what `value` holds to the work list, if freeing it here would free
/// more in turn.
fn detach(value: &mut Value, work: &mut Vec<Garbage>) {
    let last = match value {
        Value::Clos(_, env) => Rc::strong_count(env) == 1,
        Value::Data(data) => Rc::strong_count(data) == 1 && !data.fields.is_empty(),
        Value::Group(group) => Rc::strong_count(group) == 1 && !group.items.is_empty(),
        Value::Map(Some(node)) => Rc::strong_count(node) == 1,
        Value::Cursor(cursor) => Rc::strong_count(cursor) == 1,
        _ => false,
    };
    if last {
        match std::mem::replace(value, Value::None) {
            Value::Clos(_, env) => work.push(Garbage::Env(env)),
            Value::Data(data) => work.push(Garbage::Data(data)),
            Value::Group(group) => work.push(Garbage::Group(group)),
            Value::Map(Some(node)) => work.push(Garbage::Node(node)),
            Value::Cursor(cursor) => work.push(Garbage::Cursor(cursor)),
            _ => {}
        }
    }
}

fn detach_node(node: &mut Node, work: &mut Vec<Garbage>) {
    detach(&mut node.key, work);
    detach(&mut node.value, work);
    for side in [&mut node.left, &mut node.right] {
        if side.as_ref().map_or(false, |under| Rc::strong_count(under) == 1) {
            work.extend(side.take().map(Garbage::Node));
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
            Garbage::Node(node) => {
                if let Ok(mut node) = Rc::try_unwrap(node) {
                    detach_node(&mut node, &mut work);
                }
            }
            Garbage::Cursor(cursor) => {
                if let Ok(mut cursor) = Rc::try_unwrap(cursor) {
                    detach(&mut cursor.over, &mut work);
                }
            }
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        let mut work = Vec::new();
        detach_node(self, &mut work);
        dismantle(work);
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

// (The layout is fixed, three words of which the first says what the value
// is, because compiled code has values of its own: see `rt`.  One that is
// all zeros is `None`, and a number is 1 and then the number.)
#[derive(Clone)]
#[repr(C, u64)]
pub enum Value {
    /// what a register or variable holds before anything is stored in it
    None = 0,
    Int(i64) = 1,
    Str(Rc<Text>),
    /// a quotation, by its index in the program
    Quot(usize),
    /// a quotation and its access link
    Clos(usize, Rc<Env>),
    /// a value of a declared type
    Data(Rc<Data>),
    /// a tuple or a vector
    Group(Rc<Group>),
    /// a map
    Map(Tree),
    /// a place in a vector or a map
    Cursor(Rc<Cursor>),
    /// a `u64`.  (An integer of any other type is an `Int`: these two are
    /// after the rest so that what compiled code knows of the first values
    /// stays as it is.)
    Nat(u64),
    /// an `f64`, or an `f32` as the `f64` that it is
    Float(f64),
    /// a pointer: an address of C's
    Ptr(usize),
}

/// A number with a fraction as the machine shows it: with the fewest
/// digits that count of which `%g` makes a text that reads back as the same
/// number, and `.0` after one that would look like an integer: `1.5`,
/// `2.0`, `1e+300`, `inf`, `nan`.  (So the compiler in Parles, which has
/// formats and nothing else to write a number with, shows the same.)
pub fn shortest(x: f64) -> String {
    if x.is_nan() {
        return "nan".to_string();
    }
    let mut text = String::new();
    for digits in 1..=17 {
        text = format::precise(x, digits);
        if text.parse::<f64>() == Ok(x) {
            break;
        }
    }
    if text.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        text.push_str(".0");
    }
    text
}

/// Values print as Python prints them, which is the format of the tests'
/// expected output.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::None => write!(f, "None"),
            Value::Int(n) => write!(f, "{}", n),
            Value::Nat(n) => write!(f, "{}", n),
            Value::Float(x) => write!(f, "{}", shortest(*x)),
            Value::Ptr(0) => write!(f, "<null>"),
            Value::Ptr(at) => write!(f, "<ptr {:#x}>", at),
            Value::Str(s) => write!(f, "{}", &***s),
            Value::Quot(_) => write!(f, "<quotation>"),
            Value::Clos(..) => write!(f, "<closure>"),
            Value::Data(_) | Value::Group(_) | Value::Map(_) | Value::Cursor(_) => {
                write!(f, "{}", shown(self))
            }
        }
    }
}

/// A value as the final stack shows it: a string quoted, and a value of a
/// declared type as its constructor followed by its fields, in brackets if
/// it has any: `(cons 1 (cons 2 nil))`.  A tuple, a vector and a map are
/// shown as they are written, `#(1 'a')`, `#[1 2 3]`, `#{'a' 1 'b' 2}`, a
/// map in the order of its keys.  A cursor is shown as how many items it
/// has gone past and what it goes through: `<cursor 1 #[1 2 3]>`.  (Without
/// recursion: a value can be as deep
/// as the program made it.)
fn shown(value: &Value) -> String {
    enum Piece<'a> {
        Value(&'a Value),
        Text(&'static str),
        Count(usize),
    }
    let mut out = String::new();
    let mut work = vec![Piece::Value(value)];
    while let Some(piece) = work.pop() {
        match piece {
            Piece::Text(text) => out.push_str(text),
            Piece::Count(n) => out.push_str(&n.to_string()),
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
            Piece::Value(Value::Map(tree)) => {
                out.push_str(Shape::Map.open());
                work.push(Piece::Text(Shape::Map.close()));
                for (i, item) in pairs(tree).into_iter().enumerate().rev() {
                    work.push(Piece::Value(item));
                    if i > 0 {
                        work.push(Piece::Text(" "));
                    }
                }
            }
            Piece::Value(Value::Cursor(cursor)) => {
                out.push_str("<cursor ");
                work.push(Piece::Text(">"));
                work.push(Piece::Value(&cursor.over));
                work.push(Piece::Text(" "));
                work.push(Piece::Count(cursor.at));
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
    /// `made` is how many environments have been made so far.
    fn new(
        prog: &[Quotation],
        quot: usize,
        penv: Rc<Env>,
        r_ip: usize,
        made: &mut u64,
    ) -> Result<Frame, String> {
        let q = prog.get(quot).ok_or_else(|| format!("no quotation {}", quot))?;
        // insert an extra display link if this quotation creates captured
        // variables
        let env = if q.vsize == 0 {
            penv
        } else {
            let global = Some(penv.global.clone().unwrap_or_else(|| penv.clone()));
            let depth = penv.depth + 1;
            *made += 1;
            Rc::new(Env::new(Some(penv), global, depth, *made, nones(q.vsize)))
        };
        Ok(Frame { quot, env, rfile: nones(q.rsize), r_ip })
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

fn getv(arg: &Arg, frame: &Frame, objects: &[Value]) -> Result<Value, String> {
    Ok(match arg {
        Arg::Image(n) => objects.get(*n).ok_or_else(|| format!("no object @{}", n))?.clone(),
        Arg::Unused => Value::None,
        Arg::Const(Lit::Num(n)) => Value::Int(*n),
        Arg::Const(Lit::Nat(n)) => Value::Nat(*n),
        Arg::Const(Lit::Float(bits)) => Value::Float(f64::from_bits(*bits)),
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
        v => Err(format!("expected a vector or a tuple, found {}", v)),
    }
}

fn map(v: &Value) -> Result<&Tree, String> {
    match v {
        Value::Map(tree) => Ok(tree),
        Value::Group(group) => Err(format!(
            "expected a map, found a {}",
            if group.shape == Shape::Tuple { "tuple" } else { "vector" }
        )),
        v => Err(format!("expected a map, found {}", v)),
    }
}

fn cursor(v: &Value) -> Result<&Cursor, String> {
    match v {
        Value::Cursor(cursor) => Ok(cursor),
        v => Err(format!("expected a cursor, found {}", v)),
    }
}

fn text(v: &Value) -> Result<&Text, String> {
    match v {
        Value::Str(text) => Ok(text),
        v => Err(format!("expected a string, found {}", v)),
    }
}

/// Are two values of one type equal?  Numbers, booleans and strings are if
/// they are the same (numbers with a fraction as IEEE 754 has it: 0.0 and
/// -0.0 are equal, and a NaN is equal to nothing); values of a declared type if they were made by the
/// same constructor from equal fields; functions only if they are one and
/// the same closure; cursors if they are as far through equal vectors or
/// equal maps.  (Without recursion: a value can be as deep as the
/// program made it.)
fn equal(a: &Value, b: &Value) -> bool {
    let mut work = vec![(a, b)];
    while let Some(pair) = work.pop() {
        let same = match pair {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Nat(a), Value::Nat(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Ptr(a), Value::Ptr(b)) => a == b,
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
                    work.extend(a.items.iter().zip(&b.items));
                    true
                } else {
                    false
                }
            }
            (Value::Map(a), Value::Map(b)) => {
                if same_tree(a, b) {
                    true
                } else if count(a) == count(b) {
                    // key by key in order: the trees may differ in shape
                    work.extend(pairs(a).into_iter().zip(pairs(b)));
                    true
                } else {
                    false
                }
            }
            (Value::Cursor(a), Value::Cursor(b)) => {
                if Rc::ptr_eq(a, b) {
                    true
                } else if a.at == b.at {
                    // (a cursor of a vector and one of a map can have the
                    // same type: they are not equal)
                    work.push((&a.over, &b.over));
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

/// Are two maps one and the same tree?
fn same_tree(a: &Tree, b: &Tree) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// The order of two values of one type, which is the order of the keys of a
/// map.  Two values are `Equal` here exactly if `equal` says they are, but
/// for numbers with a fraction, which are here in the total order of IEEE
/// 754: -0.0 is before 0.0, and a NaN is equal to itself and after (or,
/// with its sign set, before) every number.
///
/// Numbers are in their own order (so false is before true), strings in the
/// order of their characters' code points, values of a declared type in the
/// order of their constructors in the declaration and then of their fields,
/// the first field first; tuples, vectors and maps are in the order of their
/// lengths and then of their items, cursors in the order of how far through
/// they are and then of what they go through, a vector before a map.
/// Functions are in the order of their quotations and then of the numbers
/// of their environments, which is the order they were made in.  (Without recursion: a value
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
            Value::Map(_) => 7,
            Value::Cursor(_) => 8,
            Value::Nat(_) => 9,
            Value::Float(_) => 10,
            Value::Ptr(_) => 11,
        }
    }
    // (the keys of most maps)
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => return a.cmp(b),
        (Value::Str(a), Value::Str(b)) => return a.text.cmp(&b.text),
        _ => {}
    }
    // the pairs still to compare, the next one last
    let mut work = vec![(a, b)];
    while let Some(pair) = work.pop() {
        let found = match pair {
            (Value::Int(a), Value::Int(b)) => a.cmp(b),
            (Value::Nat(a), Value::Nat(b)) => a.cmp(b),
            (Value::Float(a), Value::Float(b)) => a.total_cmp(b),
            (Value::Ptr(a), Value::Ptr(b)) => a.cmp(b),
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
            (Value::Map(a), Value::Map(b)) => {
                if same_tree(a, b) {
                    Ordering::Equal
                } else {
                    let first = count(a).cmp(&count(b));
                    if first == Ordering::Equal {
                        work.extend(pairs(a).into_iter().zip(pairs(b)).rev());
                    }
                    first
                }
            }
            (Value::Cursor(a), Value::Cursor(b)) => {
                if Rc::ptr_eq(a, b) {
                    Ordering::Equal
                } else {
                    let first = a.at.cmp(&b.at);
                    if first == Ordering::Equal {
                        work.push((&a.over, &b.over));
                    }
                    first
                }
            }
            (Value::Clos(a, aenv), Value::Clos(b, benv)) => {
                (a, aenv.id).cmp(&(b, benv.id))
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

/// What was kept of what a program printed, as a string.
fn text_of(kept: Vec<u8>) -> String {
    // (what is printed is strings and numbers, which are text)
    String::from_utf8(kept).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// The instruction `native`: the file, the code, the name of the code, how
/// fast, and whether to link.  The string that it answers is empty if the
/// file was made, or says why it was not.
fn native(file: &Value, code: &Value, name: &Value, level: &Value, linked: &Value) -> Result<Value, String> {
    let level = match int(level)? {
        level @ 0..=3 => level as u8,
        level => return Err(format!("native: {} is not how fast a program can be made: 0 to 3", level)),
    };
    let file = text(file)?.to_string();
    let made = crate::native::make(text(code)?, level, text(name)?, std::path::Path::new(&file), int(linked)? != 0);
    Ok(Value::Str(Text::new(made.err().unwrap_or_default())))
}

/// The number as one of the type that the machine knows by `code`
/// (`types::code_of`), or what stops the program.
///
/// After arithmetic on a type narrower than the machine's own, the result
/// has to be a number of the type: an integer that is not is an overflow,
/// and a number with a fraction is rounded to the nearest `f32`.
///
/// A number `converted` to a type is of any type before: an integer that
/// the type does not have stops the program, as does a number with a
/// fraction whose whole part (the fraction is cut off) it does not have, or
/// that is no number at all; an integer becomes the nearest number with a
/// fraction.  Two more codes are for the bits of an `f64` (`types::BITS`,
/// `types::UNBITS`).
fn fit(v: &Value, code: i64, converted: bool) -> Result<Value, String> {
    use crate::types::{coded, range_of, ADDRESS, AT_ADDRESS, BITS, UNBITS};
    match (code, v) {
        (BITS, Value::Float(x)) => return Ok(Value::Nat(x.to_bits())),
        (UNBITS, Value::Nat(n)) => return Ok(Value::Float(f64::from_bits(*n))),
        (ADDRESS, Value::Ptr(at)) => return Ok(Value::Nat(*at as u64)),
        (AT_ADDRESS, Value::Nat(n)) => return Ok(Value::Ptr(*n as usize)),
        _ => {}
    }
    let ty = coded(code).ok_or_else(|| format!("no number type {}", code))?;
    let Some((least, most)) = range_of(ty) else {
        let single = ty == "f32";
        return Ok(Value::Float(match v {
            Value::Int(n) if single => *n as f32 as f64,
            Value::Int(n) => *n as f64,
            Value::Nat(n) if single => *n as f32 as f64,
            Value::Nat(n) => *n as f64,
            Value::Float(x) if single => *x as f32 as f64,
            Value::Float(x) => *x,
            v => return Err(format!("expected a number, found {}", v)),
        }));
    };
    let (n, shown) = match v {
        Value::Int(n) => (Some(*n as i128), n.to_string()),
        Value::Nat(n) => (Some(*n as i128), n.to_string()),
        // (every whole number of a type is far inside what the cast can
        // say, which is the nearest that it has)
        Value::Float(x) => ((!x.is_nan()).then_some(x.trunc() as i128), format::general(*x)),
        v => return Err(format!("expected a number, found {}", v)),
    };
    match n {
        Some(n) if (least..=most).contains(&n) => Ok(if ty == "u64" { Value::Nat(n as u64) } else { Value::Int(n as i64) }),
        _ if converted => Err(format!("{}: {} is not one ({} to {})", ty, shown, least, most)),
        _ => Err("integer overflow".to_string()),
    }
}

/// The arithmetic of two numbers of one type.  Integers that overflow stop
/// the program, as does division by zero; numbers with a fraction do as
/// IEEE 754 says and never do.  Division of integers rounds towards
/// negative infinity, and the remainder that goes with it has the sign of
/// the divisor; the remainder of numbers with a fraction has it too.
fn arith(op: Op, a: &Value, b: &Value) -> Result<Value, String> {
    const OVER: &str = "integer overflow";
    Ok(match (a, b) {
        (Value::Int(a), Value::Int(b)) => Value::Int(match op {
            Op::Add => a.checked_add(*b).ok_or(OVER)?,
            Op::Sub => a.checked_sub(*b).ok_or(OVER)?,
            Op::Mul => a.checked_mul(*b).ok_or(OVER)?,
            Op::Div => divmod(*a, *b)?.0,
            _ => divmod(*a, *b)?.1,
        }),
        (Value::Nat(a), Value::Nat(b)) => Value::Nat(match op {
            Op::Add => a.checked_add(*b).ok_or(OVER)?,
            Op::Sub => a.checked_sub(*b).ok_or(OVER)?,
            Op::Mul => a.checked_mul(*b).ok_or(OVER)?,
            Op::Div => a.checked_div(*b).ok_or("division by zero")?,
            _ => a.checked_rem(*b).ok_or("division by zero")?,
        }),
        (Value::Float(a), Value::Float(b)) => Value::Float(match op {
            Op::Add => a + b,
            Op::Sub => a - b,
            Op::Mul => a * b,
            Op::Div => a / b,
            _ => {
                let r = a % b;
                if r != 0.0 && (r < 0.0) != (*b < 0.0) {
                    r + b
                } else {
                    r
                }
            }
        }),
        (Value::Int(_) | Value::Nat(_) | Value::Float(_), v) | (v, _) => {
            return Err(format!("expected a number, found {}", v))
        }
    })
}

/// Is the first of two numbers of one type less than the second?
fn less(a: &Value, b: &Value) -> Result<bool, String> {
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => Ok(a < b),
        (Value::Nat(a), Value::Nat(b)) => Ok(a < b),
        (Value::Float(a), Value::Float(b)) => Ok(a < b),
        (Value::Int(_) | Value::Nat(_) | Value::Float(_), v) | (v, _) => {
            Err(format!("expected a number, found {}", v))
        }
    }
}

/// The quotient and the remainder of two integers of one type.
fn quotient(a: &Value, b: &Value) -> Result<(Value, Value), String> {
    match (a, b) {
        (Value::Nat(_), Value::Nat(_)) => Ok((arith(Op::Div, a, b)?, arith(Op::Mod, a, b)?)),
        _ => {
            let (q, r) = divmod(int(a)?, int(b)?)?;
            Ok((Value::Int(q), Value::Int(r)))
        }
    }
}

/// The number that a string is, if it is one as numbers with a fraction
/// are written (and `inf`, `infinity` and `nan`, in letters of either
/// case): what `str-f64` leaves under whether it was one.
fn float_of(text: &str) -> (Value, Value) {
    let plain = !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'));
    match text.parse::<f64>() {
        Ok(x) if plain => (Value::Float(x), truth(true)),
        _ => (Value::Float(0.0), truth(false)),
    }
}

/// The text that a directive of a format makes of a value.
fn formatted(spec: &format::Spec, value: Value) -> Result<String, String> {
    match (value, spec.arg()) {
        (Value::Int(n), ArgType::Num) => spec.num(n),
        (Value::Nat(n), ArgType::Num) => spec.nat(n),
        (Value::Float(x), ArgType::Float) => Ok(spec.float(x)),
        (Value::Str(s), ArgType::Str) => Ok(spec.text(&s)),
        (v, ArgType::Num) => Err(format!("expected a number to format, found {}", v)),
        (v, ArgType::Float) => Err(format!("expected a number with a fraction to format, found {}", v)),
        (v, ArgType::Str) => Err(format!("expected a string to format, found {}", v)),
    }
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
    /// what the program's initialisation made, if the compiler ran it
    pub image: Image,
    /// the C functions that it calls and the libraries that it names
    pub foreign: crate::foreign::Table,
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

// A compiled program and a compiled fragment are run differently (see
// `compiler::compile` and `compiler::compile_fragment`).
//
// A program is given its arguments.  Until its `args` instruction, which is
// where the call of `main` begins, it is being initialised, and the machine
// stops it if it prints or reads.  It ends with an exit status: the number
// that `main` left, or 0 if there was no `main` to call.
//
// The compiler runs a program up to that instruction (`initialise`) and
// writes what was made on the way, so the program that the machine is given
// to run begins there, with its values (`Program::image`).
//
// A fragment has no arguments, may print and read wherever it likes, and
// ends with the stack it leaves.

/// Runs a fragment that declares no types, with no input.  What it prints
/// goes to `out`.  Returns the final stack, top first.
pub fn run<W: Write>(prog: &[Quotation], entry: usize, out: &mut W) -> Result<Vec<Value>, String> {
    let image = Image::default();
    let none = crate::foreign::Table::default();
    execute(prog, entry, &[], image, &none, &mut std::io::empty(), out, &mut false, Mode::Fragment)
        .map(End::stack)
}

/// Runs a fragment with no input.  What it prints goes to `out`.  Returns
/// the final stack, top first.
pub fn run_program<W: Write>(program: &Program, out: &mut W) -> Result<Vec<Value>, String> {
    let (quots, ctors) = (&program.quots, &program.ctors);
    let mut failed = false;
    let image = program.image.clone();
    execute(quots, program.entry, ctors, image, &program.foreign, &mut std::io::empty(), out, &mut failed, Mode::Fragment)
        .map(End::stack)
}

/// Runs a program with the arguments `args`, the first of which is by
/// custom the name of the program.  What it reads comes from `input` and
/// what it prints goes to `out`.  Returns its exit status.
pub fn run_main<R: Read, W: Write>(
    program: &Program,
    args: &[String],
    input: &mut R,
    out: &mut W,
) -> Result<i64, Stop> {
    let mut failed = false;
    let (quots, ctors) = (&program.quots, &program.ctors);
    execute(quots, program.entry, ctors, program.image.clone(), &program.foreign, input, out, &mut failed, Mode::Main(args))
        .map(|end| match end {
            End::Exit(status) => status,
            _ => 0,
        })
        .map_err(|message| if failed { Stop::Failed(message) } else { Stop::Fault(message) })
}

/// Runs a program as `run_main` does, once: the values it starts with are
/// taken out of it, so that there is one of each and not two while it runs.
pub fn run_main_once<R: Read, W: Write>(
    mut program: Program,
    args: &[String],
    input: &mut R,
    out: &mut W,
) -> Result<i64, Stop> {
    let mut failed = false;
    let image = std::mem::take(&mut program.image);
    let (quots, ctors) = (&program.quots, &program.ctors);
    execute(quots, program.entry, ctors, image, &program.foreign, input, out, &mut failed, Mode::Main(args))
        .map(|end| match end {
            End::Exit(status) => status,
            _ => 0,
        })
        .map_err(|message| if failed { Stop::Failed(message) } else { Stop::Fault(message) })
}

/// Runs the initialisation of a program: everything up to the call of its
/// `main`.  Returns what the initialisation made, as far as `main` can
/// reach it, and the number of the object that is `main`; or nothing, if
/// the program came to its end without a `main` to call.
///
/// Nothing is printed or read: a program that tries to is stopped, as it is
/// by anything else that would stop it when run.
pub fn initialise(
    prog: &[Quotation],
    entry: usize,
    ctors: &[CtorDef],
) -> Result<Option<(Image, usize)>, Stop> {
    let mut failed = false;
    let image = Image::default();
    let (input, out) = (&mut std::io::empty(), &mut std::io::sink());
    let none = crate::foreign::Table::default();
    execute(prog, entry, ctors, image, &none, input, out, &mut failed, Mode::Initialise)
        .map(|end| match end {
            End::Main(image, main) => Some((image, main)),
            _ => None,
        })
        .map_err(|message| if failed { Stop::Failed(message) } else { Stop::Fault(message) })
}

/// Why a run ended without a final stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The program ran `fail`; this is its message.
    Failed(String),
    /// The machine could not go on.
    Fault(String),
}

/// Runs a fragment.  What it reads comes from `input` and what it prints
/// goes to `out`.  Returns the final stack, top first.
pub fn run_with<R: Read, W: Write>(
    program: &Program,
    input: &mut R,
    out: &mut W,
) -> Result<Vec<Value>, Stop> {
    let mut failed = false;
    let (quots, ctors) = (&program.quots, &program.ctors);
    execute(quots, program.entry, ctors, program.image.clone(), &program.foreign, input, out, &mut failed, Mode::Fragment)
        .map(End::stack)
        .map_err(|message| if failed { Stop::Failed(message) } else { Stop::Fault(message) })
}

/// What is being run.
#[derive(Clone, Copy)]
enum Mode<'a> {
    /// a fragment: it may print and read, and ends with the stack it leaves
    Fragment,
    /// a program, with its arguments
    Main(&'a [String]),
    /// the initialisation of a program, by the compiler: the run ends where
    /// `main` would be called
    Initialise,
}

/// How a run ended.
enum End {
    /// at the end of the code: the stack that is left, top first
    Stack(Vec<Value>),
    /// at `exit`: the status
    Exit(i64),
    /// at the call of `main`, the initialisation being what was run: what
    /// it made and the number of the object that is `main`
    Main(Image, usize),
}

impl End {
    fn stack(self) -> Vec<Value> {
        match self {
            End::Stack(stack) => stack,
            _ => Vec::new(),
        }
    }
}

/// What the machine says when a program prints or reads before its `main`
/// has been called.
fn initialising(what: &str, mode: Mode) -> String {
    match mode {
        // (the compiler says what kind of error it is)
        Mode::Initialise => format!("only main, and what it calls, can {}", what),
        _ => format!("{} during initialisation: only main, and what it calls, can {}", what, what),
    }
}

/// Runs a program, a fragment or the initialisation of a program.
///
/// `failed` is set if the error returned is the message of the program's
/// own `fail`.
fn execute<W: Write>(
    prog: &[Quotation],
    entry: usize,
    ctors: &[CtorDef],
    image: Image,
    foreign: &crate::foreign::Table,
    input: &mut dyn Read,
    out: &mut W,
    failed: &mut bool,
    mode: Mode,
) -> Result<End, String> {
    let ctors: Vec<Rc<CtorDef>> = ctors.iter().cloned().map(Rc::new).collect();
    let ends: Vec<Vec<bool>> = prog.iter().map(|q| endings(&q.instrs)).collect();
    // set up the global environment
    let genv = Rc::new(Env::new(None, None, 0, 0, (0..prog.len()).map(Value::Quot).collect()));
    // the values that the program starts with, and how many environments
    // have been made
    let (objects, made) = restore(image, prog.len(), &ctors, &genv)?;
    let mut shared = Shared {
        prog,
        ends,
        ctors,
        objects,
        foreign,
        mode,
        made,
        c: ffi::State::default(),
        init: !matches!(mode, Mode::Fragment),
        kept: None,
        formats: HashMap::new(),
        input,
        out,
        failed,
        stopped: None,
    };
    // start up the main function
    let frames = vec![Frame::new(prog, entry, genv, 0, &mut shared.made)?];
    unsafe { run_calls(&mut shared, frames, Vec::new()) }
}

/// What a run of the machine has in common with the runs inside it: a
/// function of the program that a C function calls is run by a run of its
/// own (`reenter`), with its own calls under way and its own stack, on the
/// same program, with the same output, the same count of environments.
struct Shared<'a, W: Write> {
    prog: &'a [Quotation],
    ends: Vec<Vec<bool>>,
    ctors: Vec<Rc<CtorDef>>,
    /// the values that the program starts with
    objects: Vec<Value>,
    foreign: &'a crate::foreign::Table,
    mode: Mode<'a>,
    /// how many environments have been made
    made: u64,
    /// the C side of the program
    c: ffi::State,
    /// a program is being initialised until it comes to its `args`
    init: bool,
    /// what the program has printed since it said `capture`
    kept: Option<Vec<u8>>,
    /// the format strings met so far, parsed, by quotation and instruction
    formats: HashMap<(usize, usize), Vec<Piece>>,
    input: &'a mut dyn Read,
    out: &'a mut W,
    failed: &'a mut bool,
    /// what stopped a function of the program that C called: the program
    /// is stopped with it when C returns to the machine
    stopped: Option<String>,
}

/// A function of the program that C calls (`ffi::Runner`): the machine
/// that made the call of the C function runs it, with the arguments as its
/// stack, and what it leaves on top is what C is given.  If it stops the
/// program, that is kept until C returns, and nothing more is run for C.
unsafe fn reenter<W: Write>(with: *mut (), closure: &Value, args: Vec<Value>, gives: bool) -> Option<Value> {
    let shared = with as *mut Shared<W>;
    if (*shared).stopped.is_some() {
        return None;
    }
    let Value::Clos(quot, env) = closure else { return None };
    let ended = match Frame::new((*shared).prog, *quot, env.clone(), 0, &mut (*shared).made) {
        Ok(frame) => run_calls(shared, vec![frame], args),
        Err(message) => Err(message),
    };
    match ended {
        // (the stack that is left, top first)
        Ok(End::Stack(stack)) if gives => stack.into_iter().next(),
        Ok(_) => None,
        Err(message) => {
            (*shared).stopped = Some(message);
            None
        }
    }
}

unsafe fn stopped<W: Write>(with: *mut (), message: String) {
    let shared = with as *mut Shared<W>;
    (*shared).stopped.get_or_insert(message);
}

/// Runs the calls `frames`, the innermost last, on the stack `stack`,
/// until the first of them returns.
///
/// # Safety
/// `shared` is what `execute` made, and nothing else is using it.  (It is a
/// pointer and no reference because a run inside this one uses it while
/// this one waits for a C function: see `Op::Ccall`.)
unsafe fn run_calls<W: Write>(shared: *mut Shared<W>, mut frames: Vec<Frame>, mut stack: Vec<Value>) -> Result<End, String> {
    let mut ip: usize = 0;
    // how high the stack was at the start of each literal under way
    let mut marks: Vec<usize> = Vec::new();
    let (prog, mode, foreign) = ((*shared).prog, (*shared).mode, (*shared).foreign);

    while let Some(frame) = frames.last_mut() {
        // (found again at each instruction, and not kept over a call of a
        // C function)
        let Shared { ends, ctors, objects, made, c, init: initialising_now, kept, formats, input, out, failed, .. } =
            &mut *shared;
        let init = *initialising_now;
        let instrs = &prog[frame.quot].instrs;
        // implicit return
        if ip >= instrs.len() {
            ip = frame.r_ip;
            frames.pop();
            continue;
        }

        // decode
        let Instr { dest, op, arg1, arg2 } = &instrs[ip];
        let v1 = getv(arg1, frame, &objects)?;
        let v2 = getv(arg2, frame, &objects)?;

        // execute
        ip += 1;
        let output = match op {
            Op::Mov => v1,
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Mod => arith(*op, &v1, &v2)?,
            Op::Lt => truth(less(&v1, &v2)?),
            Op::Gt => truth(less(&v2, &v1)?),
            Op::Flt => {
                let (number, found) = float_of(text(&v1)?);
                stack.push(number);
                stack.push(found);
                Value::None
            }
            Op::Eq => truth(equal(&v1, &v2)),
            Op::Read => {
                if init {
                    return Err(initialising("read", mode));
                }
                let mut bytes = Vec::new();
                input.read_to_end(&mut bytes).map_err(|e| format!("cannot read the input: {}", e))?;
                Value::Str(Text::new(String::from_utf8(bytes).map_err(|_| "the input is not UTF-8")?))
            }
            Op::File => {
                if init {
                    return Err(initialising("read-file", mode));
                }
                let name = text(&v1)?.to_string();
                match std::fs::read(&name).map(String::from_utf8) {
                    Ok(Ok(contents)) => Value::Str(Text::new(contents)),
                    Ok(Err(_)) => return Err(format!("read-file: the file {} is not UTF-8", name)),
                    Err(_) => return Err(format!("read-file: the file {} cannot be read", name)),
                }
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
                **failed = true;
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
                        Piece::Arg(spec) => {
                            text.push_str(&formatted(spec, stack.pop().ok_or("stack underflow")?)?)
                        }
                    }
                }
                Value::Str(Text::new(text))
            }
            Op::Dmod => {
                let (q, r) = quotient(&v1, &v2)?;
                stack.push(r);
                stack.push(q);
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
                if init {
                    return Err(initialising("print", mode));
                }
                if c.called {
                    // (what C printed before this comes before it)
                    c.called = false;
                    ffi::flush_c();
                }
                match kept {
                    Some(kept) => writeln!(kept, "{}", v1),
                    None => writeln!(out, "{}", v1),
                }
                .map_err(|e| e.to_string())?;
                Value::None
            }
            Op::Ccall => {
                if init {
                    return Err(initialising("call C functions", mode));
                }
                let at = usize::try_from(int(&v1)?).map_err(|_| "no such C function")?;
                let count = foreign.funcs.get(at).map_or(0, |func| func.args.len());
                if stack.len() < count {
                    return Err("stack underflow".to_string());
                }
                // (the top of the stack is C's first parameter)
                let mut args = stack.split_off(stack.len() - count);
                args.reverse();
                // (what the program printed before this comes before what C prints)
                out.flush().map_err(|e| e.to_string())?;
                let call = c.prepare(foreign, at, &args)?;
                // C may call a function of the program, which this machine
                // then runs (`reenter`): nothing of what the runs share is
                // held on to while C runs
                let before = ffi::runner(Some(ffi::Runner { with: shared as *mut (), run: reenter::<W>, stop: stopped::<W> }));
                let given = ffi::make(&foreign.funcs[at], &call);
                ffi::runner(before);
                let shared = &mut *shared;
                if let Some(message) = shared.stopped.take() {
                    return Err(message);
                }
                stack.extend(shared.c.finish(foreign, at, call, given?)?);
                Value::None
            }
            Op::Errno => Value::Int(c.errno as i64),
            Op::Keep => {
                if init {
                    return Err(initialising("capture", mode));
                }
                kept.get_or_insert_with(Vec::new);
                Value::None
            }
            Op::Kept => {
                if init {
                    return Err(initialising("captured", mode));
                }
                Value::Str(Text::new(text_of(kept.take().unwrap_or_default())))
            }
            Op::Native => {
                if init {
                    return Err(initialising("native", mode));
                }
                let name = stack.pop().ok_or("stack underflow")?;
                let level = stack.pop().ok_or("stack underflow")?;
                let linked = stack.pop().ok_or("stack underflow")?;
                native(&v1, &v2, &name, &level, &linked)?
            }
            Op::Call => {
                let (quot, penv) = match v1 {
                    Value::Clos(quot, penv) => (quot, penv),
                    // (a variable has no value until it is bound, and a
                    // word with a declared type can be referred to before
                    // that)
                    Value::None => {
                        return Err("a word was called before its definition was reached".to_string())
                    }
                    v => return Err(format!("expected a closure, found {}", v)),
                };
                if ends[frame.quot][ip] {
                    // tail call- don't save the current frame
                    *frame = Frame::new(prog, quot, penv, frame.r_ip, made)?;
                } else {
                    frames.push(Frame::new(prog, quot, penv, ip, made)?);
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
            Op::Key => match lookup(map(&v1)?, &v2) {
                Some(value) => value.clone(),
                None => return Err(format!("get: the map has no key {}", shown(&v2))),
            },
            Op::Has => truth(lookup(map(&v1)?, &v2).is_some()),
            Op::Put => {
                let value = stack.pop().ok_or("stack underflow")?;
                let mut tree = map(&v1)?.clone();
                insert(&mut tree, v2, value);
                Value::Map(tree)
            }
            Op::Size => match &v1 {
                Value::Group(group) => Value::Int(group.items.len() as i64),
                Value::Map(tree) => Value::Int(count(tree) as i64),
                v => return Err(format!("expected a tuple, a vector or a map, found {}", v)),
            },
            Op::Iter => match &v1 {
                Value::Group(group) if group.shape == Shape::Tuple => {
                    return Err("expected a vector or a map, found a tuple".to_string())
                }
                Value::Group(_) | Value::Map(_) => Value::Cursor(Rc::new(Cursor { over: v1, at: 0 })),
                v => return Err(format!("expected a vector or a map, found {}", v)),
            },
            Op::Done => {
                let cursor = cursor(&v1)?;
                truth(cursor.at >= cursor.length())
            }
            Op::Next => {
                let cursor = cursor(&v1)?;
                let (key, value) = match &cursor.over {
                    Value::Group(group) => {
                        (Value::Int(cursor.at as i64), group.items.get(cursor.at).cloned())
                    }
                    Value::Map(tree) => match nth(tree, cursor.at) {
                        Some(node) => (node.key.clone(), Some(node.value.clone())),
                        None => (Value::None, None),
                    },
                    _ => (Value::None, None),
                };
                let value = value.ok_or("next: the cursor is at the end")?;
                let after = Cursor { over: cursor.over.clone(), at: cursor.at + 1 };
                stack.push(Value::Cursor(Rc::new(after)));
                stack.push(value);
                stack.push(key);
                Value::None
            }
            Op::Args => {
                let args = match mode {
                    Mode::Fragment => return Err("args: a fragment has no arguments".to_string()),
                    Mode::Main(args) => args,
                    Mode::Initialise => {
                        // the initialisation is over: what follows is the
                        // call of main
                        let main = match instrs.get(ip) {
                            Some(Instr { op: Op::Call, arg1, .. }) => getv(arg1, frame, &objects)?,
                            _ => return Err("args: no call of main follows".to_string()),
                        };
                        let live = reached(prog, &main)?;
                        let (image, main) = Shot::new(&ctors, live).take(main)?;
                        return Ok(End::Main(image, main));
                    }
                };
                *initialising_now = false;
                stack.push(Value::Int(args.len() as i64));
                let items = args.iter().map(|arg| Value::Str(Text::new(arg.as_str()))).collect();
                stack.push(Value::Group(Rc::new(Group { shape: Shape::Vector, items })));
                Value::None
            }
            Op::Exit => return Ok(End::Exit(int(&v1)?)),
            Op::Fit => fit(&v1, int(&v2)?, false)?,
            Op::To => {
                // (an address is of when the program runs, not of before)
                if init && int(&v2)? >= crate::types::ADDRESS {
                    let word = if int(&v2)? == crate::types::ADDRESS { "address" } else { "pointer" };
                    return Err(initialising(word, mode));
                }
                fit(&v1, int(&v2)?, true)?
            }
            Op::Null => Value::Ptr(0),
            Op::Alloc | Op::Free | Op::Load | Op::Store | Op::Offset | Op::Pstr | Op::Pstrn | Op::Strp if init => {
                let word = match op {
                    Op::Alloc => "alloc",
                    Op::Free => "free",
                    Op::Load => "load",
                    Op::Store => "store",
                    Op::Offset => "offset",
                    Op::Pstr => "ptr-str",
                    Op::Pstrn => "ptr-str-n",
                    _ => "str-ptr",
                };
                return Err(initialising(word, mode));
            }
            Op::Alloc => ffi::alloc(&v1, int(&v2)?)?,
            Op::Free => {
                ffi::release(&v1)?;
                Value::None
            }
            Op::Load => ffi::load(&v1, int(&v2)?)?,
            Op::Store => {
                let value = stack.pop().ok_or("stack underflow")?;
                ffi::store(&v1, int(&v2)?, &value)?;
                Value::None
            }
            Op::Offset => ffi::offset(&v1, &v2)?,
            Op::Pstr => ffi::text(&v1)?,
            Op::Pstrn => ffi::text_of(&v1, &v2)?,
            Op::Strp => ffi::copy(text(&v1)?)?,
            Op::Blen => Value::Int(text(&v1)?.len() as i64),
            Op::Tup | Op::Vec | Op::Map => {
                let at = marks.pop().ok_or("the end of a literal that was not begun")?;
                if at > stack.len() {
                    return Err("stack underflow".to_string());
                }
                // the top of the stack is the first item
                let mut items = stack.split_off(at);
                items.reverse();
                match op {
                    Op::Tup => Value::Group(Rc::new(Group { shape: Shape::Tuple, items })),
                    Op::Vec => Value::Group(Rc::new(Group { shape: Shape::Vector, items })),
                    _ => Value::Map(map_of(items)?),
                }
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
    Ok(End::Stack(stack))
}

// ------------------------------------------------------ initialised values

/// Makes the values of an image, which is used up.  Returns the objects,
/// by number, and the greatest number that an environment has.  `quots`
/// is how many quotations the program has.
fn restore(
    image: Image,
    quots: usize,
    ctors: &[Rc<CtorDef>],
    genv: &Rc<Env>,
) -> Result<(Vec<Value>, u64), String> {
    let mut envs: HashMap<u64, Rc<Env>> = HashMap::new();
    envs.insert(0, genv.clone());
    let mut made = 0;
    for def in &image.envs {
        if def.id <= made {
            return Err(format!("environment {} is not in its place", def.id));
        }
        made = def.id;
        let parent = envs.get(&def.parent).ok_or_else(|| format!("no environment {}", def.parent))?;
        let env = Env::new(Some(parent.clone()), Some(genv.clone()), parent.depth + 1, def.id, Vec::new());
        envs.insert(def.id, Rc::new(env));
    }
    let mut objects: Vec<Value> = Vec::with_capacity(image.objects.len());
    fn value(item: Ref, objects: &[Value]) -> Result<Value, String> {
        Ok(match item {
            Ref::None => Value::None,
            Ref::Num(n) => Value::Int(n),
            Ref::Nat(n) => Value::Nat(n),
            Ref::Float(bits) => Value::Float(f64::from_bits(bits)),
            Ref::Null => Value::Ptr(0),
            Ref::Str(s) => Value::Str(Text::new(s)),
            Ref::Obj(n) => objects.get(n).ok_or_else(|| format!("no object @{} yet", n))?.clone(),
        })
    }
    fn values(items: Vec<Ref>, objects: &[Value]) -> Result<Vec<Value>, String> {
        items.into_iter().map(|item| value(item, objects)).collect()
    }
    for object in image.objects {
        let made = match object {
            Object::Clos(quot, env) => {
                if quot >= quots {
                    return Err(format!("no quotation {}", quot));
                }
                let env = envs.get(&env).ok_or_else(|| format!("no environment {}", env))?;
                Value::Clos(quot, env.clone())
            }
            Object::Data(ctor, fields) => {
                let ctor = ctors.get(ctor).ok_or_else(|| format!("no constructor {}", ctor))?;
                if fields.len() != ctor.fields.len() {
                    return Err(format!("{} has {} fields", ctor.name, ctor.fields.len()));
                }
                Value::Data(Rc::new(Data { ctor: ctor.clone(), fields: values(fields, &objects)? }))
            }
            Object::Tuple(items) => {
                Value::Group(Rc::new(Group { shape: Shape::Tuple, items: values(items, &objects)? }))
            }
            Object::Vector(items) => {
                Value::Group(Rc::new(Group { shape: Shape::Vector, items: values(items, &objects)? }))
            }
            Object::Map(items) => Value::Map(map_of(values(items, &objects)?)?),
            Object::Cursor(at, over) => {
                let over = value(over, &objects)?;
                match &over {
                    Value::Map(_) => {}
                    Value::Group(group) if group.shape == Shape::Vector => {}
                    _ => return Err("a cursor goes through a vector or a map".to_string()),
                }
                Value::Cursor(Rc::new(Cursor { over, at }))
            }
        };
        objects.push(made);
    }
    for def in image.envs {
        envs[&def.id].fill(values(def.vars, &objects)?);
    }
    Ok((objects, made))
}

/// The variables that the code which can still run can refer to, when the
/// initialisation of a program is over and `main` is what will be called:
/// each is the number of its environment and its place there.
///
/// The code that can still run is that of the closures that `main` can
/// reach, `main` being one, and of the closures which that code makes.  A
/// closure is reached through the values of such variables, and through
/// nothing else: a variable that no such code names keeps nothing alive,
/// whatever the environment it is in, and however that is reached.
///
/// The code of a quotation says which variables it refers to by how many
/// links up from the environment it runs in they are.  It runs in the
/// closure's environment, or in a new one linked to that, and the closures
/// it makes are in turn linked to one of those: so where code can run is a
/// known environment and a number of new ones below it (`below`), which
/// are not made yet and whose variables are of no concern here.
fn reached(prog: &[Quotation], main: &Value) -> Result<HashSet<(u64, usize)>, String> {
    let mut live: HashSet<(u64, usize)> = HashSet::new();
    // the values to look through, and the ones that have been (by address)
    let mut values: Vec<Value> = vec![main.clone()];
    let mut met: HashSet<usize> = HashSet::new();
    // the code to look through: a quotation, how many new environments it
    // runs below a known one, and that one; and what has been
    let mut code: Vec<(usize, usize, Rc<Env>)> = Vec::new();
    let mut run: HashSet<(usize, usize, u64)> = HashSet::new();
    // the environment so many links up from where code runs, unless it is
    // one of the new ones: then how many of those are still below it
    fn up(below: usize, env: &Rc<Env>, links: usize) -> Result<(usize, Rc<Env>), String> {
        if links < below {
            Ok((below - links, env.clone()))
        } else {
            Ok((0, ancestor(env, links - below)?.clone()))
        }
    }
    loop {
        if let Some(value) = values.pop() {
            let address = match &value {
                Value::Data(data) => Rc::as_ptr(data) as usize,
                Value::Group(group) => Rc::as_ptr(group) as usize,
                Value::Map(Some(node)) => Rc::as_ptr(node) as usize,
                Value::Cursor(cursor) => Rc::as_ptr(cursor) as usize,
                _ => 0,
            };
            if address != 0 && !met.insert(address) {
                continue;
            }
            match &value {
                Value::Clos(quot, env) => {
                    let q = prog.get(*quot).ok_or_else(|| format!("no quotation {}", quot))?;
                    let below = usize::from(q.vsize != 0);
                    if run.insert((*quot, below, env.id)) {
                        code.push((*quot, below, env.clone()));
                    }
                }
                Value::Data(data) => values.extend(data.fields.iter().cloned()),
                Value::Group(group) => values.extend(group.items.iter().cloned()),
                Value::Map(tree) => values.extend(pairs(tree).into_iter().cloned()),
                Value::Cursor(cursor) => values.push(cursor.over.clone()),
                Value::None | Value::Int(_) | Value::Nat(_) | Value::Float(_) | Value::Ptr(_) | Value::Str(_)
                | Value::Quot(_) => {}
            }
        } else if let Some((quot, below, env)) = code.pop() {
            for instr in &prog[quot].instrs {
                if let (Op::Clos, Arg::Display(_, made)) = (instr.op, &instr.arg1) {
                    // a closure that this code makes: its code runs too
                    let q = prog.get(*made).ok_or_else(|| format!("no quotation {}", made))?;
                    let (below, env) = up(below, &env, q.dskip)?;
                    let below = below + usize::from(q.vsize != 0);
                    if run.insert((*made, below, env.id)) {
                        code.push((*made, below, env));
                    }
                    continue;
                }
                for arg in [&instr.arg1, &instr.arg2] {
                    let Arg::Display(links, index) = arg else { continue };
                    let (below, env) = up(below, &env, *links)?;
                    // (the global environment holds the quotations)
                    if below == 0 && env.id != 0 && live.insert((env.id, *index)) {
                        if let Some(value) = env.vars.borrow().get(*index) {
                            values.push(value.clone());
                        }
                    }
                }
            }
        } else {
            return Ok(live);
        }
    }
}

/// What is to be done next in writing down a value.
enum Task {
    /// write down this value, and leave what stands for it
    Value(Value),
    /// make an object of as many items as it says, which are the last ones
    /// left, and leave what stands for it; the address is that of the value
    Build(Built, usize, usize),
    /// write down this environment, if that has not been done
    Env(Rc<Env>),
    /// its variables are the last items left, as many as it says
    EnvDone(u64, u64, usize),
}

/// The kind of object that is under way.
enum Built {
    Clos(usize, u64),
    Data(usize),
    Tuple,
    Vector,
    Map,
    Cursor(usize),
}

/// The initialised values of a program, while they are written down.
///
/// A value is written down after everything in it (and so without
/// recursion: a value can be as deep as the program made it), and the
/// environment of a closure, with the one it is linked to before its own
/// variables, before the closure.  A value that is equal to one written
/// down already is that object: values cannot be changed, so nothing can
/// tell two that are equal apart.  (Environments can be changed, and are
/// what they are: one that is reached twice is written down once.)
///
/// An environment is written down for its place among the access links,
/// with as many variables as it has; but only those that the code which
/// can still run refers to (`reached`) are written down with their values.
/// The others are written as variables that have none, and what only they
/// held is not in the program.
struct Shot {
    /// the number of the constructor at an address
    ctors: HashMap<usize, usize>,
    objects: Vec<Rc<Object>>,
    /// the number of each object
    numbers: HashMap<Rc<Object>, usize>,
    /// the number of the object that the value at an address became
    met: HashMap<usize, usize>,
    envs: BTreeMap<u64, EnvDef>,
    begun: HashSet<u64>,
    /// the variables that are written down with their values
    live: HashSet<(u64, usize)>,
}

impl Shot {
    fn new(ctors: &[Rc<CtorDef>], live: HashSet<(u64, usize)>) -> Shot {
        Shot {
            ctors: ctors.iter().enumerate().map(|(i, ctor)| (Rc::as_ptr(ctor) as usize, i)).collect(),
            objects: Vec::new(),
            numbers: HashMap::new(),
            met: HashMap::new(),
            envs: BTreeMap::new(),
            begun: HashSet::new(),
            live,
        }
    }

    /// The number of the object, which is a new one unless there is one
    /// like it.
    fn object(&mut self, object: Object) -> usize {
        if let Some(number) = self.numbers.get(&object) {
            return *number;
        }
        let (object, number) = (Rc::new(object), self.objects.len());
        self.objects.push(object.clone());
        self.numbers.insert(object, number);
        number
    }

    /// Writes down `main` and all that it can reach.  Returns the image
    /// and the number of the object that `main` is.
    fn take(mut self, main: Value) -> Result<(Image, usize), String> {
        let mut work = vec![Task::Value(main)];
        let mut left: Vec<Ref> = Vec::new();
        while let Some(task) = work.pop() {
            match task {
                Task::Value(value) => self.value(value, &mut work, &mut left)?,
                Task::Build(built, count, address) => {
                    let mut items = left.split_off(left.len() - count);
                    let object = match built {
                        Built::Clos(quot, env) => Object::Clos(quot, env),
                        Built::Data(ctor) => Object::Data(ctor, items),
                        Built::Tuple => Object::Tuple(items),
                        Built::Vector => Object::Vector(items),
                        Built::Map => Object::Map(items),
                        Built::Cursor(at) => Object::Cursor(at, items.pop().unwrap_or(Ref::None)),
                    };
                    let number = self.object(object);
                    if address != 0 {
                        self.met.insert(address, number);
                    }
                    left.push(Ref::Obj(number));
                }
                Task::Env(env) => {
                    if !self.begun.insert(env.id) {
                        continue;
                    }
                    let vars = env.vars.borrow();
                    let parent = env.parent.as_ref().ok_or("an environment has no access link")?;
                    work.push(Task::EnvDone(env.id, parent.id, vars.len()));
                    for (index, var) in vars.iter().enumerate().rev() {
                        let kept = self.live.contains(&(env.id, index));
                        work.push(Task::Value(if kept { var.clone() } else { Value::None }));
                    }
                    if parent.id != 0 {
                        work.push(Task::Env(parent.clone()));
                    }
                }
                Task::EnvDone(id, parent, count) => {
                    let vars = left.split_off(left.len() - count);
                    self.envs.insert(id, EnvDef { id, parent, vars });
                }
            }
        }
        let main = match left.pop() {
            Some(Ref::Obj(number)) => number,
            _ => return Err("main is not a function".to_string()),
        };
        let Shot { objects, numbers, envs, .. } = self;
        // (each object is in the list and in the table: the table goes first)
        drop(numbers);
        let objects = objects
            .into_iter()
            .map(|object| Rc::try_unwrap(object).unwrap_or_else(|shared| (*shared).clone()))
            .collect();
        Ok((Image { envs: envs.into_values().collect(), objects }, main))
    }

    fn value(&mut self, value: Value, work: &mut Vec<Task>, left: &mut Vec<Ref>) -> Result<(), String> {
        // a value met before is the object it became
        let address = match &value {
            Value::Data(data) => Rc::as_ptr(data) as usize,
            Value::Group(group) => Rc::as_ptr(group) as usize,
            Value::Map(Some(node)) => Rc::as_ptr(node) as usize,
            Value::Cursor(cursor) => Rc::as_ptr(cursor) as usize,
            _ => 0,
        };
        if let Some(number) = self.met.get(&address) {
            left.push(Ref::Obj(*number));
            return Ok(());
        }
        match &value {
            Value::None => left.push(Ref::None),
            Value::Int(n) => left.push(Ref::Num(*n)),
            Value::Nat(n) => left.push(Ref::Nat(*n)),
            Value::Float(x) => left.push(Ref::Float(x.to_bits())),
            Value::Ptr(0) => left.push(Ref::Null),
            Value::Ptr(_) => return Err("a pointer cannot be among the values that a program starts with".to_string()),
            Value::Str(text) => left.push(Ref::Str(text.to_string())),
            Value::Quot(_) => return Err("a quotation that is not a closure".to_string()),
            Value::Clos(quot, env) => {
                if let Some(number) = self.numbers.get(&Object::Clos(*quot, env.id)) {
                    left.push(Ref::Obj(*number));
                    return Ok(());
                }
                work.push(Task::Build(Built::Clos(*quot, env.id), 0, 0));
                if env.id != 0 {
                    work.push(Task::Env(env.clone()));
                }
            }
            Value::Data(data) => {
                let ctor = self.ctors.get(&(Rc::as_ptr(&data.ctor) as usize)).copied();
                let ctor = ctor.ok_or("a value of no constructor")?;
                work.push(Task::Build(Built::Data(ctor), data.fields.len(), address));
                work.extend(data.fields.iter().rev().cloned().map(Task::Value));
            }
            Value::Group(group) => {
                let built = if group.shape == Shape::Tuple { Built::Tuple } else { Built::Vector };
                work.push(Task::Build(built, group.items.len(), address));
                work.extend(group.items.iter().rev().cloned().map(Task::Value));
            }
            Value::Map(tree) => {
                let items = pairs(tree);
                work.push(Task::Build(Built::Map, items.len(), address));
                work.extend(items.into_iter().rev().cloned().map(Task::Value));
            }
            Value::Cursor(cursor) => {
                work.push(Task::Build(Built::Cursor(cursor.at), 1, address));
                work.push(Task::Value(cursor.over.clone()));
            }
        }
        Ok(())
    }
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
        b'#' => match parse_ref(arg)? {
            Ref::Nat(n) => Arg::Const(Lit::Nat(n)),
            Ref::Float(bits) => Arg::Const(Lit::Float(bits)),
            _ => Arg::Const(Lit::Num(number(rest)?)),
        },
        b'"' => {
            let bytes = base64::decode(rest)?;
            Arg::Const(Lit::Str(String::from_utf8(bytes).map_err(|_| "string is not UTF-8")?))
        }
        b'r' => Arg::Reg(number(rest)?),
        b'@' => Arg::Image(number(rest)?),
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

/// What a line of the initialised values says an object or a variable
/// holds.
fn parse_ref(item: &str) -> Result<Ref, String> {
    let rest = item.get(1..).ok_or("empty item")?;
    Ok(match item.as_bytes()[0] {
        b'-' if rest.is_empty() => Ref::None,
        b'#' if rest == "0p" => Ref::Null,
        b'#' => match (rest.strip_suffix('u'), rest.strip_prefix('f')) {
            (Some(n), _) => Ref::Nat(number(n)?),
            (_, Some(bits)) if bits.len() == 16 => {
                Ref::Float(u64::from_str_radix(bits, 16).map_err(|_| format!("invalid number: {}", item))?)
            }
            (_, Some(_)) => return Err(format!("invalid number: {}", item)),
            _ => Ref::Num(number(rest)?),
        },
        b'"' => {
            let bytes = base64::decode(rest)?;
            Ref::Str(String::from_utf8(bytes).map_err(|_| "string is not UTF-8")?)
        }
        b'@' => Ref::Obj(number(rest)?),
        _ => return Err(format!("invalid item: {}", item)),
    })
}

/// A line that is an environment: `e number link variable...`.
fn parse_env(line: &str) -> Result<EnvDef, String> {
    let mut parts = line.split(' ').skip(1);
    let mut next = || parts.next().ok_or_else(|| format!("invalid environment: {}", line));
    let (id, parent) = (number(next()?)?, number(next()?)?);
    let vars: Result<Vec<Ref>, String> = parts.map(parse_ref).collect();
    Ok(EnvDef { id, parent, vars: vars? })
}

/// A line that is an object: `o kind ...`.
fn parse_object(line: &str) -> Result<Object, String> {
    let mut parts = line.split(' ').skip(1);
    let kind = parts.next().unwrap_or("");
    let mut next = || parts.next().ok_or_else(|| format!("invalid object: {}", line));
    Ok(match kind {
        "c" => {
            let object = Object::Clos(number(next()?)?, number(next()?)?);
            if parts.next().is_some() {
                return Err(format!("invalid object: {}", line));
            }
            object
        }
        "p" => {
            let object = Object::Cursor(number(next()?)?, parse_ref(next()?)?);
            if parts.next().is_some() {
                return Err(format!("invalid object: {}", line));
            }
            object
        }
        "d" => {
            let ctor = number(next()?)?;
            Object::Data(ctor, parts.map(parse_ref).collect::<Result<_, _>>()?)
        }
        "t" => Object::Tuple(parts.map(parse_ref).collect::<Result<_, _>>()?),
        "v" => Object::Vector(parts.map(parse_ref).collect::<Result<_, _>>()?),
        "m" => Object::Map(parts.map(parse_ref).collect::<Result<_, _>>()?),
        _ => return Err(format!("invalid object: {}", line)),
    })
}

/// Reads a serialized program.
pub fn load_program(text: &str) -> Result<Program, LoadError> {
    let mut lines = text.lines();
    let first = lines.next().ok_or(LoadError::NoProgram)?;
    let invalid = |n: usize, m: String| LoadError::Invalid(format!("line {}: {}", n, m));
    let entry: usize = number(first.trim()).map_err(|m| invalid(1, m))?;
    let mut quots: Vec<Quotation> = Vec::new();
    let mut ctors: Vec<CtorDef> = Vec::new();
    let mut image = Image::default();
    let mut foreign = crate::foreign::Table::default();
    for (i, line) in lines.enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(function) = line.strip_prefix("f ") {
            let function = crate::foreign::Func::parse(function);
            foreign.funcs.push(function.ok_or_else(|| invalid(i + 2, format!("invalid C function: {}", line)))?);
        } else if let Some(library) = line.strip_prefix("l ") {
            match library.split_once(' ') {
                Some((kind, name)) if ["d", "s", "f"].contains(&kind) => {
                    foreign.libs.push((kind.as_bytes()[0] as char, name.to_string()))
                }
                _ => return Err(invalid(i + 2, format!("invalid library: {}", line))),
            }
        } else if line.starts_with("d ") {
            ctors.push(parse_ctor(line).map_err(|m| invalid(i + 2, m))?);
        } else if line.starts_with("e ") {
            image.envs.push(parse_env(line).map_err(|m| invalid(i + 2, m))?);
        } else if line.starts_with("o ") {
            image.objects.push(parse_object(line).map_err(|m| invalid(i + 2, m))?);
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
    Ok(Program { quots, entry, ctors, image, foreign })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The height of a tree, having checked that every node has the height
    /// and the count it says and that its two sides differ by one at most.
    fn checked(tree: &Tree) -> u8 {
        let Some(node) = tree else { return 0 };
        let (left, right) = (checked(&node.left), checked(&node.right));
        assert!(left.abs_diff(right) <= 1, "one side of a node is two higher than the other");
        assert_eq!(node.height, 1 + left.max(right));
        assert_eq!(node.count, 1 + count(&node.left) + count(&node.right));
        node.height
    }

    fn keys(tree: &Tree) -> Vec<i64> {
        pairs(tree).iter().step_by(2).map(|key| int(key).unwrap()).collect()
    }

    #[test]
    fn a_map_stays_balanced_and_in_order() {
        // keys going up, going down and in no order
        let orders: [Box<dyn Fn(i64) -> i64>; 3] =
            [Box::new(|i| i), Box::new(|i| -i), Box::new(|i| (i * 7919) % 10007)];
        for key in orders {
            let mut tree: Tree = None;
            let mut earlier = Vec::new();
            for i in 0..3000 {
                if i % 500 == 0 {
                    earlier.push((tree.clone(), i as usize));
                }
                insert(&mut tree, Value::Int(key(i)), Value::Int(i));
            }
            let height = checked(&tree);
            assert!(height <= 17, "3,000 keys in a tree {} high", height);
            let mut sorted: Vec<i64> = (0..3000).map(&key).collect();
            sorted.sort();
            assert_eq!(keys(&tree), sorted);
            // the maps that this one was made from are what they were
            for (old, n) in earlier {
                checked(&old);
                assert_eq!(count(&old), n);
                let mut sorted: Vec<i64> = (0..n as i64).map(&key).collect();
                sorted.sort();
                assert_eq!(keys(&old), sorted);
            }
            // a key that is there already gets a new value and nothing else changes
            insert(&mut tree, Value::Int(key(7)), Value::Int(-1));
            assert_eq!(count(&tree), 3000);
            assert_eq!(int(lookup(&tree, &Value::Int(key(7))).unwrap()), Ok(-1));
            assert_eq!(int(lookup(&tree, &Value::Int(key(8))).unwrap()), Ok(8));
            assert!(lookup(&tree, &Value::Int(20000)).is_none());
        }
    }

    #[test]
    fn the_map_of_a_literal_is_balanced() {
        for n in [0, 1, 2, 3, 100, 1000] {
            let items = (0..n).rev().flat_map(|k| [Value::Int(k), Value::Int(k * 2)]).collect();
            let tree = map_of(items).unwrap();
            checked(&tree);
            assert_eq!(keys(&tree), (0..n).collect::<Vec<i64>>());
        }
    }
}
