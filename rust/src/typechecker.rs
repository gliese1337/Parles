//! Type inference for Parles.
//!
//! Every piece of code has a stack effect, a `FuncType` from an input stack
//! to an output stack.  Inference threads one global substitution through the
//! program, so a constraint discovered anywhere reaches every type that
//! mentions the same variable.
//!
//! Polymorphism comes from exactly three places:
//!
//!   * built-in words and words bound to a quote (`\name [...]`, which the
//!     parser turns into a quote followed by a block that binds it).  Their
//!     types are generalised and instantiated afresh at every reference.
//!     Such a word is in scope inside its own quote and those of the other
//!     words defined alongside it, so words can be recursive and mutually
//!     recursive;
//!   * quote literals, whose inferred type is generalised on the spot so that
//!     a quote can be handed to a parameter that demands a polymorphic
//!     function;
//!   * `forall` annotations on arguments (higher-rank types).  Inside the
//!     body such an argument is a polymorphic word; at the call site the
//!     supplied function is checked to be at least that polymorphic.
//!
//! Every other variable has a single type.  Whether a variable is a *word*
//! (runs when referenced) or a *value* (pushed when referenced) is decided by
//! syntax, never by inference: it is a word iff it is bound to a quote
//! literal or annotated with a function type.
//!
//! Composition is directional: what the code on the right leaves on the stack
//! is the *actual* type and what the code on its left consumes is the
//! *expected* type, which is what lets a polymorphic function be supplied
//! where a less polymorphic one is wanted but not the reverse.

use crate::ast::{
    flat, islet, letchain, node_id, Arm, Lit, Literal, Match, Node, Scope, ScopeKind, SeqKind, ARGS, ENTRY,
    EXIT, START, TOP,
};
use crate::builtins::{item_word, ARITHMETIC, ITER, POINTED, SIZE};
use crate::data::{builtin_app, Data, BUILTIN_TYPES};
use crate::format::{self, ArgType};
use crate::types::{
    admits, agree, article, default_of, kind_of, prefix_of, range_of, FuncType, Key, Kind, Name, Poly, StackType, Type,
    TypeApp, VarSet, DEFAULT_NUMBER, NUMBERS,
};
use crate::Error;
use std::cell::{Cell, RefCell};
use crate::alphavary::{Origins, Overloads};
use crate::modules;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

// Nothing in this module recurses along the nesting of the program or of a
// type.  Inference keeps the constructs it is inside of in a list (`Frame`),
// matching two types keeps what is still to be matched in a list (`Job`),
// and every traversal of a type keeps its own list of what is left to visit.

/// The result of a step of inference; the error is the message of a type
/// error.
type Check<T> = Result<T, String>;

// ---------------------------------------------------------------- environments

pub struct Binding {
    /// the type (for a word, its stack effect)
    pub ty: Type,
    /// true: runs on reference; false: is pushed
    pub word: bool,
    /// generalised variables
    pub quantified: VarSet,
    /// has it been referenced?
    pub used: Cell<bool>,
    /// May the type be another the next time the code around the binder is
    /// inferred?  It may if it has free variables, or is only assumed (see
    /// "Types that do not depend on their surroundings").
    varies: bool,
    /// Where in the list of names in scope the outermost binding is that
    /// the type was worked out from and that varies; `FIXED` if there is
    /// none.
    floor: usize,
}

/// The `floor` of a type that was worked out from nothing that varies.
const FIXED: usize = usize::MAX;

/// What a reference to the binding at `place` adds to `Checker::reach`.
fn reached(b: &Binding, place: usize) -> usize {
    if b.varies {
        place.min(b.floor)
    } else {
        b.floor
    }
}

impl Binding {
    fn make(ty: Type, word: bool, quantified: VarSet, varies: bool, floor: usize) -> Rc<Binding> {
        Rc::new(Binding { ty, word, quantified, used: Cell::new(false), varies, floor })
    }

    fn new(ty: Type, word: bool, quantified: VarSet) -> Rc<Binding> {
        let varies = !closed(&ty, &quantified);
        Binding::make(ty, word, quantified, varies, FIXED)
    }

    fn word(effect: FuncType, quantified: VarSet) -> Rc<Binding> {
        Binding::new(Type::func(effect), true, quantified)
    }
}

/// Is it certain that the type has no free variables?  That is so if every
/// variable written in it is quantified.  The substitution is not consulted,
/// so the answer holds whatever is learnt later (or forgotten, see
/// `Checker::undo`).
fn closed(ty: &Type, quantified: &VarSet) -> bool {
    ty.all_written(|kind, name| kind != Kind::Rigid && quantified.contains(&(kind, name.clone())))
}

/// The outermost environment: the built-in words.
pub struct Env {
    table: HashMap<String, Rc<Binding>>,
}

/// The outermost environment: the built-in words, each fully generalised.
pub fn builtin_env(typetable: Vec<(&'static str, FuncType)>) -> Rc<Env> {
    let checker = Checker::new();
    let table = typetable
        .into_iter()
        .map(|(name, t)| {
            let mut vars = VarSet::new();
            checker.ftv_func(&t, &mut vars);
            (name.to_string(), Binding::word(t, vars))
        })
        .collect();
    Rc::new(Env { table })
}

/// How far the variables in scope reached at some point (see
/// `Scopes::leave`).
type Mark = (usize, usize);

/// The variables in scope.
///
/// They are kept in one table that is added to on entering a scope and put
/// back on leaving it, so that looking a name up takes the same time however
/// many scopes are open.
#[derive(Default)]
struct Scopes {
    /// for each name, the bindings that have it, innermost last, each with
    /// its place in `trail`
    table: HashMap<String, Vec<(Rc<Binding>, usize)>>,
    /// the names bound so far, in order
    trail: Vec<String>,
    /// the bindings in scope whose types may have free variables; kept only
    /// in a debug build, for `Checker::check_levels`
    open: Vec<Rc<Binding>>,
}

impl Scopes {
    fn mark(&self) -> Mark {
        (self.trail.len(), self.open.len())
    }

    fn enter(&mut self, bindings: Vec<(String, Rc<Binding>)>) {
        for (name, b) in bindings {
            if cfg!(debug_assertions) && b.varies {
                self.open.push(b.clone());
            }
            let entry = (b, self.trail.len());
            match self.table.get_mut(&name) {
                Some(bound) => bound.push(entry),
                None => {
                    self.table.insert(name.clone(), vec![entry]);
                }
            }
            self.trail.push(name);
        }
    }

    /// Takes out of scope everything that entered it since `mark`.
    fn leave(&mut self, mark: Mark) {
        while self.trail.len() > mark.0 {
            let name = self.trail.pop().expect("the trail is longer than the mark");
            if let Some(bound) = self.table.get_mut(&name) {
                bound.pop();
                if bound.is_empty() {
                    self.table.remove(&name);
                }
            }
        }
        self.open.truncate(mark.1);
    }
}

// ---------------------------------------------------------------- state

/// The binders met during inference.
type Records = Vec<Record>;

enum Record {
    /// A binder, by its (unique) name, with its binding.
    Binder(String, Rc<Binding>),
    /// The binders met in the definitions of words whose types are kept (see
    /// `Kept`), and what the variables of the kept types are for these
    /// binders: themselves, if nothing is given.
    Kept(Rc<Kept>, Option<Rc<Stands>>),
}

/// What a variable is found to be: a type, or for a row a stack.
enum Found {
    Type(Type),
    Stack(StackType),
}

/// Variables, and what each is found to be.
type Stands = Vec<(Key, Found)>;

/// The stack that is the row `row` and nothing on it.
fn bare(row: &Name) -> StackType {
    StackType { row: row.clone(), top: Vec::new() }
}

/// A list of records that is in the record more than once.  Such lists are
/// inside each other as deep as the definitions they come from, so one is
/// freed from a work list and not by recursion.
struct Chunk(Records);

impl Drop for Chunk {
    fn drop(&mut self) {
        let mut work = std::mem::take(&mut self.0);
        while let Some(record) = work.pop() {
            if let Record::Kept(mut kept, _) = record {
                // (one that is held elsewhere too is left for later)
                if let Some(kept) = Rc::get_mut(&mut kept) {
                    work.append(&mut kept.records.0);
                }
            }
        }
    }
}

// Kept types
//
// The type of a recursive word is found by inferring its quote more than
// once (see `Checker::component`), and everything defined inside the quote
// is inferred again each time: words inside words inside words, each
// recursive, would take time that doubles with each level.  But most of that
// work gives the same answer every time.  The types of a set of words depend
// on their surroundings only through the names their quotes refer to, and
// only through those whose types vary: variables whose types have free
// variables, and words whose types are only assumed for now, or were worked
// out from such things.
//
// A set of words that refers to nothing of the kind from outside itself has
// the same types wherever and whenever it is inferred, so they are kept and
// used again.  To know, every binding has a `floor`: the place, in the list
// of names in scope, of the outermost varying binding that its type was
// worked out from.  While a set of words is inferred the checker keeps the
// least floor of what is referred to (`Checker::reach`); if that is not
// outside the set, the types are kept.
//
// A set of words that does refer to such things is inferred as it stands
// the first time it is met.  If it is met again (so the quote around it is
// being inferred again), it is inferred apart from its surroundings
// (`Apart`).  A reference to a name outside it whose type varies is then
// given a stand-in for the binding of that name: a copy of the binding's
// type as it is known at that moment, in which every free variable is
// replaced by a new one (the same new one wherever the variable is: in the
// types of all the names referred to).  Inference inside the words cannot
// tell the copy from the type, so it does exactly what it would have done
// with the type, and every message it could give reads the same; but what it
// learns about the surroundings, it learns about the new variables.  At the
// end each new variable is made equal to the variable it stands for, which
// is all it takes to be where inferring the words in place would have got
// to (`Checker::release`).
//
// What is kept is then the types of the words together with what they were
// worked out from (`Kept::needs`: the names, and the copies of their types
// as they were at the start) and what the new variables were found to be
// (`Kept::vars`).  When the words are met again and the names have types
// of the same form as those copies, variable for variable (`Checker::alike`),
// inferring the words would go the same way again: so the kept types are
// used, with new variables for the ones left in them, and each variable of
// the names' types is made equal to what the variable that stood for it was
// found to be (`Checker::reuse`).  If the types are of another form (the
// assumed type of a recursive word is one thing in the first pass and
// another in the second), the words are inferred again, and both results
// are kept: a few for each set of words (`KEPT`).
//
// The variables left in what is kept are renamed once more as it is put
// away, to names that are in no type outside it, so that nothing can ever
// give them a value: what is kept is read with the values of variables put
// in, as every type is, and has to read the same whenever it is used.  (The
// variables it was worked out with do not stay unknown.  They are in the
// types of the surroundings from then on; and the guess that a pass leaves
// for the type of a recursive word takes the variables of that pass into
// the next.)

/// The types of a set of words, and what they depend on.
struct Kept {
    /// the bindings of the words; if anything is needed, `floor` is not
    /// used, and their types may have free variables, all of them in `free`
    lets: Vec<Rc<Binding>>,
    /// the names from outside the words whose types those were worked out
    /// from, in the order they were first referred to
    needs: Vec<Need>,
    /// the variables that stood for the free variables of the needed types,
    /// and what became of them
    vars: Vec<Stood>,
    /// the variables free in what those were found to be, which are in no
    /// type but the ones kept here: each use of the kept types has its own
    /// copies of them
    free: VarSet,
    /// the binders met in the quotes of the words, with their final types
    records: Chunk,
}

/// What became of a variable that stood for one in a needed type.
struct Stood {
    var: Key,
    /// what it was found to be
    found: Found,
    /// was nothing found out about it?  (`found` is then the variable
    /// itself, by the name it has in what is kept.)
    same: bool,
}

/// A name from outside a set of words that their types depend on.
struct Need {
    name: String,
    /// what stood in for its binding
    like: Rc<Binding>,
}

/// How many results are kept for one set of words.
const KEPT: usize = 4;

/// A set of words that is being inferred apart from its surroundings (see
/// "Kept types").
struct Apart {
    /// how many names were in scope before the words
    place: usize,
    /// the level outside the words: that of the variables in stand-ins
    level: u32,
    /// the names outside the words that have been referred to
    needs: Vec<Held>,
    /// where each is in `needs`, by its place in the list of names in scope
    held: HashMap<usize, usize>,
    /// the new variable for each free variable of their types
    renamed: HashMap<Key, Type>,
    /// the same, in the order they were made
    order: Vec<(Key, Name)>,
}

/// A name outside a set of words inferred apart, while that is going on.
struct Held {
    name: String,
    /// what stands in for its binding
    like: Rc<Binding>,
    /// the binding it stands in for: the one in scope, or what stands in
    /// for that in the set of words around this one
    source: Rc<Binding>,
}

// Declared types
//
// A declared type is a name and a type for each of its parameters
// (`Type::App`); two are the same type if the names are the same and the
// arguments are.  A constructor is a word like a built-in one, from its
// fields to the type, polymorphic in the type's parameters; so is a field
// that only one type has, from the type to the field.
//
// A field name that several types have is a word whose type depends on the
// value it is applied to.  A reference to it takes a value of a type not yet
// known and leaves one of another, and what is known about the two is put on
// a list (`Pending`).  When the first turns out to be a declared type, the
// second is that type's field.  The list is gone through wherever types are
// generalised: a type that is still not known there stays one type for
// everything, and is not generalised, until something settles it.  One that
// nothing ever settles is an error at the end of the program.
//
// Words for tuples, vectors and maps
//
// `at`, `get`, `has`, `put`, `done` and `next` are words like any other
// built-in one.  Three kinds of word have a type that depends on the value
// they are applied to, as a field that several types have does, and are
// dealt with in the same way: `size`, which takes a tuple, a vector or a
// map and leaves a number, `#0`, `#1` and so on, which take a tuple and
// leave the item at that position, whose type is the one at that position
// in the tuple's type, and `iter`, which takes a vector or a map and leaves
// a cursor: a `(cursor i64 'a)` for a `(vec 'a)`, whose keys are its
// positions, and a `(cursor 'k 'v)` for a `(map 'k 'v)`.
// They are built in, so a variable, a constructor or a field of the same
// name is found first.

/// A declared type.
struct DeclaredType {
    name: Name,
    /// the variables that stand for its parameters in the types below
    params: Vec<Name>,
    /// the names of its constructors
    ctors: Vec<String>,
    /// the fields that can be taken from every value of it, with their types
    fields: HashMap<String, Type>,
}

/// The declared types, with the types written in them converted.
#[derive(Default)]
struct Declared {
    types: Vec<DeclaredType>,
    numbers: HashMap<String, usize>,
    /// for each constructor, the number of its type and the types of its
    /// fields
    ctors: HashMap<String, (usize, Vec<Type>)>,
    /// the field names that more than one type has, with those types
    shared: HashMap<String, Vec<usize>>,
    /// the field names that are not words, because only some constructors
    /// of their type have them: one such constructor and the type
    partial: HashMap<String, (String, usize)>,
}

/// What a word whose type depends on the value it is applied to takes from
/// the value.
enum Taken {
    /// the field of this name, which several declared types have
    Field(String),
    /// the number of its items
    Size,
    /// the item at this position of a tuple
    Item(usize),
    /// a cursor at its start
    Iter,
    /// nothing: the use is of an overloaded word (see `Over`)
    Over,
}

/// One of the words that an overloaded reference could mean.
#[derive(Clone)]
enum Cand {
    /// a definition, a constructor, a field that one type has or a built-in
    /// word
    Bound(Rc<Binding>),
    /// the field of this declared type that has this name
    Field(usize, String),
    /// `size` of a tuple, a vector or a map
    Size(Coll),
    /// `iter` of a vector or a map
    Iter(Coll),
}

#[derive(Clone, Copy, PartialEq)]
enum Coll {
    Tuple,
    Vector,
    Map,
}

/// A use of a name that several words have, which is not settled yet.
struct Over {
    /// its number: the uses are numbered in the order they are met
    id: usize,
    /// the name `alphavary` gave the reference
    name: String,
    /// the word whose definition it is in, if it is in one
    within: Option<String>,
    /// the words it could mean, each with the name the reference is given
    /// if it is that one; the innermost (or last defined) first
    cands: Rc<Vec<(Cand, String)>>,
    /// which of them take what another takes or something more special
    /// (`Order`), if that cannot change
    order: Option<Rc<Order>>,
    /// what the use takes and leaves
    effect: FuncType,
    /// Is what lies under the items it is known to take never going to be
    /// known?  (Its row has been generalised, the brackets it is in have
    /// been closed, or the program has ended.)
    closed: bool,
    /// Do all the candidates take the same number of items and leave the
    /// same number on the same row?  Then `effect` has that shape.
    shaped: bool,
    /// settled, and waiting to be taken off the list
    done: bool,
    /// for each candidate, the number of the import that brought it in
    from: Rc<Vec<u32>>,
}

/// How the candidates of a use compare.
struct Order {
    /// le[i][j]: what i takes is an instance of what j takes
    le: Vec<Vec<bool>>,
    /// hidden[j]: a candidate before j takes just what j takes
    hidden: Vec<bool>,
    /// for each candidate, the number of the import that brought it from
    /// another module, or 0 (see `clash`); empty if none was
    from: Rc<Vec<u32>>,
}

impl Order {
    /// Do the two candidates take the same, and were they brought in by
    /// two imports?  Then neither hides the other, and a use that would
    /// mean one of them is an error.
    fn clash(&self, i: usize, j: usize) -> bool {
        match (self.from.get(i), self.from.get(j)) {
            (Some(&a), Some(&b)) => a != 0 && b != 0 && a != b && self.le[i][j] && self.le[j][i],
            _ => false,
        }
    }
}

/// What is known about which word an overloaded reference means.
enum Verdict {
    Pick(usize),
    /// It would be the first of these, but for the second, which another
    /// import brought in and which takes the same.
    Clash(usize, usize),
    /// with the candidates that could still fit
    Wait(Vec<usize>),
    NoFit,
    Ambiguous(Vec<usize>),
}

/// A place in a stack: the items of the value of the row variable below
/// the one at the index, and whatever is under them.
type Place = (Name, usize);

/// The bindings that `overlay` tries: of variables to types and of row
/// variables to stacks, on top of the substitution, which is not changed.
struct Local {
    vals: HashMap<Name, Type>,
    /// a row variable that stands for the stack from a place down
    rows: HashMap<Name, Place>,
    /// the stacks being compared, each under a name of its own
    parts: HashMap<Name, StackType>,
    /// variables numbered above this are the candidate's own
    own_from: usize,
    /// was a variable of the context given a value?
    bound: bool,
    /// the variables without a value that the answer was found to depend on
    met: Vec<Key>,
}

/// What `Checker::l_walk` has still to look through.
enum Look {
    Type(Type),
    Stack(Place),
}

struct Pending {
    taken: Taken,
    from: Type,
    to: Type,
    over: Option<Box<Over>>,
}

/// A polymorphic function type in two parts.
type Scheme = (VarSet, FuncType);

fn forall(scheme: &Scheme) -> Type {
    Type::forall(scheme.0.clone(), scheme.1.clone())
}

#[derive(Clone, Copy)]
enum Relation {
    Unify,
    Subsume,
}

const RECURSION_PASSES: usize = 8;

/// How many types (the items of stacks, and so on inwards) one type may be
/// made of while it is worked out from the guessed type of a recursive word,
/// in a program of no size; `GUESSED_PER_NODE` more for each word, literal
/// and bracket of the program (`Checker::most`).  It is how many of them
/// there may be to copy or to look through for variables, and a quarter of
/// how many steps matching two types may take.
///
/// A guess that does not hold is replaced by the type that was found with
/// it, and where a word is applied to its own result
/// (`\\ f [ c -> if c [ f f ] ]`) that type has the guess in it at every
/// place where the guess has a row variable, so its size is the square of
/// the size of the guess: after a few passes it is beyond any memory, long
/// before `RECURSION_PASSES`.  Such a word has no type that can be inferred,
/// and a type this big is taken as the sign of it.  (The types of ordinary
/// code are as big as the stack is high or as the brackets are deep, which
/// is why this is not small, and why it grows with the program: code that
/// is a million brackets deep has a type that is.)
///
/// The types are not there to be measured: most of such a type is in the
/// values of its variables, each written once and used in many places, so
/// it is the work on a type that is counted.
const GUESSED_SIZE: usize = 1 << 17;
const GUESSED_PER_NODE: usize = 4;

/// In a debug build, what "High stacks" leaves undone is done all the same,
/// to see that nothing comes of it, while no more variables than this have
/// been given a value (so that a debug build is not slow where it need not
/// be).
const CHECKED_TRAIL: usize = 1 << 13;

/// How many variables may have been given a value since a piece of code was
/// begun, and how many types their values may be made of, for the values to
/// be looked through when the piece is joined on (see "High stacks").
const LOOKED_THROUGH: usize = 64;

/// How many variables that each stand for the next there may be before a
/// short cut is made (see `Checker::vprune`).
const LONG_CHAIN: usize = 4;

pub struct Checker {
    count: usize,
    /// value type variable -> type
    vsub: HashMap<Name, Type>,
    /// for each variable whose value is a declared type with arguments: the
    /// variables that were free in the value when it was given.  (What is
    /// free in it now is what is free in those.  A declared type inside
    /// another, inside another, is a chain of such variables, and finding
    /// what is free at one end must not mean walking to the other.)
    within: HashMap<Name, VarSet>,
    /// the variables whose set in `within` is without the variables for the
    /// types of numbers that were free in the value
    numbered: HashSet<Name>,
    /// while the free variables of a value are found for `unify`: whether a
    /// variable for the type of a number was met, and left out
    plain: Cell<Option<bool>>,
    /// row variable -> stack
    rsub: HashMap<Name, StackType>,
    /// the variables given a value so far, in order (see `undo`)
    trail: Vec<Key>,
    /// rigid row names
    row_skolems: HashSet<Name>,
    /// how many quote literals and groups of definitions the code being
    /// inferred is inside of (see "levels" below)
    level: u32,
    /// the level of each variable, by the number in its name
    levels: Vec<u32>,
    /// the variables whose level was lowered, with the level each had, in
    /// order (see `undo`)
    lowered: Vec<(usize, u32)>,
    /// identity of a binder -> Binding, for words whose group is done
    solved: HashMap<usize, Rc<Binding>>,
    builtins: Option<Rc<Env>>,
    scopes: Scopes,
    records: Records,
    /// the least `floor` of the bindings referred to since the set of words
    /// being inferred was begun, and their own places if they vary
    reach: usize,
    /// how many sets of words are being inferred, one inside the other
    inferring: usize,
    /// the kept types, by the identity of the binder of the first word, the
    /// latest last
    kept: HashMap<usize, Vec<Rc<Kept>>>,
    /// the sets of words inside other words that have been met, by the
    /// identity of the binder of the first word
    met: HashSet<usize>,
    /// the sets of words being inferred apart from their surroundings, each
    /// inside the one before
    apart: Vec<Apart>,
    declared: Declared,
    /// the uses of shared field names that are not settled yet, in the
    /// order they were met
    /// the variables for the types of numbers that were made (see
    /// `number`)
    open_numbers: Vec<Name>,
    pending: Vec<Pending>,
    /// the candidates of each overloaded reference, by the name it was given
    overloads: HashMap<String, Vec<String>>,
    /// for the candidates of those that imports brought in, the numbers of
    /// the imports; and the imports as they were written
    origins: Origins,
    imports: Vec<String>,
    /// the overloaded references that have each word as a candidate
    over_by_cand: HashMap<String, Vec<String>>,
    /// the word that each overloaded reference turned out to mean
    resolved: HashMap<String, String>,
    /// the words whose type is not even guessed yet (first pass)
    unknown: HashSet<String>,
    /// those of them that a reference could have meant in this pass
    blind: HashSet<String>,
    /// how many overloaded uses on `pending` are not settled
    waiting: usize,
    /// for each set of words being inferred, how long `pending` was before
    /// and how many overloaded uses there had been
    pend_floor: Vec<(usize, usize)>,
    /// the numbers of the overloaded uses that are to be looked at again:
    /// something they were waiting for has become known
    dirty: BTreeSet<usize>,
    /// for a variable without a value, the uses that wait for it
    watch: HashMap<Key, Vec<usize>>,
    /// how much of `trail` has been gone through for `watch`
    seen: usize,
    /// how many overloaded uses there have been
    uses: usize,
    /// where on `pending` each overloaded use is, by its number
    over_at: HashMap<usize, usize>,
    /// the numbers of the uses that are neither settled nor closed
    open: BTreeSet<usize>,
    /// the words whose definitions the code being inferred is in, the
    /// innermost last
    defining: Vec<String>,
    /// the sets of recursive words being inferred with a guess that a pass
    /// came up with, each inside the one before: the names of their words
    /// without a declared type
    guessing: Vec<String>,
    /// how many types such a type may be made of (see `GUESSED_SIZE`)
    most: usize,
    /// has one outgrown that?
    outgrown: Cell<bool>,
    /// the least number of a variable that was given a value with a younger
    /// variable free in it, since this was last put back to `usize::MAX`
    /// (see "High stacks")
    oldest: usize,
    /// for a variable that leads to others, one of those that have a value
    /// (see "Short cuts")
    short: RefCell<HashMap<Name, Name>>,
    /// are there any?
    cuts: Cell<bool>,
    /// the same for row variables
    row_short: RefCell<HashMap<Name, Name>>,
    row_cuts: Cell<bool>,
    /// how many row variables `split` has made
    splits: usize,
    /// the row variables that `split` made two of, in order: how many
    /// variables had been given a value by then, the row variable and the
    /// new one (see `undo`)
    split_rows: Vec<(usize, Name, Name)>,
    /// while the effect of a piece of code is joined to that of the code
    /// before it (`join`): what was so when the piece was begun; otherwise
    /// `Began::NEVER`
    since: Began,
    /// the words whose types are declared with `#type`, by their new names:
    /// in scope everywhere, like the built-in ones
    forward: HashMap<String, Rc<Binding>>,
    /// the stack that a program starts with, once its first word has been
    /// met (see "The program's own line")
    ground: Option<Name>,
    /// the stack that each statement outside all brackets left, and the
    /// names that the statement binds
    marks: Vec<(Name, String)>,
    /// the new name of `main`, if the program has one to call
    entry: Option<String>,
}

impl Default for Checker {
    fn default() -> Self {
        Checker::new()
    }
}

/// Something still to be visited in a traversal that follows the
/// substitution.
enum Walk<'a> {
    Type(&'a Type),
    Row(&'a Name),
    /// a value type variable
    Var(&'a Name),
}

/// What `Checker::build` is building a copy of.
#[derive(Clone, Copy)]
enum Source<'a> {
    Func(&'a FuncType),
    /// a polymorphic function type: its quantified variables and its body
    Poly(&'a VarSet, &'a FuncType),
    /// a declared type with arguments
    App(&'a TypeApp),
}

/// A type that `Checker::build` is building: a function type, one stack
/// after the other, or a declared type, whose arguments are built like the
/// items of a stack.
struct Copying<'a> {
    src: Source<'a>,
    /// the input stack, once it is complete
    input: Option<StackType>,
    /// the row of the stack being built
    row: Name,
    /// the items still to copy into it, the next one last
    todo: Vec<&'a Type>,
    /// the items copied so far
    items: Vec<Type>,
}

/// What `Checker::build` built.
enum Built {
    Func(FuncType),
    Type(Type),
}

/// Something that matching two types still has to do.
enum Job {
    Relate(Type, Type, Relation),
    Stacks(StackType, StackType, Relation),
    /// What is left of two stacks after their items have been matched.
    Rest(StackType, StackType, Relation),
    /// `a` is supplied where the polymorphic `e` is expected.
    Poly(Type, Type),
    /// The end of that: the function types have been matched.
    PolyEnd { a: Type, e: Type, rigids: VarSet },
}

impl Checker {
    pub fn new() -> Checker {
        Checker {
            count: 0,
            vsub: HashMap::new(),
            within: HashMap::new(),
            numbered: HashSet::new(),
            plain: Cell::new(None),
            guessing: Vec::new(),
            most: GUESSED_SIZE,
            outgrown: Cell::new(false),
            rsub: HashMap::new(),
            trail: Vec::new(),
            row_skolems: HashSet::new(),
            level: 0,
            levels: vec![0],
            lowered: Vec::new(),
            solved: HashMap::new(),
            builtins: None,
            scopes: Scopes::default(),
            records: Records::new(),
            reach: FIXED,
            inferring: 0,
            kept: HashMap::new(),
            met: HashSet::new(),
            apart: Vec::new(),
            declared: Declared::default(),
            open_numbers: Vec::new(),
            pending: Vec::new(),
            overloads: HashMap::new(),
            origins: HashMap::new(),
            imports: Vec::new(),
            over_by_cand: HashMap::new(),
            resolved: HashMap::new(),
            unknown: HashSet::new(),
            blind: HashSet::new(),
            waiting: 0,
            pend_floor: Vec::new(),
            dirty: BTreeSet::new(),
            watch: HashMap::new(),
            seen: 0,
            uses: 0,
            over_at: HashMap::new(),
            open: BTreeSet::new(),
            defining: Vec::new(),
            oldest: usize::MAX,
            short: RefCell::new(HashMap::new()),
            cuts: Cell::new(false),
            row_short: RefCell::new(HashMap::new()),
            row_cuts: Cell::new(false),
            splits: 0,
            split_rows: Vec::new(),
            since: Began::NEVER,
            forward: HashMap::new(),
            ground: None,
            marks: Vec::new(),
            entry: None,
        }
    }

    fn name(&mut self, prefix: char) -> Name {
        self.name_at(prefix, self.level)
    }

    /// A new name for a variable of the level `level`.
    fn name_at(&mut self, prefix: char, level: u32) -> Name {
        self.count += 1;
        self.levels.push(level);
        format!("{}{}", prefix, self.count).into()
    }

    // Levels
    //
    // The type of a quote literal or of a word is generalised over the
    // variables in it that are free in the type of nothing in scope.  To
    // find those without going through everything in scope, every variable
    // has a level.  It starts as the number of quote literals and groups of
    // definitions around the code that made the variable, and is lowered,
    // when a variable is given a value, to that variable's level for every
    // variable in the value.  A variable that something in scope outside a
    // quote can reach is then never above the level outside the quote, and
    // one that only the quote's own code made stays above it.

    /// The number in the name of a variable made by `name`.
    fn number(name: &Name) -> Option<usize> {
        name.get(1..)?.parse().ok()
    }

    fn level_of(&self, name: &Name) -> u32 {
        Checker::number(name).and_then(|i| self.levels.get(i)).copied().unwrap_or(0)
    }

    /// Lowers to `level` the variables that are above it.
    fn lower(&mut self, vars: &VarSet, level: u32) {
        for (_, name) in vars {
            if let Some(i) = Checker::number(name) {
                if self.levels.get(i).map_or(false, |l| *l > level) {
                    self.lowered.push((i, self.levels[i]));
                    self.levels[i] = level;
                }
            }
        }
    }

    fn fresh(&mut self) -> Name {
        self.name('#')
    }

    /// The binding of a name and its place in the list of names in scope.
    fn lookup(&self, name: &str) -> Option<(Rc<Binding>, usize)> {
        if let Some(found) = self.scopes.table.get(name).and_then(|bound| bound.last()) {
            return Some(found.clone());
        }
        if let Some(found) = self.forward.get(name) {
            return Some((found.clone(), 0));
        }
        Some((self.builtins.as_ref()?.table.get(name)?.clone(), 0))
    }

    // ------------------------------------------------------------ substitution

    /// Forgets the values of the variables that were given one since the
    /// trail was `mark.0` long, which puts the substitution back as it was
    /// then (a variable is only ever given a value once), and likewise puts
    /// the levels back.
    fn undo(&mut self, mark: (usize, usize)) {
        self.undo_but(mark, false)
    }

    /// The same; with `numbers`, the variables for the types of numbers
    /// keep their values.  That is how a pass over a set of words starts
    /// again: such a variable is one type, never any type, so what a pass
    /// found it to be the next would find again, if it went through the
    /// same code; but it does not go through the words inside whose types
    /// were kept, and what a use in one of those said of a number type
    /// would be lost.
    fn undo_but(&mut self, mark: (usize, usize), numbers: bool) {
        self.uncut();
        // (first the row variables that were made two of since are made
        // one again, the last first: the value of such a one may be older
        // than the mark)
        while self.split_rows.last().map_or(false, |(at, _, _)| *at >= mark.0) {
            let (_, row, lower) = self.split_rows.pop().expect("there is a last one");
            let mut whole = self.rsub.remove(&lower).expect("the new row variable has a value");
            let upper = self.rsub.get_mut(&row).expect("the row variable has a value");
            whole.top.append(&mut upper.top);
            *upper = whole;
        }
        for (kind, name) in self.trail.drain(mark.0..) {
            if kind == Kind::Row {
                self.rsub.remove(&name);
            } else if numbers && kind_of(&name) != 0 {
                // (its value is a number type or another such variable)
            } else {
                self.vsub.remove(&name);
                if !self.within.is_empty() {
                    self.within.remove(&name);
                    self.numbered.remove(&name);
                }
            }
        }
        while self.lowered.len() > mark.1 {
            let (i, level) = self.lowered.pop().expect("the list is longer than the mark");
            self.levels[i] = level;
        }
        self.seen = self.seen.min(self.trail.len());
    }

    fn vprune<'a>(&'a self, t: &'a Type) -> &'a Type {
        let mut end = t;
        let mut hops = 0;
        while let Type::Var(name) = end {
            match self.value_of(name) {
                Some(bound) => end = bound,
                None => break,
            }
            hops += 1;
        }
        if hops >= LONG_CHAIN {
            if let Type::Var(first) = t {
                self.shorten(first);
            }
        }
        end
    }

    // Short cuts
    //
    // A variable that is made equal to one new variable after another (the
    // type of a variable of the program that is not known yet, used n
    // times with words that take anything) comes to stand for the first,
    // which stands for the second, and so on: n variables in a row, gone
    // along from the start every time the first is looked at.  So for a
    // variable in such a row there is a short cut, to a variable further
    // along it.  The values of the variables stay as they were given.

    /// What the variable stands for, or what a variable that it leads to
    /// stands for, if it has a value.
    fn value_of<'a>(&'a self, name: &Name) -> Option<&'a Type> {
        if self.cuts.get() {
            if let Some(found) = self.short.borrow().get(name).and_then(|to| self.vsub.get(to)) {
                return Some(found);
            }
        }
        self.vsub.get(name)
    }

    /// Makes short cuts for the variables that the variable `first` leads
    /// through, to the last of them whose value is a variable.  (Not to
    /// one whose value is a type: see `within`, which is asked about that
    /// one.)
    fn shorten(&self, first: &Name) {
        let mut along: Vec<&Name> = Vec::new();
        let mut name = first;
        while let Some(Type::Var(next)) = self.value_of(name) {
            along.push(name);
            name = next;
        }
        if let Some((last, others)) = along.split_last() {
            let mut short = self.short.borrow_mut();
            for name in others {
                short.insert((*name).clone(), (*last).clone());
            }
            self.cuts.set(!short.is_empty());
        }
    }

    /// Forgets the short cuts: a variable has lost its value.
    fn uncut(&self) {
        if self.cuts.get() {
            self.short.borrow_mut().clear();
            self.cuts.set(false);
        }
        if self.row_cuts.get() {
            self.row_short.borrow_mut().clear();
            self.row_cuts.set(false);
        }
    }

    // The same goes for row variables.  One whose value is another row
    // variable with nothing on it (the stack that a function held in a
    // variable leaves, each time the function is called) is the first of
    // such a row, and has a short cut to the last of them.

    /// What the row variable stands for, or, if that is a row variable with
    /// nothing on it, what a row variable that it leads to in that way
    /// stands for; nothing if it has no value.
    fn row_value<'a>(&'a self, name: &Name) -> Option<&'a StackType> {
        if self.row_cuts.get() {
            let short = self.row_short.borrow();
            if let Some(found) = short.get(name).and_then(|to| self.rsub.get(to)) {
                return Some(found);
            }
        }
        self.rsub.get(name)
    }

    /// Makes those short cuts all the way down the stack that the row
    /// variable `first` stands for.
    fn shorten_all_rows(&self, first: &Name) {
        let mut name = first;
        let mut empty = 0;
        let mut start = first;
        while let Some(under) = self.row_value(name) {
            if under.top.is_empty() {
                if empty == 0 {
                    start = name;
                }
                empty += 1;
            } else {
                if empty >= LONG_CHAIN {
                    self.shorten_rows(start);
                }
                empty = 0;
            }
            name = &under.row;
        }
        if empty >= LONG_CHAIN {
            self.shorten_rows(start);
        }
    }

    /// Makes short cuts for the row variables that `first` leads through
    /// whose values are row variables with nothing on them, to the last of
    /// those.
    fn shorten_rows(&self, first: &Name) {
        let mut along: Vec<&Name> = Vec::new();
        let mut name = first;
        while let Some(under) = self.row_value(name) {
            if !under.top.is_empty() {
                break;
            }
            along.push(name);
            name = &under.row;
        }
        if let Some((last, others)) = along.split_last() {
            let mut short = self.row_short.borrow_mut();
            for name in others {
                short.insert((*name).clone(), (*last).clone());
            }
            self.row_cuts.set(!short.is_empty());
        }
    }

    /// The row a stack ends in and the items known to be on it, bottom
    /// first.
    fn stack_items<'a>(&'a self, s: &'a StackType) -> (&'a Name, Vec<&'a Type>) {
        let mut row = &s.row;
        // the parts of the stack, the top one first
        let mut parts: Vec<&'a [Type]> = vec![&s.top];
        let mut empty = 0;
        while let Some(r) = self.row_value(row) {
            if r.top.is_empty() {
                empty += 1;
            } else {
                parts.push(&r.top);
            }
            row = &r.row;
        }
        if empty >= LONG_CHAIN {
            self.shorten_all_rows(&s.row);
        }
        let mut items = Vec::with_capacity(parts.iter().map(|p| p.len()).sum());
        for part in parts.into_iter().rev() {
            items.extend(part);
        }
        (row, items)
    }

    fn sprune(&self, s: &StackType) -> StackType {
        if !self.rsub.contains_key(&s.row) {
            return s.clone();
        }
        let (row, items) = self.stack_items(s);
        StackType { row: row.clone(), top: items.into_iter().cloned().collect() }
    }

    /// The number of items known to be on a stack.
    fn height(&self, s: &StackType) -> usize {
        self.stack_items(s).1.len()
    }

    fn resolve_stack(&self, s: &StackType) -> StackType {
        let unused = StackType { row: s.row.clone(), top: Vec::new() };
        let mut f = self.resolve_func(&FuncType { input: s.clone(), output: unused.clone() });
        std::mem::replace(&mut f.input, unused)
    }

    /// A copy of a stack (see `copy_func`).
    fn copy_whole_stack(&self, s: &StackType, m: &HashMap<Key, Type>) -> StackType {
        // (no variable has the empty name)
        let unused = StackType::new("", Vec::new());
        let mut f = self.copy_func(&FuncType { input: s.clone(), output: unused.clone() }, m);
        std::mem::replace(&mut f.input, unused)
    }

    /// A copy of what a variable was found to be (see `copy_func`).
    fn copy_found(&self, found: &Found, m: &HashMap<Key, Type>) -> Found {
        match found {
            Found::Type(t) => Found::Type(self.copy(t, m)),
            Found::Stack(s) => Found::Stack(self.copy_whole_stack(s, m)),
        }
    }

    /// What a variable is now.
    fn found(&self, kind: Kind, name: &Name) -> Found {
        match kind {
            Kind::Row => Found::Stack(self.copy_whole_stack(&bare(name), &HashMap::new())),
            _ => Found::Type(self.resolve(&Type::Var(name.clone()))),
        }
    }

    fn resolve_func(&self, f: &FuncType) -> FuncType {
        self.copy_func(f, &HashMap::new())
    }

    fn resolve(&self, t: &Type) -> Type {
        self.copy(t, &HashMap::new())
    }

    /// Adds to `acc` the free variables of what is in `work`: rows (rigid
    /// ones included), value variables and rigid value types.
    fn ftv_walk<'a>(&'a self, work: Vec<Walk<'a>>, acc: &mut VarSet) {
        self.ftv_above(work, acc, None)
    }

    /// The same, but if a level is given, without what the variables that
    /// have a value and are at that level or below it stand for: nothing in
    /// the value of a variable is above the variable's own level (see
    /// "Levels"), so no variable above the level is left out.
    fn ftv_above<'a>(&'a self, mut work: Vec<Walk<'a>>, acc: &mut VarSet, level: Option<u32>) {
        // (a row variable made by `split` is part of the one it was made
        // from, whose level its age gives)
        let low = |name: &Name| match (level, Checker::age(name)) {
            (Some(level), Some(i)) => self.levels.get(i).map_or(false, |l| *l <= level),
            _ => false,
        };
        let mut room = self.room();
        while let Some(item) = work.pop() {
            if room == 0 {
                // not all of them: the inference is over (see
                // `Checker::outgrew`)
                self.outgrown.set(true);
                return;
            }
            room -= 1;
            match item {
                Walk::Row(mut row) => {
                    let mut left_out = false;
                    while let Some(s) = self.row_value(row) {
                        if low(row) {
                            left_out = true;
                            break;
                        }
                        work.extend(s.top.iter().map(Walk::Type));
                        row = &s.row;
                    }
                    if !left_out {
                        acc.insert((Kind::Row, row.clone()));
                    }
                }
                Walk::Type(Type::Var(first)) | Walk::Var(first) => {
                    // along the variables it leads through
                    let (mut name, mut hops) = (first, 0);
                    loop {
                        if level.is_some() && self.vsub.contains_key(name) && low(name) {
                            // (left out)
                            break;
                        }
                        // (a set that was kept without the variables for
                        // the types of numbers that there were is of use
                        // only where they are not wanted: see `unify`)
                        let kept = match self.within.get(name) {
                            Some(vars) if !self.numbered.contains(name) => Some(vars),
                            Some(vars) if self.plain.get().is_some() => {
                                self.plain.set(Some(true));
                                Some(vars)
                            }
                            _ => None,
                        };
                        if let Some(vars) = kept {
                            // what was free in its value, as far as it still is
                            for (kind, var) in vars {
                                match kind {
                                    Kind::Row => work.push(Walk::Row(var)),
                                    Kind::Value => work.push(Walk::Var(var)),
                                    Kind::Rigid => {
                                        acc.insert((Kind::Rigid, var.clone()));
                                    }
                                }
                            }
                            break;
                        }
                        match self.value_of(name) {
                            Some(Type::Var(next)) => {
                                name = next;
                                hops += 1;
                            }
                            Some(t) => {
                                work.push(Walk::Type(t));
                                break;
                            }
                            None => {
                                if self.plain.get().is_some() && kind_of(name) != 0 {
                                    self.plain.set(Some(true));
                                } else {
                                    acc.insert((Kind::Value, name.clone()));
                                }
                                break;
                            }
                        }
                    }
                    if hops >= LONG_CHAIN {
                        self.shorten(first);
                    }
                }
                Walk::Type(t) => match t {
                    Type::Var(_) => unreachable!("a variable is dealt with above"),
                    Type::Skolem(name) => {
                        acc.insert((Kind::Rigid, name.clone()));
                    }
                    Type::Atom(_) => {}
                    Type::App(a) => work.extend(a.args.iter().map(Walk::Type)),
                    Type::Func(f) => {
                        for s in [&f.input, &f.output] {
                            work.push(Walk::Row(&s.row));
                            work.extend(s.top.iter().map(Walk::Type));
                        }
                    }
                    Type::Forall(p) if !self.sound(p) => {
                        // the long way: the variables left when every value
                        // has been put in
                        let resolved = Poly::new(p.vars.clone(), self.resolve_func(&p.body));
                        acc.extend(resolved.written().iter().cloned());
                    }
                    // the quantified variables stand for nothing, so only
                    // the others can lead anywhere
                    Type::Forall(p) => {
                        for (kind, name) in p.written() {
                            match kind {
                                Kind::Row => work.push(Walk::Row(name)),
                                Kind::Value => match self.vsub.get(name) {
                                    Some(t) => work.push(Walk::Type(t)),
                                    None => {
                                        acc.insert((Kind::Value, name.clone()));
                                    }
                                },
                                Kind::Rigid => {
                                    acc.insert((Kind::Rigid, name.clone()));
                                }
                            }
                        }
                    }
                },
            }
        }
    }

    fn ftv_stack(&self, s: &StackType, acc: &mut VarSet) {
        let mut work = vec![Walk::Row(&s.row)];
        work.extend(s.top.iter().map(Walk::Type));
        self.ftv_walk(work, acc);
    }

    fn ftv_func(&self, f: &FuncType, acc: &mut VarSet) {
        self.ftv_stack(&f.input, acc);
        self.ftv_stack(&f.output, acc);
    }

    fn ftv(&self, t: &Type, acc: &mut VarSet) {
        self.ftv_walk(vec![Walk::Type(t)], acc);
    }

    fn free(&self, t: &Type) -> VarSet {
        let mut acc = VarSet::new();
        self.ftv(t, &mut acc);
        acc
    }

    fn free_func(&self, f: &FuncType) -> VarSet {
        let mut acc = VarSet::new();
        self.ftv_func(f, &mut acc);
        acc
    }

    fn free_stack(&self, s: &StackType) -> VarSet {
        let mut acc = VarSet::new();
        self.ftv_stack(s, &mut acc);
        acc
    }

    /// The free variables of the types of the variables in scope (in a debug
    /// build).
    fn env_free(&self) -> VarSet {
        let mut acc = VarSet::new();
        let stood = self.apart.iter().flat_map(|apart| apart.needs.iter().map(|held| &held.like));
        for b in self.scopes.open.iter().chain(stood) {
            acc.extend(self.free(&b.ty).into_iter().filter(|k| !b.quantified.contains(k)));
        }
        acc
    }

    /// The variables of `f`, the type of code at the level being left, that
    /// are free in the type of nothing in scope outside it.
    fn generalizable(&self, f: &FuncType) -> VarSet {
        let mut free = self.free_func(f);
        // (the type of a number that is not known yet is one type, to be
        // known later, and not any type: see "Number types")
        let open = |kind: &Kind, name: &Name| *kind == Kind::Value && kind_of(name) != 0;
        free.retain(|(kind, name)| self.level_of(name) >= self.level && !open(kind, name));
        if cfg!(debug_assertions) && self.scopes.open.len() + self.stood() <= 64 {
            // the definition, which the levels are a quick way to (checked
            // where it is not too slow a way)
            // (the types that a field is still to be taken from, or is, are
            // kept from being generalised by their levels alone)
            let mut bound = self.env_free();
            for use_ in &self.pending {
                self.pending_vars(use_, &mut bound);
            }
            let slow: VarSet =
                self.free_func(f).into_iter().filter(|k| !bound.contains(k) && !open(&k.0, &k.1)).collect();
            // (not all the variables were looked for where a type has
            // outgrown what a type may be: see `Checker::outgrew`)
            assert!(free == slow || self.outgrown.get(), "levels disagree with the variables in scope");
        }
        free
    }

    /// How many names have something standing in for them.
    fn stood(&self) -> usize {
        self.apart.iter().map(|apart| apart.needs.len()).sum()
    }

    fn known(&self, key: &Key) -> bool {
        match key.0 {
            Kind::Row => self.rsub.contains_key(&key.1),
            Kind::Value => self.vsub.contains_key(&key.1),
            Kind::Rigid => false,
        }
    }

    /// Do the quantified variables of the polymorphic type stand for
    /// nothing, as quantified variables should?  One can have been given a
    /// value all the same, where a type that it is free in was matched with
    /// something: the type found for a word quantifies the variables that
    /// stand for the `any`s of the word's declared type, and is then checked
    /// against that type.
    fn sound(&self, p: &Poly) -> bool {
        !p.vars.iter().any(|key| self.known(key))
    }

    /// Would a copy of the polymorphic type be the type itself?  It is if
    /// none of the variables written in it has a value or is to be replaced.
    fn unchanged(&self, p: &Poly, m: &HashMap<Key, Type>) -> bool {
        self.sound(p) && p.written().iter().all(|key| !self.known(key) && !m.contains_key(key))
    }

    /// The start of the copy of a stack: its row, and its items, the bottom
    /// one last.
    fn copy_stack<'a>(
        &'a self,
        s: &'a StackType,
        m: &HashMap<Key, Type>,
    ) -> (Name, Vec<&'a Type>) {
        let (row, mut items) = self.stack_items(s);
        items.reverse();
        // a row is replaced by the name of the variable it is mapped to
        let row = match m.get(&(Kind::Row, row.clone())) {
            Some(Type::Var(name)) | Some(Type::Skolem(name)) => name.clone(),
            _ => row.clone(),
        };
        (row, items)
    }

    fn copying<'a>(&'a self, src: Source<'a>, m: &HashMap<Key, Type>) -> Copying<'a> {
        let (row, todo) = match src {
            Source::Func(f) | Source::Poly(_, f) => self.copy_stack(&f.input, m),
            // (a declared type has no row; its arguments are copied in order)
            Source::App(a) => (a.name.clone(), a.args.iter().rev().collect()),
        };
        Copying { src, input: None, row, todo, items: Vec::new() }
    }

    /// A copy of what `first` is of, with the variables in `m` (keyed like
    /// ftv) replaced and those that have a value replaced by it.
    fn build<'a>(&'a self, first: Copying<'a>, m: &HashMap<Key, Type>) -> Built {
        // while the type of a recursive word is a guess, how many more
        // types this one may be made of
        let mut room = self.room();
        let whole = first.src;
        // the types being built, each for the one before
        let mut building = vec![first];
        // an item that is ready for the type being built
        let mut done: Option<Type> = None;
        loop {
            let top = building.last_mut().expect("a type is being built");
            top.items.extend(done.take());
            if let Some(t) = top.todo.pop() {
                if room == 0 {
                    // no copy: the inference is over (see `Checker::outgrew`)
                    self.outgrown.set(true);
                    return match whole {
                        Source::Func(f) | Source::Poly(_, f) => Built::Func(f.clone()),
                        Source::App(a) => Built::Type(Type::app(&a.name, a.args.clone())),
                    };
                }
                room -= 1;
                match self.vprune(t) {
                    Type::Var(name) => {
                        done = Some(match m.get(&(Kind::Value, name.clone())) {
                            Some(t) => t.clone(),
                            None => Type::Var(name.clone()),
                        })
                    }
                    Type::Func(g) => building.push(self.copying(Source::Func(g), m)),
                    t @ Type::Forall(p) => {
                        if self.unchanged(p, m) {
                            done = Some(t.clone());
                        } else {
                            building.push(self.copying(Source::Poly(&p.vars, &p.body), m));
                        }
                    }
                    Type::App(a) if !a.args.is_empty() => {
                        building.push(self.copying(Source::App(a), m))
                    }
                    t => done = Some(t.clone()),
                }
                continue;
            }
            // the stack (or the list of arguments) being built is complete
            let items = std::mem::take(&mut top.items);
            let output = match top.src {
                Source::App(a) => {
                    building.pop();
                    let ty = Type::app(&a.name, items);
                    if building.is_empty() {
                        return Built::Type(ty);
                    }
                    done = Some(ty);
                    continue;
                }
                Source::Func(f) | Source::Poly(_, f) => &f.output,
            };
            let stack = StackType { row: top.row.clone(), top: items };
            if top.input.is_none() {
                top.input = Some(stack);
                let (row, todo) = self.copy_stack(output, m);
                top.row = row;
                top.todo = todo;
                continue;
            }
            let top = building.pop().expect("a type is being built");
            let input = top.input.expect("the input stack is complete");
            let copy = FuncType { input, output: stack };
            if building.is_empty() {
                return Built::Func(copy);
            }
            done = Some(match top.src {
                Source::Poly(vars, _) => Type::forall(vars.clone(), copy),
                _ => Type::func(copy),
            });
        }
    }

    /// A copy of a function type with the variables in `m` (keyed like ftv)
    /// replaced and those that have a value replaced by it.
    fn copy_func(&self, f: &FuncType, m: &HashMap<Key, Type>) -> FuncType {
        match self.build(self.copying(Source::Func(f), m), m) {
            Built::Func(copy) => copy,
            Built::Type(_) => unreachable!("a function type was built"),
        }
    }

    fn copy(&self, t: &Type, m: &HashMap<Key, Type>) -> Type {
        match self.vprune(t) {
            Type::Var(name) => match m.get(&(Kind::Value, name.clone())) {
                Some(t) => t.clone(),
                None => Type::Var(name.clone()),
            },
            Type::Func(f) => Type::func(self.copy_func(f, m)),
            t @ Type::Forall(p) => {
                if self.unchanged(p, m) {
                    t.clone()
                } else {
                    Type::forall(p.vars.clone(), self.copy_func(&p.body, m))
                }
            }
            Type::App(a) if !a.args.is_empty() => {
                match self.build(self.copying(Source::App(a), m), m) {
                    Built::Type(copy) => copy,
                    Built::Func(_) => unreachable!("a declared type was built"),
                }
            }
            t => t.clone(),
        }
    }

    fn fresh_map(&mut self, qvars: &VarSet) -> HashMap<Key, Type> {
        qvars
            .iter()
            .map(|k| {
                // (a variable for the type of a number stays one)
                let name = match (k.0, prefix_of(kind_of(&k.1))) {
                    (Kind::Value, Some(prefix)) => self.new_number(prefix),
                    _ => self.fresh(),
                };
                (k.clone(), Type::Var(name))
            })
            .collect()
    }

    /// A new variable for the type of a number (`%`), of an integer (`$`)
    /// or of a number with a fraction (`^`).  It is noted: one that has no type when the program has been
    /// gone through is given the type that numbers have if nothing says.
    fn new_number(&mut self, prefix: char) -> Name {
        let name = self.name(prefix);
        self.open_numbers.push(name.clone());
        name
    }

    /// Gives the variables for the types of numbers that have no type yet
    /// the one that numbers have if nothing says.  Whether any was.
    fn default_numbers(&mut self) -> Check<bool> {
        let mut any = false;
        for name in std::mem::take(&mut self.open_numbers) {
            let var = Type::Var(name);
            // (what it stands for now can be of a narrower kind)
            if let Type::Var(now) = self.vprune(&var) {
                let ty = Type::atom(default_of(kind_of(now)));
                self.solve(Job::Relate(var, ty, Relation::Unify))?;
                any = true;
            }
        }
        Ok(any)
    }

    /// Notes the type that a number written in the program, or the result
    /// of a word of arithmetic, has where it is written: `node` is where.
    /// It is noted as the types of binders are, and found again by
    /// `set_types`, which stops at a number that its type does not have
    /// and has the result of arithmetic on a narrow type looked at.
    fn note_number(&mut self, node: &Node, ty: Type) {
        let b = Binding::make(ty, true, VarSet::new(), false, FIXED);
        self.records.push(Record::Binder(number_key(node), b));
    }

    /// Replace quantified variables with fresh unknowns.
    fn instantiate_func(&mut self, qvars: &VarSet, body: &FuncType) -> FuncType {
        if qvars.is_empty() {
            return body.clone();
        }
        let m = self.fresh_map(qvars);
        self.copy_func(body, &m)
    }

    fn instantiate(&mut self, qvars: &VarSet, body: &Type) -> Type {
        if qvars.is_empty() {
            return body.clone();
        }
        let m = self.fresh_map(qvars);
        self.copy(body, &m)
    }

    /// A new rigid row (as the variable that names it) or rigid value type.
    fn rigid(&mut self, kind: Kind) -> Type {
        let name = self.name('!');
        if kind == Kind::Row {
            self.row_skolems.insert(name.clone());
            Type::Var(name)
        } else {
            Type::Skolem(name)
        }
    }

    /// Replace quantified variables with rigid types.  Returns the new body
    /// and the rigid types' ftv keys.
    fn skolemize(&mut self, qvars: &VarSet, body: &FuncType) -> (FuncType, VarSet) {
        let m: HashMap<Key, Type> = qvars.iter().map(|k| (k.clone(), self.rigid(k.0))).collect();
        let rigids = m
            .iter()
            .map(|(k, v)| {
                let name = match v {
                    Type::Var(name) | Type::Skolem(name) => name.clone(),
                    _ => unreachable!(),
                };
                (if k.0 == Kind::Row { Kind::Row } else { Kind::Rigid }, name)
            })
            .collect();
        (self.copy_func(body, &m), rigids)
    }

    /// The quantified variables of a Forall in order of first use, so that
    /// two Foralls can be compared whatever their variables are called.
    /// The items of a stack are gone through from the top down, or, if
    /// `written`, from the bottom up, which is the order they are shown in.
    fn qorder(&self, vars: &VarSet, body: &FuncType, written: bool) -> Vec<Key> {
        enum Visit<'a> {
            Type(&'a Type),
            Stack(&'a StackType),
        }
        let mut order: Vec<Key> = Vec::new();
        let mut note = |key: Key| {
            if vars.contains(&key) && !order.contains(&key) {
                order.push(key);
            }
        };
        // what is still to be visited, the next thing last: the input
        // before the output, and a row before the items above it
        let mut work = vec![Visit::Stack(&body.output), Visit::Stack(&body.input)];
        let mut room = self.room();
        while let Some(visit) = work.pop() {
            if room == 0 {
                self.outgrown.set(true);
                break;
            }
            room -= 1;
            match visit {
                Visit::Stack(s) => {
                    let (row, items) = self.stack_items(s);
                    note((Kind::Row, row.clone()));
                    if written {
                        work.extend(items.into_iter().rev().map(Visit::Type));
                    } else {
                        work.extend(items.into_iter().map(Visit::Type));
                    }
                }
                Visit::Type(t) => match self.vprune(t) {
                    Type::Var(name) => note((Kind::Value, name.clone())),
                    Type::Func(f) => {
                        work.push(Visit::Stack(&f.output));
                        work.push(Visit::Stack(&f.input));
                    }
                    t @ Type::Forall(p) => {
                        // nothing to find where none of the variables is free
                        if !self.free(t).is_disjoint(vars) {
                            work.push(Visit::Stack(&p.body.output));
                            work.push(Visit::Stack(&p.body.input));
                        }
                    }
                    Type::App(a) => work.extend(a.args.iter().rev().map(Visit::Type)),
                    _ => {}
                },
            }
        }
        order
    }

    // ------------------------------------------------------------ unification

    /// Works through `first` and everything it leads to.
    ///
    /// An error inside the check of a polymorphic type (`Job::Poly`) is
    /// reported as that check failing, with the error as the reason, and
    /// that again by the checks around it.  The jobs of a check sit above
    /// its `PolyEnd`, so the checks that an error is inside of are the
    /// `PolyEnd`s still waiting.
    fn solve(&mut self, first: Job) -> Check<()> {
        let mut jobs = vec![first];
        let mut room = self.room().saturating_mul(4);
        while let Some(job) = jobs.pop() {
            if room == 0 {
                self.outgrown.set(true);
                self.outgrew()?;
            }
            room -= 1;
            let step = match job {
                Job::Relate(p, q, Relation::Unify) => self.unify(&p, &q, &mut jobs),
                Job::Relate(p, q, Relation::Subsume) => self.subsume(&p, &q, &mut jobs),
                Job::Stacks(p, q, relation) => {
                    self.match_stack(&p, &q, relation, &mut jobs);
                    Ok(())
                }
                Job::Rest(p, q, relation) => self.match_rest(p, q, relation, &mut jobs),
                Job::Poly(a, e) => self.check_poly(&a, &e, &mut jobs),
                Job::PolyEnd { a, e, rigids } => self.check_escape(&a, &e, &rigids),
            };
            // (what the rest would be matched against is no copy)
            self.outgrew()?;
            if let Err(mut err) = step {
                while let Some(job) = jobs.pop() {
                    if let Job::PolyEnd { a, e, .. } = job {
                        let (sa, se) = self.showall(&a, &e);
                        err = format!("{} is not as polymorphic as {}\n  ({})", sa, se, err);
                    }
                }
                return Err(err);
            }
        }
        Ok(())
    }

    /// How many types a type may be made of here (see `GUESSED_SIZE`).
    fn room(&self) -> usize {
        if self.guessing.is_empty() {
            usize::MAX
        } else if self.outgrown.get() {
            0
        } else {
            self.most
        }
    }

    /// The error if a type has outgrown `Checker::most`: the guessed types
    /// of the recursive words lead nowhere.
    fn outgrew(&self) -> Check<()> {
        if !self.outgrown.get() {
            return Ok(());
        }
        let stuck = self.guessing.last().expect("the type of a recursive word is a guess");
        Err(format!("Cannot infer a type for the recursive word(s) {}; declare one", stuck))
    }

    /// Make two value types equal.
    fn unify(&mut self, a: &Type, b: &Type, jobs: &mut Vec<Job>) -> Check<()> {
        let (mut a, mut b) = (self.vprune(a).clone(), self.vprune(b).clone());
        let mut swapped = false;
        if !matches!(a, Type::Var(_)) && matches!(b, Type::Var(_)) {
            std::mem::swap(&mut a, &mut b);
            swapped = true;
        }
        // A variable that stands for the type of a number (`types::kind_of`)
        // is given no other type, and of two variables the one that can
        // stand for more is the one given a value.  What is said of a type
        // that is no number's is what was said when the type of every
        // number was the one that the variable is if nothing says.
        match (&a, &b) {
            (Type::Var(x), Type::Var(y)) => {
                // (of two for numbers, the later made is given the earlier:
                // the many numbers of a long literal then each stand for
                // one variable, and not each for the one before it)
                let later = kind_of(x) != 0 && kind_of(y) == kind_of(x) && Checker::number(x) < Checker::number(y);
                if !agree(kind_of(x), kind_of(y)) {
                    // (an integer and a number with a fraction: what is
                    // said is what is said of the types they would be)
                    let (x, y) = (Type::atom(default_of(kind_of(x))), Type::atom(default_of(kind_of(y))));
                    return if swapped { self.unify(&y, &x, jobs) } else { self.unify(&x, &y, jobs) };
                }
                if kind_of(y) < kind_of(x) || later {
                    std::mem::swap(&mut a, &mut b);
                }
            }
            (Type::Var(x), other) if kind_of(x) != 0 => {
                if !matches!(other, Type::Atom(name) if admits(kind_of(x), name)) {
                    let number = Type::atom(default_of(kind_of(x)));
                    return if swapped { self.unify(&b, &number, jobs) } else { self.unify(&number, &b, jobs) };
                }
            }
            _ => {}
        }
        match (&a, &b) {
            (Type::Var(x), _) => {
                if a == b {
                    return Ok(());
                }
                // The free variables of the value, but for the variables
                // for the types of numbers: those are never generalised and
                // stand for no type with variables in it, so nothing that
                // is done here with the set needs them, and a literal of
                // literals of numbers, however deep, has one at each level
                // (the sets kept in `within` would be the square of that).
                // Whether there were any is noted with the set.
                self.plain.set(Some(false));
                let free = self.free(&b);
                let numbers = self.plain.replace(None) == Some(true);
                if free.contains(&(Kind::Value, x.clone())) {
                    return Err(format!(
                        "Recursive type: {} occurs in {}",
                        self.show(&a),
                        self.show(&b)
                    ));
                }
                self.lower(&free, self.level_of(x));
                self.given(x, &free);
                if numbers {
                    // (as if one of them were the last variable made)
                    self.oldest = self.oldest.min(Checker::number(x).unwrap_or(0));
                }
                self.trail.push((Kind::Value, x.clone()));
                self.vsub.insert(x.clone(), b.clone());
                if matches!(&b, Type::App(a) if !a.args.is_empty()) {
                    self.within.insert(x.clone(), free);
                    if numbers {
                        self.numbered.insert(x.clone());
                    }
                }
                Ok(())
            }
            (Type::Skolem(_), _) | (_, Type::Skolem(_)) => {
                if a == b {
                    return Ok(());
                }
                let (sa, sb) = self.showall(&a, &b);
                Err(format!(
                    "Cannot unify {} with {}: a quantified type variable \
                     cannot be given a particular type",
                    sa, sb
                ))
            }
            (Type::Forall(pa), Type::Forall(pb)) => {
                let (oa, ob) = (self.qorder(&pa.vars, &pa.body, false), self.qorder(&pb.vars, &pb.body, false));
                if !oa.iter().map(|k| k.0).eq(ob.iter().map(|k| k.0)) {
                    let (sa, sb) = self.showall(&a, &b);
                    return Err(format!("Cannot unify {} with {}", sa, sb));
                }
                let shared: Vec<Type> = oa.iter().map(|k| self.rigid(k.0)).collect();
                let ma = oa.into_iter().zip(shared.iter().cloned()).collect();
                let mb = ob.into_iter().zip(shared.iter().cloned()).collect();
                let (ca, cb) = (self.copy_func(&pa.body, &ma), self.copy_func(&pb.body, &mb));
                unify_func(&ca, &cb, jobs);
                Ok(())
            }
            (Type::Func(fa), Type::Func(fb)) => {
                unify_func(fa, fb, jobs);
                Ok(())
            }
            (Type::Atom(x), Type::Atom(y)) if x == y => Ok(()),
            (Type::App(x), Type::App(y)) if x.name == y.name && x.args.len() == y.args.len() => {
                // the same declared type: the same arguments
                for (p, q) in x.args.iter().zip(&y.args).rev() {
                    jobs.push(Job::Relate(p.clone(), q.clone(), Relation::Unify));
                }
                Ok(())
            }
            (Type::Forall(..), Type::Func(_)) => {
                let (sa, sb) = self.showall(&a, &b);
                Err(format!("Cannot unify polymorphic {} with monomorphic {}", sa, sb))
            }
            (Type::Func(_), Type::Forall(..)) => {
                let (sb, sa) = self.showall(&b, &a);
                Err(format!("Cannot unify polymorphic {} with monomorphic {}", sb, sa))
            }
            _ => {
                let (sa, sb) = self.showall(&a, &b);
                Err(format!("Cannot unify {} with {}", sa, sb))
            }
        }
    }

    /// Check that a value of type `actual` may be used where `expected` is
    /// wanted, instantiating polymorphic actual types and checking that
    /// actual types are polymorphic enough for polymorphic expected ones.
    fn subsume(&mut self, actual: &Type, expected: &Type, jobs: &mut Vec<Job>) -> Check<()> {
        let (mut a, mut e) = (self.vprune(actual).clone(), self.vprune(expected).clone());
        // (a variable for the type of a number is that type where the other
        // side is not the type of a number: see `unify`)
        let number = |t: &Type| match t {
            Type::Var(x) => kind_of(x),
            _ => 0,
        };
        let other = |t: &Type, kind: u8| !matches!(t, Type::Var(_)) && !matches!(t, Type::Atom(n) if admits(kind, n));
        if number(&a) != 0 && other(&e, number(&a)) {
            a = Type::atom(default_of(number(&a)));
        } else if number(&e) != 0 && other(&a, number(&e)) {
            e = Type::atom(default_of(number(&e)));
        }
        match (&a, &e) {
            (Type::Var(_), Type::Forall(..)) => self.unify(&a, &e, jobs),
            (_, Type::Forall(..)) => self.check_poly(&a, &e, jobs),
            (Type::Forall(p), _) => {
                if !matches!(e, Type::Var(_) | Type::Func(_)) {
                    let (sa, se) = self.showall(&a, &e);
                    return Err(format!("Cannot unify {} with {}", sa, se));
                }
                let inst = Type::func(self.instantiate_func(&p.vars, &p.body));
                jobs.push(Job::Relate(inst, e.clone(), Relation::Subsume));
                Ok(())
            }
            (Type::Func(fa), Type::Func(fe)) => {
                subsume_func(fa, fe, jobs);
                Ok(())
            }
            _ => self.unify(&a, &e, jobs),
        }
    }

    /// `a` is supplied where the polymorphic function type `e` is expected:
    /// a must work for every choice of e's quantified variables.
    fn check_poly(&mut self, a: &Type, e: &Type, jobs: &mut Vec<Job>) -> Check<()> {
        let expected = match e {
            Type::Forall(p) => p,
            _ => unreachable!("check_poly expects a polymorphic type"),
        };
        if !matches!(a, Type::Forall(..) | Type::Func(_)) {
            let (sa, se) = self.showall(a, e);
            return Err(format!("Cannot unify {} with {}", sa, se));
        }
        let (body, rigids) = self.skolemize(&expected.vars, &expected.body);
        let inst = match a {
            Type::Forall(p) => self.instantiate_func(&p.vars, &p.body),
            Type::Func(f) => (**f).clone(),
            _ => unreachable!(),
        };
        jobs.push(Job::PolyEnd { a: a.clone(), e: e.clone(), rigids });
        subsume_func(&inst, &body, jobs);
        Ok(())
    }

    /// The end of `check_poly`: none of the rigid types that stood for e's
    /// quantified variables may have got into a or e.
    fn check_escape(&mut self, a: &Type, e: &Type, rigids: &VarSet) -> Check<()> {
        let mut seen = self.free(a);
        self.ftv(e, &mut seen);
        if rigids.iter().any(|k| seen.contains(k)) {
            let (sa, se) = self.showall(a, e);
            return Err(format!(
                "{} is not as polymorphic as {}: its type is fixed by its surroundings.\n  \
                 (A polymorphic argument must be a quote literal, or a quote around a \
                 polymorphic word, passed directly.)",
                sa, se
            ));
        }
        Ok(())
    }

    // High stacks
    //
    // Code that leaves n values on the stack is n pieces of code, the
    // effect of each joined to the effect of all those before it (`then`):
    // what they leave is matched with what the piece takes, and the rest of
    // it becomes the value of the row variable of the piece.  If that meant
    // going through the rest, to copy it or to look for the row variable in
    // it, n values would take n * n steps, and they would take as much
    // memory if each row variable had the whole stack as its value.  So:
    //
    //   * two stacks are matched from the top down, as far as both have
    //     items, without looking at what is under them (`match_stack`);
    //   * the value of a row variable is what was left as it was found: a
    //     few items and the row variable under them, which has a value of
    //     its own (`settled`), and where what is left is part of the value
    //     of a row variable, that one is made two of (`split`);
    //   * the row variable of the piece is not looked for in what it is
    //     given as its value if it cannot be there (`apart_from`), and the
    //     levels of the variables in the value are lowered only as far
    //     down the stack as there can be any to lower (`ftv_above`).
    //
    // It cannot be there if it is *young*, made after the piece was begun,
    // and everything written in the value is *old*, and nothing old has
    // come to stand for it meanwhile: what an old variable led to when the
    // piece was begun was old, so the way from the value to a young
    // variable goes through an old variable that has been given a value
    // since.  Mostly there is none whose value has anything young in it,
    // which `oldest` tells: it is the least number of a variable that was
    // given a value in which a variable with a greater number is free,
    // since it was last put back; the code that begins a piece puts it
    // back and keeps what it was, and takes the lesser of the two when the
    // piece is joined on (`begin`, `join`).  If there is one, the values of
    // the old variables that were given one since the piece was begun are
    // looked through, if that is little work.
    //
    // None of this changes which variable is given which value, so the
    // types found are the same, down to the names of their variables.

    /// Notes that the variable `x` is given a value whose free variables
    /// are `free`.
    fn given(&mut self, x: &Name, free: &VarSet) {
        let at = Checker::number(x).unwrap_or(0);
        if at < self.oldest
            && free.iter().any(|(_, name)| Checker::number(name).map_or(false, |n| n > at))
        {
            self.oldest = at;
        }
    }

    /// Was the variable made before the piece of code being joined on was
    /// begun?
    fn old(&self, name: &Name) -> bool {
        Checker::age(name).map_or(true, |n| n <= self.since.count)
    }

    /// The number of a variable, or for a row variable made by `split` the
    /// number of the variable it was made from: what tells how old it is.
    fn age(name: &Name) -> Option<usize> {
        match name.strip_prefix('~') {
            Some(rest) => rest.split('~').next()?.parse().ok(),
            None => Checker::number(name),
        }
    }

    /// Is it certain that the row variable `row`, which has no value, is
    /// not free in the stack `value`?  (See "High stacks".)
    fn apart_from(&self, row: &Name, value: &StackType) -> bool {
        if self.since.count == usize::MAX || self.old(row) {
            return false;
        }
        if self.row_skolems.contains(row) || !self.old(&value.row) {
            return false;
        }
        // everything written in the value is old
        let mut todo: Vec<&Type> = value.top.iter().collect();
        while let Some(t) = todo.pop() {
            let old = match t {
                Type::Var(name) | Type::Skolem(name) => self.old(name),
                Type::Atom(_) => true,
                Type::App(a) => {
                    todo.extend(&a.args);
                    true
                }
                Type::Func(f) => {
                    todo.extend(f.input.top.iter().chain(&f.output.top));
                    self.old(&f.input.row) && self.old(&f.output.row)
                }
                // (its own variables stand for nothing, if all is well)
                Type::Forall(p) => self.sound(p) && p.written().iter().all(|(_, name)| self.old(name)),
            };
            if !old {
                return false;
            }
        }
        if self.oldest > self.since.count {
            return true;
        }
        // something old has come to stand for something young: for the
        // row, if it is in the value of an old variable given since
        let given = &self.trail[self.since.trail.min(self.trail.len())..];
        if given.len() > LOOKED_THROUGH {
            return false;
        }
        let mut left = LOOKED_THROUGH;
        let mut work: Vec<Walk> = Vec::new();
        for (kind, name) in given {
            if self.old(name) {
                match kind {
                    Kind::Row => work.extend(self.rsub.get(name).map(|s| Walk::Row(&s.row))),
                    _ => work.push(Walk::Var(name)),
                }
                if let (Kind::Row, Some(s)) = (kind, self.rsub.get(name)) {
                    work.extend(s.top.iter().map(Walk::Type));
                }
            }
        }
        while let Some(item) = work.pop() {
            if left == 0 {
                return false;
            }
            left -= 1;
            match item {
                Walk::Row(r) => {
                    if r == row {
                        return false;
                    }
                    if let Some(s) = self.rsub.get(r) {
                        work.push(Walk::Row(&s.row));
                        work.extend(s.top.iter().map(Walk::Type));
                    }
                }
                Walk::Var(name) | Walk::Type(Type::Var(name)) => {
                    work.extend(self.value_of(name).map(Walk::Type));
                }
                Walk::Type(Type::Skolem(_)) | Walk::Type(Type::Atom(_)) => {}
                Walk::Type(Type::App(a)) => work.extend(a.args.iter().map(Walk::Type)),
                Walk::Type(Type::Func(f)) => {
                    for s in [&f.input, &f.output] {
                        work.push(Walk::Row(&s.row));
                        work.extend(s.top.iter().map(Walk::Type));
                    }
                }
                Walk::Type(Type::Forall(p)) => {
                    if !self.sound(p) {
                        return false;
                    }
                    for (kind, name) in p.written() {
                        match kind {
                            Kind::Row => work.push(Walk::Row(name)),
                            Kind::Value => work.push(Walk::Var(name)),
                            Kind::Rigid => {}
                        }
                    }
                }
            }
        }
        true
    }

    /// The stack `s` in the form in which it is the value of a row
    /// variable: if it has no items of its own, its row variable has no
    /// value, or has one with items of its own.
    fn settled(&self, s: StackType) -> StackType {
        if !s.top.is_empty() {
            return s;
        }
        let mut row = &s.row;
        let mut empty = 0;
        while let Some(under) = self.row_value(row) {
            if !under.top.is_empty() {
                break;
            }
            row = &under.row;
            empty += 1;
        }
        if empty >= LONG_CHAIN {
            self.shorten_rows(&s.row);
        }
        if *row == s.row {
            return s;
        }
        bare(row)
    }

    /// Is the stack, which is `settled`, known to have an item?
    fn has_items(&self, s: &StackType) -> bool {
        !s.top.is_empty() || self.rsub.contains_key(&s.row)
    }

    /// Makes two row variables of the row variable `row`, whose value has
    /// more than `keep` items of its own: a new one that has the lowest
    /// `keep` of them, which is returned, and `row`, with the others on
    /// the new one.  What `row` stands for is what it was.
    ///
    /// (This is how part of the value of a row variable becomes the value
    /// of another without being copied: a word that leaves n values, which
    /// are then taken one after another, would have them copied n times.)
    fn split(&mut self, row: &Name, keep: usize) -> Name {
        // (not a variable like the others: it never is without a value,
        // and it is as old as the one it is part of, see `age`)
        self.splits += 1;
        let age = Checker::age(row).unwrap_or(0);
        let lower: Name = format!("~{}~{}", age, self.splits).into();
        let whole = self.rsub.get_mut(row).expect("the row variable has a value");
        let upper = whole.top.split_off(keep);
        let under = std::mem::replace(whole, StackType { row: lower.clone(), top: upper });
        self.rsub.insert(lower.clone(), under);
        self.split_rows.push((self.trail.len(), row.clone(), lower.clone()));
        lower
    }

    /// Match two stack types, relating aligned items with
    /// relation(p_item, q_item).
    fn match_stack(&mut self, p: &StackType, q: &StackType, relation: Relation, jobs: &mut Vec<Job>) {
        /// A place in a stack, on the way down from the top: the items of
        /// the part being gone through that are still to come, and the row
        /// under them.
        struct Place<'a> {
            row: &'a Name,
            part: &'a [Type],
            /// the row variable that the part is the value of, if it is
            /// not the stack's own items, and how many items that has
            of: Option<(&'a Name, usize)>,
        }
        /// What is left of a stack.
        enum Left {
            Is(StackType),
            /// what a row variable has as its value, less the upper items:
            /// so many are left
            Part(Name, usize),
        }
        impl<'a> Place<'a> {
            /// The next item down, if the stack is known to have one.
            fn item(&mut self, checker: &'a Checker) -> Option<&'a Type> {
                let (first, mut empty) = (self.row, 0);
                let mut found = true;
                while self.part.is_empty() {
                    let under = match checker.row_value(self.row) {
                        Some(under) => under,
                        None => {
                            found = false;
                            break;
                        }
                    };
                    if under.top.is_empty() {
                        empty += 1;
                    } else {
                        // (a row variable with items on it is its own value)
                        self.of = Some((self.row, under.top.len()));
                    }
                    self.part = &under.top;
                    self.row = &under.row;
                }
                if empty >= LONG_CHAIN {
                    checker.shorten_rows(first);
                }
                if found {
                    self.part.last()
                } else {
                    None
                }
            }
            fn left(&self) -> Left {
                match self.of {
                    _ if self.part.is_empty() => Left::Is(bare(self.row)),
                    None => Left::Is(StackType { row: self.row.clone(), top: self.part.to_vec() }),
                    // (all of it)
                    Some((of, all)) if all == self.part.len() => Left::Is(bare(of)),
                    Some((of, _)) => Left::Part(of.clone(), self.part.len()),
                }
            }
        }
        // stacks are aligned at the top: the items are paired from there
        // down, as far as both stacks are known to go
        let mut pairs = Vec::new();
        let mut pp = Place { row: &p.row, part: &p.top, of: None };
        let mut qp = Place { row: &q.row, part: &q.top, of: None };
        loop {
            let (pi, qi) = (pp.item(self), qp.item(self));
            match (pi, qi) {
                (Some(pi), Some(qi)) => pairs.push(Job::Relate(pi.clone(), qi.clone(), relation)),
                _ => break,
            }
            pp.part = &pp.part[..pp.part.len() - 1];
            qp.part = &qp.part[..qp.part.len() - 1];
        }
        let (pleft, qleft) = (pp.left(), qp.left());
        let mut rest = |left: Left| match left {
            Left::Is(stack) => stack,
            Left::Part(of, keep) => bare(&self.split(&of, keep)),
        };
        // matching the items may bind p.row or q.row, so the rests are
        // looked at after it
        let (prest, qrest) = (rest(pleft), rest(qleft));
        jobs.push(Job::Rest(prest, qrest, relation));
        // the top items are related first: they are the last to go on the
        // list
        jobs.extend(pairs.into_iter().rev());
    }

    fn match_rest(
        &mut self,
        prest: StackType,
        qrest: StackType,
        relation: Relation,
        jobs: &mut Vec<Job>,
    ) -> Check<()> {
        let (mut prest, mut qrest) = (self.settled(prest), self.settled(qrest));
        let (pitems, qitems) = (self.has_items(&prest), self.has_items(&qrest));
        if pitems && qitems {
            jobs.push(Job::Stacks(prest, qrest, relation));
            return Ok(());
        }
        // (one of them is a row variable without a value)
        if pitems && self.apart_from(&qrest.row, &prest) {
            // the row of a piece of code that is joined to the code before
            // it: what that code leaves is under what the piece takes
            let level = self.level_of(&qrest.row);
            let mut above = VarSet::new();
            let mut work = vec![Walk::Row(&prest.row)];
            work.extend(prest.top.iter().map(Walk::Type));
            self.ftv_above(work, &mut above, Some(level));
            self.lower(&above, level);
            if cfg!(debug_assertions) && self.trail.len() < CHECKED_TRAIL {
                let free = self.free_stack(&prest);
                assert!(
                    !free.contains(&(Kind::Row, qrest.row.clone())),
                    "a row variable is in the stack under it"
                );
                assert!(
                    // (but a variable for the type of a number, which is
                    // never generalised and has no level to speak of: see
                    // `unify`)
                    free.iter().all(|(kind, name)| {
                        self.level_of(name) <= level || (*kind == Kind::Value && kind_of(name) != 0)
                    }) || self.outgrown.get(),
                    "a variable is above the level of the row it is under"
                );
            }
            self.trail.push((Kind::Row, qrest.row.clone()));
            self.rsub.insert(qrest.row, prest);
            return Ok(());
        }
        if pitems {
            // make prest the one that is a bare row
            std::mem::swap(&mut prest, &mut qrest);
        }
        let bare = !pitems && !qitems;
        if bare && prest.row == qrest.row {
            return Ok(());
        }
        if !self.row_skolems.contains(&prest.row) {
            let free = self.free_stack(&qrest);
            if free.contains(&(Kind::Row, prest.row.clone())) {
                return Err(format!(
                    "Stack depth mismatch: {} would have to contain itself",
                    self.show_stack(&qrest)
                ));
            }
            self.lower(&free, self.level_of(&prest.row));
            self.given(&prest.row, &free);
            self.trail.push((Kind::Row, prest.row.clone()));
            self.rsub.insert(prest.row, qrest);
            Ok(())
        } else if bare && !self.row_skolems.contains(&qrest.row) {
            // (prest is a bare rigid row here)
            let free = VarSet::from([(Kind::Row, prest.row.clone())]);
            self.lower(&free, self.level_of(&qrest.row));
            self.given(&qrest.row, &free);
            self.trail.push((Kind::Row, qrest.row.clone()));
            self.rsub.insert(qrest.row, prest);
            Ok(())
        } else {
            let mut namer = Namer::new(self);
            let sp = namer.stack(&self.resolve_stack(&prest));
            let sq = namer.stack(&self.resolve_stack(&qrest));
            Err(format!(
                "Stack depth mismatch: {} against {}; a quantified row \
                 variable cannot be given a particular shape",
                sp, sq
            ))
        }
    }

    // ------------------------------------------------------------ annotations

    fn annot_var(
        &mut self,
        key: Key,
        names: &mut HashMap<Key, Name>,
        bound: &HashMap<Key, Name>,
    ) -> Name {
        if let Some(name) = bound.get(&key) {
            return name.clone();
        }
        names.entry(key).or_insert_with(|| self.fresh()).clone()
    }

    /// The named type `name`, written with `args` arguments, if there is
    /// such a type: is it a declared one (and not a built-in one)?
    fn named(&self, name: &str, args: usize) -> Check<bool> {
        let params = if BUILTIN_TYPES.contains(&name) {
            0
        } else if let Some(params) = builtin_app(name) {
            // (a tuple is of any number of types)
            params.unwrap_or(args)
        } else {
            match self.declared.numbers.get(name) {
                Some(&number) => self.declared.types[number].params.len(),
                // (what the one type of numbers was called)
                None if name == "num" => {
                    return Err("Unknown type: num (the type that was num is i64: tools/numtypes.py rewrites a program)"
                        .to_string())
                }
                None => return Err(format!("Unknown type: {}", modules::written(name))),
            }
        };
        if args != params {
            let takes = match params {
                0 => "no arguments".to_string(),
                1 => "1 argument".to_string(),
                n => format!("{} arguments", n),
            };
            return Err(format!("The type {} takes {}, and is given {}", name, takes, args));
        }
        Ok(!BUILTIN_TYPES.contains(&name))
    }

    /// Convert a parsed annotation into a type.
    ///
    /// `names` holds the variables named so far in the annotation's scope and
    /// is extended as new names are met.  Row variables are named by an
    /// ordinary word, value type variables by a word beginning with ', and
    /// each `any` is a separate anonymous variable.  Any other name must be
    /// that of a type.
    fn annot(&mut self, t: Option<&Type>, names: &mut HashMap<Key, Name>) -> Check<Type> {
        /// What is being converted.
        #[derive(Clone, Copy)]
        enum Src<'a> {
            Func(&'a FuncType),
            App(&'a TypeApp),
        }
        /// A function type, or a declared type with arguments, that is being
        /// converted.
        struct Frame<'a> {
            /// the new quantified variables, if it is polymorphic
            vars: Option<VarSet>,
            /// what its quantified variables were bound to outside it
            outside: Vec<(Key, Option<Name>)>,
            src: Src<'a>,
            input: Option<StackType>,
            row: Name,
            /// the items still to convert, the next one last
            todo: Vec<&'a Type>,
            items: Vec<Type>,
        }
        let mut next = match t {
            Some(t) => Some(t),
            None => return Ok(Type::Var(self.fresh())),
        };
        // the variables of the foralls around the type being converted
        let mut bound: HashMap<Key, Name> = HashMap::new();
        let mut frames: Vec<Frame> = Vec::new();
        let mut done: Option<Type> = None;
        loop {
            if let Some(t) = next.take() {
                let (vars, outside, src) = match t {
                    Type::Func(f) => (None, Vec::new(), &**f),
                    Type::Forall(p) => {
                        let mut qvars = VarSet::new();
                        let mut outside = Vec::new();
                        for key in &p.vars {
                            let name = self.fresh();
                            qvars.insert((key.0, name.clone()));
                            outside.push((key.clone(), bound.insert(key.clone(), name)));
                        }
                        (Some(qvars), outside, &p.body)
                    }
                    Type::Atom(val) if &**val == "any" => {
                        done = Some(Type::Var(self.fresh()));
                        continue;
                    }
                    Type::Atom(val) if val.starts_with('\'') => {
                        let name = self.annot_var((Kind::Value, val.clone()), names, &bound);
                        done = Some(Type::Var(name));
                        continue;
                    }
                    Type::Atom(val) => {
                        done = Some(if self.named(val, 0)? { Type::app(val, Vec::new()) } else { t.clone() });
                        continue;
                    }
                    Type::App(a) => {
                        done = if self.named(&a.name, a.args.len())? {
                            frames.push(Frame {
                                vars: None,
                                outside: Vec::new(),
                                src: Src::App(a),
                                input: None,
                                row: a.name.clone(),
                                todo: a.args.iter().rev().collect(),
                                items: Vec::new(),
                            });
                            None
                        } else {
                            // (a built-in type in brackets)
                            Some(Type::Atom(a.name.clone()))
                        };
                        continue;
                    }
                    t => {
                        done = Some(t.clone());
                        continue;
                    }
                };
                let row = self.annot_var((Kind::Row, src.input.row.clone()), names, &bound);
                let todo = src.input.top.iter().rev().collect();
                let src = Src::Func(src);
                frames.push(Frame { vars, outside, src, input: None, row, todo, items: Vec::new() });
            }
            let top = match frames.last_mut() {
                Some(top) => top,
                None => return Ok(done.expect("a type was converted")),
            };
            top.items.extend(done.take());
            if let Some(t) = top.todo.pop() {
                next = Some(t);
                continue;
            }
            // the stack (or the list of arguments) being converted is
            // complete
            let items = std::mem::take(&mut top.items);
            let output = match top.src {
                Src::App(a) => {
                    frames.pop();
                    done = Some(Type::app(&a.name, items));
                    continue;
                }
                Src::Func(f) => &f.output,
            };
            let stack = StackType { row: top.row.clone(), top: items };
            if top.input.is_none() {
                top.input = Some(stack);
                top.row = self.annot_var((Kind::Row, output.row.clone()), names, &bound);
                top.todo = output.top.iter().rev().collect();
                continue;
            }
            let top = frames.pop().expect("a function type is being converted");
            for (key, name) in top.outside.into_iter().rev() {
                match name {
                    Some(name) => bound.insert(key, name),
                    None => bound.remove(&key),
                };
            }
            let f = FuncType { input: top.input.expect("the input is complete"), output: stack };
            done = Some(match top.vars {
                Some(vars) => Type::forall(vars, f),
                None => Type::func(f),
            });
        }
    }

    /// Checks code against the type declared for it, `code : type`, given
    /// the code's effect.
    ///
    /// A type that is not a function type says what the code leaves: one
    /// value of that type, with nothing taken from the stack.  A function
    /// type is the type of the function.  For code that runs where it is
    /// written (`runs`: a word, a bracket that is not a quote, a method
    /// call, and so on) that is its effect; for a function that is a value
    /// (a quote, a variable that holds one) it is the type of the value.
    fn declared_as(&mut self, effect: FuncType, written: &Type, runs: bool) -> Check<FuncType> {
        let declared = self.annot(Some(written), &mut HashMap::new())?;
        let expected = match declared {
            Type::Func(f) if runs => (*f).clone(),
            // (the effect of code is one type, whatever it could be made to
            // be: the quantified variables stand for what it is here)
            Type::Forall(p) if runs => self.instantiate_func(&p.vars, &p.body),
            value => self.produce(value),
        };
        self.solve(Job::Relate(Type::func(effect.clone()), Type::func(expected), Relation::Subsume))?;
        Ok(effect)
    }

    // ------------------------------------------------------------ declarations

    /// The binding of a word whose type is declared with `#type`, for the
    /// references to it that come before its definition (and, since the
    /// definition takes the declared type for its own, after it).
    fn forward_word(&mut self, name: &str, written: &Type) -> Check<Rc<Binding>> {
        let mut names = HashMap::new();
        let sig = self.annot(Some(written), &mut names)?;
        let mut vars: VarSet = names.into_iter().map(|((k, _), v)| (k, v)).collect();
        let body = match sig {
            Type::Forall(p) => {
                vars.extend(p.vars.iter().cloned());
                p.body.clone()
            }
            Type::Func(f) => (*f).clone(),
            _ => unreachable!("the parser takes only a function type"),
        };
        let binding = Binding::word(body, vars);
        if binding.varies {
            // (`any` stands for a type that is found by inference, and
            // there is nothing to infer it from where the word is used
            // before it is defined)
            return Err(format!(
                "The type declared for the word {} cannot leave anything open: write a variable \
                 where it has any",
                name.split(':').next().unwrap_or(name)
            ));
        }
        Ok(binding)
    }

    /// The type of a field of the declared type `ty`, converted.  `names`
    /// holds the variables that stand for the type's parameters, which are
    /// the only variables that may be free in it.
    fn field_type(
        &mut self,
        written: &Type,
        names: &mut HashMap<Key, Name>,
        params: &[String],
        ty: &str,
    ) -> Check<Type> {
        let field = self.annot(Some(written), names)?;
        let param = |(kind, name): &Key| *kind == Kind::Value && params.iter().any(|p| **p == **name);
        if let Some((kind, name)) = names.keys().find(|key| !param(key)) {
            return Err(if *kind == Kind::Row {
                format!(
                    "The row variable {} in the declaration of {} must be bound: write \
                     (forall {} . ...)",
                    name, ty, name
                )
            } else {
                format!("Unknown type variable {} in the declaration of {}", name, ty)
            });
        }
        // (every other free variable was written `any`)
        if self.free(&field).iter().any(|(_, name)| !name.starts_with("p.")) {
            return Err(format!("any cannot be written in the declaration of {}", ty));
        }
        Ok(field)
    }

    /// Takes in the declared types.  Returns the outermost environment with
    /// their words in it: the constructors, and the fields that one type
    /// has.  (The fields that several types have are not words with a type
    /// of their own: see "Declared types".)
    fn declare(&mut self, data: &Data, builtins: &Env) -> Check<Rc<Env>> {
        // the names first: a field can have a type that is declared later
        for ty in &data.types {
            self.declared.numbers.insert(ty.name.clone(), self.declared.types.len());
            self.declared.types.push(DeclaredType {
                name: ty.name.as_str().into(),
                // (names that the checker makes for no variable of its own)
                params: (0..ty.params.len()).map(|i| format!("p.{}", i).into()).collect(),
                ctors: ty.ctors.iter().map(|&c| data.ctors[c].name.clone()).collect(),
                fields: HashMap::new(),
            });
        }
        let mut table = builtins.table.clone();
        let row: Name = "r.".into();
        // a word from `input` to `output`, for any parameters of the type
        let word = |params: &[Name], input: Vec<Type>, output: Type| {
            let mut quantified: VarSet = params.iter().map(|p| (Kind::Value, p.clone())).collect();
            quantified.insert((Kind::Row, row.clone()));
            let effect = FuncType {
                input: StackType { row: row.clone(), top: input },
                output: StackType { row: row.clone(), top: vec![output] },
            };
            Binding::word(effect, quantified)
        };
        let value = |name: &str, params: &[Name]| {
            Type::app(name, params.iter().map(|p| Type::Var(p.clone())).collect())
        };
        for (number, ty) in data.types.iter().enumerate() {
            let params = self.declared.types[number].params.clone();
            let mut names: HashMap<Key, Name> = HashMap::new();
            for (written, param) in ty.params.iter().zip(&params) {
                names.insert((Kind::Value, written.as_str().into()), param.clone());
            }
            for &c in &ty.ctors {
                let ctor = &data.ctors[c];
                let mut fields = Vec::with_capacity(ctor.fields.len());
                for field in &ctor.fields {
                    fields.push(self.field_type(&field.ty, &mut names, &ty.params, &ty.name)?);
                }
                // the first field is on top
                let input = fields.iter().rev().cloned().collect();
                table.insert(ctor.name.clone(), word(&params, input, value(&ty.name, &params)));
                self.declared.ctors.insert(ctor.name.clone(), (number, fields));
                for name in ctor.fields.iter().filter_map(|field| field.name.as_ref()) {
                    if data.accessor(name).is_none() {
                        let partial = (ctor.name.clone(), number);
                        self.declared.partial.entry(name.clone()).or_insert(partial);
                    }
                }
            }
            for (name, written) in &ty.accessors {
                let field = self.field_type(written, &mut names, &ty.params, &ty.name)?;
                self.declared.types[number].fields.insert(name.clone(), field);
            }
        }
        for (name, types) in data.accessors() {
            match types[..] {
                [number] => {
                    let ty = &self.declared.types[number];
                    let input = vec![value(&ty.name, &ty.params)];
                    table.insert(name.clone(), word(&ty.params, input, ty.fields[name].clone()));
                }
                _ => {
                    table.remove(name);
                    self.declared.shared.insert(name.clone(), types.clone());
                }
            }
        }
        Ok(Rc::new(Env { table }))
    }

    // ------------------------------------------------------------ inference

    fn produce(&mut self, t: Type) -> FuncType {
        let row = self.fresh();
        FuncType {
            input: StackType { row: row.clone(), top: Vec::new() },
            output: StackType { row, top: vec![t] },
        }
    }

    fn identity(&mut self) -> FuncType {
        let row = self.fresh();
        FuncType {
            input: StackType { row: row.clone(), top: Vec::new() },
            output: StackType { row, top: Vec::new() },
        }
    }

    /// The effect of running f and then g.
    fn then(&mut self, mut f: FuncType, mut g: FuncType) -> Check<FuncType> {
        self.solve(Job::Stacks(f.output.clone(), g.input.clone(), Relation::Subsume))?;
        // (the fields of a function type cannot be moved out of it: see
        // its `Drop` in types.rs)
        std::mem::swap(&mut f.output, &mut g.output);
        if self.waiting > 0 {
            // (something an overloaded use waits for may be known now)
            let since = std::mem::replace(&mut self.since, Began::NEVER);
            let settled = self.settle_overloads();
            self.since = since;
            settled?;
        }
        Ok(f)
    }

    /// Begins a piece of code whose effect is to be joined to the effect
    /// of the code before it (see "High stacks"): what `join` needs.
    fn begin(&mut self) -> Began {
        Began {
            count: self.count,
            trail: self.trail.len(),
            oldest: std::mem::replace(&mut self.oldest, usize::MAX),
        }
    }

    /// The effect of running f and then g, a piece of code begun at
    /// `began`, when f was what it is now.
    fn join(&mut self, f: FuncType, g: FuncType, began: Began) -> Check<FuncType> {
        self.since = began;
        let joined = self.then(f, g);
        self.since = Began::NEVER;
        self.oldest = self.oldest.min(began.oldest);
        joined
    }

    /// The bindings of the arguments of a scope and the types of the
    /// arguments it pops.  `bound`, if given, is the binding for the first
    /// argument, which is not popped (it is a word defined by the quote
    /// before the scope).
    fn scope_bindings(
        &mut self,
        node: &Scope,
        bound: Option<Rc<Binding>>,
    ) -> Check<(Vec<(String, Rc<Binding>)>, Vec<Type>)> {
        let mut names = HashMap::new();
        let mut bindings = Vec::with_capacity(node.args.len());
        let mut argtypes = Vec::new();
        let mut bound = bound;
        for (i, a) in node.args.iter().enumerate() {
            let b = match bound.take() {
                Some(b) if i == 0 => b,
                _ => {
                    let t = self.annot(a.ty.as_ref(), &mut names)?;
                    argtypes.push(t.clone());
                    match t {
                        Type::Forall(p) => Binding::word(p.body.clone(), p.vars.clone()),
                        t => {
                            let word = matches!(t, Type::Func(_));
                            Binding::new(t, word, VarSet::new())
                        }
                    }
                }
            };
            bindings.push((a.val.clone(), b.clone()));
            self.records.push(Record::Binder(a.val.clone(), b));
        }
        Ok((bindings, argtypes))
    }

    /// Leaves a scope: its stack effect is popping its arguments, then
    /// running its body.
    fn scope_exit(
        &mut self,
        kind: ScopeKind,
        argtypes: Vec<Type>,
        mut body: FuncType,
        fields: usize,
    ) -> Check<FuncType> {
        if self.waiting > 0 && (kind == ScopeKind::Paren || kind == ScopeKind::Value || kind.literal()) {
            // nothing outside these brackets is an argument inside them:
            // what lies under an overloaded use in them is never known
            let inside = self.open.split_off(&fields);
            for id in inside {
                if let Some(over) = self.over_at.get(&id).and_then(|&i| self.pending[i].over.as_mut()) {
                    over.closed = true;
                    self.dirty.insert(id);
                }
            }
            self.settle_overloads()?;
        }
        let mut inp = self.sprune(&body.input);
        if kind == ScopeKind::Paren && !inp.top.is_empty() {
            return Err("Paren bodies cannot require arguments".to_string());
        }
        if kind.literal() {
            debug_assert!(argtypes.is_empty(), "a literal binds nothing");
            return self.collect(kind, inp, &body.output);
        }
        if kind == ScopeKind::Value {
            if !inp.top.is_empty() {
                return Err("#struct: the value of a field cannot take arguments from outside it"
                    .to_string());
            }
            let out = self.sprune(&body.output);
            if out.row != inp.row || out.top.len() != 1 {
                return Err("#struct: the value of a field must be exactly one value".to_string());
            }
        }
        inp.top.extend(argtypes.into_iter().rev());
        body.input = inp;
        Ok(body)
    }

    /// The effect of a literal `#(...)`, `#[...]` or `#{...}`, whose
    /// contents take `inp` and leave `out`: it takes nothing and leaves one
    /// value, made of everything the contents leave.
    ///
    /// How many values that is has to be known here, since it is part of the
    /// type of a tuple, and decides whether a map has a value for each key.
    /// Each value is taken as a plain value is by a variable: a quote in a
    /// literal has one type, like one that `dup` has moved.
    fn collect(&mut self, kind: ScopeKind, inp: StackType, out: &StackType) -> Check<FuncType> {
        let lit = kind.brackets();
        if !inp.top.is_empty() {
            return Err(format!("{}: the contents cannot take arguments from outside the brackets", lit));
        }
        let out = self.sprune(out);
        if out.row != inp.row {
            return Err(format!(
                "{}: cannot tell how many values the contents leave; declare a type for the code \
                 that leaves them",
                lit
            ));
        }
        // the values, the top one (the first written) first
        let mut items = Vec::with_capacity(out.top.len());
        for found in out.top.iter().rev() {
            let item = Type::Var(self.fresh());
            self.solve(Job::Relate(found.clone(), item.clone(), Relation::Subsume))?;
            items.push(item);
        }
        let ty = match kind {
            ScopeKind::Tuple => Type::app("tuple", items),
            ScopeKind::Vector => {
                let of = Type::Var(self.fresh());
                for item in items {
                    self.solve(Job::Relate(item, of.clone(), Relation::Unify)).map_err(|e| {
                        format!("{}: the values must all have the same type ({})", lit, e)
                    })?;
                }
                Type::app("vec", vec![of])
            }
            ScopeKind::Map => {
                if items.len() % 2 != 0 {
                    return Err(format!(
                        "{}: the contents must leave a value for each key, and leave {} value{}",
                        lit,
                        items.len(),
                        if items.len() == 1 { "" } else { "s" }
                    ));
                }
                let (key, value) = (Type::Var(self.fresh()), Type::Var(self.fresh()));
                for (i, item) in items.into_iter().enumerate() {
                    let (of, what) = if i % 2 == 0 { (&key, "keys") } else { (&value, "values") };
                    self.solve(Job::Relate(item, of.clone(), Relation::Unify)).map_err(|e| {
                        format!("{}: the {} must all have the same type ({})", lit, what, e)
                    })?;
                }
                Type::app("map", vec![key, value])
            }
            _ => unreachable!("not a literal"),
        };
        Ok(FuncType { input: bare(&inp.row), output: StackType { row: inp.row, top: vec![ty] } })
    }

    /// The stack effect of a literal or a word.
    fn leaf(&mut self, node: &Node) -> Check<FuncType> {
        let (effect, runs) = self.leaf_effect(node)?;
        // the type declared for it, if there is one
        let written = match node {
            Node::Literal(l) => l.ty.as_ref(),
            Node::Word(w) => w.ty.as_ref(),
            _ => None,
        };
        match written {
            Some(written) => self.declared_as(effect, written, runs),
            None => Ok(effect),
        }
    }

    /// The stack effect of a literal or a word, and whether it is code that
    /// runs (a word, a string that formats) or a value that is pushed.
    fn leaf_effect(&mut self, node: &Node) -> Check<(FuncType, bool)> {
        match node {
            Node::Literal(l) => match &l.val {
                Lit::Fmt(text) => Ok((self.format_effect(text)?, true)),
                Lit::Num(_) => {
                    // an integer of whatever integer type its use needs
                    let ty = Type::Var(self.new_number('$'));
                    self.note_number(node, ty.clone());
                    Ok((self.produce(ty), false))
                }
                Lit::Nat(_) => {
                    let ty = Type::Var(self.new_number('$'));
                    self.note_number(node, ty.clone());
                    Ok((self.produce(ty), false))
                }
                Lit::Float(_) => {
                    // one or the other type of number with a fraction
                    let ty = Type::Var(self.new_number('^'));
                    self.note_number(node, ty.clone());
                    Ok((self.produce(ty), false))
                }
                Lit::Str(_) => Ok((self.produce(Type::atom("str")), false)),
            },
            Node::Word(w) if w.val.starts_with(':') => {
                let effect = self.own_word(&w.val)?;
                // (the struct that a field is of is the type of the pointer
                // that its word takes: noted, as for a word on a pointer)
                if w.val.starts_with(crate::foreign::FIELD) {
                    self.note_number(node, effect.input.top[0].clone());
                }
                Ok((effect, true))
            }
            Node::Word(w) if crate::alphavary::overloaded(&w.val) => {
                let names = self.overloads.get(&w.val).cloned().unwrap_or_default();
                let effect = self.overloaded(w, &names)?;
                // (if it turns out to be the word of arithmetic of its name)
                if ARITHMETIC.contains(&Checker::source_name(&w.val)) {
                    if let Some(result) = effect.output.top.last() {
                        self.note_number(node, result.clone());
                    }
                }
                // (or the word on a pointer)
                if let Some(carrier) = pointed(Checker::source_name(&w.val), &effect) {
                    self.note_number(node, carrier);
                }
                Ok((effect, true))
            }
            Node::Word(w) => {
                let shared = !self.declared.shared.is_empty()
                    && self.declared.shared.contains_key(&w.val)
                    && !self.scopes.table.contains_key(&w.val);
                if shared {
                    return Ok((self.field(&w.val), true));
                }
                let (b, place) = match self.lookup(&w.val) {
                    Some(found) => found,
                    None => {
                        if let Some(effect) = self.collection_word(&w.val) {
                            return Ok((effect, true));
                        }
                        return Err(match self.declared.partial.get(&w.val) {
                            Some((ctor, ty)) => format!(
                                "Unbound word: {} (a field of {}, but not of every constructor of {} with \
                                 the same type; use #match)",
                                w.val, ctor, self.declared.types[*ty].name
                            ),
                            None => format!("Unbound word: {}", modules::written(&w.val)),
                        })
                    }
                };
                self.reach = self.reach.min(reached(&b, place));
                let b = self.outside(&w.val, b, place);
                b.used.set(true);
                let t = self.instantiate(&b.quantified, &b.ty);
                if !b.word {
                    return Ok((self.produce(t), false));
                }
                // the type of what a word of arithmetic leaves
                if place == 0 && ARITHMETIC.contains(&w.val.as_str()) && !self.forward.contains_key(&w.val) {
                    if let Type::Func(f) = &t {
                        if let Some(result) = f.output.top.last() {
                            self.note_number(node, result.clone());
                        }
                    }
                }
                // the type of the pointer that a word on a pointer is given
                // or leaves, for what it points to
                if place == 0 && POINTED.contains(&w.val.as_str()) && !self.forward.contains_key(&w.val) {
                    if let Type::Func(f) = &t {
                        if let Some(carrier) = pointed(&w.val, f) {
                            self.note_number(node, carrier);
                        }
                    }
                }
                match t {
                    Type::Func(f) => Ok((Rc::try_unwrap(f).unwrap_or_else(|f| (*f).clone()), true)),
                    _ => unreachable!("a word has a function type"),
                }
            }
            _ => unreachable!("not a leaf"),
        }
    }

    // ------------------------------------------------- the program's own line
    //
    // The statements of a program that are outside all brackets may bind
    // names and do nothing else: each takes nothing from the stack and
    // leaves nothing on it.  The parser puts a word of its own after each
    // of them (see `parser::Mode`), and one before the first.
    //
    // The stack that the program starts with is a row variable, the
    // _ground_.  The word after a statement takes whatever stack there is,
    // which is noted, and leaves the ground: the next statement starts from
    // the empty stack whatever the one before it did, so a mistake in one
    // is not met again as a mistake in the next.  A statement that takes
    // something from the stack gives the ground items, which is found at
    // the word after it.  What a statement left is looked at when the whole
    // program has been inferred, by `grounded`, and not before: a statement
    // that binds names is `value {names -> the statements after it}`, and
    // what the value leaves under the names is only known once the block
    // has been inferred.

    /// What a message calls a statement that binds `names` (each with a
    /// space before it).
    fn statement(names: &str) -> String {
        if names.is_empty() {
            "A top-level expression".to_string()
        } else {
            format!("The top-level binding of{}", names)
        }
    }

    /// The stack effect of a word that the parser put into the program.
    fn own_word(&mut self, word: &str) -> Check<FuncType> {
        // a C function: the word says its type; a library: nothing happens
        if word.starts_with(crate::foreign::WORD) {
            let row = self.fresh();
            return crate::foreign::effect(word, &row, &mut || self.fresh())
                .ok_or_else(|| format!("Internal compiler error: no C function in {}", word));
        }
        if word.starts_with(crate::foreign::LIBRARY) {
            return Ok(self.identity());
        }
        // the field of a struct of C's: a pointer to one thing for a
        // pointer to another (the type written for the word says which)
        if word.starts_with(crate::foreign::FIELD) {
            let ptr = |c: &mut Checker| Type::app("ptr", vec![Type::Var(c.fresh())]);
            let (row, from, to) = (self.fresh(), ptr(self), ptr(self));
            return Ok(FuncType { input: StackType { row: row.clone(), top: vec![from] }, output: StackType { row, top: vec![to] } });
        }
        if word == START {
            // (also what the first statement after a definition starts
            // with: there the ground is known already)
            let any = self.fresh();
            let ground = match &self.ground {
                Some(ground) => ground.clone(),
                None => {
                    let ground = self.fresh();
                    self.ground = Some(ground.clone());
                    ground
                }
            };
            return Ok(FuncType { input: bare(&any), output: bare(&ground) });
        }
        if let Some(names) = word.strip_prefix(TOP) {
            let ground = self.ground.clone().expect("a program starts with its first word");
            if !self.sprune(&bare(&ground)).top.is_empty() {
                return Err(format!(
                    "{} takes values from the stack, which is empty there",
                    Checker::statement(names)
                ));
            }
            let left = self.fresh();
            self.marks.push((left.clone(), names.to_string()));
            return Ok(FuncType { input: bare(&left), output: bare(&ground) });
        }
        if let Some(name) = word.strip_prefix(ENTRY) {
            if let Some(names) = name.strip_prefix(' ') {
                self.find_main(names)?;
            }
            return Ok(self.identity());
        }
        unreachable!("no other word has a colon in it: {}", word)
    }

    /// Finds the program's `main` among `names`, the words called `main`
    /// that are in scope where the program ends, the innermost first (or
    /// the one thing that the name means there): a word that can be called
    /// on the empty stack with the number of arguments and, on top of it,
    /// the arguments, to leave a number on top of whatever else it leaves.
    /// The number is the program's status, and what is under it is not
    /// looked at.  If there is none the program has no `main`: a word
    /// called `main` that cannot be called like that is a word like any
    /// other, and nothing is changed.
    ///
    /// A program has one `main`.  Where several words are called `main`
    /// (see "Overloaded words"), each is tried: if more than one of them
    /// can be called like that it is an error, whether or not one takes
    /// what another takes or is the more specific.
    fn find_main(&mut self, names: &str) -> Check<()> {
        let ground = match self.ground.clone() {
            Some(ground) => ground,
            None => return Ok(()),
        };
        let given = vec![Type::atom("i64"), Type::app("vec", vec![Type::atom("str")])];
        let names: Vec<&str> = names.split(' ').collect();
        let name = if names.len() == 1 {
            names[0].to_string()
        } else {
            // a program has one `main`: of the words called so, at most
            // one can be called like that
            let mut fitting: Vec<&str> = Vec::new();
            for name in names {
                let before = (self.trail.len(), self.lowered.len());
                if self.main_fits(name, &ground, given.clone()) {
                    self.undo(before);
                    fitting.push(name);
                }
            }
            match fitting[..] {
                [] => return Ok(()),
                [name] => name.to_string(),
                _ => {
                    return Err(format!(
                        "A program has one main: {} words called main can be called with the \
                         number of arguments and the arguments",
                        fitting.len()
                    ))
                }
            }
        };
        if self.main_fits(&name, &ground, given) {
            self.entry = Some(name);
            if self.waiting > 0 {
                // (what main is given may settle overloaded uses in it)
                self.settle_overloads()?;
            }
        }
        Ok(())
    }

    /// Can the word `name` be called on the ground with `given` on it, to
    /// leave a number on top?  The call is inferred as any other call is,
    /// so a `main` whose type is not as general as `(U i64 (vec str) -> V
    /// i64)` but can be made to fit where it is called (one that calls a
    /// function kept in a variable, say, which runs on one stack only) is
    /// called.  If it cannot, what was learnt on the way is forgotten.
    fn main_fits(&mut self, name: &str, ground: &Name, given: Vec<Type>) -> bool {
        let b = match self.lookup(name) {
            Some((b, _)) if b.word => b,
            _ => return false,
        };
        let before = (self.trail.len(), self.lowered.len());
        let effect = match self.instantiate(&b.quantified, &b.ty) {
            Type::Func(f) => (*f).clone(),
            _ => return false,
        };
        let given = FuncType {
            input: bare(ground),
            output: StackType { row: ground.clone(), top: given },
        };
        // (what it leaves under the number is its own affair: any stack)
        let rest = self.fresh();
        let wanted = StackType { row: rest, top: vec![Type::atom("i64")] };
        // (nothing else is done on the way: the overloaded uses that this
        // settles are looked at once the word is known to be the main)
        let fits = self.solve(Job::Stacks(given.output.clone(), effect.input.clone(), Relation::Subsume)).is_ok()
            && self.solve(Job::Stacks(effect.output.clone(), wanted, Relation::Subsume)).is_ok();
        // (a word that takes more than it is given would take it from the
        // empty stack)
        if fits && self.sprune(&bare(ground)).top.is_empty() {
            return true;
        }
        self.undo(before);
        false
    }

    /// Sees to it that every statement outside all brackets left the stack
    /// as empty as the program found it.
    ///
    /// This is done twice.  The first time, before what is still unsettled
    /// at the end of the program is settled (a field that several types
    /// have, a word that several words are called by), a stack of which
    /// nothing is known yet is passed over: it may be about to become
    /// known, and then says more than that it is not the empty one.  The
    /// last time (`last`), such a stack is made the empty one, as that of a
    /// statement that never returns can be.
    fn grounded(&mut self, last: bool) -> Check<()> {
        let ground = match self.ground.clone() {
            Some(ground) => bare(&ground),
            None => return Ok(()),
        };
        for (left, names) in self.marks.clone() {
            let left = self.sprune(&bare(&left));
            let empty = self.sprune(&ground);
            let plural = |n: usize| if n == 1 { "" } else { "s" };
            if left.row == empty.row {
                let (has, wants) = (left.top.len(), empty.top.len());
                if has > wants {
                    return Err(format!(
                        "{} leaves {} value{} on the stack; top-level code can only bind names",
                        Checker::statement(&names),
                        has - wants,
                        plural(has - wants)
                    ));
                }
                if has < wants {
                    return Err(format!(
                        "{} is {} value{} short",
                        Checker::statement(&names),
                        wants - has,
                        plural(wants - has)
                    ));
                }
                continue;
            }
            if !last {
                continue;
            }
            self.solve(Job::Stacks(left, empty, Relation::Unify)).map_err(|e| {
                format!("{} does not leave the stack empty ({})", Checker::statement(&names), e)
            })?;
        }
        if !self.sprune(&ground).top.is_empty() {
            return Err("Top-level code takes values from the stack, which is empty there".to_string());
        }
        Ok(())
    }

    /// The stack effect of a field name that several types have: it takes a
    /// value of one of them, which one is not known yet, and leaves the
    /// field (see "Declared types").
    fn field(&mut self, name: &str) -> FuncType {
        let (row, from, to) = (self.fresh(), Type::Var(self.fresh()), Type::Var(self.fresh()));
        self.takes(Taken::Field(name.to_string()), row, from, to)
    }

    /// The stack effect of a word that takes `taken` from a value of the
    /// type `from`, which is not known yet, and leaves it, a `to`.
    fn takes(&mut self, taken: Taken, row: Name, from: Type, to: Type) -> FuncType {
        self.pending.push(Pending { taken, from: from.clone(), to: to.clone(), over: None });
        FuncType {
            input: StackType { row: row.clone(), top: vec![from] },
            output: StackType { row, top: vec![to] },
        }
    }

    /// The stack effect of a built-in word that has no one type, if `name`
    /// is one (see "Words for tuples, vectors and maps").
    fn collection_word(&mut self, name: &str) -> Option<FuncType> {
        let (taken, to) = if name == SIZE {
            (Taken::Size, Type::atom("i64"))
        } else if name == ITER {
            let (key, value) = (Type::Var(self.fresh()), Type::Var(self.fresh()));
            (Taken::Iter, Type::app("cursor", vec![key, value]))
        } else {
            (Taken::Item(item_word(name)?), Type::Var(self.fresh()))
        };
        let (row, from) = (self.fresh(), Type::Var(self.fresh()));
        Some(self.takes(taken, row, from, to))
    }

    // Overloaded words
    //
    // Several words may have one name.  A reference to such a name is given
    // the words it could mean, its candidates, by `alphavary`, and which of
    // them it means is decided here, from the stack it is used on.
    //
    // A candidate fits if what it takes, with types put for its own
    // variables, is the top of that stack.  It could fit if that may become
    // so when more is known: a type that is still a variable, or what lies
    // under the items that are known to be there.  It cannot if what it
    // takes or what it leaves can never be what the use takes or leaves.
    // One candidate is more specific than another if what it takes is an
    // instance of what the other takes; of two that take the same, the
    // later definition is the only one that counts.
    //
    // If no candidate could fit, that is an error.  If one could, it is the
    // one meant.  Otherwise the one meant is a candidate that fits and is
    // more specific than every other that could; until there is such a one
    // the use waits, and if there can never be one, because several fit and
    // none that could fit is as specific as all of them, that is an error.
    // A decision is therefore never changed by what is found out later, and
    // it does not matter when a use is looked at: that is done after each
    // piece of code is joined to the code before it, for the uses that
    // something has been found out about (`watch`), wherever types are
    // generalised, and at the end.
    //
    // The use is on the list of uses to settle (`Pending`) until then, like
    // a use of a field that several types have.  What all the candidates
    // that could fit agree on is known at once: how many items they take
    // and leave, and the type in a place where they all have the same one.
    //
    // A type that is still not known when the use's surroundings are
    // generalised is not generalised, as with fields.  What lies under the
    // use is different: once its row is generalised, or the brackets that
    // nothing reaches out of are closed, the candidates that need more than
    // is known to be there are out.  At the end of the program a use still
    // waiting takes the most specific candidate that could fit, if one is.
    //
    // A use with a type written for it is settled where it is met, from
    // what that type takes, with its variables standing for themselves.
    //
    // The words of a set that is being inferred have no types in the first
    // pass.  A reference that could mean one of them is left open in that
    // pass, which is then only good for guesses (`blind`); from the second
    // pass on the guesses are the candidates' types.

    /// The variables that a use on the list keeps from being generalised.
    fn pending_vars(&self, use_: &Pending, acc: &mut VarSet) {
        match &use_.over {
            Some(over) if over.done => {}
            // (the row under a use whose candidates all reach equally deep
            // is generalised: nothing is waited for there)
            Some(over) if over.closed && over.shaped => {
                for item in over.effect.input.top.iter().chain(&over.effect.output.top) {
                    self.ftv(item, acc);
                }
            }
            _ => {
                self.ftv(&use_.from, acc);
                self.ftv(&use_.to, acc);
            }
        }
    }

    /// Is the row under the stack about to be generalised?
    fn row_closes(&self, s: &StackType) -> bool {
        let row = self.stack_items(s).0;
        !self.row_skolems.contains(row) && self.level_of(row) >= self.level
    }

    /// The item on top of a stack, if one is known to be there.
    fn top_item(&self, s: &StackType) -> Option<Type> {
        let mut s = s;
        loop {
            if let Some(item) = s.top.last() {
                return Some(self.vprune(item).clone());
            }
            s = self.row_value(&s.row)?;
        }
    }

    /// What a candidate takes and leaves, with new variables for the ones
    /// it is polymorphic in; `row`, if given, for its row.  `top` is what
    /// the use has on top of the stack, if that is known: `size` of a tuple
    /// is of a tuple of as many items as that one has.
    fn cand_effect(&mut self, cand: &Cand, field: &str, row: Option<&Name>, top: Option<&Type>) -> FuncType {
        // (a field has its name with it)
        let _ = field;
        let one = |c: &mut Checker, from: Type, to: Type| {
            let r = row.cloned().unwrap_or_else(|| c.fresh());
            FuncType {
                input: StackType { row: r.clone(), top: vec![from] },
                output: StackType { row: r, top: vec![to] },
            }
        };
        match cand {
            Cand::Bound(b) => {
                let f = match &b.ty {
                    Type::Func(f) => f.clone(),
                    _ => unreachable!("a word has a function type"),
                };
                let mut m = self.fresh_map(&b.quantified);
                if let Some(row) = row {
                    let key = (Kind::Row, f.input.row.clone());
                    if m.contains_key(&key) {
                        m.insert(key, Type::Var(row.clone()));
                    }
                }
                self.copy_func(&f, &m)
            }
            Cand::Field(number, field) => {
                let ty = &self.declared.types[*number];
                let (name, params) = (ty.name.clone(), ty.params.clone());
                let written = ty.fields.get(field).cloned().expect("the type has the field");
                let args: Vec<Type> = params.iter().map(|_| Type::Var(self.fresh())).collect();
                let m: HashMap<Key, Type> =
                    params.into_iter().map(|p| (Kind::Value, p)).zip(args.iter().cloned()).collect();
                let to = self.copy(&written, &m);
                one(self, Type::app(&name, args), to)
            }
            Cand::Size(coll) | Cand::Iter(coll) => {
                let (k, v) = (Type::Var(self.fresh()), Type::Var(self.fresh()));
                let from = match coll {
                    Coll::Map => Type::app("map", vec![k.clone(), v.clone()]),
                    Coll::Vector => Type::app("vec", vec![v.clone()]),
                    Coll::Tuple => {
                        let items = match top {
                            Some(Type::App(a)) if &*a.name == "tuple" => a.args.len(),
                            _ => 0,
                        };
                        Type::app("tuple", (0..items).map(|_| Type::Var(self.fresh())).collect())
                    }
                };
                let to = match (cand, coll) {
                    (Cand::Size(_), _) => Type::atom("i64"),
                    (_, Coll::Map) => Type::app("cursor", vec![k, v]),
                    _ => Type::app("cursor", vec![Type::atom("i64"), v]),
                };
                one(self, from, to)
            }
        }
    }

    // Laying one stack on another
    //
    // `overlay` finds out whether two stacks can be made the same, and
    // whether that takes giving values to variables of the first, the
    // context, or only to the second's own.  It changes nothing: the values
    // it tries are kept in a `Local`.  It looks no further into either
    // stack than it has to, so that a use on a high stack costs no more
    // than one on a low stack, and it notes the variables without a value
    // that it came to: the answer can only be another once one of those has
    // a value.

    fn l_own(&self, l: &Local, name: &Name) -> bool {
        !self.row_skolems.contains(name) && Checker::number(name).map_or(false, |i| i > l.own_from)
    }

    /// The type, or the type that the variable it is stands for.
    fn l_prune(&self, l: &mut Local, t: &Type) -> Type {
        let mut t = self.vprune(t).clone();
        while let Type::Var(name) = &t {
            match l.vals.get(name) {
                Some(value) => t = self.vprune(value).clone(),
                None => {
                    if !self.l_own(l, name) {
                        l.met.push((Kind::Value, name.clone()));
                    }
                    break;
                }
            }
        }
        t
    }

    /// The stack that a row variable stands for, if it has a value.
    fn l_part<'a>(&'a self, l: &'a Local, row: &Name) -> Option<&'a StackType> {
        l.parts.get(row).or_else(|| self.row_value(row))
    }

    /// The place where the stack `s` begins.
    fn l_start(&self, l: &mut Local, s: &StackType) -> Place {
        let name: Name = format!("${}", l.parts.len()).into();
        l.parts.insert(name.clone(), s.clone());
        (name, s.top.len())
    }

    /// The same place, as the one where the next item down is, or as the
    /// row variable without a value that the stack ends in.
    fn l_norm(&self, l: &Local, place: Place) -> Place {
        let (mut row, mut upto) = place;
        loop {
            if let Some(to) = l.rows.get(&row) {
                (row, upto) = to.clone();
                continue;
            }
            match self.l_part(l, &row) {
                Some(part) if upto == 0 => {
                    let under = part.row.clone();
                    upto = match l.rows.get(&under) {
                        Some(_) => 0,
                        None => self.l_part(l, &under).map_or(0, |part| part.top.len()),
                    };
                    row = under;
                }
                _ => return (row, upto),
            }
        }
    }

    /// The item at a place that `l_norm` gave, if there is one.
    fn l_item(&self, l: &Local, place: &Place) -> Option<Type> {
        self.l_part(l, &place.0).map(|part| part.top[place.1 - 1].clone())
    }

    /// Is the variable in the type, or the row variable in the stack?
    fn l_walk(&self, l: &mut Local, key: &Key, first: Look) -> bool {
        let mut work = vec![first];
        while let Some(next) = work.pop() {
            match next {
                Look::Type(t) => match self.l_prune(l, &t) {
                    Type::Var(name) => {
                        if key.0 == Kind::Value && name == key.1 {
                            return true;
                        }
                    }
                    Type::App(a) => work.extend(a.args.iter().cloned().map(Look::Type)),
                    Type::Func(f) => {
                        let (i, o) = (self.l_start(l, &f.input), self.l_start(l, &f.output));
                        work.push(Look::Stack(i));
                        work.push(Look::Stack(o));
                    }
                    _ => {}
                },
                Look::Stack(place) => {
                    let place = self.l_norm(l, place);
                    match self.l_item(l, &place) {
                        Some(item) => {
                            work.push(Look::Type(item));
                            work.push(Look::Stack((place.0, place.1 - 1)));
                        }
                        None => {
                            if key.0 == Kind::Row && place.0 == key.1 {
                                return true;
                            }
                            // (only what was made here can have a variable
                            // of the candidate under it)
                            if key.0 == Kind::Row && !self.l_own(l, &place.0) {
                                continue;
                            }
                        }
                    }
                }
            }
        }
        false
    }

    /// The row variable stands for the stack from `to` down, if it may:
    /// not if it is rigid, or `fixed`, or is in that stack.
    fn l_bind_row(&self, l: &mut Local, row: &Name, to: &Place, fixed: bool) -> bool {
        let own = self.l_own(l, row);
        if !own && (self.row_skolems.contains(row) || fixed) {
            return false;
        }
        // (a stack is not part of itself; a variable of the candidate can
        // only be under something that was made here)
        let mut at = self.l_norm(l, to.clone());
        loop {
            if &at.0 == row {
                return false;
            }
            let under = match self.l_part(l, &at.0) {
                Some(part) if l.parts.contains_key(&at.0) || !own => part.row.clone(),
                _ => break,
            };
            at = self.l_norm(l, (under, 0));
            if self.l_part(l, &at.0).is_some() && !l.parts.contains_key(&at.0) && own {
                break;
            }
        }
        if !own {
            l.bound = true;
        }
        l.rows.insert(row.clone(), to.clone());
        true
    }

    /// Makes two stacks the same from the places given down, if they can
    /// be: the pairs of items that are to be the same are added to `work`.
    /// `fixed`: the row that the first ends in may not be given a value.
    fn l_stacks(&self, l: &mut Local, p: Place, q: Place, fixed: bool, work: &mut Vec<(Type, Type)>) -> bool {
        let (mut p, mut q) = (p, q);
        loop {
            p = self.l_norm(l, p);
            q = self.l_norm(l, q);
            if p == q {
                return true;
            }
            match (self.l_item(l, &p), self.l_item(l, &q)) {
                (Some(a), Some(b)) => {
                    work.push((a, b));
                    p.1 -= 1;
                    q.1 -= 1;
                }
                (Some(_), None) => {
                    if !self.l_own(l, &q.0) {
                        l.met.push((Kind::Row, q.0.clone()));
                    }
                    return self.l_bind_row(l, &q.0, &p, false);
                }
                (None, Some(_)) => {
                    if !self.l_own(l, &p.0) {
                        l.met.push((Kind::Row, p.0.clone()));
                    }
                    return self.l_bind_row(l, &p.0, &q, fixed);
                }
                (None, None) => {
                    for row in [&p.0, &q.0] {
                        if !self.l_own(l, row) {
                            l.met.push((Kind::Row, row.clone()));
                        }
                    }
                    return if self.l_own(l, &p.0) {
                        self.l_bind_row(l, &p.0, &q, false)
                    } else if self.l_own(l, &q.0) {
                        self.l_bind_row(l, &q.0, &p, false)
                    } else {
                        self.l_bind_row(l, &q.0, &p, false) || self.l_bind_row(l, &p.0, &q, fixed)
                    };
                }
            }
        }
    }

    /// Makes the types of each pair the same, if they can be.  The first of
    /// a pair is from the context and the second from the candidate.
    fn l_run(&mut self, l: &mut Local, mut work: Vec<(Type, Type)>) -> bool {
        while let Some((a, b)) = work.pop() {
            let (a, b) = (self.l_prune(l, &a), self.l_prune(l, &b));
            match (&a, &b) {
                (Type::Var(x), Type::Var(y)) if x == y => {}
                (Type::Var(_), _) | (_, Type::Var(_)) => {
                    let own = |c: &Checker, l: &Local, t: &Type| matches!(t, Type::Var(n) if c.l_own(l, n));
                    let (var, other) = if own(self, l, &a) {
                        (&a, &b)
                    } else if own(self, l, &b) {
                        (&b, &a)
                    } else {
                        // (the type of a number that is not known yet is
                        // known to be one: a number fits it as things are)
                        if !(numberish(&a) && numberish(&b)) {
                            l.bound = true;
                        }
                        if matches!(a, Type::Var(_)) {
                            (&a, &b)
                        } else {
                            (&b, &a)
                        }
                    };
                    // (a variable for the type of a number: see `unify`)
                    let (var, other) = match (var, other) {
                        // (an integer is no number with a fraction)
                        (Type::Var(v), Type::Var(o)) if !agree(kind_of(v), kind_of(o)) => return false,
                        (Type::Var(v), Type::Var(o)) if kind_of(o) < kind_of(v) => {
                            if !self.l_own(l, o) && kind_of(o) == 0 {
                                l.bound = true;
                            }
                            (other, var)
                        }
                        // (a variable of the candidate's own stands for the
                        // number type of the use, not the other way round)
                        (Type::Var(v), Type::Var(o))
                            if kind_of(o) == kind_of(v) && kind_of(v) != 0 && !self.l_own(l, v) && self.l_own(l, o) =>
                        {
                            (other, var)
                        }
                        _ => (var, other),
                    };
                    let name = match var {
                        Type::Var(name) => name.clone(),
                        _ => unreachable!("one of the two is a variable"),
                    };
                    if kind_of(&name) != 0
                        && !matches!(other, Type::Var(_))
                        && !matches!(other, Type::Atom(n) if admits(kind_of(&name), n))
                    {
                        return false;
                    }
                    if !matches!(other, Type::Var(_))
                        && self.l_walk(l, &(Kind::Value, name.clone()), Look::Type(other.clone()))
                    {
                        return false;
                    }
                    l.vals.insert(name, other.clone());
                }
                (Type::Atom(m), Type::Atom(n)) | (Type::Skolem(m), Type::Skolem(n)) => {
                    if m != n {
                        return false;
                    }
                }
                (Type::App(p), Type::App(q)) => {
                    if p.name != q.name || p.args.len() != q.args.len() {
                        return false;
                    }
                    work.extend(p.args.iter().cloned().zip(q.args.iter().cloned()));
                }
                (Type::Func(f), Type::Func(g)) => {
                    if Rc::ptr_eq(f, g) {
                        continue;
                    }
                    let (fi, gi) = (self.l_start(l, &f.input), self.l_start(l, &g.input));
                    let (fo, go) = (self.l_start(l, &f.output), self.l_start(l, &g.output));
                    if !self.l_stacks(l, fi, gi, false, &mut work) || !self.l_stacks(l, fo, go, false, &mut work) {
                        return false;
                    }
                }
                // (a polymorphic function is whichever of its types is
                // wanted; where a polymorphic one is wanted, it must be at
                // least that)
                (Type::Forall(p), Type::Forall(q)) => {
                    if Rc::ptr_eq(p, q) {
                        continue;
                    }
                    let m = self.fresh_map(&p.vars);
                    let given = Type::func(self.copy_func(&p.body, &m));
                    let (wanted, _) = self.skolemize(&q.vars, &q.body);
                    work.push((given, Type::func(wanted)));
                }
                (Type::Forall(p), Type::Func(_)) => {
                    let m = self.fresh_map(&p.vars);
                    work.push((Type::func(self.copy_func(&p.body, &m)), b.clone()));
                }
                (Type::Func(_), Type::Forall(p)) => {
                    let m = self.fresh_map(&p.vars);
                    work.push((a.clone(), Type::func(self.copy_func(&p.body, &m))));
                }
                _ => return false,
            }
        }
        true
    }

    /// Can the stack `cand`, whose own variables are those numbered above
    /// `own_from`, be laid on the top of the stack `ctx`?  `None` if not;
    /// `Some(true)` if it fits as things are; `Some(false)` if it would
    /// only if more were known about `ctx`.  `closed`: nothing more will be
    /// known of what lies under `ctx`.
    ///
    /// `outs`, if given, is what the use and the candidate leave: if those
    /// cannot be the same, the answer is `None` too.
    ///
    /// The variables without a value that an answer other than `None`
    /// depends on are added to `met`.
    fn overlay(
        &mut self,
        ctx: &StackType,
        cand: &StackType,
        own_from: usize,
        closed: bool,
        outs: Option<(&StackType, &StackType)>,
        met: &mut Vec<Key>,
    ) -> Option<bool> {
        let mut l = Local {
            vals: HashMap::new(),
            rows: HashMap::new(),
            parts: HashMap::new(),
            own_from,
            bound: false,
            met: Vec::new(),
        };
        let (p, q) = (self.l_start(&mut l, ctx), self.l_start(&mut l, cand));
        let mut work: Vec<(Type, Type)> = Vec::new();
        if !self.l_stacks(&mut l, p, q, closed, &mut work) || !self.l_run(&mut l, work) {
            return None;
        }
        let fits = !l.bound;
        if let Some((mine, theirs)) = outs {
            // (what lies under the use may not be taken by it, but it may
            // well be known by what is left on it)
            let (p, q) = (self.l_start(&mut l, mine), self.l_start(&mut l, theirs));
            let mut work: Vec<(Type, Type)> = Vec::new();
            if !self.l_stacks(&mut l, p, q, false, &mut work) || !self.l_run(&mut l, work) {
                return None;
            }
        }
        met.append(&mut l.met);
        Some(fits)
    }

    /// Are the two types, which have no variables, the same?
    fn same_type(&mut self, a: &Type, b: &Type) -> bool {
        let mut l = Local {
            vals: HashMap::new(),
            rows: HashMap::new(),
            parts: HashMap::new(),
            own_from: usize::MAX,
            bound: false,
            met: Vec::new(),
        };
        self.l_run(&mut l, vec![(a.clone(), b.clone())]) && !l.bound
    }

    /// How the candidates compare, and whether that can change: it can if
    /// the type of one is not all its own.
    fn order(&mut self, cands: &[(Cand, String)], field: &str, from: &Rc<Vec<u32>>) -> (Order, bool) {
        let n = cands.len();
        let mut le = vec![vec![false; n]; n];
        let mut met = Vec::new();
        for i in 0..n {
            let ci = self.cand_effect(&cands[i].0, field, None, None);
            for j in 0..n {
                if i != j {
                    let from = self.count;
                    let cj = self.cand_effect(&cands[j].0, field, None, None);
                    le[i][j] = self.overlay(&ci.input, &cj.input, from, true, None, &mut met) == Some(true);
                }
            }
        }
        // a word hides the ones before it that take the same, unless the
        // two were brought in by different imports
        let mut order = Order { le, hidden: vec![false; n], from: from.clone() };
        for j in 0..n {
            order.hidden[j] = (0..j).any(|i| {
                !order.hidden[i] && order.le[i][j] && order.le[j][i] && !order.clash(i, j)
            });
        }
        let open = cands.iter().any(|(c, _)| matches!(c, Cand::Bound(b) if b.varies));
        (order, open)
    }

    /// Which of the candidates a use that takes `ctx` and leaves `leaves`
    /// means.  `closed`: nothing more will be known of what lies under
    /// `ctx`.  `rigid`: nor of the types in it (it is a type that was
    /// written).  `default`: nor of anything (the program has ended).
    fn decide(
        &mut self,
        cands: &[(Cand, String)],
        field: &str,
        order: &Order,
        ctx: &StackType,
        leaves: Option<&StackType>,
        closed: bool,
        rigid: bool,
        default: bool,
        met: &mut Vec<Key>,
    ) -> Verdict {
        let Order { le, hidden, .. } = order;
        let top = self.top_item(ctx);
        let mut could = Vec::new();
        let mut fits = Vec::new();
        for i in 0..cands.len() {
            if hidden[i] {
                continue;
            }
            let from = self.count;
            let ci = self.cand_effect(&cands[i].0, field, None, top.as_ref());
            let outs = leaves.map(|mine| (mine, &ci.output));
            match self.overlay(ctx, &ci.input, from, closed, outs, met) {
                Some(true) => {
                    could.push(i);
                    fits.push(i);
                }
                Some(false) if !rigid => could.push(i),
                _ => {}
            }
        }
        if could.is_empty() {
            return Verdict::NoFit;
        }
        if could.len() == 1 {
            return Verdict::Pick(could[0]);
        }
        // the one meant must be at least as specific as all that fit
        if !could.iter().any(|&c| fits.iter().all(|&m| c == m || le[c][m])) {
            return Verdict::Ambiguous(fits);
        }
        // (the other that two imports brought in, if there is one)
        let rival = |c: usize| could.iter().copied().find(|&d| d != c && order.clash(c, d));
        for &c in &fits {
            if could.iter().all(|&d| d == c || (le[c][d] && (!le[d][c] || order.clash(c, d)))) {
                return match rival(c) {
                    Some(d) => Verdict::Clash(c, d),
                    None => Verdict::Pick(c),
                };
            }
        }
        if default {
            for &c in &could {
                if could.iter().all(|&d| d == c || le[c][d]) {
                    return match rival(c) {
                        Some(d) => Verdict::Clash(c, d),
                        None => Verdict::Pick(c),
                    };
                }
            }
        }
        Verdict::Wait(could)
    }

    /// The name as it was written of an overloaded reference, or of a
    /// variable.
    fn source_name(name: &str) -> &str {
        if crate::alphavary::overloaded(name) {
            return crate::alphavary::source(name);
        }
        name.split(':').next().unwrap_or(name)
    }

    /// Which candidate the use `i` on the list means, as things are.  If it
    /// has to wait, it is looked at again when one of the variables that
    /// the answer depends on has a value.
    fn decide_use(&mut self, i: usize, default: bool) -> Verdict {
        let over = self.pending[i].over.as_deref().expect("an overloaded use");
        let (id, cands, closed) = (over.id, over.cands.clone(), over.closed);
        let (input, output) = (over.effect.input.clone(), over.effect.output.clone());
        let field = Checker::source_name(&over.name).to_string();
        let from = over.from.clone();
        let order = match &over.order {
            Some(order) => order.clone(),
            None => Rc::new(self.order(&cands, &field, &from).0),
        };
        let mut met = Vec::new();
        let verdict = self.decide(&cands, &field, &order, &input, Some(&output), closed, false, default, &mut met);
        if matches!(verdict, Verdict::Wait(_) | Verdict::Ambiguous(_)) {
            for (c, _) in cands.iter() {
                // (and the candidates' types, where they can change)
                if let Cand::Bound(b) = c {
                    if b.varies {
                        let mut free = self.free(&b.ty);
                        free.retain(|k| !b.quantified.contains(k));
                        met.extend(free);
                    }
                }
            }
            for key in met {
                let ids = self.watch.entry(key).or_default();
                if ids.last() != Some(&id) {
                    ids.push(id);
                }
            }
        }
        verdict
    }

    /// Notes which uses wait for a variable that has been given a value.
    ///
    /// A variable that now stands for another variable, or a row for
    /// another row with nothing on it, tells a use nothing unless the use
    /// waits for both, which are then known to be the same: the use waits
    /// for the other one from here on.  (Without this, uses of an
    /// overloaded word on one value of unknown type would each be looked at
    /// again for every other.)
    fn note_bound(&mut self) {
        while self.seen < self.trail.len() {
            let key = &self.trail[self.seen];
            self.seen += 1;
            let ids = match self.watch.remove(key) {
                Some(ids) => ids,
                None => continue,
            };
            // (the other one must be without a value itself: one that has
            // a value will not be given one, and tells something)
            let other = match key.0 {
                Kind::Row => match self.rsub.get(&key.1) {
                    Some(s)
                        if s.top.is_empty()
                            && !self.row_skolems.contains(&s.row)
                            && !self.rsub.contains_key(&s.row) =>
                    {
                        Some((Kind::Row, s.row.clone()))
                    }
                    _ => None,
                },
                _ => match self.vsub.get(&key.1) {
                    Some(Type::Var(name)) if !self.vsub.contains_key(name) => {
                        Some((Kind::Value, name.clone()))
                    }
                    _ => None,
                },
            };
            match other {
                Some(other) => {
                    let there = self.watch.entry(other).or_default();
                    if there.is_empty() {
                        *there = ids;
                        continue;
                    }
                    let known: HashSet<usize> = there.iter().copied().collect();
                    for id in ids {
                        if known.contains(&id) {
                            self.dirty.insert(id);
                        } else {
                            there.push(id);
                        }
                    }
                }
                None => self.dirty.extend(ids),
            }
        }
    }

    /// The use `i` on the list means its candidate `k`.
    fn commit(&mut self, i: usize, k: usize) -> Check<()> {
        let over = self.pending[i].over.as_deref().expect("an overloaded use");
        let (cands, shaped) = (over.cands.clone(), over.shaped);
        let (input, output) = (over.effect.input.clone(), over.effect.output.clone());
        let (name, field) = (over.name.clone(), Checker::source_name(&over.name).to_string());
        // (a candidate of the shape they all have is given the use's own
        // row, so that settling it gives no row a value: the row may have
        // been generalised)
        let row = if shaped { Some(input.row.clone()) } else { None };
        let top = self.top_item(&input);
        let inst = self.cand_effect(&cands[k].0, &field, row.as_ref(), top.as_ref());
        if shaped {
            // (item by item, the top one first: the rows are the same row,
            // and the stack under the use, which may be high, is left alone)
            for (mine, theirs) in input.top.iter().rev().zip(inst.input.top.iter().rev()) {
                self.solve(Job::Relate(mine.clone(), theirs.clone(), Relation::Subsume))?;
            }
            for (theirs, mine) in inst.output.top.iter().rev().zip(output.top.iter().rev()) {
                self.solve(Job::Relate(theirs.clone(), mine.clone(), Relation::Unify))?;
            }
        } else {
            self.solve(Job::Stacks(input, inst.input.clone(), Relation::Subsume))?;
            self.solve(Job::Stacks(inst.output.clone(), output, Relation::Unify))?;
        }
        self.resolved.insert(name, cands[k].1.clone());
        if let Some(over) = &mut self.pending[i].over {
            over.done = true;
            self.dirty.remove(&over.id);
            self.open.remove(&over.id);
        }
        self.waiting -= 1;
        Ok(())
    }

    /// What all the candidates `could` of the use `i` take in one place, or
    /// leave in one place, the use takes or leaves there, if it is a type
    /// without variables and nothing is known of what the use has there.
    /// Returns whether that told anything.
    fn improve(&mut self, i: usize, could: &[usize]) -> Check<bool> {
        let over = self.pending[i].over.as_deref().expect("an overloaded use");
        let (cands, shaped) = (over.cands.clone(), over.shaped);
        let (input, output) = (over.effect.input.clone(), over.effect.output.clone());
        let field = Checker::source_name(&over.name).to_string();
        let top = self.top_item(&input);
        let effects: Vec<FuncType> =
            could.iter().map(|&k| self.cand_effect(&cands[k].0, &field, None, top.as_ref())).collect();
        let mut told = false;
        for (mine, lined_up, input_side) in [(&input, true, true), (&output, shaped, false)] {
            if !lined_up {
                continue;
            }
            let side = |f: &FuncType| -> StackType {
                if input_side {
                    self.sprune(&f.input)
                } else {
                    self.sprune(&f.output)
                }
            };
            let theirs: Vec<StackType> = effects.iter().map(side).collect();
            let depth = theirs.iter().map(|s| s.top.len()).min().unwrap_or(0).min(mine.top.len());
            for at in 1..=depth {
                let item = &mine.top[mine.top.len() - at];
                if !matches!(self.vprune(item), Type::Var(_)) {
                    continue;
                }
                let first = theirs[0].top[theirs[0].top.len() - at].clone();
                if !self.free(&first).is_empty() {
                    continue;
                }
                let mut same = true;
                for s in &theirs[1..] {
                    let other = s.top[s.top.len() - at].clone();
                    same = same && self.free(&other).is_empty() && self.same_type(&first, &other);
                }
                if same {
                    self.solve(Job::Relate(item.clone(), first, Relation::Unify))?;
                    told = true;
                }
            }
        }
        Ok(told)
    }

    /// The types of the candidates `which` of a use, for a message.
    fn cand_list(&mut self, over: &Over, which: &[usize]) -> String {
        let field = Checker::source_name(&over.name).to_string();
        let shown: Vec<String> = which
            .iter()
            .map(|&k| {
                let f = self.cand_effect(&over.cands[k].0, &field, None, None);
                self.show(&Type::func(f))
            })
            .collect();
        shown.join(", ")
    }

    /// For a message about an overloaded use: the word it is in, if any.
    fn where_(over: &Over) -> String {
        match &over.within {
            Some(word) => format!(" in {}", Checker::source_name(word)),
            None => String::new(),
        }
    }

    fn over_at(&mut self, i: usize) -> Over {
        let over = self.pending[i].over.as_deref().expect("an overloaded use");
        Over {
            id: over.id,
            name: over.name.clone(),
            within: over.within.clone(),
            cands: over.cands.clone(),
            order: None,
            effect: over.effect.clone(),
            closed: over.closed,
            shaped: over.shaped,
            done: over.done,
            from: over.from.clone(),
        }
    }

    fn no_fit(&mut self, i: usize) -> String {
        let over = self.over_at(i);
        let all: Vec<usize> = (0..over.cands.len()).collect();
        format!(
            "No {} fits {}{}: there are {}",
            Checker::source_name(&over.name),
            self.show(&Type::func(over.effect.clone())),
            Checker::where_(&over),
            self.cand_list(&over, &all)
        )
    }

    fn ambiguous(&mut self, i: usize, which: &[usize]) -> String {
        let over = self.over_at(i);
        format!(
            "Cannot tell which {} is meant{} for {}: {} fit and none of them is more specific than the others",
            Checker::source_name(&over.name),
            Checker::where_(&over),
            self.show_stack(&over.effect.input),
            self.cand_list(&over, which)
        )
    }

    /// The message for a use that would mean the candidate `c` if another
    /// import had not brought in `d`, which takes the same.
    fn clash(&mut self, i: usize, c: usize, d: usize) -> String {
        let over = self.over_at(i);
        self.clash_of(&over, c, d)
    }

    fn clash_of(&mut self, over: &Over, c: usize, d: usize) -> String {
        let import = |c: &Checker, k: usize| {
            let number = over.from.get(k).copied().unwrap_or(0) as usize;
            c.imports.get(number.wrapping_sub(1)).cloned().unwrap_or_else(|| "an import".to_string())
        };
        // (the one brought in first is named first)
        let (first, second) = (import(self, d), import(self, c));
        format!(
            "Cannot tell which {} is meant{}: {} and {} both bring in one of type {}; \
             import one of them with 'as'",
            Checker::source_name(&over.name),
            Checker::where_(over),
            first,
            second,
            self.cand_list(over, &[c])
        )
    }

    fn undecided(&mut self, i: usize) -> String {
        let over = self.over_at(i);
        let all: Vec<usize> = (0..over.cands.len()).collect();
        format!(
            "Cannot tell which {} is meant{} ({}); declare the type of the value",
            Checker::source_name(&over.name),
            Checker::where_(&over),
            self.cand_list(&over, &all)
        )
    }

    /// Settles the overloaded uses that can be now, among those met since
    /// the innermost set of words being inferred was begun: the ones that
    /// something has been found out about, in the order they were met, and
    /// again for as long as settling one finds something out about another.
    fn settle_overloads(&mut self) -> Check<()> {
        self.note_bound();
        let first = self.pend_floor.last().map_or(0, |floor| floor.1);
        while self.dirty.range(first..).next().is_some() {
            let mut from = first;
            while let Some(&id) = self.dirty.range(from..).next() {
                self.dirty.remove(&id);
                from = id + 1;
                // (a number that no use on the list has any more is dropped)
                let i = match self.over_at.get(&id) {
                    Some(&i) if matches!(self.pending.get(i).and_then(|p| p.over.as_deref()), Some(o) if o.id == id && !o.done) => i,
                    _ => continue,
                };
                match self.decide_use(i, false) {
                    Verdict::Pick(k) => self.commit(i, k)?,
                    Verdict::Clash(c, d) => return Err(self.clash(i, c, d)),
                    Verdict::Wait(could) => {
                        self.improve(i, &could)?;
                    }
                    Verdict::NoFit => return Err(self.no_fit(i)),
                    // (told at the end of the code the use is in)
                    Verdict::Ambiguous(_) => {}
                }
                self.note_bound();
            }
        }
        Ok(())
    }

    /// Notes where on the list the overloaded uses from `mark` on are,
    /// after some before them have been taken off it.
    fn place_overs(&mut self, mark: usize) {
        for i in mark..self.pending.len() {
            if let Some(over) = &self.pending[i].over {
                self.over_at.insert(over.id, i);
            }
        }
    }

    /// The stack effect of a reference to a name that several words have.
    fn overloaded(&mut self, w: &crate::ast::Word, names: &[String]) -> Check<FuncType> {
        let source = Checker::source_name(&w.val).to_string();
        let mut cands: Vec<(Cand, String)> = Vec::new();
        let mut blind = Vec::new();
        for name in names {
            if !crate::alphavary::variable(name) {
                // what the name means everywhere
                if let Some(types) = self.declared.shared.get(name).cloned() {
                    cands.extend(types.into_iter().map(|t| (Cand::Field(t, name.clone()), name.clone())));
                    continue;
                }
                if self.lookup(name).is_none() {
                    if name == SIZE {
                        for coll in [Coll::Tuple, Coll::Vector, Coll::Map] {
                            cands.push((Cand::Size(coll), name.clone()));
                        }
                    } else if name == ITER {
                        for coll in [Coll::Vector, Coll::Map] {
                            cands.push((Cand::Iter(coll), name.clone()));
                        }
                    }
                    continue;
                }
            }
            let (b, place) = match self.lookup(name) {
                Some(found) => found,
                None => return Err(format!("Internal compiler error: {} is not in scope", name)),
            };
            self.reach = self.reach.min(reached(&b, place));
            let b = self.outside(name, b, place);
            b.used.set(true);
            if self.unknown.contains(name) {
                blind.push(name.clone());
            }
            cands.push((Cand::Bound(b), name.clone()));
        }
        if !blind.is_empty() {
            // nothing is known yet of what one of them takes: this pass is
            // only to find that out
            self.blind.extend(blind);
            let (i, o) = (self.fresh(), self.fresh());
            return Ok(FuncType { input: bare(&i), output: bare(&o) });
        }
        let from = Rc::new(self.origins.get(&w.val).cloned().unwrap_or_default());
        let (order, open) = self.order(&cands, &source, &from);
        if let Some(written) = &w.ty {
            // a type written for the use is what it is chosen by
            let declared = self.annot(Some(written), &mut HashMap::new())?;
            let ctx = match &declared {
                Type::Func(f) => f.input.clone(),
                Type::Forall(p) => p.body.input.clone(),
                _ => bare(&self.fresh()),
            };
            let mut met = Vec::new();
            return match self.decide(&cands, &source, &order, &ctx, None, true, true, false, &mut met) {
                Verdict::Pick(k) => {
                    self.resolved.insert(w.val.clone(), cands[k].1.clone());
                    let top = self.top_item(&ctx);
                    Ok(self.cand_effect(&cands[k].0, &source, None, top.as_ref()))
                }
                Verdict::Clash(c, d) => {
                    let over = Over {
                        id: 0,
                        name: w.val.clone(),
                        within: self.defining.last().cloned(),
                        cands: Rc::new(cands),
                        order: None,
                        effect: FuncType { input: ctx.clone(), output: ctx },
                        closed: true,
                        shaped: false,
                        done: false,
                        from,
                    };
                    Err(self.clash_of(&over, c, d))
                }
                Verdict::NoFit => Err(format!(
                    "No {} takes {}, as the type written for it says",
                    source,
                    self.show_stack(&ctx)
                )),
                _ => Err(format!("Cannot tell which {} is meant by the type written for it", source)),
            };
        }
        // what all the candidates have in common is known at once
        let effects: Vec<FuncType> =
            cands.iter().map(|(c, _)| self.cand_effect(c, &source, None, None)).collect();
        let shape = |c: &Checker, f: &FuncType| {
            let (i, o) = (c.sprune(&f.input), c.sprune(&f.output));
            (i.top.len(), if i.row == o.row { Some(o.top.len()) } else { None })
        };
        let shapes: Vec<(usize, Option<usize>)> = effects.iter().map(|f| shape(self, f)).collect();
        let takes = shapes.iter().map(|s| s.0).min().unwrap_or(0);
        let shaped = shapes.iter().all(|s| *s == shapes[0] && s.1.is_some());
        let row = self.fresh();
        let input = StackType { row: row.clone(), top: (0..takes).map(|_| Type::Var(self.fresh())).collect() };
        let output = match shapes[0].1 {
            Some(leaves) if shaped => {
                StackType { row, top: (0..leaves).map(|_| Type::Var(self.fresh())).collect() }
            }
            _ => bare(&self.fresh()),
        };
        let effect = FuncType { input, output };
        let id = self.uses;
        self.uses += 1;
        let over = Over {
            id,
            name: w.val.clone(),
            within: self.defining.last().cloned(),
            cands: Rc::new(cands),
            order: if open { None } else { Some(Rc::new(order)) },
            effect: effect.clone(),
            closed: false,
            shaped,
            done: false,
            from,
        };
        self.pending.push(Pending {
            taken: Taken::Over,
            from: Type::func(effect.clone()),
            to: Type::atom("i64"),
            over: Some(Box::new(over)),
        });
        self.over_at.insert(id, self.pending.len() - 1);
        self.waiting += 1;
        self.dirty.insert(id);
        self.open.insert(id);
        Ok(effect)
    }

    /// Is the type one of the built-in types named, with whatever arguments?
    fn is_builtin_app(&self, t: &Type, names: &[&str]) -> bool {
        matches!(self.vprune(t), Type::App(a) if names.contains(&&*a.name))
    }

    /// Goes through the uses of shared field names met since there were
    /// `mark` of them, and settles those whose value now has a known type.
    ///
    /// The types in the others are kept from being generalised at the level
    /// being left: such a type stays one type until it is settled.  At the
    /// end of the program (`last`) there is nothing left to settle them, and
    /// they are an error.
    fn settle_fields(&mut self, mark: usize, last: bool) -> Check<()> {
        if last {
            // what no use has given a number type is given the one that
            // numbers have if nothing says
            // (again for as long as something comes of it: a use that is
            // settled then can have a number of its own)
            let mut seen = None;
            loop {
                self.settle_fields_once(mark, false)?;
                let now = (self.pending.len(), self.waiting);
                if seen == Some(now) || !self.default_numbers()? {
                    break;
                }
                seen = Some(now);
            }
        }
        self.settle_fields_once(mark, last)
    }

    fn settle_fields_once(&mut self, mark: usize, last: bool) -> Check<()> {
        if self.pending.len() <= mark {
            return Ok(());
        }
        if self.uses > 0 {
            // (the overloaded uses that were settled as they were met go at
            // once: there may be many)
            let mut rest = self.pending.split_off(mark);
            rest.retain(|use_| !matches!(&use_.over, Some(over) if over.done));
            self.pending.append(&mut rest);
            if self.pending.len() <= mark {
                return Ok(());
            }
        }
        // (settling one can make the type of another known)
        loop {
            let mut settled = false;
            let mut i = mark;
            while i < self.pending.len() {
                if let Some(over) = &self.pending[i].over {
                    if over.done {
                        self.pending.remove(i);
                        continue;
                    }
                    let closed = last || over.closed || self.row_closes(&over.effect.input);
                    let id = over.id;
                    if let Some(over) = &mut self.pending[i].over {
                        over.closed = closed;
                    }
                    if closed {
                        self.open.remove(&id);
                    }
                    self.dirty.remove(&id);
                    match self.decide_use(i, false) {
                        Verdict::Pick(k) => {
                            self.commit(i, k)?;
                            self.pending.remove(i);
                            settled = true;
                        }
                        Verdict::Wait(could) => {
                            settled |= self.improve(i, &could)?;
                            i += 1;
                        }
                        Verdict::Clash(c, d) => return Err(self.clash(i, c, d)),
                        Verdict::NoFit => return Err(self.no_fit(i)),
                        Verdict::Ambiguous(which) => return Err(self.ambiguous(i, &which)),
                    }
                    continue;
                }
                let (number, args) = match self.vprune(&self.pending[i].from) {
                    // (a variable for the type of a number is known not to
                    // be a declared type, a tuple, a vector or a map)
                    Type::Var(x) if kind_of(x) == 0 => {
                        i += 1;
                        continue;
                    }
                    Type::App(a) => (self.declared.numbers.get(&*a.name).copied(), a.args.clone()),
                    _ => (None, Vec::new()),
                };
                let Pending { taken, from, to, .. } = self.pending.remove(i);
                settled = true;
                let field = match taken {
                    Taken::Over => unreachable!("an overloaded use was dealt with above"),
                    Taken::Field(field) => field,
                    Taken::Size => {
                        if !self.is_builtin_app(&from, &["tuple", "vec", "map"]) {
                            return Err(format!(
                                "{}: {} is not a tuple, a vector or a map",
                                SIZE,
                                self.show(&from)
                            ));
                        }
                        continue;
                    }
                    Taken::Item(at) => {
                        if !self.is_builtin_app(&from, &["tuple"]) {
                            return Err(format!("#{}: {} is not a tuple", at, self.show(&from)));
                        }
                        match args.get(at) {
                            Some(item) => {
                                self.solve(Job::Relate(item.clone(), to, Relation::Subsume))?
                            }
                            None => {
                                return Err(format!(
                                    "#{}: {} has {}",
                                    at,
                                    self.show(&from),
                                    match args.len() {
                                        0 => "no items".to_string(),
                                        1 => "only 1 item, #0".to_string(),
                                        n => format!("only {} items, #0 to #{}", n, n - 1),
                                    }
                                ))
                            }
                        }
                        continue;
                    }
                    Taken::Iter => {
                        // the keys of a vector are its positions
                        let over = match self.vprune(&from) {
                            Type::App(a) if &*a.name == "vec" => {
                                Some(vec![Type::atom("i64"), a.args[0].clone()])
                            }
                            Type::App(a) if &*a.name == "map" => Some(a.args.clone()),
                            _ => None,
                        };
                        let Some(over) = over else {
                            return Err(format!(
                                "{}: {} is not a vector or a map",
                                ITER,
                                self.show(&from)
                            ));
                        };
                        let cursor = Type::app("cursor", over);
                        self.solve(Job::Relate(cursor, to, Relation::Subsume))?;
                        continue;
                    }
                };
                let ty = number.map(|number| &self.declared.types[number]);
                let found = ty.and_then(|ty| Some((ty.fields.get(&field)?.clone(), ty.params.clone())));
                let (written, params) = match found {
                    Some(found) => found,
                    None => return Err(format!("{} has no field {}", self.show(&from), field)),
                };
                let m: HashMap<Key, Type> =
                    params.into_iter().map(|p| (Kind::Value, p)).zip(args).collect();
                let actual = self.copy(&written, &m);
                self.solve(Job::Relate(actual, to, Relation::Subsume))?;
            }
            if !settled && last {
                // Nothing more will be known.  The first overloaded use
                // still waiting that has one takes the most specific of the
                // candidates that could fit, and what that tells is looked
                // into before the next one is given the same.
                let mut defaulted = false;
                for i in mark..self.pending.len() {
                    if self.pending[i].over.is_some() {
                        match self.decide_use(i, true) {
                            Verdict::Pick(k) => {
                                self.commit(i, k)?;
                                self.pending.remove(i);
                                defaulted = true;
                                break;
                            }
                            Verdict::Clash(c, d) => return Err(self.clash(i, c, d)),
                            _ => {}
                        }
                    }
                }
                if defaulted {
                    continue;
                }
            }
            if !settled {
                break;
            }
        }
        if self.waiting > 0 {
            self.place_overs(mark);
        }
        if let (true, Some(use_)) = (last, self.pending.get(mark)) {
            if let Some(i) = (mark..self.pending.len()).find(|&i| self.pending[i].over.is_some()) {
                return Err(self.undecided(i));
            }
            let field = match &use_.taken {
                Taken::Over => unreachable!(),
                Taken::Field(field) => field,
                Taken::Size => {
                    return Err(format!(
                        "Cannot tell whether {} is given a tuple, a vector or a map; declare \
                         the type of the value",
                        SIZE
                    ))
                }
                Taken::Item(at) => {
                    return Err(format!(
                        "Cannot tell which tuple #{} is taken from; declare the type of the value",
                        at
                    ))
                }
                Taken::Iter => {
                    return Err(format!(
                        "Cannot tell whether {} is given a vector or a map; declare the type \
                         of the value",
                        ITER
                    ))
                }
            };
            let mut types: Vec<&str> =
                self.declared.shared[field].iter().map(|&n| &*self.declared.types[n].name).collect();
            types.sort_unstable();
            let last = types.pop().unwrap_or("");
            return Err(format!(
                "Cannot tell which type the field {} is taken from ({} and {} have one); \
                 declare the type of the value",
                field,
                types.join(", "),
                last
            ));
        }
        if !last {
            let mut free = VarSet::new();
            for use_ in &self.pending[mark..] {
                self.pending_vars(use_, &mut free);
            }
            self.lower(&free, self.level.saturating_sub(1));
        }
        Ok(())
    }

    /// Enters a scope: brings its arguments into scope and goes on to its
    /// body.
    fn enter_scope<'a>(
        &mut self,
        scope: &'a Scope,
        bound: Option<Rc<Binding>>,
        frames: &mut Vec<Frame<'a>>,
    ) -> Check<Step<'a>> {
        let (bindings, argtypes) = self.scope_bindings(scope, bound)?;
        let mark = self.scopes.mark();
        self.scopes.enter(bindings);
        frames.push(Frame::Scope { kind: scope.kind, argtypes, mark, fields: self.uses });
        Ok(Step::Enter(scope.body.as_deref()))
    }

    /// Starts on a `#match`: finds the type its arms are for, and checks
    /// that there is an arm for every value of it.
    fn matching<'a>(&mut self, node: &'a Match) -> Check<Matching<'a>> {
        let mut number: Option<usize> = None;
        let mut named: Vec<&String> = Vec::new();
        for name in node.arms.iter().filter_map(|arm| arm.ctor.as_ref()) {
            let of = match self.declared.ctors.get(name) {
                Some((of, _)) => *of,
                None => {
                    return Err(format!("#match: {} is not a constructor", modules::written(name)))
                }
            };
            if named.contains(&name) {
                return Err(format!("#match: there are two arms for {}", name));
            }
            match number {
                Some(number) if number != of => {
                    return Err(format!(
                        "#match: {} is a constructor of {}, and {} of {}",
                        named[0], self.declared.types[number].name, name, self.declared.types[of].name
                    ))
                }
                _ => number = Some(of),
            }
            named.push(name);
        }
        let number = match number {
            Some(number) => number,
            None => return Err("#match: at least one arm must be for a constructor".to_string()),
        };
        let ty = &self.declared.types[number];
        if node.arms.iter().all(|arm| arm.ctor.is_some()) {
            let missing: Vec<&str> =
                ty.ctors.iter().filter(|c| !named.contains(c)).map(|c| c.as_str()).collect();
            if !missing.is_empty() {
                return Err(format!(
                    "#match: no arm for {} of the type {} (add one, or an #else arm)",
                    missing.join(", "),
                    ty.name
                ));
            }
        }
        let (name, params) = (ty.name.clone(), ty.params.clone());
        let mut args = HashMap::new();
        let mut value = Vec::with_capacity(params.len());
        for param in params {
            let arg = Type::Var(self.fresh());
            value.push(arg.clone());
            args.insert((Kind::Value, param), arg);
        }
        Ok(Matching {
            arms: &node.arms,
            next: 0,
            value: Type::app(&name, value),
            args,
            under: self.fresh(),
            after: self.fresh(),
        })
    }

    /// What the arm of a `#match` finds on the stack, above what was under
    /// the value: the fields of its constructor, the first on top, or (for
    /// `#else`) the value.
    fn arm_input(&self, matching: &Matching, arm: &Arm) -> Vec<Type> {
        match &arm.ctor {
            None => vec![matching.value.clone()],
            Some(name) => {
                let fields = &self.declared.ctors[name].1;
                fields.iter().rev().map(|field| self.copy(field, &matching.args)).collect()
            }
        }
    }

    /// Starts on the code `node`.
    fn enter<'a>(&mut self, node: &'a Node, frames: &mut Vec<Frame<'a>>) -> Check<Step<'a>> {
        Ok(match node {
            Node::Literal(_) | Node::Word(_) => Step::Return(self.leaf(node)?),
            Node::Sequence(s) => match s.kind {
                SeqKind::Seq => {
                    let acc = self.identity();
                    frames.push(Frame::Seq { items: flat(node), next: 0, acc, began: None });
                    Step::Resume
                }
                SeqKind::Pipe => {
                    frames.push(Frame::Pipe { right: &s.right, left: None });
                    Step::Enter(Some(&s.left))
                }
                SeqKind::Method => {
                    frames.push(Frame::Method { right: &s.right, left: None });
                    Step::Enter(Some(&s.left))
                }
            },
            Node::Scope(s) => {
                if s.kind == ScopeKind::Quote {
                    self.level += 1;
                    frames.push(Frame::Quote { fields: self.pending.len() });
                }
                self.enter_scope(s, None, frames)?
            }
            Node::Match(m) => {
                let matching = self.matching(m)?;
                frames.push(Frame::Match(matching));
                Step::Resume
            }
            Node::Typed(t) => {
                // a quote is a value; everything else here is code that runs
                let runs = !matches!(&*t.node, Node::Scope(s) if s.kind == ScopeKind::Quote);
                frames.push(Frame::Typed { written: &t.ty, runs });
                Step::Enter(Some(&t.node))
            }
            Node::Build(_) => unreachable!("alphavary replaces #struct with a call"),
        })
    }

    /// Goes on with `frame`, which was waiting for `value`: the effect of
    /// the code inside it, or nothing if it was waiting for something else
    /// to be done.
    fn resume<'a>(
        &mut self,
        frame: Frame<'a>,
        value: Option<FuncType>,
        frames: &mut Vec<Frame<'a>>,
        uses: &mut Uses<'a>,
    ) -> Check<Step<'a>> {
        let effect = |value: Option<FuncType>| value.expect("the frame was waiting for an effect");
        match frame {
            Frame::Seq { items, mut next, mut acc, began } => {
                if let Some(value) = value {
                    acc = match began {
                        Some(began) => self.join(acc, value, began)?,
                        None => self.then(acc, value)?,
                    };
                }
                while next < items.len() {
                    let pair = match items.get(next + 1) {
                        Some(after) => islet(items[next], after),
                        None => None,
                    };
                    if let Some((quote, binder)) = pair {
                        // a word: its type is worked out along with the rest
                        // of its group when the first definition of the
                        // group is reached
                        if !self.solved.contains_key(&node_id(binder)) {
                            let group = self.group(letchain(quote, binder), uses);
                            frames.push(Frame::Seq { items, next, acc, began: None });
                            frames.push(Frame::Group(group));
                            return Ok(Step::Resume);
                        }
                        let bound = self.solved.remove(&node_id(binder));
                        let began = Some(self.begin());
                        frames.push(Frame::Seq { items, next: next + 2, acc, began });
                        return self.enter_scope(binder, bound, frames);
                    }
                    let item = items[next];
                    next += 1;
                    let began = self.begin();
                    if let Node::Literal(_) | Node::Word(_) = item {
                        let value = self.leaf(item)?;
                        acc = self.join(acc, value, began)?;
                    } else {
                        frames.push(Frame::Seq { items, next, acc, began: Some(began) });
                        return self.enter(item, frames);
                    }
                }
                Ok(Step::Return(acc))
            }
            Frame::Scope { kind, argtypes, mark, fields } => {
                let effect = self.scope_exit(kind, argtypes, effect(value), fields)?;
                self.scopes.leave(mark);
                Ok(Step::Return(effect))
            }
            Frame::Typed { written, runs } => {
                Ok(Step::Return(self.declared_as(effect(value), written, runs)?))
            }
            Frame::Match(mut matching) => {
                let arms = matching.arms;
                if let Some(found) = value {
                    // the arm that was under way runs on what it is given,
                    // and leaves what every arm does
                    let given = self.arm_input(&matching, &arms[matching.next - 1]);
                    let under = StackType { row: matching.under.clone(), top: Vec::new() };
                    let supplied = FuncType {
                        output: StackType { row: matching.under.clone(), top: given },
                        input: under,
                    };
                    let ran = self.then(supplied, found)?;
                    let after = StackType { row: matching.after.clone(), top: Vec::new() };
                    self.solve(Job::Stacks(ran.output.clone(), after, Relation::Subsume))?;
                }
                match arms.get(matching.next) {
                    Some(arm) => {
                        matching.next += 1;
                        frames.push(Frame::Match(matching));
                        self.enter_scope(&arm.body, None, frames)
                    }
                    None => Ok(Step::Return(FuncType {
                        input: StackType { row: matching.under, top: vec![matching.value] },
                        output: StackType { row: matching.after, top: Vec::new() },
                    })),
                }
            }
            Frame::Quote { fields } => {
                // the type of a quote literal is generalised on the spot
                self.settle_fields(fields, false)?;
                let qt = self.resolve_func(&effect(value));
                let qvars = self.generalizable(&qt);
                self.level -= 1;
                let t = if qvars.is_empty() { Type::func(qt) } else { Type::forall(qvars, qt) };
                Ok(Step::Return(self.produce(t)))
            }
            Frame::Pipe { right, left: None } => {
                frames.push(Frame::Pipe { right, left: value });
                Ok(Step::Enter(Some(right)))
            }
            Frame::Pipe { left: Some(l), .. } => {
                let r = effect(value);
                if self.height(&l.output) != self.height(&r.input) {
                    return Err("Pipe mismatch".to_string());
                }
                Ok(Step::Return(self.then(l, r)?))
            }
            Frame::Method { right, left: None } => {
                let mut l = effect(value);
                // (in a chain of calls each receiver's input is the one
                // before's, a row further on: keep it short)
                l.input = self.sprune(&l.input);
                if !l.input.top.is_empty() {
                    return Err("Receiver expression cannot require arguments".to_string());
                }
                if self.height(&l.output) != 1 {
                    return Err("Receiver expression must produce a single output".to_string());
                }
                frames.push(Frame::Method { right, left: Some(l) });
                Ok(Step::Enter(Some(right)))
            }
            Frame::Method { left: Some(l), .. } => {
                let r = effect(value);
                if self.height(&r.input) == 0 {
                    return Err("Method calls must take at least one argument (the receiver)"
                        .to_string());
                }
                Ok(Step::Return(self.then(l, r)?))
            }
            Frame::Group(mut group) => {
                let comp = match group.comps.get(group.next) {
                    Some(comp) => comp,
                    None => {
                        self.scopes.leave(group.mark);
                        return Ok(Step::Resume);
                    }
                };
                let members: Vec<(&Scope, &Scope)> = comp.iter().map(|&i| group.chain[i]).collect();
                group.next += 1;
                frames.push(Frame::Group(group));
                let id = node_id(members[0].1);
                if let Some(all) = self.kept.get(&id).cloned() {
                    // these words were inferred before: if what their types
                    // were worked out from is as it was then, so are they
                    for kept in all.iter().rev() {
                        if let Some(fit) = self.fits(kept) {
                            self.reuse(&members, kept, fit)?;
                            return Ok(Step::Resume);
                        }
                    }
                }
                // words met again are inferred apart from what is around
                // them, so that the result can be kept whatever that is
                let apart = self.inferring > 0 && !self.met.insert(id);
                let component = self.component(members, apart)?;
                self.pass(component, frames)
            }
            Frame::Component(mut component) => {
                component.types.push(effect(value));
                self.defining.pop();
                if let Some(&(quote, binder)) = component.members.get(component.types.len()) {
                    self.defining.push(binder.args[0].val.clone());
                    frames.push(Frame::Component(component));
                    return self.enter_scope(quote, None, frames);
                }
                self.scopes.leave(component.inside);
                match self.settle(&mut component)? {
                    Some(lets) => {
                        if component.passes > 0 {
                            self.guessing.pop();
                        }
                        self.pend_floor.pop();
                        for (_, binder) in &component.members {
                            self.unknown.remove(&binder.args[0].val);
                        }
                        self.level -= 1;
                        self.inferring -= 1;
                        // Types worked out from nothing that varies outside
                        // these words are the same every time.  They are
                        // kept if this may be done again, which is if the
                        // words are inside a quote that is being inferred
                        // for a word.
                        // (nor from a field that is still to be settled)
                        let fixed = self.reach >= component.place
                            && lets.iter().all(|b| !b.varies)
                            && self.pending.len() == component.fields;
                        // (places inside the words mean nothing outside them)
                        self.reach = if fixed { component.reach } else { self.reach.min(component.reach) };
                        let lets = if component.apart {
                            let apart = self.apart.pop().expect("the words are being inferred apart");
                            self.release(&component, lets, apart)?
                        } else {
                            if fixed && self.inferring > 0 {
                                let kept = Kept {
                                    lets: lets.clone(),
                                    needs: Vec::new(),
                                    vars: Vec::new(),
                                    free: VarSet::new(),
                                    records: Chunk(Vec::new()),
                                };
                                self.keep(&component, kept, &HashMap::new(), None);
                            }
                            lets
                        };
                        self.define(&component.members, lets);
                        Ok(Step::Resume)
                    }
                    None => {
                        self.records.truncate(component.records);
                        component.passes += 1;
                        let stuck: Vec<&str> = component
                            .members
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| component.guesses[*i].is_some())
                            .map(|(_, (_, b))| b.args[0].val.split(':').next().unwrap_or(""))
                            .collect();
                        // (a pass in which overloaded references were left
                        // open found less than a pass does otherwise)
                        let limit = if self.overloads.is_empty() {
                            RECURSION_PASSES
                        } else {
                            2 * RECURSION_PASSES
                        };
                        if component.passes == limit {
                            return Err(format!(
                                "Cannot infer a type for the recursive word(s) {}; declare one",
                                stuck.join(", ")
                            ));
                        }
                        // from here on the words are assumed to have types
                        // that a pass found (see `GUESSED_SIZE`)
                        if component.passes == 1 {
                            self.guessing.push(stuck.join(", "));
                        }
                        self.pass(component, frames)
                    }
                }
            }
        }
    }

    /// Find the types of a group of word definitions (see `ast::letchain`).
    ///
    /// The words are in scope in each other's quotes.  The group is split
    /// into sets of words that really do depend on each other, and the sets
    /// are solved one at a time, each after the ones it uses, so that a word
    /// is as polymorphic as it can be wherever it is merely used and not
    /// recursed into.
    fn group<'a>(&mut self, chain: Vec<(&'a Scope, &'a Scope)>, uses: &mut Uses<'a>) -> Group<'a> {
        let comps = if chain.len() == 1 {
            // (whether a lone word uses itself is found out by inferring it)
            vec![vec![0]]
        } else {
            let position: HashMap<&String, usize> =
                chain.iter().enumerate().map(|(i, (_, b))| (&b.args[0].val, i)).collect();
            let deps: Vec<Vec<usize>> = chain
                .iter()
                .map(|(q, _)| {
                    // the words of the group that the quote refers to: found
                    // by going through the quote if it is small, and by
                    // looking each word up if the group is
                    let (from, to) = uses.span(q);
                    let mut d: Vec<usize> = if (to - from) / 8 <= chain.len() {
                        let mut refs = HashSet::new();
                        references(q.body.as_deref(), &mut refs);
                        let mut d: Vec<usize> = refs.iter().filter_map(|n| position.get(n).copied()).collect();
                        for n in &refs {
                            if let Some(cands) = self.overloads.get(*n) {
                                d.extend(cands.iter().filter_map(|c| position.get(c).copied()));
                            }
                        }
                        d
                    } else {
                        let by = &self.over_by_cand;
                        let used = position.iter().filter(|(name, _)| {
                            uses.within(name, from, to)
                                || by.get(**name).map_or(false, |ps| ps.iter().any(|p| uses.within(p, from, to)))
                        });
                        used.map(|(_, i)| *i).collect()
                    };
                    d.sort_unstable();
                    d.dedup();
                    d
                })
                .collect();
            components(&deps)
        };
        // the words solved so far come into scope here
        Group { chain, comps, next: 0, mark: self.scopes.mark() }
    }

    /// Brings a set of words whose types are known into scope for the rest
    /// of their group.
    fn define(&mut self, members: &[(&Scope, &Scope)], lets: Vec<Rc<Binding>>) {
        let mut bindings = Vec::with_capacity(lets.len());
        for ((_, binder), bound) in members.iter().zip(lets) {
            self.solved.insert(node_id(binder), bound.clone());
            bindings.push((binder.args[0].val.clone(), bound));
        }
        self.scopes.enter(bindings);
    }

    /// Keeps the types of a set of words that has just been inferred, and
    /// the binders met in their quotes with the types those have now: what
    /// the variables in them stand for may be forgotten before the types are
    /// used again (see `undo`).
    ///
    /// `kept` is what is kept, but for the binders; `renamed` gives the
    /// names that the free variables have in it, and `here` is what those
    /// are for the binders just met.
    fn keep(
        &mut self,
        component: &Component,
        mut kept: Kept,
        renamed: &HashMap<Key, Type>,
        here: Option<Rc<Stands>>,
    ) {
        let mut records: Records = self.records.drain(component.records..).collect();
        for record in &mut records {
            match record {
                Record::Binder(_, b) => {
                    *b = Binding::make(self.copy(&b.ty, renamed), b.word, VarSet::new(), false, FIXED);
                }
                // what the variables of kept types inside these words are
                // now, likewise
                Record::Kept(_, Some(stands)) => {
                    let now: Stands =
                        stands.iter().map(|(key, found)| (key.clone(), self.copy_found(found, renamed))).collect();
                    *stands = Rc::new(now);
                }
                Record::Kept(_, None) => {}
            }
        }
        kept.records = Chunk(records);
        let kept = Rc::new(kept);
        self.records.push(Record::Kept(kept.clone(), here));
        let all = self.kept.entry(node_id(component.members[0].1)).or_default();
        if all.len() == KEPT {
            all.remove(0);
        }
        all.push(kept);
    }

    /// The binding that a reference to `name` is to use: `real`, the one in
    /// scope, or what stands in for it if the reference is from a set of
    /// words that is being inferred apart from it (see "Kept types").
    fn outside(&mut self, name: &str, real: Rc<Binding>, place: usize) -> Rc<Binding> {
        match self.apart.last() {
            // (a binding that is the same every time needs no stand-in)
            Some(top) if place < top.place && (real.varies || real.floor != FIXED) => {
                if let Some(&i) = top.held.get(&place) {
                    return top.needs[i].like.clone();
                }
            }
            _ => return real,
        }
        // Each set of words that the name is outside of has its own
        // stand-in, for the stand-in of the set around it: find the
        // innermost one there is so far, and go inwards from it.
        let mut from = self.apart.len() - 1;
        let mut source = real;
        while from > 0 {
            let around = &self.apart[from - 1];
            if place >= around.place {
                break;
            }
            if let Some(&i) = around.held.get(&place) {
                source = around.needs[i].like.clone();
                break;
            }
            from -= 1;
        }
        for i in from..self.apart.len() {
            source = self.stand_in(i, name, place, source);
        }
        source
    }

    /// Makes what stands in for the binding `source` of `name` in the set
    /// of words `self.apart[i]`: the same binding with the free variables of
    /// its type, as that is now, renamed.
    fn stand_in(&mut self, i: usize, name: &str, place: usize, source: Rc<Binding>) -> Rc<Binding> {
        let level = self.apart[i].level;
        for key in self.free(&source.ty) {
            // (a rigid type stands for itself)
            let own = source.quantified.contains(&key)
                || key.0 == Kind::Rigid
                || self.row_skolems.contains(&key.1);
            if !own && !self.apart[i].renamed.contains_key(&key) {
                // (what stands in for the type of a number is one too)
                let prefix = match (key.0, prefix_of(kind_of(&key.1))) {
                    (Kind::Value, Some(prefix)) => prefix,
                    _ => '#',
                };
                let var = self.name_at(prefix, level);
                self.apart[i].order.push((key.clone(), var.clone()));
                self.apart[i].renamed.insert(key, Type::Var(var));
            }
        }
        let ty = self.copy(&source.ty, &self.apart[i].renamed);
        let like = Binding::make(ty, source.word, source.quantified.clone(), true, FIXED);
        let apart = &mut self.apart[i];
        apart.held.insert(place, apart.needs.len());
        apart.needs.push(Held { name: name.to_string(), like: like.clone(), source });
        like
    }

    /// The end of a set of words that was inferred apart from its
    /// surroundings: puts what was found out about the stand-ins to the
    /// bindings they stood for, and keeps the result if it is all there is
    /// to inferring the words.  Returns the bindings of the words.
    fn release(
        &mut self,
        component: &Component,
        lets: Vec<Rc<Binding>>,
        apart: Apart,
    ) -> Check<Vec<Rc<Binding>>> {
        let Apart { needs, order, .. } = apart;
        // what the new variables were found to be, and the types of the
        // words, with every value put in: a later pass of an enclosing word
        // forgets the values
        let mut vars: Vec<Stood> = Vec::with_capacity(order.len());
        let mut free = VarSet::new();
        for ((kind, _), var) in &order {
            let found = self.found(*kind, var);
            match &found {
                Found::Type(t) => self.ftv(t, &mut free),
                Found::Stack(s) => self.ftv_stack(s, &mut free),
            }
            let var = (*kind, var.clone());
            let same = !self.known(&var);
            vars.push(Stood { var, found, same });
        }
        let lets: Vec<Rc<Binding>> = lets
            .iter()
            .map(|b| {
                let ty = self.resolve(&b.ty);
                let varies = !closed(&ty, &b.quantified);
                Binding::make(ty, true, b.quantified.clone(), varies, b.floor)
            })
            .collect();
        // The result can be used again if nothing else came of inferring
        // the words: no use of a field is left to settle, and the types of
        // the words have no free variables but those of what was needed.
        let rigid = |(kind, name): &Key| *kind == Kind::Rigid || self.row_skolems.contains(name);
        let whole = self.pending.len() == component.fields
            && !free.iter().any(rigid)
            && lets.iter().all(|b| {
                b.ty.all_written(|kind, name| {
                    let key = (kind, name.clone());
                    // (the type of a number that is not known yet is one
                    // type wherever the words are used: it stays as it is)
                    // (the type of a number that is not known yet is one
                    // type wherever the words are used: it stays as it is)
                    b.quantified.contains(&key) || free.contains(&key) || (kind == Kind::Value && kind_of(name) != 0)
                })
            });
        if whole {
            // what is kept has variables of its own (it is put away before
            // the variables it was worked out with are given values)
            // (those are no numbers of the program: what is kept has no
            // type until it is used)
            let open = self.open_numbers.len();
            let renamed = self.fresh_map(&free);
            self.open_numbers.truncate(open);
            let name = |t: &Type| match t {
                Type::Var(name) => name.clone(),
                _ => unreachable!("a variable is renamed to a variable"),
            };
            let here: Stands = renamed
                .iter()
                .map(|((kind, real), own)| {
                    let found = match kind {
                        Kind::Row => Found::Stack(bare(real)),
                        _ => Found::Type(Type::Var(real.clone())),
                    };
                    ((*kind, name(own)), found)
                })
                .collect();
            let kept = Kept {
                lets: lets
                    .iter()
                    .map(|b| {
                        let ty = self.copy(&b.ty, &renamed);
                        Binding::make(ty, true, b.quantified.clone(), b.varies, FIXED)
                    })
                    .collect(),
                needs: needs.iter().map(|held| Need { name: held.name.clone(), like: held.like.clone() }).collect(),
                vars: vars
                    .iter()
                    .map(|stood| Stood {
                        var: stood.var.clone(),
                        found: self.copy_found(&stood.found, &renamed),
                        same: stood.same,
                    })
                    .collect(),
                free: renamed.iter().map(|((kind, _), own)| (*kind, name(own))).collect(),
                records: Chunk(Vec::new()),
            };
            self.keep(component, kept, &renamed, (!here.is_empty()).then(|| Rc::new(here)));
        }
        // Here, the stand-ins are what they stood for.  A variable that
        // nothing was found out about is given the variable it stood for as
        // its value, and otherwise that one is given what was found: in
        // either case the variable of the surroundings is the one that is
        // left in every type, as it would be had it been used itself.  (It
        // matters which: when the pass of an enclosing word is over, the
        // guess it leaves keeps the variables in it, but not their values.)
        for held in &needs {
            if held.like.used.get() {
                held.source.used.set(true);
            }
        }
        for (((kind, real), var), stood) in order.iter().zip(&vars) {
            let (to, from) = if stood.same { (var, real) } else { (real, var) };
            self.solve(match kind {
                Kind::Row => Job::Stacks(bare(to), bare(from), Relation::Unify),
                _ => Job::Relate(Type::Var(to.clone()), Type::Var(from.clone()), Relation::Unify),
            })?;
        }
        Ok(lets)
    }

    /// Can the kept types be used here?  They can if the names they were
    /// worked out from have types of the same form here as they had then.
    fn fits(&mut self, kept: &Kept) -> Option<Fit> {
        let mut fit = Fit { refs: Vec::with_capacity(kept.needs.len()), onto: HashMap::new() };
        if kept.needs.is_empty() {
            return Some(fit);
        }
        for need in &kept.needs {
            let (real, place) = self.lookup(&need.name)?;
            let reach = reached(&real, place);
            fit.refs.push((self.outside(&need.name, real, place), reach));
        }
        fit.onto = self.alike(kept, &fit.refs)?;
        // (every variable that was renamed is in one of the types)
        kept.vars.iter().all(|stood| fit.onto.contains_key(&stood.var)).then_some(fit)
    }

    /// Compares the types that kept types were worked out from with the
    /// types of the same names here, `refs`.  If they differ only in what
    /// their variables are called (free ones for free ones, each for one,
    /// and likewise the quantified ones), returns the variable here for
    /// each variable there.
    fn alike(&self, kept: &Kept, refs: &[(Rc<Binding>, usize)]) -> Option<HashMap<Key, Key>> {
        enum Pair<'a> {
            Types(&'a Type, &'a Type),
            Stacks(&'a StackType, &'a StackType),
        }
        /// The variables matched so far, and the quantified ones on each
        /// side.
        #[derive(Default)]
        struct Vars {
            onto: HashMap<Key, Key>,
            back: HashMap<Key, Key>,
            there: HashSet<Key>,
            here: HashSet<Key>,
        }
        impl Vars {
            fn same(&mut self, checker: &Checker, kind: Kind, there: &Name, here: &Name) -> bool {
                if checker.row_skolems.contains(there) || checker.row_skolems.contains(here) {
                    return there == here;
                }
                let (there, here) = ((kind, there.clone()), (kind, here.clone()));
                if self.there.contains(&there) != self.here.contains(&here) {
                    return false;
                }
                match (self.onto.get(&there), self.back.get(&here)) {
                    (None, None) => {
                        self.onto.insert(there.clone(), here.clone());
                        self.back.insert(here, there);
                        true
                    }
                    (Some(h), Some(t)) => *h == here && *t == there,
                    _ => false,
                }
            }
        }
        let mut vars = Vars::default();
        // the types there are as they were written down then; the types
        // here are read with the values of their variables put in
        let mut work: Vec<Pair> = Vec::new();
        for (need, (b, _)) in kept.needs.iter().zip(refs) {
            let like = &need.like;
            if like.word != b.word || like.quantified.len() != b.quantified.len() {
                return None;
            }
            vars.there.extend(like.quantified.iter().cloned());
            vars.here.extend(b.quantified.iter().cloned());
            work.push(Pair::Types(&like.ty, &b.ty));
            while let Some(pair) = work.pop() {
                match pair {
                    Pair::Stacks(there, here) => {
                        let (row, items) = self.stack_items(here);
                        if there.top.len() != items.len() || !vars.same(self, Kind::Row, &there.row, row) {
                            return None;
                        }
                        work.extend(there.top.iter().zip(items).map(|(t, h)| Pair::Types(t, h)));
                    }
                    Pair::Types(there, here) => match (there, self.vprune(here)) {
                        (Type::Var(t), Type::Var(h)) => {
                            if !vars.same(self, Kind::Value, t, h) {
                                return None;
                            }
                        }
                        (Type::Skolem(t), Type::Skolem(h)) if t == h => {}
                        (Type::Atom(t), Type::Atom(h)) if t == h => {}
                        (Type::App(t), Type::App(h)) if t.name == h.name && t.args.len() == h.args.len() => {
                            work.extend(t.args.iter().zip(&h.args).map(|(t, h)| Pair::Types(t, h)));
                        }
                        (Type::Func(t), Type::Func(h)) => {
                            work.push(Pair::Stacks(&t.output, &h.output));
                            work.push(Pair::Stacks(&t.input, &h.input));
                        }
                        (Type::Forall(t), Type::Forall(h)) => {
                            // (the very same type, with nothing in it that
                            // could be something else now)
                            if Rc::ptr_eq(t, h) && t.written().is_empty() && self.sound(h) {
                                continue;
                            }
                            if t.vars.len() != h.vars.len() {
                                return None;
                            }
                            vars.there.extend(t.vars.iter().cloned());
                            vars.here.extend(h.vars.iter().cloned());
                            work.push(Pair::Stacks(&t.body.output, &h.body.output));
                            work.push(Pair::Stacks(&t.body.input, &h.body.input));
                        }
                        _ => return None,
                    },
                }
            }
        }
        Some(vars.onto)
    }

    /// Uses kept types for a set of words (see "Kept types"): what
    /// inferring the words would find out about the names they refer to
    /// is put to those names, and the words come into scope.
    fn reuse(&mut self, members: &[(&Scope, &Scope)], kept: &Rc<Kept>, fit: Fit) -> Check<()> {
        if kept.needs.is_empty() {
            self.records.push(Record::Kept(kept.clone(), None));
            self.define(members, kept.lets.clone());
            return Ok(());
        }
        // the names count as referred to
        let mut low = FIXED;
        for (b, reach) in &fit.refs {
            b.used.set(true);
            low = low.min(*reach);
        }
        self.reach = self.reach.min(low);
        debug_assert!(kept.free.iter().all(|key| !self.known(key)), "a kept variable has a value");
        // A variable that nothing was found out about is, here, the
        // variable of the surroundings that is where it was; the other
        // variables in what is kept are new ones for each use.
        let mut m: HashMap<Key, Type> = HashMap::new();
        for stood in kept.vars.iter().filter(|stood| stood.same) {
            let own = match &stood.found {
                Found::Type(Type::Var(name)) => name.clone(),
                Found::Stack(s) => s.row.clone(),
                _ => unreachable!("nothing was found out about the variable"),
            };
            m.insert((stood.var.0, own), Type::Var(fit.onto[&stood.var].1.clone()));
        }
        for key in &kept.free {
            if !m.contains_key(key) {
                m.insert(key.clone(), Type::Var(self.fresh()));
            }
        }
        for stood in kept.vars.iter().filter(|stood| !stood.same) {
            let here = &fit.onto[&stood.var].1;
            let job = match self.copy_found(&stood.found, &m) {
                Found::Type(t) => Job::Relate(Type::Var(here.clone()), t, Relation::Unify),
                Found::Stack(s) => Job::Stacks(bare(here), s, Relation::Unify),
            };
            self.solve(job)?;
        }
        let lets = kept
            .lets
            .iter()
            .map(|b| Binding::make(self.copy(&b.ty, &m), true, b.quantified.clone(), b.varies, low))
            .collect();
        let stands: Stands = m
            .into_iter()
            .map(|(key, t)| {
                let found = match (key.0, t) {
                    (Kind::Row, Type::Var(name)) => Found::Stack(bare(&name)),
                    (_, t) => Found::Type(t),
                };
                (key, found)
            })
            .collect();
        self.records.push(Record::Kept(kept.clone(), (!stands.is_empty()).then(|| Rc::new(stands))));
        self.define(members, lets);
        Ok(())
    }

    /// Types for words that are defined in terms of each other (or one word,
    /// recursive or not).
    ///
    /// Each word is polymorphic inside the quotes as well as after them: a
    /// recursive call usually happens with more on the stack than the outer
    /// call had, so it needs its own row at least.
    ///
    /// A declared type is a signature.  The word has exactly that type, in
    /// the quotes and after them, and its quote must be at least as general
    /// as it says.
    ///
    /// The types of the other words are found by iteration.  The quotes are
    /// first checked with nothing assumed about those words, which gives a
    /// candidate type for each; they are then checked again assuming the
    /// candidates, and the candidates are accepted once every quote is seen
    /// to have its candidate type under those assumptions.  (The earlier
    /// passes only supply guesses.  The accepting pass is an ordinary check
    /// of the quotes against assumed signatures.)
    fn component<'a>(
        &mut self,
        members: Vec<(&'a Scope, &'a Scope)>,
        apart: bool,
    ) -> Check<Component<'a>> {
        if apart {
            self.apart.push(Apart {
                place: self.scopes.trail.len(),
                level: self.level,
                needs: Vec::new(),
                held: HashMap::new(),
                renamed: HashMap::new(),
                order: Vec::new(),
            });
        }
        // everything to do with the words is a level down, until their types
        // have been generalised
        self.level += 1;
        self.inferring += 1;
        // what the words refer to is noted from here on
        let reach = std::mem::replace(&mut self.reach, FIXED);
        let n = members.len();
        let mut sigs: Vec<Option<Scheme>> = vec![None; n];
        let mut guesses: Vec<Option<Scheme>> = vec![None; n];
        for (i, (_, binder)) in members.iter().enumerate() {
            if let Some(declared_type) = &binder.args[0].ty {
                let mut names = HashMap::new();
                let sig = self.annot(Some(declared_type), &mut names)?;
                let mut declared: VarSet = names.into_iter().map(|((k, _), v)| (k, v)).collect();
                let body = match sig {
                    Type::Forall(p) => {
                        declared.extend(p.vars.iter().cloned());
                        p.body.clone()
                    }
                    Type::Func(f) => (*f).clone(),
                    _ => unreachable!("a word's declared type is a function type"),
                };
                sigs[i] = Some((declared, body));
            } else {
                let (anyin, anyout) = (self.fresh(), self.fresh());
                let vars = VarSet::from([(Kind::Row, anyin.clone()), (Kind::Row, anyout.clone())]);
                let body = FuncType {
                    input: StackType { row: anyin, top: Vec::new() },
                    output: StackType { row: anyout, top: Vec::new() },
                };
                guesses[i] = Some((vars, body));
            }
        }
        self.pend_floor.push((self.pending.len(), self.uses));
        Ok(Component {
            members,
            sigs,
            guesses,
            fields: self.pending.len(),
            entry: (self.trail.len(), self.lowered.len()),
            passes: 0,
            recs: Vec::new(),
            types: Vec::new(),
            records: 0,
            inside: self.scopes.mark(),
            reach,
            place: self.scopes.trail.len(),
            apart,
        })
    }

    /// Starts a pass over the quotes of a component, with the words assumed
    /// to have their declared or guessed types.
    fn pass<'a>(
        &mut self,
        mut component: Component<'a>,
        frames: &mut Vec<Frame<'a>>,
    ) -> Check<Step<'a>> {
        // each pass starts again from the substitution as it was on entry
        self.undo_but(component.entry, true);
        self.pending.truncate(component.fields);
        // (the overloaded uses of the pass before are gone)
        self.waiting = self.pending.iter().filter(|p| matches!(&p.over, Some(o) if !o.done)).count();
        if let Some(&(_, first)) = self.pend_floor.last() {
            self.dirty.split_off(&first);
            self.open.split_off(&first);
        }
        self.defining.push(component.members[0].1.args[0].val.clone());
        for (i, (_, binder)) in component.members.iter().enumerate() {
            if component.sigs[i].is_none() {
                if component.passes == 0 {
                    self.unknown.insert(binder.args[0].val.clone());
                } else {
                    self.unknown.remove(&binder.args[0].val);
                }
            }
        }
        component.records = self.records.len();
        component.types.clear();
        component.recs = (0..component.members.len())
            .map(|i| {
                let (vars, body) =
                    component.sigs[i].as_ref().or(component.guesses[i].as_ref()).unwrap();
                // (assumed: it varies whatever its type is)
                Binding::make(Type::func(body.clone()), true, vars.clone(), true, FIXED)
            })
            .collect();
        let assumed = component
            .members
            .iter()
            .zip(&component.recs)
            .map(|((_, b), rec)| (b.args[0].val.clone(), rec.clone()))
            .collect();
        // A guess from the pass before may mention variables of that pass,
        // which is over: they stand for the types of things in scope then.
        // While the guess is assumed they are free in the type of something
        // in scope, so they are at this level and not at the one they were
        // made at, inside the quotes (see "Levels").
        for rec in &component.recs {
            let mut free = self.free(&rec.ty);
            free.retain(|k| !rec.quantified.contains(k));
            self.lower(&free, self.level);
        }
        component.inside = self.scopes.mark();
        self.scopes.enter(assumed);
        let quote = component.members[0].0;
        frames.push(Frame::Component(component));
        self.enter_scope(quote, None, frames)
    }

    /// The end of a pass.  Returns the bindings of the words if the pass
    /// bore out what it assumed, and otherwise leaves better guesses for the
    /// next one.
    fn settle(&mut self, component: &mut Component) -> Check<Option<Vec<Rc<Binding>>>> {
        self.settle_fields(component.fields, false)?;
        // was a reference left unsettled because nothing was known of a
        // word of this set?  Then this pass only supplies guesses.
        let mut blind = false;
        for (_, binder) in &component.members {
            blind |= self.blind.remove(&binder.args[0].val);
        }
        let Component { sigs, guesses, recs, types, place, .. } = component;
        let mut settled = true;
        // (only now is it known which of the words were referred to)
        for (i, qt) in types.iter().enumerate() {
            let qt = self.resolve_func(qt);
            self.outgrew()?;
            let found: Scheme = (self.generalizable(&qt), qt);
            if let Some(sig) = &sigs[i] {
                self.solve(Job::Poly(forall(&found), forall(sig)))?;
            } else if blind {
                guesses[i] = Some(found);
                settled = false;
            } else if !recs[i].used.get() {
                // not recursive after all: nothing was assumed
                guesses[i] = Some(found);
            } else {
                let guess = forall(guesses[i].as_ref().unwrap());
                if self.solve(Job::Poly(forall(&found), guess)).is_err() {
                    // (the one error that is not the guess being wrong)
                    self.outgrew()?;
                    guesses[i] = Some(found);
                    settled = false;
                }
            }
        }
        if !settled {
            return Ok(None);
        }
        // what the types were worked out from, if that is outside the words
        let floor = if self.reach < *place { self.reach } else { FIXED };
        let mut lets = Vec::with_capacity(sigs.len());
        for i in 0..sigs.len() {
            let (vars, body) = match (&sigs[i], &guesses[i]) {
                (Some((vars, body)), _) => {
                    let mut vars = vars.clone();
                    vars.extend(self.generalizable(body));
                    (vars, body)
                }
                (None, Some((vars, body))) => (vars.clone(), body),
                (None, None) => unreachable!(),
            };
            let ty = Type::func(body.clone());
            let varies = !closed(&ty, &vars);
            lets.push(Binding::make(ty, true, vars, varies, floor));
        }
        Ok(Some(lets))
    }

    /// The stack effect of the code `node`.
    fn infer(&mut self, node: Option<&Node>) -> Check<FuncType> {
        // the constructs that the code being inferred is inside of
        let mut frames: Vec<Frame> = Vec::new();
        let mut uses = Uses { program: node, index: None };
        let mut step = Step::Enter(node);
        loop {
            self.outgrew()?;
            step = match step {
                Step::Enter(None) => Step::Return(self.identity()),
                Step::Enter(Some(node)) => self.enter(node, &mut frames)?,
                Step::Return(effect) => match frames.pop() {
                    Some(frame) => self.resume(frame, Some(effect), &mut frames, &mut uses)?,
                    None => return Ok(effect),
                },
                Step::Resume => {
                    let frame = frames.pop().expect("something is waiting to go on");
                    self.resume(frame, None, &mut frames, &mut uses)?
                }
            };
        }
    }

    /// The stack effect of a string with directives: it takes an argument
    /// for each, the first directive's on top, and leaves a string.
    fn format_effect(&mut self, text: &str) -> Check<FuncType> {
        let pieces = format::parse(text)?;
        let row = self.fresh();
        let mut top: Vec<Type> = format::args(&pieces)
            .into_iter()
            .map(|arg| match arg {
                ArgType::Num => Type::Var(self.new_number('$')),
                ArgType::Float => Type::Var(self.new_number('^')),
                ArgType::Str => Type::atom("str"),
            })
            .collect();
        top.reverse();
        Ok(FuncType {
            input: StackType { row: row.clone(), top },
            output: StackType { row, top: vec![Type::atom("str")] },
        })
    }

    // ------------------------------------------------------------ display

    /// A type in source syntax: stacks top last, variables renamed.
    fn show(&self, t: &Type) -> String {
        Namer::new(self).show(&self.resolve(t))
    }

    fn show_stack(&self, s: &StackType) -> String {
        Namer::new(self).stack(&self.resolve_stack(s))
    }

    /// Two types shown with consistent variable names.
    fn showall(&self, a: &Type, b: &Type) -> (String, String) {
        let mut namer = Namer::new(self);
        let sa = namer.show(&self.resolve(a));
        let sb = namer.show(&self.resolve(b));
        (sa, sb)
    }
}

fn unify_func(a: &FuncType, b: &FuncType, jobs: &mut Vec<Job>) {
    // the inputs first: they are the last to go on the list
    jobs.push(Job::Stacks(a.output.clone(), b.output.clone(), Relation::Unify));
    jobs.push(Job::Stacks(a.input.clone(), b.input.clone(), Relation::Unify));
}

fn subsume_func(a: &FuncType, e: &FuncType, jobs: &mut Vec<Job>) {
    jobs.push(Job::Stacks(a.output.clone(), e.output.clone(), Relation::Subsume));
    // arguments are contravariant
    jobs.push(Job::Stacks(e.input.clone(), a.input.clone(), Relation::Subsume));
}

/// What inference does next.
enum Step<'a> {
    /// Start on this code.
    Enter(Option<&'a Node>),
    /// The code last started on has this effect: hand it to what was
    /// waiting for it.
    Return(FuncType),
    /// Go on with what was waiting, which was not waiting for an effect.
    Resume,
}

/// A construct that inference is inside of.
/// What was so when a piece of code was begun: how many variables there
/// were, how many had been given a value, and `Checker::oldest`.
#[derive(Clone, Copy)]
struct Began {
    count: usize,
    trail: usize,
    oldest: usize,
}

impl Began {
    /// No piece of code is being joined on: no variable is young.
    const NEVER: Began = Began { count: usize::MAX, trail: 0, oldest: usize::MAX };
}

enum Frame<'a> {
    /// A plain sequence: its members in execution order, the next one to
    /// infer, and the effect of those before it; `began` is for the member
    /// under way, if it is to be joined to them (see "High stacks").
    Seq { items: Vec<&'a Node>, next: usize, acc: FuncType, began: Option<Began> },
    /// A scope, whose body is being inferred.  `fields` is how many
    /// overloaded uses there had been before it.
    Scope { kind: ScopeKind, argtypes: Vec<Type>, mark: Mark, fields: usize },
    /// A quote literal, whose scope is being inferred.  `fields` is how
    /// many uses of shared field names were unsettled before it.
    Quote { fields: usize },
    /// A `#match`, one of whose arms is being inferred.
    Match(Matching<'a>),
    /// Code with a declared type, which is being inferred.
    Typed { written: &'a Type, runs: bool },
    /// `left | right`; `left` is its effect once that is known.
    Pipe { right: &'a Node, left: Option<FuncType> },
    /// `left . right`
    Method { right: &'a Node, left: Option<FuncType> },
    Group(Group<'a>),
    Component(Component<'a>),
}

/// A `#match` whose arms are being inferred.
struct Matching<'a> {
    arms: &'a [Arm],
    /// the arm after the one under way
    next: usize,
    /// the type of the value
    value: Type,
    /// what the parameters of that type stand for
    args: HashMap<Key, Type>,
    /// the stack under the value
    under: Name,
    /// the stack that every arm leaves
    after: Name,
}

/// A group of word definitions that is being solved.
struct Group<'a> {
    /// the (quote, binder) of each word
    chain: Vec<(&'a Scope, &'a Scope)>,
    /// the words in sets that depend on each other, in the order to solve
    /// them
    comps: Vec<Vec<usize>>,
    /// the next set to solve
    next: usize,
    /// where the scope stood before the group
    mark: Mark,
}

/// A set of words that depend on each other, being solved (see
/// `Checker::component`).
struct Component<'a> {
    members: Vec<(&'a Scope, &'a Scope)>,
    /// the declared types
    sigs: Vec<Option<Scheme>>,
    /// the candidate types of the words without one
    guesses: Vec<Option<Scheme>>,
    /// how many uses of shared field names were unsettled before the words
    fields: usize,
    /// where the substitution and the levels stood before the first pass
    /// (see `Checker::undo`)
    entry: (usize, usize),
    /// the passes that have failed
    passes: usize,
    // the pass in progress:
    /// what the words are assumed to be
    recs: Vec<Rc<Binding>>,
    /// the effects of the quotes inferred so far
    types: Vec<FuncType>,
    /// how many binders were on record before it
    records: usize,
    /// where the scope stood before the assumptions
    inside: Mark,
    /// `Checker::reach` as it was before these words
    reach: usize,
    /// how many names were in scope before these words
    place: usize,
    /// are the words being inferred apart from their surroundings (see
    /// "Kept types")?
    apart: bool,
}

/// Whether kept types can be used: see `Checker::fits`.
struct Fit {
    /// the bindings here of the names the types were worked out from, and
    /// what a reference to each adds to `Checker::reach`
    refs: Vec<(Rc<Binding>, usize)>,
    /// the variable here for each variable in the types those names had
    onto: HashMap<Key, Key>,
}

/// Where in the program each name is referred to, worked out when it is
/// first asked for.  The references are numbered in the order of a walk over
/// the program, so that those inside a scope are a range of numbers.
struct Uses<'a> {
    program: Option<&'a Node>,
    index: Option<UseIndex<'a>>,
}

#[derive(Default)]
struct UseIndex<'a> {
    /// the references to each name, in order
    at: HashMap<&'a str, Vec<usize>>,
    /// the references inside each scope (by `node_id`): from, to
    spans: HashMap<usize, (usize, usize)>,
}

impl<'a> Uses<'a> {
    fn index(&mut self) -> &UseIndex<'a> {
        let program = self.program;
        self.index.get_or_insert_with(|| {
            enum Visit<'a> {
                Node(&'a Node),
                /// The end of the scope that began at this reference.
                End(&'a Scope, usize),
            }
            let mut index = UseIndex::default();
            let mut count = 0;
            let mut work: Vec<Visit> = program.into_iter().map(Visit::Node).collect();
            while let Some(visit) = work.pop() {
                match visit {
                    Visit::Node(Node::Word(w)) => {
                        index.at.entry(&w.val).or_default().push(count);
                        count += 1;
                    }
                    Visit::Node(Node::Sequence(s)) => {
                        work.push(Visit::Node(&s.left));
                        work.push(Visit::Node(&s.right));
                    }
                    Visit::Node(Node::Scope(s)) => {
                        work.push(Visit::End(s, count));
                        work.extend(s.body.as_deref().map(Visit::Node));
                    }
                    Visit::Node(Node::Match(m)) => {
                        for arm in &m.arms {
                            work.extend(arm.body.body.as_deref().map(Visit::Node));
                        }
                    }
                    Visit::Node(Node::Typed(t)) => work.push(Visit::Node(&t.node)),
                    Visit::Node(Node::Literal(_) | Node::Build(_)) => {}
                    Visit::End(scope, from) => {
                        index.spans.insert(node_id(scope), (from, count));
                    }
                }
            }
            index
        })
    }

    /// The range of the references inside a scope.
    fn span(&mut self, scope: &Scope) -> (usize, usize) {
        self.index().spans.get(&node_id(scope)).copied().unwrap_or((0, 0))
    }

    /// Is `name` referred to in the range?
    fn within(&mut self, name: &str, from: usize, to: usize) -> bool {
        match self.index().at.get(name) {
            Some(at) => at.get(at.partition_point(|&n| n < from)).map_or(false, |&n| n < to),
            None => false,
        }
    }
}

/// How many words, literals and brackets a piece of code has.
fn size(node: Option<&Node>) -> usize {
    let mut count = 0;
    let mut work: Vec<&Node> = node.into_iter().collect();
    while let Some(node) = work.pop() {
        match node {
            Node::Sequence(s) => {
                work.push(&s.left);
                work.push(&s.right);
            }
            Node::Scope(s) => {
                count += 1;
                work.extend(s.body.as_deref());
            }
            Node::Match(m) => {
                for arm in &m.arms {
                    count += 1;
                    work.extend(arm.body.body.as_deref());
                }
            }
            Node::Typed(t) => work.push(&t.node),
            Node::Word(_) | Node::Literal(_) | Node::Build(_) => count += 1,
        }
    }
    count
}

/// The names of the words used in a piece of code.
fn references<'a>(node: Option<&'a Node>, acc: &mut HashSet<&'a String>) {
    let mut work: Vec<&Node> = node.into_iter().collect();
    while let Some(node) = work.pop() {
        match node {
            Node::Word(w) => {
                acc.insert(&w.val);
            }
            Node::Sequence(s) => {
                work.push(&s.left);
                work.push(&s.right);
            }
            Node::Scope(s) => work.extend(s.body.as_deref()),
            Node::Match(m) => {
                for arm in &m.arms {
                    work.extend(arm.body.body.as_deref());
                }
            }
            Node::Typed(t) => work.push(&t.node),
            Node::Literal(_) | Node::Build(_) => {}
        }
    }
}

/// Strongly connected components of a graph given as a list of sorted
/// successor lists, each component a sorted list of nodes, with every
/// component after the ones it leads to (Tarjan's algorithm, without
/// recursion: a chain of words that each use the one before is as deep as it
/// is long).
fn components(deps: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let n = deps.len();
    let mut index: Vec<Option<usize>> = vec![None; n];
    let mut low = vec![0; n];
    let mut on_stack = vec![false; n];
    let mut visited = 0;
    let mut stack: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    // the nodes being visited, each with the number of its successors
    // already looked at
    let mut path: Vec<(usize, usize)> = Vec::new();
    for root in 0..n {
        if index[root].is_some() {
            continue;
        }
        path.push((root, 0));
        while let Some(&(v, next)) = path.last() {
            if next == 0 {
                index[v] = Some(visited);
                low[v] = visited;
                visited += 1;
                stack.push(v);
                on_stack[v] = true;
            }
            if let Some(&w) = deps[v].get(next) {
                path.last_mut().expect("v is on the path").1 += 1;
                match index[w] {
                    None => path.push((w, 0)),
                    Some(iw) => {
                        if on_stack[w] {
                            low[v] = low[v].min(iw);
                        }
                    }
                }
                continue;
            }
            // every successor of v has been visited
            path.pop();
            if let Some(&(parent, _)) = path.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if Some(low[v]) == index[v] {
                let mut comp = Vec::new();
                loop {
                    let w = stack.pop().expect("the component's root is on the stack");
                    on_stack[w] = false;
                    comp.push(w);
                    if w == v {
                        break;
                    }
                }
                comp.sort_unstable();
                out.push(comp);
            }
        }
    }
    out
}

/// Chooses readable names for the variables of the types it is shown.
struct Namer<'a> {
    checker: &'a Checker,
    names: HashMap<Key, String>,
    /// how many rows, and how many value types, have a name
    named: [usize; 2],
}

/// Something still to be written out by `Namer::write`.
enum Show<'a> {
    Type(&'a Type),
    Stack(&'a StackType),
    Text(&'static str),
    /// The end of a polymorphic type, whose opening bracket is the piece at
    /// `open`.
    Quantifier { open: usize, poly: &'a Poly },
}

/// A function type after its opening bracket, the last part first.
fn inside(f: &FuncType) -> [Show<'_>; 4] {
    [Show::Text(")"), Show::Stack(&f.output), Show::Text(" -> "), Show::Stack(&f.input)]
}

impl<'a> Namer<'a> {
    fn new(checker: &'a Checker) -> Namer<'a> {
        Namer { checker, names: HashMap::new(), named: [0, 0] }
    }

    fn name(&mut self, key: Key, alphabet: &str) -> String {
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        let count = &mut self.named[if key.0 == Kind::Row { 0 } else { 1 }];
        let n = *count;
        *count += 1;
        let name = if n < alphabet.len() {
            alphabet[n..n + 1].to_string()
        } else {
            format!("{}{}", &alphabet[..1], n)
        };
        self.names.insert(key, name.clone());
        name
    }

    /// Writes out what is in `work`, the last thing first.
    fn write(&mut self, mut work: Vec<Show>) -> String {
        let mut pieces: Vec<String> = Vec::new();
        while let Some(show) = work.pop() {
            match show {
                Show::Text(text) => pieces.push(text.to_string()),
                Show::Stack(s) => {
                    pieces.push(self.name((Kind::Row, s.row.clone()), "RSTUVW"));
                    // the top item is written last: it goes on the list first
                    for x in s.top.iter().rev() {
                        work.push(Show::Type(x));
                        work.push(Show::Text(" "));
                    }
                }
                Show::Type(Type::Func(f)) => {
                    pieces.push("(".to_string());
                    work.extend(inside(f));
                }
                Show::Type(Type::Forall(p)) => {
                    // the quantifier is written when it is known which of
                    // the variables got a name
                    work.push(Show::Quantifier { open: pieces.len(), poly: p });
                    pieces.push("(".to_string());
                    work.extend(inside(&p.body));
                }
                // (the type of a number that is not known yet is shown as
                // what it is if nothing says)
                Show::Type(Type::Var(name)) if kind_of(name) != 0 => {
                    pieces.push(default_of(kind_of(name)).to_string())
                }
                Show::Type(Type::Var(name)) | Show::Type(Type::Skolem(name)) => {
                    let name = self.name((Kind::Value, name.clone()), "abcdefgh");
                    pieces.push(format!("'{}", name));
                }
                Show::Type(Type::Atom(val)) => pieces.push(val.to_string()),
                Show::Type(Type::App(a)) if a.args.is_empty() => pieces.push(a.name.to_string()),
                Show::Type(Type::App(a)) => {
                    pieces.push(format!("({}", a.name));
                    work.push(Show::Text(")"));
                    for x in a.args.iter().rev() {
                        work.push(Show::Type(x));
                        work.push(Show::Text(" "));
                    }
                }
                Show::Quantifier { open, poly } => {
                    let qs: Vec<String> = self
                        .checker
                        .qorder(&poly.vars, &poly.body, true)
                        .iter()
                        .filter_map(|k| {
                            let name = self.names.get(k)?;
                            Some(if k.0 == Kind::Value { format!("'{}", name) } else { name.clone() })
                        })
                        .collect();
                    if !qs.is_empty() {
                        pieces[open] = format!("(forall {} . ", qs.join(" "));
                    }
                }
            }
        }
        pieces.concat()
    }

    fn stack(&mut self, s: &StackType) -> String {
        self.write(vec![Show::Stack(s)])
    }

    fn func(&mut self, f: &FuncType) -> String {
        format!("({}", self.write(Vec::from(inside(f))))
    }

    fn show(&mut self, t: &Type) -> String {
        self.write(vec![Show::Type(t)])
    }
}

/// A resolved stack effect in source syntax: stacks top last, variables
/// renamed.
pub fn show(t: &FuncType) -> String {
    Namer::new(&Checker::new()).func(t)
}

// ---------------------------------------------------------------- entry point

/// Check a program against an Env from `builtin_env`.  Returns the program's
/// stack effect.
///
/// As a side effect each binder's `ty` is set for the code generator, which
/// calls a variable iff its type is a function type and pushes it otherwise.
///
/// `forward` are the words whose types are declared with `#type`: their new
/// names and the declared types.  The words that the parser put after the
/// statements of a program are replaced by nothing, and its call of `main`
/// by the call, if the program has a `main` to call, which is also returned.
///
/// `overloads` is what `alphavary` found: the references that several words
/// could be meant by.  Each is replaced by the name of the word it means.
pub fn typecheck(
    node: &mut Option<Node>,
    env: &Rc<Env>,
    data: &Data,
    forward: &[(String, Type)],
    overloads: Overloads,
    origins: Origins,
    imports: &[String],
) -> Result<(FuncType, bool), Error> {
    let mut checker = Checker::new();
    checker.origins = origins;
    checker.imports = imports.to_vec();
    checker.builtins = Some(if data.is_empty() {
        env.clone()
    } else {
        checker.declare(data, env).map_err(Error::Type)?
    });
    checker.overloads = overloads;
    for (placeholder, cands) in &checker.overloads {
        for cand in cands {
            checker.over_by_cand.entry(cand.clone()).or_default().push(placeholder.clone());
        }
    }
    for (name, written) in forward {
        let binding = checker.forward_word(name, written).map_err(Error::Type)?;
        checker.forward.insert(name.clone(), binding);
    }
    checker.most = GUESSED_SIZE.saturating_add(GUESSED_PER_NODE.saturating_mul(size(node.as_ref())));
    let effect = checker.infer(node.as_ref()).map_err(Error::Type)?;
    checker.grounded(false).map_err(Error::Type)?;
    checker.settle_fields(0, true).map_err(Error::Type)?;
    checker.default_numbers().map_err(Error::Type)?;
    checker.grounded(true).map_err(Error::Type)?;
    let effect = checker.resolve_func(&effect);
    let mut types: HashMap<String, Option<Type>> = HashMap::new();
    let records = std::mem::take(&mut checker.records);
    /// What is left to go through.
    enum Left<'a> {
        Records(&'a [Record]),
        /// the end of the records of kept types: these variables were
        /// given values for them
        Forget(Vec<Key>),
    }
    // the lists of records still to go through, the innermost last
    let mut lists = vec![Left::Records(&records)];
    while let Some(left) = lists.pop() {
        let list = match left {
            Left::Records(list) => list,
            Left::Forget(keys) => {
                checker.uncut();
                for (kind, name) in keys {
                    if kind == Kind::Row {
                        checker.rsub.remove(&name);
                    } else {
                        checker.vsub.remove(&name);
                    }
                }
                continue;
            }
        };
        let (first, rest) = match list.split_first() {
            Some(split) => split,
            None => continue,
        };
        lists.push(Left::Records(rest));
        match first {
            Record::Kept(kept, stands) => {
                // The types of these binders are in terms of the variables
                // of the kept types.  While they are gone through, each of
                // those has as its value what it is for this use of the
                // types.
                let mut given = Vec::new();
                for (key, found) in stands.iter().flat_map(|stands| stands.iter()) {
                    debug_assert!(!checker.known(key), "a kept variable has a value");
                    match found {
                        Found::Type(t) => {
                            checker.vsub.insert(key.1.clone(), t.clone());
                            given.push(key.clone());
                        }
                        Found::Stack(s) => {
                            checker.rsub.insert(key.1.clone(), s.clone());
                            given.push(key.clone());
                        }
                    }
                }
                if !given.is_empty() {
                    lists.push(Left::Forget(given));
                }
                lists.push(Left::Records(&kept.records.0));
            }
            Record::Binder(name, b) => {
                let rt = checker.resolve(&b.ty);
                let ty = if b.word || !matches!(rt, Type::Func(_) | Type::Forall(..) | Type::Var(_))
                {
                    Some(rt)
                } else {
                    None
                };
                types.insert(name.clone(), ty);
            }
        }
    }
    // (freed without recursion: see `Chunk`)
    drop(Chunk(records));
    if let Some(node) = node {
        set_types(node, &types, &checker.resolved, checker.entry.as_deref(), data).map_err(Error::Type)?;
    }
    Ok((effect, checker.entry.is_some()))
}

/// The name that the type of a number written at `node` is noted by.
fn number_key(node: &Node) -> String {
    format!("\u{0}{}", node as *const Node as usize)
}

/// A word of arithmetic on a type narrower than the machine's numbers says
/// which: the code generator has the result looked at (`builtins::ops`).
fn narrow(w: &mut crate::ast::Word, number: Option<&str>) {
    if let Some(ty) = number {
        if ARITHMETIC.contains(&w.val.as_str()) && crate::types::narrow(ty) {
            w.val = format!("{}:{}", w.val, ty);
        }
    }
}

/// For a word on a pointer that needs to know what the pointer points to
/// (`builtins::POINTED`): the type among those of its effect that says so,
/// which is noted as the type of a number is (`note_number`).  It is what
/// `load` leaves, or the pointer that the word leaves or is given.
fn pointed(word: &str, effect: &FuncType) -> Option<Type> {
    match word {
        "load" | "alloc" | "offset" => effect.output.top.last().cloned(),
        "store" | "item-size" => effect.input.top.last().cloned(),
        _ => None,
    }
}

/// A word on a pointer says what the pointer points to (`load:u8`,
/// `store:ptr`), from the type that was noted for it; or what is wrong.
fn point(w: &mut crate::ast::Word, noted: Option<&Option<Type>>, data: &Data) -> Result<(), String> {
    // the field of a struct of C's: how far in it is, now that the struct
    // is known
    if let Some(at) = w.val.strip_prefix(crate::foreign::FIELD) {
        let layout = match noted {
            Some(Some(Type::App(a))) if &*a.name == "ptr" => match a.args.first() {
                Some(Type::Atom(name)) => data.layout(name),
                Some(Type::App(of)) => data.layout(&of.name),
                _ => None,
            },
            _ => None,
        };
        let far = layout.and_then(|layout| layout.offsets.get(at.parse::<usize>().ok()?));
        return match far {
            Some(far) => {
                w.val = format!("{}{}", crate::foreign::FAR, far);
                Ok(())
            }
            None => Err("Internal compiler error: a field of no foreign struct".to_string()),
        };
    }
    if !POINTED.contains(&w.val.as_str()) {
        return Ok(());
    }
    // (what `load` leaves is what is pointed to; the others have a pointer)
    let to = match (w.val.as_str(), noted) {
        ("load", Some(Some(ty))) => Some(ty),
        (_, Some(Some(Type::App(a)))) if &*a.name == "ptr" => a.args.first(),
        _ => None,
    };
    let name = match to {
        Some(Type::Atom(name)) if NUMBERS.contains(&&**name) => name.to_string(),
        Some(Type::App(a)) if &*a.name == "ptr" => "ptr".to_string(),
        // (a struct of C's: how many bytes it is)
        Some(ty) if data.size_of(ty).is_some() && !matches!(w.val.as_str(), "load" | "store") => {
            data.size_of(ty).map_or(0, |(size, _)| size).to_string()
        }
        None | Some(Type::Var(_)) => {
            return Err(format!(
                "{}: the type of what the pointer points to is not known here; say it, as in (alloc 16) : (ptr u8)",
                w.val
            ))
        }
        Some(_) if matches!(w.val.as_str(), "load" | "store") => {
            return Err(format!("{}: only a number or a pointer is read or written through a pointer", w.val))
        }
        Some(_) => {
            return Err(format!("{}: what a pointer points to is a number, a pointer or a foreign struct", w.val))
        }
    };
    w.val = format!("{}:{}", w.val, name);
    Ok(())
}

/// Is this the type of a number, or a variable for one?
fn numberish(t: &Type) -> bool {
    match t {
        Type::Var(x) => kind_of(x) != 0,
        Type::Atom(n) => NUMBERS.contains(&&**n),
        _ => false,
    }
}

fn set_types(
    node: &mut Node,
    types: &HashMap<String, Option<Type>>,
    resolved: &HashMap<String, String>,
    entry: Option<&str>,
    data: &Data,
) -> Result<(), String> {
    let mut bad: Option<(i128, i64)> = None;
    // what is wrong with a word on a pointer: of several, the one whose
    // message is first as strings are ordered
    let mut lost: Option<String> = None;
    let mut work = vec![node];
    while let Some(node) = work.pop() {
        // the number types that were found (see `Checker::note_number`)
        let noted = match &*node {
            Node::Word(_) => types.get(&number_key(node)),
            _ => None,
        };
        let number = match &*node {
            Node::Literal(Literal { val: Lit::Num(_) | Lit::Nat(_) | Lit::Float(_), .. }) | Node::Word(_) => {
                match types.get(&number_key(node)) {
                    Some(Some(Type::Atom(name))) => Some(name.clone()),
                    _ => None,
                }
            }
            _ => None,
        };
        if let (Node::Literal(l), Some(ty)) = (&mut *node, &number) {
            let n = match l.val {
                Lit::Num(n) => Some(n as i128),
                Lit::Nat(n) => Some(n as i128),
                _ => None,
            };
            if let (Some(n), Some((least, most))) = (n, range_of(ty)) {
                // (of several, the least is the one that is said, and of
                // one written at several types the first of the types:
                // whichever way the program is gone through)
                let this = (n, crate::types::code_of(ty).unwrap_or(0));
                if !(least..=most).contains(&n) {
                    if bad.map_or(true, |b| this < b) {
                        bad = Some(this);
                    }
                } else if &**ty == "u64" {
                    // (the machine has numbers of this type apart)
                    l.val = Lit::Nat(n as u64);
                } else {
                    l.val = Lit::Num(n as i64);
                }
            }
            if let (Lit::Float(bits), "f32") = (&l.val, &**ty) {
                // the nearest number of the type to the one of 64 bits
                l.val = Lit::Float((f64::from_bits(*bits) as f32 as f64).to_bits());
            }
        }
        match node {
            // the words that the parser put into the program
            Node::Word(w) if w.val.starts_with(ENTRY) => {
                *node = match entry {
                    // main is given its arguments, and what it leaves ends
                    // the program
                    Some(main) => {
                        Node::seq(Node::word(ARGS), Node::seq(Node::word(main), Node::word(EXIT)))
                    }
                    None => Node::nothing(),
                }
            }
            // (the call of a C function is a word of the code generator's,
            // and so is the field of a struct of C's)
            Node::Word(w) if w.val.starts_with(crate::foreign::WORD) => {}
            Node::Word(w) if w.val.starts_with(crate::foreign::FIELD) => {
                if let Err(message) = point(w, noted, data) {
                    lost = Some(lost.map_or(message.clone(), |other| other.min(message)));
                }
            }
            Node::Word(w) if w.val.starts_with(':') => *node = Node::nothing(),
            Node::Sequence(s) => {
                work.push(&mut s.left);
                work.push(&mut s.right);
            }
            Node::Scope(s) => {
                for a in &mut s.args {
                    if let Some(ty) = types.get(&a.val) {
                        a.ty = ty.clone();
                    }
                }
                work.extend(s.body.as_deref_mut());
            }
            Node::Match(m) => {
                for arm in &mut m.arms {
                    for a in &mut arm.body.args {
                        if let Some(ty) = types.get(&a.val) {
                            a.ty = ty.clone();
                        }
                    }
                    work.extend(arm.body.body.as_deref_mut());
                }
            }
            Node::Typed(t) => work.push(&mut t.node),
            Node::Word(w) if crate::alphavary::overloaded(&w.val) => match resolved.get(&w.val) {
                Some(name) => {
                    w.val = name.clone();
                    narrow(w, number.as_deref());
                    if let Err(message) = point(w, noted, data) {
                        lost = Some(lost.map_or(message.clone(), |other| other.min(message)));
                    }
                }
                None => {
                    return Err(format!(
                        "Internal compiler error: the overloaded word {} was not settled",
                        w.val
                    ))
                }
            },
            Node::Word(w) => {
                narrow(w, number.as_deref());
                if let Err(message) = point(w, noted, data) {
                    lost = Some(lost.map_or(message.clone(), |other| other.min(message)));
                }
            }
            Node::Literal(_) | Node::Build(_) => {}
        }
    }
    if let Some((n, code)) = bad {
        let ty = crate::types::coded(code).unwrap_or(DEFAULT_NUMBER);
        let (least, most) = range_of(ty).unwrap_or((0, 0));
        return Err(format!("The number {} is not {}: {} to {}", n, article(ty), least, most));
    }
    if let Some(message) = lost {
        return Err(message);
    }
    Ok(())
}
