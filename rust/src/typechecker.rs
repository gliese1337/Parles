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

use crate::ast::{flat, islet, letchain, node_id, Node, Scope, ScopeKind, SeqKind};
use crate::types::{FuncType, Key, Kind, Name, StackType, Type, VarSet};
use crate::Error;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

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
}

impl Binding {
    fn new(ty: Type, word: bool, quantified: VarSet) -> Rc<Binding> {
        Rc::new(Binding { ty, word, quantified, used: Cell::new(false) })
    }

    fn word(effect: FuncType, quantified: VarSet) -> Rc<Binding> {
        Binding::new(Type::func(effect), true, quantified)
    }
}

pub struct Env {
    parent: Option<Rc<Env>>,
    table: HashMap<String, Rc<Binding>>,
}

impl Env {
    fn lookup(&self, name: &str) -> Option<&Rc<Binding>> {
        let mut e = Some(self);
        while let Some(env) = e {
            if let Some(b) = env.table.get(name) {
                return Some(b);
            }
            e = env.parent.as_deref();
        }
        None
    }

    fn extend(env: &Rc<Env>, table: HashMap<String, Rc<Binding>>) -> Rc<Env> {
        Rc::new(Env { parent: Some(env.clone()), table })
    }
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
    Rc::new(Env { parent: None, table })
}

// ---------------------------------------------------------------- state

/// Each binder met during inference, by its (unique) name, with its binding.
type Records = Vec<(String, Rc<Binding>)>;

/// A polymorphic function type in two parts.
type Scheme = (VarSet, FuncType);

fn forall(scheme: &Scheme) -> Type {
    Type::Forall(scheme.0.clone(), Box::new(scheme.1.clone()))
}

#[derive(Clone, Copy)]
enum Relation {
    Unify,
    Subsume,
}

const RECURSION_PASSES: usize = 8;

pub struct Checker {
    count: usize,
    /// value type variable -> type
    vsub: HashMap<Name, Type>,
    /// row variable -> stack
    rsub: HashMap<Name, StackType>,
    /// rigid row names
    row_skolems: HashSet<Name>,
    /// identity of a binder -> Binding, for words whose group is done
    solved: HashMap<usize, Rc<Binding>>,
}

impl Default for Checker {
    fn default() -> Self {
        Checker::new()
    }
}

impl Checker {
    pub fn new() -> Checker {
        Checker {
            count: 0,
            vsub: HashMap::new(),
            rsub: HashMap::new(),
            row_skolems: HashSet::new(),
            solved: HashMap::new(),
        }
    }

    fn name(&mut self, prefix: char) -> Name {
        self.count += 1;
        format!("{}{}", prefix, self.count).into()
    }

    fn fresh(&mut self) -> Name {
        self.name('#')
    }

    // ------------------------------------------------------------ substitution

    fn vprune(&self, t: &Type) -> Type {
        let mut t = t;
        while let Type::Var(name) = t {
            match self.vsub.get(name) {
                Some(bound) => t = bound,
                None => break,
            }
        }
        t.clone()
    }

    fn sprune(&self, s: &StackType) -> StackType {
        let mut row = &s.row;
        let mut top = s.top.clone();
        while let Some(r) = self.rsub.get(row) {
            let mut below = r.top.clone();
            below.append(&mut top);
            top = below;
            row = &r.row;
        }
        StackType { row: row.clone(), top }
    }

    /// The number of items known to be on a stack.
    fn height(&self, s: &StackType) -> usize {
        self.sprune(s).top.len()
    }

    fn resolve_stack(&self, s: &StackType) -> StackType {
        let s = self.sprune(s);
        StackType { row: s.row, top: s.top.iter().map(|x| self.resolve(x)).collect() }
    }

    fn resolve_func(&self, f: &FuncType) -> FuncType {
        FuncType { input: self.resolve_stack(&f.input), output: self.resolve_stack(&f.output) }
    }

    fn resolve(&self, t: &Type) -> Type {
        match self.vprune(t) {
            Type::Func(f) => Type::func(self.resolve_func(&f)),
            Type::Forall(vars, body) => Type::Forall(vars, Box::new(self.resolve_func(&body))),
            t => t,
        }
    }

    /// Adds to `acc` the free variables of a stack: rows (rigid ones
    /// included), value variables and rigid value types.
    fn ftv_stack(&self, s: &StackType, acc: &mut VarSet) {
        let s = self.sprune(s);
        acc.insert((Kind::Row, s.row));
        for x in &s.top {
            self.ftv(x, acc);
        }
    }

    fn ftv_func(&self, f: &FuncType, acc: &mut VarSet) {
        self.ftv_stack(&f.input, acc);
        self.ftv_stack(&f.output, acc);
    }

    fn ftv(&self, t: &Type, acc: &mut VarSet) {
        match self.vprune(t) {
            Type::Var(name) => {
                acc.insert((Kind::Value, name));
            }
            Type::Skolem(name) => {
                acc.insert((Kind::Rigid, name));
            }
            Type::Func(f) => self.ftv_func(&f, acc),
            Type::Forall(vars, body) => {
                let mut inner = VarSet::new();
                self.ftv_func(&body, &mut inner);
                acc.extend(inner.into_iter().filter(|k| !vars.contains(k)));
            }
            Type::Atom(_) => {}
        }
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

    /// The free variables of the types in an environment.
    fn env_free(&self, env: &Env) -> VarSet {
        let mut acc = VarSet::new();
        let mut e = env;
        // the outermost table holds only closed built-ins
        while let Some(parent) = &e.parent {
            for b in e.table.values() {
                acc.extend(self.free(&b.ty).into_iter().filter(|k| !b.quantified.contains(k)));
            }
            e = parent;
        }
        acc
    }

    fn generalizable(&self, f: &FuncType, env: &Env) -> VarSet {
        let bound = self.env_free(env);
        self.free_func(f).into_iter().filter(|k| !bound.contains(k)).collect()
    }

    /// A copy of a stack with the variables in `m` (keyed like ftv) replaced.
    /// A row is replaced by the name of the variable it is mapped to.
    fn copy_stack(&self, s: &StackType, m: &HashMap<Key, Type>) -> StackType {
        let s = self.sprune(s);
        let row = match m.get(&(Kind::Row, s.row.clone())) {
            Some(Type::Var(name)) | Some(Type::Skolem(name)) => name.clone(),
            _ => s.row,
        };
        StackType { row, top: s.top.iter().map(|x| self.copy(x, m)).collect() }
    }

    fn copy_func(&self, f: &FuncType, m: &HashMap<Key, Type>) -> FuncType {
        FuncType { input: self.copy_stack(&f.input, m), output: self.copy_stack(&f.output, m) }
    }

    fn copy(&self, t: &Type, m: &HashMap<Key, Type>) -> Type {
        match self.vprune(t) {
            Type::Var(name) => {
                let key = (Kind::Value, name);
                match m.get(&key) {
                    Some(t) => t.clone(),
                    None => Type::Var(key.1),
                }
            }
            Type::Func(f) => Type::func(self.copy_func(&f, m)),
            Type::Forall(vars, body) => Type::Forall(vars, Box::new(self.copy_func(&body, m))),
            t => t,
        }
    }

    fn fresh_map(&mut self, qvars: &VarSet) -> HashMap<Key, Type> {
        qvars.iter().map(|k| (k.clone(), Type::Var(self.fresh()))).collect()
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
    fn qorder(&self, vars: &VarSet, body: &FuncType) -> Vec<Key> {
        let mut order = Vec::new();
        self.qorder_func(vars, body, &mut order);
        order
    }

    fn qorder_func(&self, vars: &VarSet, f: &FuncType, order: &mut Vec<Key>) {
        self.qorder_stack(vars, &f.input, order);
        self.qorder_stack(vars, &f.output, order);
    }

    fn qorder_stack(&self, vars: &VarSet, s: &StackType, order: &mut Vec<Key>) {
        let s = self.sprune(s);
        let k = (Kind::Row, s.row);
        if vars.contains(&k) && !order.contains(&k) {
            order.push(k);
        }
        for x in s.top.iter().rev() {
            self.qorder_type(vars, x, order);
        }
    }

    fn qorder_type(&self, vars: &VarSet, t: &Type, order: &mut Vec<Key>) {
        match self.vprune(t) {
            Type::Var(name) => {
                let k = (Kind::Value, name);
                if vars.contains(&k) && !order.contains(&k) {
                    order.push(k);
                }
            }
            Type::Func(f) => self.qorder_func(vars, &f, order),
            Type::Forall(_, body) => self.qorder_func(vars, &body, order),
            _ => {}
        }
    }

    // ------------------------------------------------------------ unification

    /// Make two value types equal.
    fn unify(&mut self, a: &Type, b: &Type) -> Check<()> {
        let (a, b) = (self.vprune(a), self.vprune(b));
        match (&a, &b) {
            (Type::Var(x), _) => {
                if a == b {
                    return Ok(());
                }
                if self.free(&b).contains(&(Kind::Value, x.clone())) {
                    return Err(format!(
                        "Recursive type: {} occurs in {}",
                        self.show(&a),
                        self.show(&b)
                    ));
                }
                self.vsub.insert(x.clone(), b.clone());
                Ok(())
            }
            (_, Type::Var(_)) => self.unify(&b, &a),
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
            (Type::Forall(va, ba), Type::Forall(vb, bb)) => {
                let (oa, ob) = (self.qorder(va, ba), self.qorder(vb, bb));
                if !oa.iter().map(|k| k.0).eq(ob.iter().map(|k| k.0)) {
                    let (sa, sb) = self.showall(&a, &b);
                    return Err(format!("Cannot unify {} with {}", sa, sb));
                }
                let shared: Vec<Type> = oa.iter().map(|k| self.rigid(k.0)).collect();
                let ma = oa.into_iter().zip(shared.iter().cloned()).collect();
                let mb = ob.into_iter().zip(shared.iter().cloned()).collect();
                let (ca, cb) = (self.copy_func(ba, &ma), self.copy_func(bb, &mb));
                self.unify_func(&ca, &cb)
            }
            (Type::Func(fa), Type::Func(fb)) => self.unify_func(fa, fb),
            (Type::Atom(x), Type::Atom(y)) if x == y => Ok(()),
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

    fn unify_func(&mut self, a: &FuncType, b: &FuncType) -> Check<()> {
        self.match_stack(&a.input, &b.input, Relation::Unify)?;
        self.match_stack(&a.output, &b.output, Relation::Unify)
    }

    /// Check that a value of type `actual` may be used where `expected` is
    /// wanted, instantiating polymorphic actual types and checking that
    /// actual types are polymorphic enough for polymorphic expected ones.
    fn subsume(&mut self, actual: &Type, expected: &Type) -> Check<()> {
        let (a, e) = (self.vprune(actual), self.vprune(expected));
        match (&a, &e) {
            (Type::Var(_), Type::Forall(..)) => self.unify(&a, &e),
            (_, Type::Forall(..)) => self.check_poly(&a, &e),
            (Type::Forall(vars, body), _) => {
                if !matches!(e, Type::Var(_) | Type::Func(_)) {
                    let (sa, se) = self.showall(&a, &e);
                    return Err(format!("Cannot unify {} with {}", sa, se));
                }
                let inst = Type::func(self.instantiate_func(vars, body));
                self.subsume(&inst, &e)
            }
            (Type::Func(fa), Type::Func(fe)) => self.subsume_func(fa, fe),
            _ => self.unify(&a, &e),
        }
    }

    fn subsume_func(&mut self, a: &FuncType, e: &FuncType) -> Check<()> {
        // arguments are contravariant
        self.match_stack(&e.input, &a.input, Relation::Subsume)?;
        self.match_stack(&a.output, &e.output, Relation::Subsume)
    }

    /// `a` is supplied where the polymorphic function type `e` is expected:
    /// a must work for every choice of e's quantified variables.
    fn check_poly(&mut self, a: &Type, e: &Type) -> Check<()> {
        let (evars, ebody) = match e {
            Type::Forall(vars, body) => (vars, body),
            _ => unreachable!("check_poly expects a polymorphic type"),
        };
        if !matches!(a, Type::Forall(..) | Type::Func(_)) {
            let (sa, se) = self.showall(a, e);
            return Err(format!("Cannot unify {} with {}", sa, se));
        }
        let (body, rigids) = self.skolemize(evars, ebody);
        let inst = match a {
            Type::Forall(vars, body) => self.instantiate_func(vars, body),
            Type::Func(f) => (**f).clone(),
            _ => unreachable!(),
        };
        if let Err(err) = self.subsume_func(&inst, &body) {
            let (sa, se) = self.showall(a, e);
            return Err(format!("{} is not as polymorphic as {}\n  ({})", sa, se, err));
        }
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

    fn relate(&mut self, p: &Type, q: &Type, relation: Relation) -> Check<()> {
        match relation {
            Relation::Unify => self.unify(p, q),
            Relation::Subsume => self.subsume(p, q),
        }
    }

    /// Match two stack types, relating aligned items with
    /// relation(p_item, q_item).
    fn match_stack(&mut self, p: &StackType, q: &StackType, relation: Relation) -> Check<()> {
        let (p, q) = (self.sprune(p), self.sprune(q));
        let n = p.top.len().min(q.top.len());
        for i in 1..=n {
            // stacks are aligned at the top
            self.relate(&p.top[p.top.len() - i], &q.top[q.top.len() - i], relation)?;
        }
        // matching the items may have bound p.row or q.row, so prune the
        // rests again
        let prest = StackType { top: p.top[..p.top.len() - n].to_vec(), row: p.row };
        let qrest = StackType { top: q.top[..q.top.len() - n].to_vec(), row: q.row };
        let (mut prest, mut qrest) = (self.sprune(&prest), self.sprune(&qrest));
        if !prest.top.is_empty() && !qrest.top.is_empty() {
            return self.match_stack(&prest, &qrest, relation);
        }
        if !prest.top.is_empty() {
            // make prest the one that is a bare row
            std::mem::swap(&mut prest, &mut qrest);
        }
        if qrest.top.is_empty() && prest.row == qrest.row {
            return Ok(());
        }
        if !self.row_skolems.contains(&prest.row) {
            if self.free_stack(&qrest).contains(&(Kind::Row, prest.row.clone())) {
                return Err(format!(
                    "Stack depth mismatch: {} would have to contain itself",
                    self.show_stack(&qrest)
                ));
            }
            self.rsub.insert(prest.row, qrest);
            Ok(())
        } else if qrest.top.is_empty() && !self.row_skolems.contains(&qrest.row) {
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

    fn annot_stack(
        &mut self,
        s: &StackType,
        names: &mut HashMap<Key, Name>,
        bound: &HashMap<Key, Name>,
    ) -> StackType {
        let row = self.annot_var((Kind::Row, s.row.clone()), names, bound);
        let top = s.top.iter().map(|x| self.annot(Some(x), names, bound)).collect();
        StackType { row, top }
    }

    fn annot_func(
        &mut self,
        f: &FuncType,
        names: &mut HashMap<Key, Name>,
        bound: &HashMap<Key, Name>,
    ) -> FuncType {
        let input = self.annot_stack(&f.input, names, bound);
        let output = self.annot_stack(&f.output, names, bound);
        FuncType { input, output }
    }

    /// Convert a parsed annotation into a type.
    ///
    /// `names` holds the variables named so far in the annotation's scope and
    /// is extended as new names are met; `bound` holds those of enclosing
    /// foralls.  Row variables are named by an ordinary word, value type
    /// variables by a word beginning with ', and each `any` is a separate
    /// anonymous variable.
    fn annot(
        &mut self,
        t: Option<&Type>,
        names: &mut HashMap<Key, Name>,
        bound: &HashMap<Key, Name>,
    ) -> Type {
        match t {
            None => Type::Var(self.fresh()),
            Some(Type::Func(f)) => Type::func(self.annot_func(f, names, bound)),
            Some(Type::Forall(vars, body)) => {
                let mut inner = bound.clone();
                for key in vars {
                    inner.insert(key.clone(), self.fresh());
                }
                let qvars = vars.iter().map(|k| (k.0, inner[k].clone())).collect();
                Type::Forall(qvars, Box::new(self.annot_func(body, names, &inner)))
            }
            Some(Type::Atom(val)) if &**val == "any" => Type::Var(self.fresh()),
            Some(Type::Atom(val)) if val.starts_with('\'') => {
                Type::Var(self.annot_var((Kind::Value, val.clone()), names, bound))
            }
            Some(t) => t.clone(),
        }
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
    fn then(&mut self, f: FuncType, g: FuncType) -> Check<FuncType> {
        self.match_stack(&f.output, &g.input, Relation::Subsume)?;
        Ok(FuncType { input: f.input, output: g.output })
    }

    /// Stack effect of a scope: popping its arguments, then running its body.
    /// `bound`, if given, is the binding for the first argument, which is not
    /// popped (see infer_let).
    fn scope_effect(
        &mut self,
        node: &Scope,
        env: &Rc<Env>,
        records: &mut Records,
        bound: Option<Rc<Binding>>,
    ) -> Check<FuncType> {
        let mut names = HashMap::new();
        let mut table = HashMap::new();
        let mut argtypes = Vec::new();
        let mut bound = bound;
        for (i, a) in node.args.iter().enumerate() {
            let b = match bound.take() {
                Some(b) if i == 0 => b,
                _ => {
                    let t = self.annot(a.ty.as_ref(), &mut names, &HashMap::new());
                    argtypes.push(t.clone());
                    match t {
                        Type::Forall(vars, body) => Binding::word(*body, vars),
                        t => {
                            let word = matches!(t, Type::Func(_));
                            Binding::new(t, word, VarSet::new())
                        }
                    }
                }
            };
            table.insert(a.val.clone(), b.clone());
            records.push((a.val.clone(), b));
        }
        let body = self.infer(node.body.as_deref(), &Env::extend(env, table), records)?;
        let mut inp = self.sprune(&body.input);
        if node.kind == ScopeKind::Paren && !inp.top.is_empty() {
            return Err("Paren bodies cannot require arguments".to_string());
        }
        inp.top.extend(argtypes.into_iter().rev());
        Ok(FuncType { input: inp, output: body.output })
    }

    /// A quote followed immediately by the scope that binds it: the
    /// definition of a word.  The word's type is worked out along with the
    /// rest of its group when the first definition of the group is reached.
    fn infer_let(
        &mut self,
        quote: &Scope,
        binder: &Scope,
        env: &Rc<Env>,
        records: &mut Records,
    ) -> Check<FuncType> {
        if !self.solved.contains_key(&node_id(binder)) {
            self.solve_group(&letchain(quote, binder), env, records)?;
        }
        let bound = self.solved.remove(&node_id(binder));
        self.scope_effect(binder, env, records, bound)
    }

    /// Find the types of a group of word definitions (see `ast::letchain`).
    ///
    /// The words are in scope in each other's quotes.  The group is split
    /// into sets of words that really do depend on each other, and the sets
    /// are solved one at a time, each after the ones it uses, so that a word
    /// is as polymorphic as it can be wherever it is merely used and not
    /// recursed into.
    fn solve_group(
        &mut self,
        chain: &[(&Scope, &Scope)],
        env: &Rc<Env>,
        records: &mut Records,
    ) -> Check<()> {
        let names: Vec<&String> = chain.iter().map(|(_, b)| &b.args[0].val).collect();
        let position: HashMap<&String, usize> =
            names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        let deps: Vec<Vec<usize>> = chain
            .iter()
            .map(|(q, _)| {
                let mut refs = HashSet::new();
                references(q.body.as_deref(), &mut refs);
                let mut d: Vec<usize> =
                    refs.iter().filter_map(|n| position.get(n).copied()).collect();
                d.sort_unstable();
                d.dedup();
                d
            })
            .collect();
        let mut env = env.clone();
        for comp in components(&deps) {
            let members: Vec<(&Scope, &Scope)> = comp.iter().map(|&i| chain[i]).collect();
            let lets = self.solve_component(&members, &env, records)?;
            let mut table = HashMap::new();
            for (&i, bound) in comp.iter().zip(lets) {
                self.solved.insert(node_id(chain[i].1), bound.clone());
                table.insert(names[i].clone(), bound);
            }
            env = Env::extend(&env, table);
        }
        Ok(())
    }

    /// Types for words that are defined in terms of each other (or one word,
    /// recursive or not).  Returns their Bindings.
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
    fn solve_component(
        &mut self,
        members: &[(&Scope, &Scope)],
        env: &Rc<Env>,
        records: &mut Records,
    ) -> Check<Vec<Rc<Binding>>> {
        let n = members.len();
        let mut sigs: Vec<Option<Scheme>> = vec![None; n];
        let mut guesses: Vec<Option<Scheme>> = vec![None; n];
        for (i, (_, binder)) in members.iter().enumerate() {
            if let Some(declared_type) = &binder.args[0].ty {
                let mut names = HashMap::new();
                let sig = self.annot(Some(declared_type), &mut names, &HashMap::new());
                let mut declared: VarSet = names.into_iter().map(|((k, _), v)| (k, v)).collect();
                let body = match sig {
                    Type::Forall(vars, body) => {
                        declared.extend(vars);
                        *body
                    }
                    Type::Func(f) => *f,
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

        let saved = (self.vsub.clone(), self.rsub.clone());
        for _ in 0..RECURSION_PASSES {
            // each pass starts again from the substitution as it was on entry
            self.vsub = saved.0.clone();
            self.rsub = saved.1.clone();
            let mut inner = Records::new();
            let mut settled = true;
            let recs: Vec<Rc<Binding>> = (0..n)
                .map(|i| {
                    let (vars, body) = sigs[i].as_ref().or(guesses[i].as_ref()).unwrap();
                    Binding::word(body.clone(), vars.clone())
                })
                .collect();
            let table = members
                .iter()
                .zip(&recs)
                .map(|((_, b), rec)| (b.args[0].val.clone(), rec.clone()))
                .collect();
            let inside = Env::extend(env, table);
            let mut types = Vec::with_capacity(n);
            for (quote, _) in members {
                types.push(self.scope_effect(quote, &inside, &mut inner, None)?);
            }
            // (only now is it known which of the words were referred to)
            for (i, qt) in types.iter().enumerate() {
                let qt = self.resolve_func(qt);
                let found: Scheme = (self.generalizable(&qt, env), qt);
                if let Some(sig) = &sigs[i] {
                    self.check_poly(&forall(&found), &forall(sig))?;
                } else if !recs[i].used.get() {
                    // not recursive after all: nothing was assumed
                    guesses[i] = Some(found);
                } else {
                    let guess = forall(guesses[i].as_ref().unwrap());
                    if self.check_poly(&forall(&found), &guess).is_err() {
                        guesses[i] = Some(found);
                        settled = false;
                    }
                }
            }
            if settled {
                records.extend(inner);
                let mut lets = Vec::with_capacity(n);
                for i in 0..n {
                    lets.push(match (&sigs[i], &guesses[i]) {
                        (Some((vars, body)), _) => {
                            let mut vars = vars.clone();
                            vars.extend(self.generalizable(body, env));
                            Binding::word(body.clone(), vars)
                        }
                        (None, Some((vars, body))) => Binding::word(body.clone(), vars.clone()),
                        (None, None) => unreachable!(),
                    });
                }
                return Ok(lets);
            }
        }
        let stuck: Vec<&str> = members
            .iter()
            .enumerate()
            .filter(|(i, _)| guesses[*i].is_some())
            .map(|(_, (_, b))| b.args[0].val.split(':').next().unwrap_or(""))
            .collect();
        Err(format!(
            "Cannot infer a type for the recursive word(s) {}; declare one",
            stuck.join(", ")
        ))
    }

    fn infer(
        &mut self,
        node: Option<&Node>,
        env: &Rc<Env>,
        records: &mut Records,
    ) -> Check<FuncType> {
        let node = match node {
            Some(node) => node,
            None => return Ok(self.identity()),
        };
        match node {
            Node::Literal(l) => Ok(self.produce(l.ty.clone())),
            Node::Word(w) => {
                let b = match env.lookup(&w.val) {
                    Some(b) => b.clone(),
                    None => return Err(format!("Unbound word: {}", w.val)),
                };
                b.used.set(true);
                let t = self.instantiate(&b.quantified, &b.ty);
                if !b.word {
                    return Ok(self.produce(t));
                }
                match t {
                    Type::Func(f) => Ok(*f),
                    _ => unreachable!("a word has a function type"),
                }
            }
            Node::Sequence(s) if s.kind == SeqKind::Seq => {
                let items = flat(node);
                let mut acc = self.identity();
                let mut i = 0;
                while i < items.len() {
                    let pair =
                        if i + 1 < items.len() { islet(items[i], items[i + 1]) } else { None };
                    let effect = if let Some((quote, binder)) = pair {
                        i += 2;
                        self.infer_let(quote, binder, env, records)?
                    } else {
                        i += 1;
                        self.infer(Some(items[i - 1]), env, records)?
                    };
                    acc = self.then(acc, effect)?;
                }
                Ok(acc)
            }
            Node::Sequence(s) if s.kind == SeqKind::Pipe => {
                let l = self.infer(Some(&s.left), env, records)?;
                let r = self.infer(Some(&s.right), env, records)?;
                if self.height(&l.output) != self.height(&r.input) {
                    return Err("Pipe mismatch".to_string());
                }
                self.then(l, r)
            }
            Node::Sequence(s) => {
                // a method call
                let l = self.infer(Some(&s.left), env, records)?;
                if self.height(&l.input) > 0 {
                    return Err("Receiver expression cannot require arguments".to_string());
                }
                if self.height(&l.output) != 1 {
                    return Err("Receiver expression must produce a single output".to_string());
                }
                let r = self.infer(Some(&s.right), env, records)?;
                if self.height(&r.input) == 0 {
                    return Err("Method calls must take at least one argument (the receiver)"
                        .to_string());
                }
                self.then(l, r)
            }
            Node::Scope(s) if s.kind == ScopeKind::Quote => {
                let qt = self.scope_effect(s, env, records, None)?;
                let qvars = self.generalizable(&qt, env);
                let t = if qvars.is_empty() {
                    Type::func(qt)
                } else {
                    Type::Forall(qvars, Box::new(qt))
                };
                Ok(self.produce(t))
            }
            Node::Scope(s) => self.scope_effect(s, env, records, None),
        }
    }

    // ------------------------------------------------------------ display

    /// A type in source syntax: stacks top first, variables renamed.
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

/// The names of the words used in a piece of code.
fn references<'a>(node: Option<&'a Node>, acc: &mut HashSet<&'a String>) {
    match node {
        Some(Node::Word(w)) => {
            acc.insert(&w.val);
        }
        Some(Node::Sequence(s)) => {
            references(Some(&s.left), acc);
            references(Some(&s.right), acc);
        }
        Some(Node::Scope(s)) => references(s.body.as_deref(), acc),
        Some(Node::Literal(_)) | None => {}
    }
}

/// Strongly connected components of a graph given as a list of sorted
/// successor lists, each component a sorted list of nodes, with every
/// component after the ones it leads to (Tarjan's algorithm).
fn components(deps: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct State<'a> {
        deps: &'a [Vec<usize>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        visited: usize,
        stack: Vec<usize>,
        out: Vec<Vec<usize>>,
    }

    fn visit(st: &mut State, v: usize) {
        st.index[v] = Some(st.visited);
        st.low[v] = st.visited;
        st.visited += 1;
        st.stack.push(v);
        for &w in &st.deps[v] {
            match st.index[w] {
                None => {
                    visit(st, w);
                    st.low[v] = st.low[v].min(st.low[w]);
                }
                Some(iw) => {
                    if st.stack.contains(&w) {
                        st.low[v] = st.low[v].min(iw);
                    }
                }
            }
        }
        if Some(st.low[v]) == st.index[v] {
            let mut comp = Vec::new();
            loop {
                let w = st.stack.pop().expect("the component's root is on the stack");
                comp.push(w);
                if w == v {
                    break;
                }
            }
            comp.sort_unstable();
            st.out.push(comp);
        }
    }

    let n = deps.len();
    let mut st = State {
        deps,
        index: vec![None; n],
        low: vec![0; n],
        visited: 0,
        stack: Vec::new(),
        out: Vec::new(),
    };
    for v in 0..n {
        if st.index[v].is_none() {
            visit(&mut st, v);
        }
    }
    st.out
}

/// Chooses readable names for the variables of the types it is shown.
struct Namer<'a> {
    checker: &'a Checker,
    names: HashMap<Key, String>,
}

impl<'a> Namer<'a> {
    fn new(checker: &'a Checker) -> Namer<'a> {
        Namer { checker, names: HashMap::new() }
    }

    fn name(&mut self, key: Key, alphabet: &str) -> String {
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        let n = self.names.keys().filter(|k| k.0 == key.0).count();
        let name = if n < alphabet.len() {
            alphabet[n..n + 1].to_string()
        } else {
            format!("{}{}", &alphabet[..1], n)
        };
        self.names.insert(key, name.clone());
        name
    }

    fn stack(&mut self, s: &StackType) -> String {
        let mut parts = vec![self.name((Kind::Row, s.row.clone()), "RSTUVW")];
        for x in s.top.iter().rev() {
            parts.push(self.show(x));
        }
        parts.join(" ")
    }

    fn func(&mut self, f: &FuncType) -> String {
        let input = self.stack(&f.input);
        let output = self.stack(&f.output);
        format!("({} -> {})", input, output)
    }

    fn show(&mut self, t: &Type) -> String {
        match t {
            Type::Func(f) => self.func(f),
            Type::Forall(vars, f) => {
                let body = self.func(f);
                let qs: Vec<String> = self
                    .checker
                    .qorder(vars, f)
                    .iter()
                    .filter_map(|k| {
                        let name = self.names.get(k)?;
                        Some(if k.0 == Kind::Value { format!("'{}", name) } else { name.clone() })
                    })
                    .collect();
                if qs.is_empty() {
                    body
                } else {
                    format!("(forall {} . {}", qs.join(" "), &body[1..])
                }
            }
            Type::Var(name) | Type::Skolem(name) => {
                format!("'{}", self.name((Kind::Value, name.clone()), "abcdefgh"))
            }
            Type::Atom(val) => val.to_string(),
        }
    }
}

/// A resolved stack effect in source syntax: stacks top first, variables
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
pub fn typecheck(node: &mut Option<Node>, env: &Rc<Env>) -> Result<FuncType, Error> {
    let mut checker = Checker::new();
    let mut records = Records::new();
    let effect = checker.infer(node.as_ref(), env, &mut records).map_err(Error::Type)?;
    let effect = checker.resolve_func(&effect);
    let mut types: HashMap<String, Option<Type>> = HashMap::new();
    for (name, b) in records {
        let rt = checker.resolve(&b.ty);
        let ty = if b.word || !matches!(rt, Type::Func(_) | Type::Forall(..) | Type::Var(_)) {
            Some(rt)
        } else {
            None
        };
        types.insert(name, ty);
    }
    if let Some(node) = node {
        set_types(node, &types);
    }
    Ok(effect)
}

fn set_types(node: &mut Node, types: &HashMap<String, Option<Type>>) {
    match node {
        Node::Sequence(s) => {
            set_types(&mut s.left, types);
            set_types(&mut s.right, types);
        }
        Node::Scope(s) => {
            for a in &mut s.args {
                if let Some(ty) = types.get(&a.val) {
                    a.ty = ty.clone();
                }
            }
            if let Some(body) = &mut s.body {
                set_types(body, types);
            }
        }
        Node::Word(_) | Node::Literal(_) => {}
    }
}
