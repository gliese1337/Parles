//! Tree simplification before type checking, and flattening after it.

use crate::alphavary::alphavary;
use crate::ast::{Flat, Func, Node, Scope, ScopeKind, Sequence, Word};
use crate::Error;
use std::collections::BTreeSet;

/// Dissolves the scopes that run first in `node`: a block or paren there is
/// replaced by its body, and the arguments it bound are returned for the
/// enclosing scope to bind instead.  Returns the new node, those arguments,
/// and whether anything changed.
fn hoist(node: Option<Node>) -> (Option<Node>, Vec<Word>, bool) {
    match node {
        Some(Node::Sequence(Sequence { kind, left, right })) => {
            let (nleft, args, changed) = hoist(Some(*left));
            // a dissolved scope with no body leaves nothing to run
            let nleft = nleft.unwrap_or_else(Node::nothing);
            (Some(Node::Sequence(Sequence { kind, left: Box::new(nleft), right })), args, changed)
        }
        Some(Node::Scope(Scope { kind, mut args, body })) if kind != ScopeKind::Quote => {
            let (nnode, nargs, _) = hoist(body.map(|b| *b));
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
    match node {
        Node::Sequence(Sequence { kind, left, right }) => Node::Sequence(Sequence {
            kind,
            left: Box::new(merge(*left)),
            right: Box::new(merge(*right)),
        }),
        Node::Scope(Scope { kind, mut args, body }) => {
            let (nbody, nargs, _) = hoist(body.map(|b| *b));
            args.extend(nargs);
            Node::Scope(Scope { kind, args, body: nbody.map(Box::new) })
        }
        other => other,
    }
}

pub fn simplify(node: Option<Node>) -> Result<Option<Node>, Error> {
    match node {
        Some(node) => Ok(Some(merge(alphavary(&node)?))),
        None => Ok(None),
    }
}

/// Returns (body, variables bound in this function, names used).
fn flatten_node(node: &Node) -> (Vec<Flat>, Vec<Word>, BTreeSet<String>) {
    match node {
        Node::Word(w) => {
            (vec![Flat::Word(w.val.clone())], Vec::new(), BTreeSet::from([w.val.clone()]))
        }
        Node::Sequence(s) => {
            let (mut nodes, mut vars, mut used) = flatten_node(&s.left);
            let (rnodes, rvars, rused) = flatten_node(&s.right);
            nodes.extend(rnodes);
            vars.extend(rvars);
            used.extend(rused);
            (nodes, vars, used)
        }
        Node::Scope(s) => {
            let mut body: Vec<Flat> = s.args.iter().map(|a| Flat::Pop(a.clone())).collect();
            let mut bound = s.args.clone();
            let mut used = BTreeSet::new();
            if let Some(b) = &s.body {
                let (nodes, vars, u) = flatten_node(b);
                body.extend(nodes);
                bound.extend(vars);
                used = u;
            }
            if s.kind == ScopeKind::Quote {
                let func = Func { vars: bound, used: used.clone(), body };
                (vec![Flat::Func(func)], Vec::new(), used)
            } else {
                (body, bound, used)
            }
        }
        Node::Literal(l) => (vec![Flat::Literal(l.val.clone())], Vec::new(), BTreeSet::new()),
    }
}

/// The program as one function, with every scope that is not a quote
/// dissolved into the function it runs in.
pub fn flatten(node: Option<&Node>) -> Func {
    match node {
        Some(node) => {
            let (body, vars, used) = flatten_node(node);
            Func { vars, used, body }
        }
        None => Func { vars: Vec::new(), used: BTreeSet::new(), body: Vec::new() },
    }
}
