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
                if names.is_empty() {
                    self.bound.remove(&index);
                }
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
    /// that quote's own word (see `resume`).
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

/// What renaming does next.
enum Step<'a> {
    /// Start on this code.
    Enter(Option<&'a Node>),
    /// The code last started on has been renamed: hand it to what was
    /// waiting for it.
    Return(Option<Node>),
    /// Go on with what was waiting.
    Resume,
}

/// A construct that the code being renamed is inside of.
enum Frame<'a> {
    /// A plain sequence: its members in execution order, the next one to
    /// rename, and the renamed ones before it.  `binder` is the scope that
    /// binds the quote being renamed, if that is what is going on: the
    /// scope, the new names of its arguments, and where the names stood
    /// before the pair.
    Seq {
        items: Vec<&'a Node>,
        next: usize,
        out: Vec<Node>,
        binder: Option<(&'a Scope, Vec<Word>, usize)>,
    },
    /// A scope, whose body is being renamed.  When it is done the names go
    /// back to where they stood at `before`: code after a scope does not see
    /// what it bound.
    Scope { kind: ScopeKind, args: Vec<Word>, before: usize },
    /// A pipe or a method call; `left` is the left-hand side once it has
    /// been renamed.
    Pair { kind: SeqKind, right: &'a Node, left: Option<Node> },
}

/// Starts on a scope: names its arguments, brings them into scope and goes
/// on to its body.
fn enter_scope<'a>(
    scope: &'a Scope,
    before: usize,
    names: &mut Names,
    frames: &mut Vec<Frame<'a>>,
) -> Result<Step<'a>> {
    let args = names.name_args(scope)?;
    names.bind_args(scope, &args);
    frames.push(Frame::Scope { kind: scope.kind, args, before });
    Ok(Step::Enter(scope.body.as_deref()))
}

fn rename(word: &Word, names: &Names) -> Node {
    Node::Word(match names.get(&word.val) {
        Some(name) => Word { val: name.clone(), ty: word.ty.clone() },
        None => word.clone(),
    })
}

fn enter<'a>(node: &'a Node, names: &mut Names, frames: &mut Vec<Frame<'a>>) -> Result<Step<'a>> {
    Ok(match node {
        Node::Word(w) => Step::Return(Some(rename(w, names))),
        Node::Literal(_) => Step::Return(Some(node.clone())),
        Node::Sequence(s) if s.kind == SeqKind::Seq => {
            frames.push(Frame::Seq { items: flat(node), next: 0, out: Vec::new(), binder: None });
            Step::Resume
        }
        Node::Sequence(s) => {
            frames.push(Frame::Pair { kind: s.kind, right: &s.right, left: None });
            Step::Enter(Some(&s.left))
        }
        Node::Scope(s) => enter_scope(s, names.trail.len(), names, frames)?,
    })
}

/// Goes on with `frame`, which was waiting for `value` if it was waiting
/// for anything.
fn resume<'a>(
    frame: Frame<'a>,
    value: Option<Node>,
    names: &mut Names,
    frames: &mut Vec<Frame<'a>>,
) -> Result<Step<'a>> {
    match frame {
        Frame::Seq { items, mut next, mut out, binder } => {
            out.extend(value);
            if let Some((scope, args, before)) = binder {
                // the quote is done; now the scope that binds it
                names.bind_args(scope, &args);
                frames.push(Frame::Seq { items, next, out, binder: None });
                frames.push(Frame::Scope { kind: scope.kind, args, before });
                return Ok(Step::Enter(scope.body.as_deref()));
            }
            while next < items.len() {
                let before = names.trail.len();
                let pair = match items.get(next + 1) {
                    Some(after) => islet(items[next], after),
                    None => None,
                };
                if let Some((quote, binder)) = pair {
                    if !names.prenamed.contains_key(&node_id(binder)) {
                        names.enter_group(quote, binder);
                    }
                    let args = names.name_args(binder)?;
                    // inside the quote the word's name means that word,
                    // whatever else in its group has the same name
                    let inside = names.trail.len();
                    let own = names.prenamed[&node_id(binder)].clone();
                    names.bind(&binder.args[0].val, own);
                    let binder = Some((binder, args, before));
                    frames.push(Frame::Seq { items, next: next + 2, out, binder });
                    return enter_scope(quote, inside, names, frames);
                }
                let item = items[next];
                next += 1;
                match item {
                    Node::Word(w) => out.push(rename(w, names)),
                    Node::Literal(_) => out.push(item.clone()),
                    Node::Scope(s) => {
                        frames.push(Frame::Seq { items, next, out, binder: None });
                        return enter_scope(s, before, names, frames);
                    }
                    Node::Sequence(_) => {
                        frames.push(Frame::Seq { items, next, out, binder: None });
                        return enter(item, names, frames);
                    }
                }
            }
            Ok(Step::Return(Some(chain(out))))
        }
        Frame::Scope { kind, args, before } => {
            names.leave(before);
            Ok(Step::Return(Some(Node::scope(kind, args, value))))
        }
        Frame::Pair { kind, right, left: None } => {
            frames.push(Frame::Pair { kind, right, left: Some(value.expect("code stays code")) });
            Ok(Step::Enter(Some(right)))
        }
        Frame::Pair { kind, left: Some(left), .. } => {
            Ok(Step::Return(Some(Node::sequence(kind, left, value.expect("code stays code")))))
        }
    }
}

/// Renames the code `node`.  The names in scope are the same after as
/// before.
fn vary(node: Option<&Node>, names: &mut Names) -> Result<Option<Node>> {
    // the constructs that the code being renamed is inside of
    let mut frames: Vec<Frame> = Vec::new();
    let mut step = Step::Enter(node);
    loop {
        step = match step {
            Step::Enter(None) => Step::Return(None),
            Step::Enter(Some(node)) => enter(node, names, &mut frames)?,
            Step::Return(value) => match frames.pop() {
                Some(frame) => resume(frame, value, names, &mut frames)?,
                None => return Ok(value),
            },
            Step::Resume => {
                let frame = frames.pop().expect("something is waiting to go on");
                resume(frame, None, names, &mut frames)?
            }
        };
    }
}

pub fn alphavary(node: &Node) -> Result<Node> {
    let renamed = vary(Some(node), &mut Names::default())?;
    Ok(renamed.expect("code stays code"))
}
