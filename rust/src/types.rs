//! Types.
//!
//! Stack types hold their items bottom-to-top: the last element of
//! `StackType::top` is the top of the stack.  Source syntax and printed types
//! are written the other way round, top first, so that a signature reads in
//! the same order as a call:
//!
//! ```text
//! if : (A bool (A -> B) (A -> B) -> B)      if cond [then] [else]
//! ```

use std::cell::{Cell, OnceCell};
use std::collections::BTreeSet;
use std::rc::Rc;

/// The name of a type variable, row variable, rigid type or atom.
pub type Name = Rc<str>;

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
    /// A named type such as `num`.  In a parsed annotation this is also how
    /// `any` and the value type variables `'x` appear; the type checker,
    /// which knows their scope, gives them their meaning.
    Atom(Name),
    Func(Rc<FuncType>),
    /// A polymorphic function type.
    Forall(Rc<Poly>),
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

    /// Does `test` hold of every variable written in the type that is not
    /// quantified where it is written (see `Poly::written`)?
    pub fn all_written(&self, mut test: impl FnMut(Kind, &Name) -> bool) -> bool {
        let mut todo = vec![self];
        while let Some(t) = todo.pop() {
            let ok = match t {
                Type::Var(name) => test(Kind::Value, name),
                Type::Skolem(name) => test(Kind::Rigid, name),
                Type::Atom(_) => true,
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
// nesting can overflow the stack here.
//
// (Because of this the fields of a `FuncType` cannot be moved out of it.)

/// How many function types may be freed inside each other by recursion.
const DROP_DEPTH: usize = 64;

thread_local! {
    /// How many function types are being freed inside each other.
    static DROPPING: Cell<usize> = const { Cell::new(0) };
}

impl Drop for FuncType {
    fn drop(&mut self) {
        fn nests(s: &StackType) -> bool {
            s.top.iter().any(|t| matches!(t, Type::Func(_) | Type::Forall(_)))
        }
        if !nests(&self.input) && !nests(&self.output) {
            return;
        }
        let depth = DROPPING.with(|d| d.get());
        if depth < DROP_DEPTH {
            DROPPING.with(|d| d.set(depth + 1));
            drop(std::mem::take(&mut self.input.top));
            drop(std::mem::take(&mut self.output.top));
            DROPPING.with(|d| d.set(depth));
            return;
        }
        let mut work: Vec<Type> = Vec::new();
        work.append(&mut self.input.top);
        work.append(&mut self.output.top);
        while let Some(t) = work.pop() {
            // a function type that something else still holds stays; one
            // that only `t` holds is freed here with nothing left inside it
            let f = match t {
                Type::Func(mut f) => Rc::get_mut(&mut f).map(take_tops),
                Type::Forall(mut p) => Rc::get_mut(&mut p).map(|p| take_tops(&mut p.body)),
                _ => None,
            };
            if let Some((mut input, mut output)) = f {
                work.append(&mut input);
                work.append(&mut output);
            }
        }
    }
}

fn take_tops(f: &mut FuncType) -> (Vec<Type>, Vec<Type>) {
    (std::mem::take(&mut f.input.top), std::mem::take(&mut f.output.top))
}
