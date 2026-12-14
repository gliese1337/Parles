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
//! its own word under that name, and otherwise the later one.

use crate::ast::{flat, islet, letchain, node_id, Node, Scope, SeqKind, Sequence, Word};
use crate::Error;
use std::collections::HashMap;

type Result<T> = std::result::Result<T, Error>;

/// What is shared by every scope of the program.
#[derive(Default)]
struct Names {
    counts: HashMap<String, usize>,
    /// names chosen in advance for words that are referenced before their
    /// binder, by the identity of the binder
    prenamed: HashMap<usize, String>,
}

impl Names {
    fn genvar(&mut self, index: &str) -> String {
        let count = self.counts.entry(index.to_string()).or_insert(0);
        let name = format!("{}:{}", index, count);
        *count += 1;
        name
    }
}

#[derive(Default)]
struct VarTable<'p> {
    parent: Option<&'p VarTable<'p>>,
    table: HashMap<String, String>,
}

impl<'p> VarTable<'p> {
    fn child(parent: &'p VarTable<'p>) -> VarTable<'p> {
        VarTable { parent: Some(parent), table: HashMap::new() }
    }

    fn get(&self, index: &str) -> Option<&String> {
        let mut table = Some(self);
        while let Some(t) = table {
            if let Some(name) = t.table.get(index) {
                return Some(name);
            }
            table = t.parent;
        }
        None
    }

    fn set(&mut self, index: &str, value: String) -> Result<()> {
        if self.table.contains_key(index) {
            return Err(Error::Syntax(format!("Variable bound twice in one scope: {}", index)));
        }
        self.table.insert(index.to_string(), value);
        Ok(())
    }
}

/// The table for the body of a scope, or `None` if the scope binds nothing
/// and its body sees the same table as the scope does.
fn scopetable<'p>(
    node: &Scope,
    vtable: &'p VarTable<'p>,
    names: &mut Names,
) -> Result<Option<VarTable<'p>>> {
    if node.args.is_empty() {
        return Ok(None);
    }
    let mut nvtable = VarTable::child(vtable);
    for (i, a) in node.args.iter().enumerate() {
        let name = match names.prenamed.get(&node_id(node)) {
            Some(name) if i == 0 => name.clone(),
            _ => names.genvar(&a.val),
        };
        nvtable.set(&a.val, name)?;
    }
    Ok(Some(nvtable))
}

fn varyscope(node: &Scope, nvtable: &VarTable, names: &mut Names) -> Result<Scope> {
    let args = node
        .args
        .iter()
        .map(|a| Word {
            val: nvtable.get(&a.val).cloned().unwrap_or_else(|| a.val.clone()),
            ty: a.ty.clone(),
        })
        .collect();
    let body = match &node.body {
        Some(body) => Some(Box::new(vary(body, nvtable, names)?)),
        None => None,
    };
    Ok(Scope { kind: node.kind, args, body })
}

/// Renames a scope that sees `vtable`.
fn vary_scope_in(node: &Scope, vtable: &VarTable, names: &mut Names) -> Result<Scope> {
    match scopetable(node, vtable, names)? {
        Some(nvtable) => varyscope(node, &nvtable, names),
        None => varyscope(node, vtable, names),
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

fn vary(node: &Node, vtable: &VarTable, names: &mut Names) -> Result<Node> {
    match node {
        Node::Word(w) => Ok(match vtable.get(&w.val) {
            Some(name) => Node::Word(Word { val: name.clone(), ty: w.ty.clone() }),
            None => node.clone(),
        }),
        Node::Sequence(s) if s.kind == SeqKind::Seq => {
            let items = flat(node);
            let mut out = Vec::with_capacity(items.len());
            let mut i = 0;
            while i < items.len() {
                let pair = if i + 1 < items.len() { islet(items[i], items[i + 1]) } else { None };
                if let Some((quote, binder)) = pair {
                    // name this word and the rest of its group now: the quote
                    // may refer to any of them, and the later ones are bound
                    // further in
                    let group = letchain(quote, binder);
                    for (_, b) in &group {
                        if !names.prenamed.contains_key(&node_id(b)) {
                            let name = names.genvar(&b.args[0].val);
                            names.prenamed.insert(node_id(b), name);
                        }
                    }
                    let nvtable = scopetable(binder, vtable, names)?;
                    // inside the quote only the words of the group are added
                    // to the scope
                    let mut qvtable = VarTable::child(vtable);
                    for (_, b) in group[1..].iter().chain(group[..1].iter()) {
                        qvtable
                            .table
                            .insert(b.args[0].val.clone(), names.prenamed[&node_id(b)].clone());
                    }
                    out.push(Node::Scope(vary_scope_in(quote, &qvtable, names)?));
                    out.push(Node::Scope(varyscope(
                        binder,
                        nvtable.as_ref().unwrap_or(vtable),
                        names,
                    )?));
                    i += 2;
                } else {
                    out.push(vary(items[i], vtable, names)?);
                    i += 1;
                }
            }
            Ok(chain(out))
        }
        Node::Sequence(s) => Ok(Node::Sequence(Sequence {
            kind: s.kind,
            left: Box::new(vary(&s.left, vtable, names)?),
            right: Box::new(vary(&s.right, vtable, names)?),
        })),
        Node::Scope(s) => Ok(Node::Scope(vary_scope_in(s, vtable, names)?)),
        Node::Literal(_) => Ok(node.clone()),
    }
}

pub fn alphavary(node: &Node) -> Result<Node> {
    vary(node, &VarTable::default(), &mut Names::default())
}
