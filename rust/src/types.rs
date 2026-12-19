//! Types.
//!
//! Stack types hold their items bottom-to-top: the last element of
//! `StackType::top` is the top of the stack.  Source syntax and printed types
//! are written the same way: the row variable, which stands for whatever lies
//! under the rest, then the items with the top one last.  A signature
//! therefore reads in the opposite order to a call, whose first argument is
//! the last to be pushed:
//!
//! ```text
//! if : (A (A -> B) (A -> B) bool -> B)      if cond [then] [else]
//! ```

use std::cell::{Cell, OnceCell};
use std::collections::BTreeSet;
use std::rc::Rc;

/// The name of a type variable, row variable, rigid type or atom.
pub type Name = Rc<str>;

/// The types of numbers, in the order of the numbers that the machine
/// knows them by (`code_of`): the first is 1.  The integers are first.
pub const NUMBERS: [&str; 10] = ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64"];

/// The types of integers.
pub const INTEGERS: [&str; 8] = ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"];

/// The types of numbers with a fraction.
pub const FLOATS: [&str; 2] = ["f32", "f64"];

/// The least and the greatest number of an integer type.
pub fn range_of(name: &str) -> Option<(i128, i128)> {
    Some(match name {
        "i8" => (i8::MIN as i128, i8::MAX as i128),
        "i16" => (i16::MIN as i128, i16::MAX as i128),
        "i32" => (i32::MIN as i128, i32::MAX as i128),
        "i64" => (i64::MIN as i128, i64::MAX as i128),
        "u8" => (0, u8::MAX as i128),
        "u16" => (0, u16::MAX as i128),
        "u32" => (0, u32::MAX as i128),
        "u64" => (0, u64::MAX as i128),
        _ => return None,
    })
}

/// The number that the machine knows a number type by, and the type of a
/// number.
pub fn code_of(name: &str) -> Option<i64> {
    NUMBERS.iter().position(|t| *t == name).map(|at| at as i64 + 1)
}

pub fn coded(code: i64) -> Option<&'static str> {
    usize::try_from(code - 1).ok().and_then(|at| NUMBERS.get(at)).copied()
}

/// What the machine's conversion (`to`) is given in place of the number of
/// a type for the two words that are no conversion of a number's value:
/// the bits of an `f64` as a `u64`, and the `f64` of such bits.
pub const BITS: i64 = 11;
pub const UNBITS: i64 = 12;

/// What kind of type a type variable can stand for, which is in the first
/// character of its name: 0 any type, 1 the type of a number (`%`), 2 the
/// type of an integer (`$`), 3 the type of a number with a fraction (`^`).
/// A variable of a kind is given no type that is not of the kind; of two
/// variables, the one that can stand for more is given the other as its
/// value, and one for integers and one for fractions cannot be one type.
pub fn kind_of(name: &str) -> u8 {
    match name.as_bytes().first() {
        Some(b'%') => 1,
        Some(b'$') => 2,
        Some(b'^') => 3,
        _ => 0,
    }
}

/// The first character of the name of a variable of a kind of number.
pub fn prefix_of(kind: u8) -> Option<char> {
    match kind {
        1 => Some('%'),
        2 => Some('$'),
        3 => Some('^'),
        _ => None,
    }
}

/// Can a variable of the kind be the type called `name`?
pub fn admits(kind: u8, name: &str) -> bool {
    match kind {
        1 => NUMBERS.contains(&name),
        2 => INTEGERS.contains(&name),
        3 => FLOATS.contains(&name),
        _ => true,
    }
}

/// Can variables of the two kinds be one type?  (Not one for integers and
/// one for fractions.)
pub fn agree(a: u8, b: u8) -> bool {
    !(a >= 2 && b >= 2 && a != b)
}

/// The type that a variable of a kind of number is if nothing says.
pub fn default_of(kind: u8) -> &'static str {
    if kind == 3 {
        "f64"
    } else {
        DEFAULT_NUMBER
    }
}

/// Is the type narrower than the numbers that the machine does its
/// arithmetic on?  The result of arithmetic on it is then looked at (an
/// integer) or rounded (`f32`): the machine's `fit`.
pub fn narrow(name: &str) -> bool {
    matches!(name, "i8" | "i16" | "i32" | "u8" | "u16" | "u32" | "f32")
}

/// What a pointer can point to, as far as the machine reads, writes and
/// measures it: a number, or another pointer (`ptr`).  The number that the
/// machine knows it by (a number type's own, or `POINTER`), and how many
/// bytes it is.
pub const POINTER: i64 = 11;

pub fn pointee(name: &str) -> Option<(i64, i64)> {
    let size = match name {
        "i8" | "u8" => 1,
        "i16" | "u16" => 2,
        "i32" | "u32" | "f32" => 4,
        "i64" | "u64" | "f64" => 8,
        "ptr" => return Some((POINTER, 8)),
        _ => return None,
    };
    Some((code_of(name)?, size))
}

/// What `to` is given for the two words that are the number of an address
/// and the address of a number.
pub const ADDRESS: i64 = 13;
pub const AT_ADDRESS: i64 = 14;

/// A number type with its article.
pub fn article(ty: &str) -> String {
    format!("{} {}", if ty.starts_with(['i', 'f']) { "an" } else { "a" }, ty)
}

/// The type that a number is if nothing says.
pub const DEFAULT_NUMBER: &str = "i64";

/// What a variable named in a set of variables stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A row variable: the rest of a stack.
    Row,
    /// A value type variable.
    Value,
    /// A rigid value type (see `Type::Skolem`).
    Rigid,
}

pub type Key = (Kind, Name);
pub type VarSet = BTreeSet<Key>;

/// A type.  Function types are shared, so copying a type takes the same
/// time however much is nested inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    /// A value type variable.
    Var(Name),
    /// A rigid value type: equal only to itself (see the type checker).
    Skolem(Name),
    /// A named type such as `i64`.  In a parsed annotation this is also how
    /// `any` and the value type variables `'x` appear; the type checker,
    /// which knows their scope, gives them their meaning.
    Atom(Name),
    Func(Rc<FuncType>),
    /// A polymorphic function type.
    Forall(Rc<Poly>),
    /// A declared type, with a type for each of its parameters: `point`,
    /// `(list i64)`.
    App(Rc<TypeApp>),
}

/// A declared type applied to its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeApp {
    pub name: Name,
    pub args: Vec<Type>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackType {
    pub row: Name,
    pub top: Vec<Type>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuncType {
    pub input: StackType,
    pub output: StackType,
}

/// A polymorphic function type and its quantified variables.
#[derive(Clone, Debug)]
pub struct Poly {
    pub vars: VarSet,
    pub body: FuncType,
    /// the variables written in the body that are not quantified (see
    /// `written`), once they have been asked for
    written: OnceCell<VarSet>,
}

impl PartialEq for Poly {
    fn eq(&self, other: &Poly) -> bool {
        self.vars == other.vars && self.body == other.body
    }
}

impl Eq for Poly {}

/// The variables of the two stacks of a function type, and the types in
/// them.
fn spread<'a>(f: &'a FuncType, set: &mut VarSet, todo: &mut Vec<&'a Type>) {
    for s in [&f.input, &f.output] {
        set.insert((Kind::Row, s.row.clone()));
        todo.extend(&s.top);
    }
}

impl Poly {
    pub fn new(vars: VarSet, body: FuncType) -> Poly {
        Poly { vars, body, written: OnceCell::new() }
    }

    /// The variables that are written in the body, in the polymorphic types
    /// inside it too, and are not quantified where they are written: rows,
    /// value variables and rigid types.
    ///
    /// This is a fact about the text of the type, whatever the variables
    /// have been found to stand for, so it is worked out once.  A traversal
    /// that is only after variables can then pass over a polymorphic type
    /// with nothing free in it in one step, however much is nested inside
    /// it, and that is what the type of a quote usually is.
    pub fn written(&self) -> &VarSet {
        /// A polymorphic type whose variables are being collected.
        struct Frame<'a> {
            poly: &'a Poly,
            set: VarSet,
            todo: Vec<&'a Type>,
        }
        fn frame(poly: &Poly) -> Frame<'_> {
            let mut frame = Frame { poly, set: VarSet::new(), todo: Vec::new() };
            spread(&poly.body, &mut frame.set, &mut frame.todo);
            frame
        }
        if let Some(set) = self.written.get() {
            return set;
        }
        // the polymorphic types being worked on, each inside the one before
        let mut frames = vec![frame(self)];
        while let Some(top) = frames.last_mut() {
            match top.todo.pop() {
                Some(Type::Var(name)) => {
                    top.set.insert((Kind::Value, name.clone()));
                }
                Some(Type::Skolem(name)) => {
                    top.set.insert((Kind::Rigid, name.clone()));
                }
                Some(Type::Atom(_)) => {}
                Some(Type::App(a)) => top.todo.extend(&a.args),
                Some(Type::Func(f)) => spread(f, &mut top.set, &mut top.todo),
                Some(Type::Forall(p)) => match p.written.get() {
                    Some(set) => top.set.extend(set.iter().cloned()),
                    None => frames.push(frame(p)),
                },
                None => {
                    let Frame { poly, mut set, .. } = frames.pop().expect("a frame is open");
                    set.retain(|k| !poly.vars.contains(k));
                    let set = poly.written.get_or_init(|| set);
                    if let Some(outer) = frames.last_mut() {
                        outer.set.extend(set.iter().cloned());
                    }
                }
            }
        }
        self.written.get().expect("the set was just worked out")
    }
}

impl Type {
    pub fn atom(name: &str) -> Type {
        Type::Atom(name.into())
    }

    pub fn var(name: &str) -> Type {
        Type::Var(name.into())
    }

    pub fn func(f: FuncType) -> Type {
        Type::Func(Rc::new(f))
    }

    pub fn forall(vars: VarSet, body: FuncType) -> Type {
        Type::Forall(Rc::new(Poly::new(vars, body)))
    }

    pub fn app(name: &str, args: Vec<Type>) -> Type {
        Type::App(Rc::new(TypeApp { name: name.into(), args }))
    }

    /// Does `test` hold of every variable written in the type that is not
    /// quantified where it is written (see `Poly::written`)?
    pub fn all_written(&self, mut test: impl FnMut(Kind, &Name) -> bool) -> bool {
        let mut todo = vec![self];
        while let Some(t) = todo.pop() {
            let ok = match t {
                Type::Var(name) => test(Kind::Value, name),
                Type::Skolem(name) => test(Kind::Rigid, name),
                Type::Atom(_) => true,
                Type::App(a) => {
                    todo.extend(&a.args);
                    true
                }
                Type::Func(f) => {
                    todo.extend(f.input.top.iter().chain(&f.output.top));
                    test(Kind::Row, &f.input.row) && test(Kind::Row, &f.output.row)
                }
                Type::Forall(p) => p.written().iter().all(|(kind, name)| test(*kind, name)),
            };
            if !ok {
                return false;
            }
        }
        true
    }
}

impl StackType {
    pub fn new(row: &str, top: Vec<Type>) -> StackType {
        StackType { row: row.into(), top }
    }
}

// A function type written n brackets deep is a value n levels deep, and the
// compiler-generated drop code would free it by recursion, one level of
// recursion for each level of the type.  This lets it, down to a fixed
// depth, which is the fast way and covers the types of ordinary programs;
// below that the types are freed from a work list, so that no depth of
// nesting can overflow the stack here.  The same goes for a declared type
// with types for its parameters, `(list (list ...))`.
//
// (Because of this the fields of a `FuncType` or a `TypeApp` cannot be moved
// out of it.)

/// How many types may be freed inside each other by recursion.
const DROP_DEPTH: usize = 64;

thread_local! {
    /// How many types are being freed inside each other.
    static DROPPING: Cell<usize> = const { Cell::new(0) };
}

/// Does freeing these types free types inside them in turn?
fn nests(types: &[Type]) -> bool {
    types.iter().any(|t| matches!(t, Type::Func(_) | Type::Forall(_) | Type::App(_)))
}

/// Frees the types in `work`, which were inside a type that is being freed.
fn free(mut work: Vec<Type>) {
    if !nests(&work) {
        return;
    }
    let depth = DROPPING.with(|d| d.get());
    if depth < DROP_DEPTH {
        DROPPING.with(|d| d.set(depth + 1));
        drop(work);
        DROPPING.with(|d| d.set(depth));
        return;
    }
    while let Some(t) = work.pop() {
        // a type that something else still holds stays; one that only `t`
        // holds is freed here with nothing left inside it
        match t {
            Type::Func(mut f) => {
                if let Some(f) = Rc::get_mut(&mut f) {
                    take_tops(f, &mut work);
                }
            }
            Type::Forall(mut p) => {
                if let Some(p) = Rc::get_mut(&mut p) {
                    take_tops(&mut p.body, &mut work);
                }
            }
            Type::App(mut a) => {
                if let Some(a) = Rc::get_mut(&mut a) {
                    work.append(&mut a.args);
                }
            }
            _ => {}
        }
    }
}

fn take_tops(f: &mut FuncType, work: &mut Vec<Type>) {
    work.append(&mut f.input.top);
    work.append(&mut f.output.top);
}

impl Drop for FuncType {
    fn drop(&mut self) {
        if !nests(&self.input.top) && !nests(&self.output.top) {
            return;
        }
        let mut work = Vec::new();
        take_tops(self, &mut work);
        free(work);
    }
}

impl Drop for TypeApp {
    fn drop(&mut self) {
        if nests(&self.args) {
            free(std::mem::take(&mut self.args));
        }
    }
}
