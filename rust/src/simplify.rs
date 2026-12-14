//! Tree simplification before type checking, and flattening after it.
//!
//! Neither recurses along a sequence or into the scope that ends one (see
//! "deep trees" in ast.rs).

use crate::ast::{Flat, Func, Node, Scope, ScopeKind, SeqKind, Word};
use std::collections::BTreeSet;

/// Dissolves the scopes that run first in `node`: a block or paren there is
/// replaced by its body, and the arguments it bound are returned for the
/// enclosing scope to bind instead.  Returns the new node, those arguments,
/// and whether anything changed.
fn hoist(node: Option<Node>) -> (Option<Node>, Vec<Word>, bool) {
    match node {
        Some(Node::Sequence(s)) => {
            let (kind, left, right) = s.into_parts();
            let (nleft, args, changed) = hoist(Some(left));
            // a dissolved scope with no body leaves nothing to run
            let nleft = nleft.unwrap_or_else(Node::nothing);
            (Some(Node::sequence(kind, nleft, right)), args, changed)
        }
        Some(Node::Scope(s)) if s.kind != ScopeKind::Quote => {
            let (_, mut args, body) = s.into_parts();
            let (nnode, nargs, _) = hoist(body);
            args.extend(nargs);
            (nnode, args, true)
        }
        other => (other, Vec::new(), false),
    }
}

/// Merges into each scope the scopes that run first inside it.
///
/// Only the scopes reached without passing through another scope are looked
/// at: those inside a scope's body are left as they are unless they run first
/// in it.
pub fn merge(node: Node) -> Node {
    // down the sequence to its last member, without recursion
    let mut before: Vec<(SeqKind, Node)> = Vec::new();
    let mut node = node;
    let mut merged = loop {
        match node {
            Node::Sequence(s) => {
                let (kind, left, right) = s.into_parts();
                before.push((kind, merge(left)));
                node = right;
            }
            Node::Scope(s) => {
                let (kind, mut args, body) = s.into_parts();
                let (nbody, nargs, _) = hoist(body);
                args.extend(nargs);
                break Node::scope(kind, args, nbody);
            }
            other => break other,
        }
    };
    while let Some((kind, left)) = before.pop() {
        merged = Node::sequence(kind, left, merged);
    }
    merged
}

/// The code that takes the arguments of a scope off the stack.
fn pops(scope: &Scope) -> impl Iterator<Item = Flat> + '_ {
    scope.args.iter().map(|a| Flat::Pop(a.clone()))
}

/// Adds the code of `node` to the function `out`.
fn flatten_into(node: &Node, out: &mut Func) {
    let mut work = vec![node];
    while let Some(node) = work.pop() {
        match node {
            Node::Word(w) => {
                out.body.push(Flat::Word(w.val.clone()));
                out.used.insert(w.val.clone());
            }
            Node::Sequence(s) => {
                work.push(&s.right);
                work.push(&s.left);
            }
            Node::Scope(s) if s.kind == ScopeKind::Quote => {
                let mut func =
                    Func { vars: s.args.clone(), used: BTreeSet::new(), body: pops(s).collect() };
                if let Some(body) = &s.body {
                    flatten_into(body, &mut func);
                }
                out.used.extend(func.used.iter().cloned());
                out.body.push(Flat::Func(func));
            }
            Node::Scope(s) => {
                // dissolved: its variables become the function's
                out.body.extend(pops(s));
                out.vars.extend(s.args.iter().cloned());
                work.extend(s.body.as_deref());
            }
            Node::Literal(l) => out.body.push(Flat::Literal(l.val.clone())),
        }
    }
}

/// The program as one function, with every scope that is not a quote
/// dissolved into the function it runs in.
pub fn flatten(node: Option<&Node>) -> Func {
    let mut func = Func { vars: Vec::new(), used: BTreeSet::new(), body: Vec::new() };
    if let Some(node) = node {
        flatten_into(node, &mut func);
    }
    func
}
