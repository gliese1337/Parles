//! The syntax tree, and the flattened form the code generator works from.

use crate::types::Type;
use std::collections::BTreeSet;

/// A word: a reference to something by name or, in the argument list of a
/// scope, a binder.
#[derive(Clone, Debug)]
pub struct Word {
    pub val: String,
    pub ty: Option<Type>,
}

/// A literal value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lit {
    Num(i64),
    Str(String),
}

#[derive(Clone, Debug)]
pub struct Literal {
    pub val: Lit,
    pub ty: Type,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    /// `[args -> body]`: a function value.
    Quote,
    /// `(args -> body)`: runs in place and may not reach below itself.
    Paren,
    /// `{args -> body}`: runs in place.
    Block,
}

#[derive(Clone, Debug)]
pub struct Scope {
    pub kind: ScopeKind,
    pub args: Vec<Word>,
    pub body: Option<Box<Node>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeqKind {
    Seq,
    Pipe,
    Method,
}

/// Two pieces of code run one after the other, `left` first.
#[derive(Clone, Debug)]
pub struct Sequence {
    pub kind: SeqKind,
    pub left: Box<Node>,
    pub right: Box<Node>,
}

#[derive(Clone, Debug)]
pub enum Node {
    Word(Word),
    Literal(Literal),
    Scope(Scope),
    Sequence(Sequence),
}

impl Node {
    pub fn word(val: &str) -> Node {
        Node::Word(Word { val: val.to_string(), ty: None })
    }

    pub fn scope(kind: ScopeKind, args: Vec<Word>, body: Option<Node>) -> Node {
        Node::Scope(Scope { kind, args, body: body.map(Box::new) })
    }

    pub fn sequence(kind: SeqKind, left: Node, right: Node) -> Node {
        Node::Sequence(Sequence { kind, left: Box::new(left), right: Box::new(right) })
    }

    pub fn seq(left: Node, right: Node) -> Node {
        Node::sequence(SeqKind::Seq, left, right)
    }

    /// Code that does nothing: a block with no arguments and no body.  It
    /// stands where a sequence needs a member and the source gave none (the
    /// value of `\x;`, which binds whatever is already on the stack).
    pub fn nothing() -> Node {
        Node::scope(ScopeKind::Block, Vec::new(), None)
    }
}

/// The members of a chain of plain Seq nodes, in execution order.
pub fn flat(node: &Node) -> Vec<&Node> {
    fn walk<'a>(node: &'a Node, out: &mut Vec<&'a Node>) {
        match node {
            Node::Sequence(s) if s.kind == SeqKind::Seq => {
                walk(&s.left, out);
                walk(&s.right, out);
            }
            _ => out.push(node),
        }
    }
    let mut out = Vec::new();
    walk(node, &mut out);
    out
}

/// Is `node` a quote that the scope `nxt`, which runs straight after it,
/// binds to its first argument?  This is what `\name [...]` parses to.  Such
/// a name is a word: it runs when referenced, its type is generalised, and it
/// is in scope inside the quote as well as in the scope that binds it.
///
/// Returns the quote and the binder.
pub fn islet<'a>(node: &'a Node, nxt: &'a Node) -> Option<(&'a Scope, &'a Scope)> {
    let quote = match node {
        Node::Scope(s) if s.kind == ScopeKind::Quote => s,
        _ => return None,
    };
    let binder = match nxt {
        Node::Scope(s) if s.kind != ScopeKind::Quote => s,
        _ => return None,
    };
    match binder.args.first() {
        Some(Word { ty: None, .. })
        | Some(Word { ty: Some(Type::Func(_)), .. })
        | Some(Word { ty: Some(Type::Forall(..)), .. }) => Some((quote, binder)),
        _ => None,
    }
}

/// The group of word definitions that starts with this one: the
/// (quote, binder) pairs of `\f [...]; \g [...]; ...` for as long as each
/// definition is followed directly by the next, with nothing run in between.
/// The words of a group are in scope in each other's quotes, so they can be
/// mutually recursive.
pub fn letchain<'a>(quote: &'a Scope, binder: &'a Scope) -> Vec<(&'a Scope, &'a Scope)> {
    let mut chain = vec![(quote, binder)];
    let mut binder = binder;
    while binder.args.len() == 1 {
        let body = match &binder.body {
            Some(b) => b,
            None => break,
        };
        let items = flat(body);
        if items.len() < 2 {
            break;
        }
        match islet(items[0], items[1]) {
            Some((q, b)) => {
                chain.push((q, b));
                binder = b;
            }
            None => break,
        }
    }
    chain
}

/// The identity of a scope node within the tree it belongs to.  Only
/// meaningful while that tree is borrowed and so cannot move.
pub fn node_id(scope: &Scope) -> usize {
    scope as *const Scope as usize
}

// ---------------------------------------------------------------- flat form

/// One step of a flattened function body.
#[derive(Clone, Debug)]
pub enum Flat {
    Word(String),
    Literal(Lit),
    /// Take the top of the stack and store it in a variable.
    Pop(Word),
    /// Push a function.
    Func(Func),
}

/// A function: a quote, or the whole program.  Scopes that are not quotes
/// have been dissolved into the function that contains them.
#[derive(Clone, Debug)]
pub struct Func {
    /// Every variable bound in the function, outside its nested functions.
    pub vars: Vec<Word>,
    /// Every name referred to in the function, nested functions included.
    pub used: BTreeSet<String>,
    pub body: Vec<Flat>,
}
