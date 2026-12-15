//! Tree simplification before type checking, and flattening after it.
//!
//! Neither recurses along the tree (see "deep trees" in ast.rs).

use crate::ast::{Flat, Func, Node, Scope, ScopeKind, SeqKind, Usage, Word};
use std::collections::{BTreeSet, HashMap};

/// Dissolves the scopes that run first in `node`: a block or paren there is
/// replaced by its body, and the arguments it bound are returned for the
/// enclosing scope to bind instead.  Returns the new node and those
/// arguments, the outermost scope's first.
fn hoist(node: Option<Node>) -> (Option<Node>, Vec<Word>) {
    // the sequences gone into on the way to the code that runs first, each
    // without its left-hand side
    let mut around: Vec<(SeqKind, Node)> = Vec::new();
    let mut args = Vec::new();
    let mut node = node;
    let mut first = loop {
        match node {
            Some(Node::Sequence(s)) => {
                let (kind, left, right) = s.into_parts();
                around.push((kind, right));
                node = Some(left);
            }
            Some(Node::Scope(s)) if s.kind != ScopeKind::Quote => {
                let (_, bound, body) = s.into_parts();
                args.extend(bound);
                node = body;
            }
            other => break other,
        }
    };
    while let Some((kind, right)) = around.pop() {
        // a dissolved scope with no body leaves nothing to run
        let left = first.unwrap_or_else(Node::nothing);
        first = Some(Node::sequence(kind, left, right));
    }
    (first, args)
}

/// Merges into each scope the scopes that run first inside it.
///
/// Only the scopes reached without passing through another scope are looked
/// at: those inside a scope's body are left as they are unless they run first
/// in it.
pub fn merge(node: Node) -> Node {
    enum Task {
        Visit(Node),
        /// Put a sequence back together from its two sides, which are done.
        Join(SeqKind),
    }
    let mut tasks = vec![Task::Visit(node)];
    let mut done: Vec<Node> = Vec::new();
    while let Some(task) = tasks.pop() {
        match task {
            Task::Visit(Node::Sequence(s)) => {
                let (kind, left, right) = s.into_parts();
                tasks.push(Task::Join(kind));
                tasks.push(Task::Visit(right));
                tasks.push(Task::Visit(left));
            }
            Task::Visit(Node::Scope(s)) => {
                let (kind, mut args, body) = s.into_parts();
                let (body, inner) = hoist(body);
                args.extend(inner);
                done.push(Node::scope(kind, args, body));
            }
            Task::Visit(other) => done.push(other),
            Task::Join(kind) => {
                let right = done.pop().expect("the right-hand side is done");
                let left = done.pop().expect("the left-hand side is done");
                done.push(Node::sequence(kind, left, right));
            }
        }
    }
    done.pop().expect("the node is done")
}

/// The code that takes the arguments of a scope off the stack.
fn pops(scope: &Scope) -> impl Iterator<Item = Flat> + '_ {
    scope.args.iter().map(|a| Flat::Pop(a.clone()))
}

/// The variables that the functions being flattened bind: for each name,
/// the function (see `Func::access`) and the position among its variables,
/// innermost last.
#[derive(Default)]
struct Bound<'a> {
    table: HashMap<&'a str, Vec<(usize, usize)>>,
    trail: Vec<&'a str>,
}

impl<'a> Bound<'a> {
    fn leave(&mut self, mark: usize) {
        while self.trail.len() > mark {
            let name = self.trail.pop().expect("the trail is longer than the mark");
            if let Some(found) = self.table.get_mut(name) {
                found.pop();
                if found.is_empty() {
                    self.table.remove(name);
                }
            }
        }
    }
}

/// A function that is being flattened.
struct Open<'a> {
    vars: Vec<Word>,
    usage: Vec<Usage>,
    body: Vec<Flat>,
    /// the code still to add to it, the next node last
    work: Vec<&'a Node>,
    /// the functions around it whose variables it uses
    outer: BTreeSet<usize>,
    /// how long the trail of bound names was before its variables
    mark: usize,
}

impl<'a> Open<'a> {
    /// Opens the function number `depth` with the arguments `args` and the
    /// code `code`.  Its variables are found first: they are in scope in
    /// the whole function, and a word is referred to by its own quote,
    /// which comes before the scope that binds it.
    fn new(
        depth: usize,
        args: &'a [Word],
        code: Option<&'a Node>,
        bound: &mut Bound<'a>,
    ) -> Open<'a> {
        let mut vars: Vec<&Word> = args.iter().collect();
        let mut work: Vec<&Node> = code.into_iter().collect();
        while let Some(node) = work.pop() {
            match node {
                Node::Sequence(s) => {
                    work.push(&s.right);
                    work.push(&s.left);
                }
                Node::Scope(s) if s.kind != ScopeKind::Quote => {
                    vars.extend(&s.args);
                    work.extend(s.body.as_deref());
                }
                _ => {}
            }
        }
        let mark = bound.trail.len();
        for (i, var) in vars.iter().enumerate() {
            bound.table.entry(&var.val).or_default().push((depth, i));
            bound.trail.push(&var.val);
        }
        Open {
            usage: vec![Usage::Unused; vars.len()],
            vars: vars.into_iter().cloned().collect(),
            body: args.iter().map(|a| Flat::Pop(a.clone())).collect(),
            work: code.into_iter().collect(),
            outer: BTreeSet::new(),
            mark,
        }
    }
}

/// The program as one function, with every scope that is not a quote
/// dissolved into the function it runs in.
///
/// The names of the variables are taken to be all different, as they are
/// after `alphavary`.
pub fn flatten(node: Option<&Node>) -> Func {
    let mut bound = Bound::default();
    // the functions that the one being flattened is nested in
    let mut outer: Vec<Open> = Vec::new();
    let mut open = Open::new(0, &[], node, &mut bound);
    loop {
        match open.work.pop() {
            Some(Node::Word(w)) => {
                open.body.push(Flat::Word(w.val.clone()));
                let var = bound.table.get(w.val.as_str()).and_then(|found| found.last());
                if let Some(&(depth, i)) = var {
                    if depth == outer.len() {
                        open.usage[i] = open.usage[i].max(Usage::Local);
                    } else {
                        outer[depth].usage[i] = Usage::Captured;
                        open.outer.insert(depth);
                    }
                }
            }
            Some(Node::Sequence(s)) => {
                open.work.push(&s.right);
                open.work.push(&s.left);
            }
            Some(Node::Scope(s)) if s.kind == ScopeKind::Quote => {
                let inner = Open::new(outer.len() + 1, &s.args, s.body.as_deref(), &mut bound);
                outer.push(std::mem::replace(&mut open, inner));
            }
            Some(Node::Scope(s)) => {
                // dissolved: its variables are the function's
                open.body.extend(pops(s));
                open.work.extend(s.body.as_deref());
            }
            Some(Node::Literal(l)) => open.body.push(Flat::Literal(l.val.clone())),
            None => {
                // the function is complete
                bound.leave(open.mark);
                let Open { vars, usage, body, outer: mut uses, .. } = open;
                let func = Func { vars, usage, access: uses.last().copied(), body };
                open = match outer.pop() {
                    Some(parent) => parent,
                    None => return func,
                };
                // what the function uses of the functions around its
                // parent, the parent uses too
                uses.remove(&outer.len());
                if uses.len() > open.outer.len() {
                    std::mem::swap(&mut uses, &mut open.outer);
                }
                open.outer.extend(uses);
                open.body.push(Flat::Func(func));
            }
        }
    }
}
