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
    Func(Box<FuncType>),
    /// A polymorphic function type and its quantified variables.
    Forall(VarSet, Box<FuncType>),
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

impl Type {
    pub fn atom(name: &str) -> Type {
        Type::Atom(name.into())
    }

    pub fn var(name: &str) -> Type {
        Type::Var(name.into())
    }

    pub fn func(f: FuncType) -> Type {
        Type::Func(Box::new(f))
    }
}

impl StackType {
    pub fn new(row: &str, top: Vec<Type>) -> StackType {
        StackType { row: row.into(), top }
    }
}
