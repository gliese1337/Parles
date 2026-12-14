//! Gives every bound variable a name of its own, `name:N`, and renames the
//! references to it.  A colon cannot occur in a source word, so a renamed
//! variable can never collide with another variable or with an unbound word.
//!
//! This is also where the scope of a variable is decided.  An argument is in
//! scope in the body of the scope that binds it.  A word bound directly to a
//! quote (see `ast::islet`) is additionally in scope inside that quote, so
//! that the quote can call itself, and inside the quotes of the other words
//! of its group of definitions (see `ast::letchain`), so that they can call
//! each other.  Where two words of a group have the same name, a quote sees
//! its own word under that name, and otherwise the last one.
//!
//! The names in scope are kept in one table that is changed on entering a
//! scope and restored on leaving it, so that looking a name up takes the same
//! time however many scopes are open.

use crate::ast::{flat, islet, letchain, node_id, Node, Scope, ScopeKind, SeqKind, Word};
use crate::Error;
use std::collections::HashMap;

type Result<T> = std::result::Result<T, Error>;

/// What is shared by every scope of the program.
#[derive(Default)]
struct Names {
    counts: HashMap<String, usize>,
    /// names chosen in advance for the words of a group of definitions, by
    /// the identity of the binder
    prenamed: HashMap<usize, String>,
    /// the names in scope: for each source name, the new names of the
    /// variables that have it, innermost last
    bound: HashMap<String, Vec<String>>,
    /// the source names bound so far, in order, so that a scope can be left
    /// by undoing its bindings
    trail: Vec<String>,
}

impl Names {
    fn genvar(&mut self, index: &str) -> String {
        let count = self.counts.entry(index.to_string()).or_insert(0);
        let name = format!("{}:{}", index, count);
        *count += 1;
        name
    }

    fn get(&self, index: &str) -> Option<&String> {
        self.bound.get(index)?.last()
    }

    fn bind(&mut self, index: &str, name: String) {
        match self.bound.get_mut(index) {
            Some(names) => names.push(name),
            None => {
                self.bound.insert(index.to_string(), vec![name]);
            }
        }
        self.trail.push(index.to_string());
    }

    /// Undoes every binding made since the trail was `mark` long.
    fn leave(&mut self, mark: usize) {
        while self.trail.len() > mark {
            let index = self.trail.pop().expect("the trail is longer than the mark");
            if let Some(names) = self.bound.get_mut(&index) {
                names.pop();
            }
        }
    }

    /// The new names of the arguments of a scope.  The first argument of a
    /// binder that defines a word of a group has its name already.
    fn name_args(&mut self, node: &Scope) -> Result<Vec<Word>> {
        let mut args: Vec<Word> = Vec::with_capacity(node.args.len());
        for (i, a) in node.args.iter().enumerate() {
            if node.args[..i].iter().any(|b| b.val == a.val) {
                return Err(Error::Syntax(format!("Variable bound twice in one scope: {}", a.val)));
            }
            let name = match self.prenamed.get(&node_id(node)) {
                Some(name) if i == 0 => name.clone(),
                _ => self.genvar(&a.val),
            };
            args.push(Word { val: name, ty: a.ty.clone() });
        }
        Ok(args)
    }

    /// Brings the arguments of a scope into scope, given their new names.
    fn bind_args(&mut self, node: &Scope, args: &[Word]) {
        let defines_word = self.prenamed.contains_key(&node_id(node));
        for (i, (a, renamed)) in node.args.iter().zip(args).enumerate() {
            // a word of a group is in scope already, for the whole group
            // (see `enter_group`)
            if !(i == 0 && defines_word) {
                self.bind(&a.val, renamed.val.clone());
            }
        }
    }

    /// Names the words of the group of definitions that starts with `quote`
    /// and `binder`, and brings them into scope: the quotes may refer to any
    /// of them, and the later ones are bound further in.
    ///
    /// The bindings last until the scope around the group is left, which
    /// covers the quotes of the group and all the code after it.  Where
    /// several words of the group have the same name, that name means the
    /// last of them, except in the quote of an earlier one, where it means
    /// that quote's own word (see `vary_quote`).
    fn enter_group(&mut self, quote: &Scope, binder: &Scope) {
        let group = letchain(quote, binder);
        for (_, b) in &group {
            let name = self.genvar(&b.args[0].val);
            self.prenamed.insert(node_id(b), name);
        }
        for (_, b) in &group {
            let name = self.prenamed[&node_id(b)].clone();
            self.bind(&b.args[0].val, name);
        }
    }
}

/// Rebuilds a Seq chain from its members in execution order.
fn chain(items: Vec<Node>) -> Node {
    let mut items = items.into_iter().rev();
    let mut acc = items.next().expect("a sequence has members");
    for item in items {
        acc = Node::seq(item, acc);
    }
    acc
}

/// Renames a scope.
fn vary_scope(node: &Scope, names: &mut Names) -> Result<Node> {
    let mark = names.trail.len();
    let args = names.name_args(node)?;
    names.bind_args(node, &args);
    let body = vary(node.body.as_deref(), names)?;
    names.leave(mark);
    Ok(Node::scope(node.kind, args, body))
}

/// Renames the quote that defines a word.  Inside it the word's name means
/// that word, whatever else in its group has the same name.
fn vary_quote(quote: &Scope, binder: &Scope, names: &mut Names) -> Result<Node> {
    let mark = names.trail.len();
    let own = names.prenamed[&node_id(binder)].clone();
    names.bind(&binder.args[0].val, own);
    let renamed = vary_scope(quote, names)?;
    names.leave(mark);
    Ok(renamed)
}

/// A scope whose body is being renamed.
struct Open {
    /// the members of the sequence that the scope ends, already renamed;
    /// `None` if it is not in a sequence
    before: Option<Vec<Node>>,
    kind: ScopeKind,
    args: Vec<Word>,
}

/// Renames the code `node`.  The names in scope are the same after as
/// before.
///
/// A scope that is the whole of the code or the last member of its sequence
/// is not renamed by recursion (see "deep trees" in ast.rs): it is noted in
/// `open`, the loop goes on with its body, and the scopes are put back
/// together at the end.
fn vary(node: Option<&Node>, names: &mut Names) -> Result<Option<Node>> {
    let mark = names.trail.len();
    let mut open: Vec<Open> = Vec::new();
    let mut node = node;
    let mut result = 'descend: loop {
        let n = match node {
            Some(n) => n,
            None => break None,
        };
        match n {
            Node::Word(w) => {
                break Some(match names.get(&w.val) {
                    Some(name) => Node::Word(Word { val: name.clone(), ty: w.ty.clone() }),
                    None => n.clone(),
                })
            }
            Node::Literal(_) => break Some(n.clone()),
            Node::Sequence(s) if s.kind == SeqKind::Seq => {
                let items = flat(n);
                let mut out = Vec::with_capacity(items.len());
                let mut i = 0;
                while i < items.len() {
                    let pair =
                        if i + 1 < items.len() { islet(items[i], items[i + 1]) } else { None };
                    // where the names stood before the scope to rename next,
                    // that scope, and the new names of its arguments
                    let before = names.trail.len();
                    let (scope, args) = if let Some((quote, binder)) = pair {
                        if !names.prenamed.contains_key(&node_id(binder)) {
                            names.enter_group(quote, binder);
                        }
                        let args = names.name_args(binder)?;
                        out.push(vary_quote(quote, binder, names)?);
                        i += 1;
                        (binder, args)
                    } else if let Node::Scope(s) = items[i] {
                        (s, names.name_args(s)?)
                    } else {
                        out.extend(vary(Some(items[i]), names)?);
                        i += 1;
                        continue;
                    };
                    names.bind_args(scope, &args);
                    if i + 1 == items.len() {
                        open.push(Open { before: Some(out), kind: scope.kind, args });
                        node = scope.body.as_deref();
                        continue 'descend;
                    }
                    let body = vary(scope.body.as_deref(), names)?;
                    out.push(Node::scope(scope.kind, args, body));
                    // code after a scope does not see what it bound
                    names.leave(before);
                    i += 1;
                }
                break Some(chain(out));
            }
            Node::Sequence(s) => {
                let left = vary(Some(&s.left), names)?;
                let right = vary(Some(&s.right), names)?;
                break Some(Node::sequence(
                    s.kind,
                    left.expect("code stays code"),
                    right.expect("code stays code"),
                ));
            }
            Node::Scope(s) => {
                let args = names.name_args(s)?;
                names.bind_args(s, &args);
                open.push(Open { before: None, kind: s.kind, args });
                node = s.body.as_deref();
            }
        }
    };
    while let Some(scope) = open.pop() {
        let node = Node::scope(scope.kind, scope.args, result);
        result = Some(match scope.before {
            Some(mut items) => {
                items.push(node);
                chain(items)
            }
            None => node,
        });
    }
    names.leave(mark);
    Ok(result)
}

pub fn alphavary(node: &Node) -> Result<Node> {
    let renamed = vary(Some(node), &mut Names::default())?;
    Ok(renamed.expect("code stays code"))
}
