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
//! The words that type declarations define, constructors and fields, are
//! not variables and keep their names; a variable of the same name hides
//! one.  The constructors named in `#struct` and by the arms of a `#match`
//! are looked for among the declarations only.
//!
//! `#struct ctor {field : value ...}` is taken apart here.  The parser
//! leaves the values on the stack, the first written on top, followed by a
//! `Build`; that becomes a block which binds the values and calls the
//! constructor with them in the order of its declaration.
//!
//! A word whose type is declared with `#type name : type` is in scope in
//! the whole program, from its first statement: it has its new name before
//! anything else is renamed, and its definition, which must be one of the
//! statements outside all brackets, takes the declared type as its own.
//!
//! The parser's call of `main` (`ast::ENTRY`) is given the name that `main`
//! has where the program ends, if it has one.
//!
//! Several words may have one name (see "Overloaded words" in the type
//! checker).  A reference to a name stands for every word of that name in
//! scope: the definitions, from the innermost out to the first variable of
//! that name that is not one, which hides whatever is outside it, and, if
//! no variable hides them, the constructor, the fields and the built-in
//! word of that name.  Which of them a reference means depends on types.
//! Where there is more than one, the reference is given a name of its own,
//! `name!N`, and the candidates are handed to the type checker
//! (`Overloads`), which puts the name of the one that is meant in its place.
//!
//! In a program that has modules (see modules.rs) the code has marks in
//! it, which are acted on here and taken out: a mark changes what the names
//! written after it mean.  What declarations make has names of its own
//! there (`geom::circle`), and a constructor or a field is found through
//! the name it has where it is written, as a variable is.
//!
//! The names in scope are kept in one table that is changed on entering a
//! scope and restored on leaving it, so that looking a name up takes the same
//! time however many scopes are open.

use crate::ast::{
    flat, islet, letchain, node_id, Arm, Build, Match, Node, Scope, ScopeKind, SeqKind, Word,
    WordDecl, ENTRY,
};
use crate::data::Data;
use crate::modules::{self, Mark, Scoped, Tag, SEP};
use crate::types::Type;
use crate::Error;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

/// For each reference that several words could be meant by, under the name
/// it was given here: the candidates, the innermost first.  They are the new
/// names of definitions and then, if a constructor, a field or a built-in
/// word has the name referred to, that name.
pub type Overloads = HashMap<String, Vec<String>>;

/// For the overloaded references that have candidates which imports
/// brought in: for each candidate, the number of the import that first
/// brought it from one module into another, or 0.
pub type Origins = HashMap<String, Vec<u32>>;

/// Is this the name that `alphavary` gave an overloaded reference?  (No
/// word can be written with a `!` in it.)
pub fn overloaded(name: &str) -> bool {
    name.contains('!')
}

/// The name that was written where `alphavary` put the name `name` of an
/// overloaded reference.
pub fn source(name: &str) -> &str {
    match name.rfind('!') {
        Some(i) => &name[..i],
        None => name,
    }
}

/// Is this the name that `alphavary` gave a variable?  (What declarations
/// make and the built-in words keep their names, in which there is no
/// colon, or two together.)
pub fn variable(name: &str) -> bool {
    name.contains(':') && !name.contains(SEP)
}

type Result<T> = std::result::Result<T, Error>;

/// What is shared by every scope of the program.
struct Names<'d> {
    /// the declared types
    data: &'d Data,
    counts: HashMap<String, usize>,
    /// names chosen in advance for the words of a group of definitions, by
    /// the identity of the binder
    prenamed: HashMap<usize, String>,
    /// the binders whose group has been brought into scope
    grouped: HashSet<usize>,
    /// the types declared with `#type` for words, by the identity of the
    /// binder that defines the word
    declared: HashMap<usize, &'d Type>,
    /// the names in scope: for each source name, the new names of the
    /// variables that have it, innermost last; and the source names bound
    /// so far, in order, so that a scope can be left by undoing its
    /// bindings
    vars: Scoped,
    /// Does the program have modules?
    modular: bool,
    /// with modules: the names in scope of constructors and fields, each
    /// with the name it has in the declarations
    made: Scoped,
    /// what the names of the declarations of the open modules begin with
    open: Vec<String>,
    /// the words with declared types, by the number of their module: source
    /// name and new name
    forward: HashMap<usize, Vec<(String, String)>>,
    /// for a name and a variable that an import brought into scope under
    /// it: the number of the import
    origins: HashMap<String, HashMap<String, u32>>,
    /// the imports as they were written
    imports: &'d [String],
    /// what `Origins` is made of
    brought: RefCell<Origins>,
    /// the new names of the words bound to quotes (definitions)
    words: HashSet<String>,
    /// the names of the built-in words
    builtins: HashSet<String>,
    /// how many overloaded references there have been
    overloads: RefCell<Overloads>,
    overloaded: Cell<usize>,
}

impl<'d> Names<'d> {
    fn new(data: &'d Data) -> Names<'d> {
        Names {
            data,
            counts: HashMap::new(),
            prenamed: HashMap::new(),
            grouped: HashSet::new(),
            declared: HashMap::new(),
            vars: Scoped::default(),
            modular: false,
            made: Scoped::default(),
            open: Vec::new(),
            forward: HashMap::new(),
            origins: HashMap::new(),
            imports: &[],
            brought: RefCell::new(HashMap::new()),
            words: HashSet::new(),
            builtins: crate::builtins::typetable()
                .into_iter()
                .map(|(n, _)| n.to_string())
                .chain([crate::builtins::SIZE.to_string(), crate::builtins::ITER.to_string()])
                .collect(),
            overloads: RefCell::new(HashMap::new()),
            overloaded: Cell::new(0),
        }
    }

    /// The code that makes a value of a constructor from the values of its
    /// fields, which are on the stack in the order they were written in, the
    /// first on top.
    fn build(&mut self, build: &Build) -> Result<Node> {
        let error = |msg: String| Err(Error::Type(msg));
        let canon = self.ctor_name(&build.ctor);
        let ctor = match self.data.ctor(&canon) {
            Some(ctor) => ctor,
            None => return error(format!("#struct: {} is not a constructor", build.ctor)),
        };
        // (the fields have the names that the constructor's module gives)
        let prefix = &canon[..canon.len() - modules::last_part(&canon).len()];
        let mut declared = Vec::with_capacity(ctor.fields.len());
        for field in &ctor.fields {
            match &field.name {
                Some(name) => declared.push(&name[prefix.len()..]),
                None => {
                    return error(format!(
                        "#struct: {} has a field without a name, so its fields can only be \
                         given in order: {} ...",
                        build.ctor, build.ctor
                    ))
                }
            }
        }
        for (i, name) in build.fields.iter().enumerate() {
            if !declared.contains(&name.as_str()) {
                return error(format!("#struct: {} has no field {}", build.ctor, name));
            }
            if build.fields[..i].contains(name) {
                return error(format!("#struct: the field {} is given twice", name));
            }
        }
        if let Some(missing) = declared.iter().find(|name| !build.fields.iter().any(|f| f == *name)) {
            return error(format!("#struct: the field {} of {} is not given", missing, build.ctor));
        }
        // {given.. -> ctor declared..}
        let args: Vec<Word> =
            build.fields.iter().map(|name| Word { val: self.genvar(name), ty: None }).collect();
        let mut body = vec![Node::word(&canon)];
        for name in declared {
            let given = build.fields.iter().position(|n| n == name).expect("the field is given");
            body.push(Node::word(&args[given].val));
        }
        // (a line runs from its last item to its first)
        body.reverse();
        Ok(Node::scope(ScopeKind::Block, args, Some(chain(body))))
    }

    fn genvar(&mut self, index: &str) -> String {
        let count = self.counts.entry(index.to_string()).or_insert(0);
        let name = format!("{}:{}", index, count);
        *count += 1;
        name
    }

    fn get(&self, index: &str) -> Option<&String> {
        self.vars.get(index)
    }

    fn bind(&mut self, index: &str, name: String) {
        self.vars.bind(index, name, Tag::default());
    }

    /// Undoes every binding made since the trail was `mark` long.
    fn leave(&mut self, mark: usize) {
        self.vars.leave(mark);
    }

    /// With modules: what the name written means as a constructor or as a
    /// field that is a word, the innermost first.  Only the innermost
    /// constructor counts.
    fn made(&self, name: &str) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        let mut ctor = false;
        for canon in self.made.bound.get(name).into_iter().flatten().rev() {
            if found.contains(canon) {
                continue;
            }
            if self.data.ctor(canon).is_some() {
                if !ctor {
                    found.push(canon.clone());
                }
                ctor = true;
            } else if self.data.accessor(canon).is_some() {
                found.push(canon.clone());
            }
        }
        found
    }

    /// The name that the constructor written as `name` has in the
    /// declarations.  If there is none, a name that no constructor has.
    fn ctor_name(&self, name: &str) -> String {
        if !self.modular {
            return name.to_string();
        }
        let chain = self.made.bound.get(name).into_iter().flatten();
        match chain.rev().find(|canon| self.data.ctor(canon).is_some()) {
            Some(canon) => canon.clone(),
            None if self.data.ctor(name).is_some() => modules::missing(name),
            None => name.to_string(),
        }
    }

    /// Acts on a mark of `modules::flatten`.
    fn mark(&mut self, word: &str) -> Result<()> {
        let error = |msg: String| Err(Error::Type(msg));
        match modules::mark(word) {
            Some(Mark::Mod { k, canon }) => {
                self.vars.open();
                self.made.open();
                self.open.push(canon.to_string());
                // the words with declared types are in scope in the whole
                // module
                for (name, new) in self.forward.remove(&k).unwrap_or_default() {
                    self.bind(&name, new);
                }
            }
            Some(Mark::Decl(items)) => {
                let canon = self.open.last().cloned().unwrap_or_default();
                for (kind, exported, name) in items {
                    if kind != b't' {
                        let tag = Tag { exported, kind, ..Tag::default() };
                        self.made.bind(name, format!("{}{}", canon, name), tag);
                    }
                }
            }
            Some(Mark::End { k, bits }) => {
                let bits: HashMap<&str, &[u8]> =
                    bits.iter().map(|(name, bits)| (*name, bits.as_bytes())).collect();
                let words = &self.words;
                self.vars.close(
                    k,
                    &mut |name, n| match bits.get(name) {
                        Some(bits) => bits.get(n).or(bits.last()) == Some(&b'1'),
                        None => false,
                    },
                    &|new| !words.contains(new),
                );
                self.made.close(k, &mut |_, _| false, &|_| false);
                self.open.pop();
            }
            Some(Mark::Use { n, dst, exported, origin, only }) => {
                let names: Option<Vec<&str>> =
                    only.as_ref().map(|items| items.iter().map(|i| i.name).collect());
                let vars = self.vars.bring(n, dst, exported, origin, names.as_deref());
                for (key, new, tag) in &vars {
                    if tag.origin != 0 {
                        self.origins.entry(key.clone()).or_default().insert(new.clone(), tag.origin);
                    }
                }
                let made = self.made.bring(n, dst, exported, origin, names.as_deref());
                for (key, canon, tag) in &made {
                    if tag.kind != b'c' {
                        continue;
                    }
                    let here = self.made.here(key);
                    let other = here.iter().find(|(c, t)| t.kind == b'c' && *c != canon);
                    if let Some((_, other)) = other {
                        return error(crate::parser::clash("constructor", key, tag, *other, self.imports));
                    }
                }
                for item in only.iter().flatten() {
                    let prefix = format!("{}{}", item.name, SEP);
                    let has = |key: &String| {
                        let key = &key[dst.len()..];
                        key == item.name || key.starts_with(&prefix)
                    };
                    let found = item.found
                        || vars.iter().any(|(key, _, _)| has(key))
                        || made.iter().any(|(key, _, _)| has(key));
                    if !found {
                        let import = self.imports.get((origin as usize).wrapping_sub(1));
                        return error(format!(
                            "{}: the module exports nothing called {}",
                            import.map_or("#import", |i| i.as_str()),
                            item.name
                        ));
                    }
                }
            }
            Some(Mark::Export(items)) => {
                for item in items {
                    let var = self.vars.export(item.name);
                    let made = self.made.export(item.name);
                    if !(var || made || item.found) {
                        return error(format!("#export: nothing called {} is in scope", item.name));
                    }
                }
            }
            None => {}
        }
        Ok(())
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
            // the type declared for the word with `#type` is its signature
            let ty = match self.declared.get(&node_id(node)) {
                Some(ty) if i == 0 => Some((*ty).clone()),
                _ => a.ty.clone(),
            };
            args.push(Word { val: name, ty });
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
            // (a word with a declared type has its name already)
            if !self.prenamed.contains_key(&node_id(b)) {
                let name = self.genvar(&b.args[0].val);
                self.words.insert(name.clone());
                self.prenamed.insert(node_id(b), name);
            }
            self.grouped.insert(node_id(b));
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
    /// A `#match`: the arms that have been renamed, the next being the one
    /// under way.
    Match { arms: &'a [Arm], out: Vec<Arm> },
    /// Code with a declared type, which is being renamed.
    Typed(&'a Type),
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

/// Starts on the next arm of a `#match`, or ends it.
fn next_arm<'a>(
    arms: &'a [Arm],
    out: Vec<Arm>,
    names: &mut Names,
    frames: &mut Vec<Frame<'a>>,
) -> Result<Step<'a>> {
    match arms.get(out.len()) {
        Some(arm) => {
            frames.push(Frame::Match { arms, out });
            enter_scope(&arm.body, names.vars.trail.len(), names, frames)
        }
        None => Ok(Step::Return(Some(Node::Match(Match { arms: out })))),
    }
}

/// The words that a name could mean: the definitions in scope, from the
/// innermost out to the first variable that is not one, which hides the
/// rest; and if there is none, what the name means everywhere.
fn candidates(name: &str, names: &Names) -> Vec<String> {
    let mut cands: Vec<String> = Vec::new();
    let mut hidden = false;
    if let Some(chain) = names.vars.bound.get(name) {
        for n in chain.iter().rev() {
            if cands.contains(n) {
                continue;
            }
            if !names.words.contains(n) {
                hidden = true;
                break;
            }
            cands.push(n.clone());
        }
    }
    if hidden {
        return cands;
    }
    if names.modular {
        // what declarations make is found by the name it has here
        cands.extend(names.made(name));
        if names.builtins.contains(name) {
            cands.push(name.to_string());
        }
    } else if !cands.is_empty() {
        let global = names.builtins.contains(name)
            || names.data.ctor(name).is_some()
            || names.data.accessor(name).is_some();
        if global {
            cands.push(name.to_string());
        }
    }
    cands
}

/// The name that a reference to several words is given, with the
/// candidates noted for the type checker.
fn several(written: &str, cands: Vec<String>, names: &Names) -> String {
    let k = names.overloaded.get();
    names.overloaded.set(k + 1);
    let name = format!("{}!{}", written, k);
    if let Some(origins) = names.origins.get(written) {
        let from: Vec<u32> = cands.iter().map(|c| origins.get(c).copied().unwrap_or(0)).collect();
        if from.iter().any(|o| *o != 0) {
            names.brought.borrow_mut().insert(name.clone(), from);
        }
    }
    names.overloads.borrow_mut().insert(name.clone(), cands);
    name
}

fn rename(word: &Word, names: &Names) -> Node {
    if word.val == ENTRY {
        // the call of `main`: of the words called `main` that are in scope
        // where the program ends, the innermost first, among which the
        // type checker chooses; or of the one thing that the name means
        // there, if that is not a word
        let mut cands = candidates("main", names);
        if cands.is_empty() {
            cands.extend(names.get("main").cloned());
        }
        return match cands.is_empty() {
            false => Node::word(&format!("{} {}", ENTRY, cands.join(" "))),
            true => Node::Word(word.clone()),
        };
    }
    let mut cands = candidates(&word.val, names);
    if cands.len() >= 2 {
        let name = several(&word.val, cands, names);
        return Node::Word(Word { val: name, ty: word.ty.clone() });
    }
    let val = match (cands.pop(), names.get(&word.val)) {
        (Some(name), _) if names.modular => name,
        (_, Some(name)) => name.clone(),
        (_, None) if names.modular => {
            // not in scope here.  It is not to be found by this name later
            // either, where it is the name of what a module declares; a
            // field that only some constructors have is, for the message
            match names.made.get(&word.val) {
                Some(canon) => canon.clone(),
                None if names.data.ctor(&word.val).is_some() => modules::missing(&word.val),
                None if names.data.field_id(&word.val).is_some() => modules::missing(&word.val),
                None => word.val.clone(),
            }
        }
        (_, None) => word.val.clone(),
    };
    Node::Word(Word { val, ty: word.ty.clone() })
}

fn enter<'a>(node: &'a Node, names: &mut Names, frames: &mut Vec<Frame<'a>>) -> Result<Step<'a>> {
    Ok(match node {
        Node::Word(w) if names.modular && modules::is_mark(&w.val) => {
            names.mark(&w.val)?;
            Step::Return(None)
        }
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
        Node::Scope(s) => enter_scope(s, names.vars.trail.len(), names, frames)?,
        Node::Match(m) => next_arm(&m.arms, Vec::with_capacity(m.arms.len()), names, frames)?,
        Node::Build(b) => Step::Return(Some(names.build(b)?)),
        Node::Typed(t) => {
            frames.push(Frame::Typed(&t.ty));
            Step::Enter(Some(&t.node))
        }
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
                let before = names.vars.trail.len();
                let pair = match items.get(next + 1) {
                    Some(after) => islet(items[next], after),
                    None => None,
                };
                if let Some((quote, binder)) = pair {
                    if !names.grouped.contains(&node_id(binder)) {
                        names.enter_group(quote, binder);
                    }
                    let args = names.name_args(binder)?;
                    // inside the quote the word's name means that word,
                    // whatever else in its group has the same name
                    let inside = names.vars.trail.len();
                    let own = names.prenamed[&node_id(binder)].clone();
                    names.bind(&binder.args[0].val, own);
                    let binder = Some((binder, args, before));
                    frames.push(Frame::Seq { items, next: next + 2, out, binder });
                    return enter_scope(quote, inside, names, frames);
                }
                let item = items[next];
                next += 1;
                match item {
                    Node::Word(w) if names.modular && modules::is_mark(&w.val) => {
                        names.mark(&w.val)?
                    }
                    Node::Word(w) => out.push(rename(w, names)),
                    Node::Literal(_) => out.push(item.clone()),
                    Node::Scope(s) => {
                        frames.push(Frame::Seq { items, next, out, binder: None });
                        return enter_scope(s, before, names, frames);
                    }
                    Node::Sequence(_) | Node::Match(_) | Node::Build(_) | Node::Typed(_) => {
                        frames.push(Frame::Seq { items, next, out, binder: None });
                        return enter(item, names, frames);
                    }
                }
            }
            Ok(Step::Return(if out.is_empty() { None } else { Some(chain(out)) }))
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
        Frame::Typed(ty) => {
            Ok(Step::Return(Some(Node::typed(value.expect("code stays code"), ty.clone()))))
        }
        Frame::Match { arms, mut out } => {
            let body = match value {
                Some(Node::Scope(body)) => body,
                _ => unreachable!("an arm is a scope"),
            };
            let ctor = arms[out.len()].ctor.as_ref().map(|name| names.ctor_name(name));
            out.push(Arm { ctor, body });
            next_arm(arms, out, names, frames)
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

/// The definitions of words among the statements outside all brackets:
/// for each module (0 where there are none) and name, the binders, in
/// order.  (A statement that binds a name is a block which holds the
/// statements after it, so the program's own line is the code that runs
/// last at each level.)
fn definitions(node: &Node) -> HashMap<(usize, &str), Vec<&Scope>> {
    let mut found: HashMap<(usize, &str), Vec<&Scope>> = HashMap::new();
    // the modules that are open, and the one whose statements these are
    let mut open: Vec<usize> = Vec::new();
    let mut module = 0;
    let mut level = Some(node);
    while let Some(node) = level.take() {
        let items = flat(node);
        for (i, item) in items.iter().enumerate() {
            match item {
                Node::Word(w) if w.val.starts_with(":mod ") || w.val.starts_with(":end ") => {
                    match modules::mark(&w.val) {
                        Some(Mark::Mod { k, .. }) => {
                            open.push(module);
                            module = k;
                        }
                        Some(Mark::End { .. }) => module = open.pop().unwrap_or(0),
                        _ => {}
                    }
                }
                _ => {}
            }
            if let Some(after) = items.get(i + 1) {
                if let Some((_, binder)) = islet(item, after) {
                    found.entry((module, binder.args[0].val.as_str())).or_default().push(binder);
                }
            }
        }
        if let Some(Node::Scope(last)) = items.last() {
            if last.kind == ScopeKind::Block {
                level = last.body.as_deref();
            }
        }
    }
    found
}

/// Brings the words that have a type declared with `#type` into scope for
/// the whole program, or with modules for the whole of their module, when
/// it begins.  Each must be defined exactly once by a statement of its
/// module, by a definition that declares no type of its own.
///
/// (One declaration for each name, for now.  When words of one name and
/// different types can stand side by side, a name will be declared once for
/// each of them, and a definition will say which declaration is its own
/// with a signature.)
fn declare<'d>(node: &'d Node, words: &'d [WordDecl], names: &mut Names<'d>) -> Result<Vec<(String, Type)>> {
    let error = |msg: String| Err(Error::Type(msg));
    let mut forward = Vec::with_capacity(words.len());
    if words.is_empty() {
        return Ok(forward);
    }
    let mut seen = HashSet::new();
    for word in words {
        if !seen.insert((word.module, &word.name)) {
            return error(format!("The type of the word {} is declared twice", word.name));
        }
    }
    let defined = definitions(node);
    for word in words {
        let key = (word.module, word.name.as_str());
        let binder = match defined.get(&key).map(|binders| binders.as_slice()) {
            None | Some([]) => {
                return error(format!(
                    "The word {} has a declared type but no definition outside all brackets",
                    word.name
                ))
            }
            Some([binder]) => *binder,
            Some(_) => {
                return error(format!(
                    "The word {} has a declared type and is defined more than once",
                    word.name
                ))
            }
        };
        if binder.args[0].ty.is_some() {
            return error(format!(
                "The word {} has a type declared with #type; its definition cannot declare another",
                word.name
            ));
        }
        let name = names.genvar(&word.name);
        names.words.insert(name.clone());
        names.prenamed.insert(node_id(binder), name.clone());
        names.declared.insert(node_id(binder), &word.ty);
        if names.modular {
            names.forward.entry(word.module).or_default().push((word.name.clone(), name.clone()));
        } else {
            names.bind(&word.name, name.clone());
        }
        forward.push((name, word.ty.clone()));
    }
    Ok(forward)
}

/// What `alphavary` gives besides the code.
pub struct Renamed {
    /// the new names of the words with declared types, each with its type
    pub forward: Vec<(String, Type)>,
    /// the references that several words could be meant by
    pub overloads: Overloads,
    pub origins: Origins,
}

/// Renames the program `node`.  `words` are the types declared for words.
/// `modular`: the program has modules, and so marks in its code; `imports`
/// are its imports as they were written.
pub fn alphavary<'d>(
    node: &'d Node,
    data: &'d Data,
    words: &'d [WordDecl],
    modular: bool,
    imports: &'d [String],
) -> Result<(Option<Node>, Renamed)> {
    let mut names = Names::new(data);
    names.modular = modular;
    names.imports = imports;
    let forward = declare(node, words, &mut names)?;
    let renamed = vary(Some(node), &mut names)?;
    let overloads = names.overloads.into_inner();
    Ok((renamed, Renamed { forward, overloads, origins: names.brought.into_inner() }))
}
