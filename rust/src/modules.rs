//! Modules: `#mod`, `#export`, `#import` and the names written `a::b`.
//!
//! A module is a matter of names and of nothing else.  The statements of
//! `#mod m { ... }` are statements of the program, in the place where they
//! are written; what differs is what the names they bind are called.  Inside
//! the braces a binding has its plain name.  After the closing brace an
//! exported binding is `m::name`, and the others have no name at all.  A
//! file that is imported is a module whose braces are the file.
//!
//! So the work is done in two places.
//!
//! **Here**, on tokens, before the parser (`flatten`).  The braces of the
//! modules are taken away, the files that are imported are read and put in
//! front of the program, each once and each before the files that import
//! it, and the module statements become *marks*: statements of one word that
//! begins with a colon, which no source word does.  Paths of modules
//! (`#import a::b`) are followed here too, since what modules a module
//! exports can be told from the tokens.
//!
//! ```text
//! :mod k canon            the statements of module number k begin; what it
//!                         declares has names that begin with `canon`
//! :decl t+name c-name ..  the types (t), constructors (c) and fields (f)
//!                         that the module declares, exported (+) or not (-)
//! :end k name bits ..     they end.  For each name that the module's own
//!                         statements bind and export: one bit for each
//!                         binding of it, in order, 1 if exported
//! :use n dst x origin * | = name ..
//!                         what module n exports comes into scope, each name
//!                         with `dst` in front of it; all of it (*) or what
//!                         is listed (=).  x: exported from here (+) or not
//!                         (-).  origin: the number of the import, 0 for the
//!                         names a module has after its own closing brace
//! :export key ..          the names listed are exported under their last
//!                         part
//! ```
//!
//! A program without any of the three words is not touched and has no
//! marks.
//!
//! **Where names are looked up**, with a table of names in scope that the
//! marks act on (`Scoped`): in the parser for the names of types, and in
//! `alphavary` for words and for the words that declarations make.  All
//! three tables work alike.  `:end` takes the names bound since `:mod` out
//! of scope and keeps the exported ones as the module's; `:use` binds what a
//! module kept.  A stage that finds a listed name puts a `!` after it in the
//! mark, so that the last stage can tell a name that nothing has.
//!
//! What a declaration in a module declares is given a name of its own for
//! the rest of the compiler, the path of the module and the name
//! (`geom::shape`); in the file that is compiled that is the plain name.

use crate::parser::{strip_comments, tokenize, Tok};
use crate::Error;
use std::collections::HashMap;

type Result<T> = std::result::Result<T, Error>;

fn syntax<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Syntax(msg.into()))
}

/// The words that are statements about modules.
pub const WORDS: [&str; 3] = ["#mod", "#export", "#import"];

/// What separates the parts of a qualified name.
pub const SEP: &str = "::";

/// Reads the file at a path; the error says why it cannot be read.
pub type Loader<'a> = dyn FnMut(&str) -> std::result::Result<String, String> + 'a;

/// The loader of a compiler that has no files.
pub fn no_files(_: &str) -> std::result::Result<String, String> {
    Err("no files".to_string())
}

/// The last part of a qualified name.
pub fn last_part(name: &str) -> &str {
    match name.rfind(SEP) {
        Some(i) => &name[i + 2..],
        None => name,
    }
}

/// A name that was looked for and is not in scope, as it is passed on: no
/// declaration has such a name, so it is not found later either.
pub fn missing(name: &str) -> String {
    format!("{}{}", name, SEP)
}

/// A name as it was written, whether or not it was found.
pub fn written(name: &str) -> &str {
    name.strip_suffix(SEP).unwrap_or(name)
}

// ------------------------------------------------------------------ tables

/// What is known of a name in scope besides what it means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tag {
    /// Does the module that is open export it?  (Of a word that the module
    /// binds itself this is not known until the module ends.)
    pub exported: bool,
    /// Was it brought into scope by a mark, and not bound where it is?
    pub alias: bool,
    /// The number of the import that first brought it into a module from
    /// another, 0 if none did.
    pub origin: u32,
    /// The number of the import that brought it into this scope.
    pub via: u32,
    /// `b't'` a type, `b'c'` a constructor, `b'f'` a field, 0 a variable.
    pub kind: u8,
}

/// The names in scope, by the name written.  Each name has the things it
/// means, the innermost last.  The names are bound in an order that is
/// remembered, so that a scope is left by undoing what was bound in it.
#[derive(Default)]
pub struct Scoped {
    pub bound: HashMap<String, Vec<String>>,
    pub trail: Vec<String>,
    /// for each binding on the trail
    pub tags: Vec<Tag>,
    /// where the trail stood when each open module began
    marks: Vec<usize>,
    /// what each closed module exports: name, meaning, tag
    kept: HashMap<usize, Vec<(String, String, Tag)>>,
    /// for the program's own scope and for each open module, what imports
    /// have brought into it: the module and the name
    seen: Vec<std::collections::HashSet<(usize, String)>>,
}

impl Scoped {
    pub fn bind(&mut self, key: &str, val: String, tag: Tag) {
        match self.bound.get_mut(key) {
            Some(vals) => vals.push(val),
            None => {
                self.bound.insert(key.to_string(), vec![val]);
            }
        }
        self.trail.push(key.to_string());
        self.tags.push(tag);
    }

    /// What the name means: the innermost binding of it.
    pub fn get(&self, key: &str) -> Option<&String> {
        self.bound.get(key)?.last()
    }

    /// Undoes every binding made since the trail was `mark` long.
    pub fn leave(&mut self, mark: usize) {
        while self.trail.len() > mark {
            let key = self.trail.pop().expect("the trail is longer than the mark");
            self.tags.pop();
            if let Some(vals) = self.bound.get_mut(&key) {
                vals.pop();
                if vals.is_empty() {
                    self.bound.remove(&key);
                }
            }
        }
    }

    /// A module begins.
    pub fn open(&mut self) {
        self.marks.push(self.trail.len());
        self.seen.resize_with(self.marks.len(), Default::default);
        self.seen.push(Default::default());
    }

    /// The bindings of `key` made in the module that is open, the first
    /// first: meaning and tag.
    pub fn here(&self, key: &str) -> Vec<(&String, Tag)> {
        let mark = self.marks.last().copied().unwrap_or(0);
        let count = self.trail[mark..].iter().filter(|k| *k == key).count();
        let vals = match self.bound.get(key) {
            Some(vals) => &vals[vals.len() - count..],
            None => return Vec::new(),
        };
        let tags = (mark..self.trail.len()).filter(|&i| self.trail[i] == key).map(|i| self.tags[i]);
        vals.iter().zip(tags).collect()
    }

    /// Module `k` ends: what was bound since it began goes out of scope,
    /// and what it exports is kept.  `own` says of the n-th binding of a
    /// name that the module's statements made whether it is exported; of
    /// the other bindings their tags say so.
    ///
    /// What a module exports under a name is what the name means where the
    /// module ends, as far as that is exported: `hides` says of a meaning
    /// whether it hides the ones before it, as a variable that is not a
    /// word hides the words of its name.  A binding of a name to what it
    /// means already, as when the same value is imported twice, hides
    /// nothing: the name is exported if either binding is.
    pub fn close(
        &mut self,
        k: usize,
        own: &mut dyn FnMut(&str, usize) -> bool,
        hides: &dyn Fn(&str) -> bool,
    ) {
        let mark = self.marks.pop().unwrap_or(0);
        self.seen.truncate(self.marks.len() + 1);
        let mut gone: Vec<(String, String, Tag)> = Vec::with_capacity(self.trail.len() - mark);
        while self.trail.len() > mark {
            let key = self.trail.pop().expect("the trail is longer than the mark");
            let tag = self.tags.pop().expect("a binding has a tag");
            let vals = self.bound.get_mut(&key).expect("a name on the trail is bound");
            let val = vals.pop().expect("a name on the trail is bound");
            if vals.is_empty() {
                self.bound.remove(&key);
            }
            gone.push((key, val, tag));
        }
        gone.reverse();
        let mut seen: HashMap<String, usize> = HashMap::new();
        let exported: Vec<bool> = gone
            .iter()
            .map(|(key, _, tag)| {
                if tag.alias || tag.kind != 0 {
                    return tag.exported;
                }
                let n = seen.entry(key.clone()).or_insert(0);
                *n += 1;
                own(key, *n - 1)
            })
            .collect();
        // from the innermost out: what is behind something that hides it
        // is not what the name means.  But a name that is bound again to
        // what it means already is not hidden by that: the bindings
        // straight before the one that hides, if they are of the same
        // thing, count with it, and it is exported if any of them is.
        // (`hidden` has what hides a name, until a binding of something
        // else is passed.)
        let mut hidden: HashMap<&str, Option<&str>> = HashMap::new();
        // Each thing that a name means is kept once, where it was bound
        // last, which is its place among the others when the module ends
        // (of two words that take the same, the one bound last is meant);
        // and it is kept as it was when it was last bound and exported.
        let mut places: HashMap<(&str, &str), usize> = HashMap::new();
        let mut found: Vec<(&String, &String, Option<Tag>)> = Vec::new();
        for ((key, val, tag), exported) in gone.iter().zip(exported).rev() {
            if let Some(hider) = hidden.get_mut(key.as_str()) {
                if *hider != Some(val.as_str()) {
                    *hider = None;
                    continue;
                }
            } else if hides(val) {
                hidden.insert(key, Some(val));
            }
            let place = *places.entry((key.as_str(), val.as_str())).or_insert_with(|| {
                found.push((key, val, None));
                found.len() - 1
            });
            if exported && found[place].2.is_none() {
                found[place].2 = Some(*tag);
            }
        }
        let mut kept: Vec<(String, String, Tag)> = found
            .into_iter()
            .filter_map(|(key, val, tag)| tag.map(|tag| (key.clone(), val.clone(), tag)))
            .collect();
        kept.reverse();
        self.kept.insert(k, kept);
    }

    /// What module `n` exports comes into scope with `dst` before each
    /// name: all of it, or the names whose first part is listed.  Returns
    /// what it brings: the new name, the meaning and the tag it has now.
    ///
    /// An import that is repeated has no effect: a name that an import of
    /// the same module has brought into this module already, under the
    /// same name, is not bound again, whatever was bound since, so what
    /// the names mean is what it was.  Only if this import is exported
    /// are the bindings of the first one exported from now on.
    pub fn bring(
        &mut self,
        n: usize,
        dst: &str,
        exported: bool,
        origin: u32,
        only: Option<&[&str]>,
    ) -> Vec<(String, String, Tag)> {
        let mut brought = Vec::new();
        let kept = match self.kept.get(&n) {
            Some(kept) => kept.clone(),
            None => return brought,
        };
        let depth = self.marks.len();
        self.seen.resize_with(depth + 1, Default::default);
        // what this import is the first to bring here
        let mut fresh: Vec<(String, String, Tag)> = Vec::new();
        for (key, val, tag) in kept {
            if let Some(names) = only {
                let first = key.split(SEP).next().unwrap_or(&key);
                if !names.contains(&first) {
                    continue;
                }
            }
            let key = format!("{}{}", dst, key);
            if self.seen[depth].contains(&(n, key.clone())) {
                // brought here before: nothing is bound.  (If this import
                // is exported, so is the thing from now on, as it was last
                // bound to the name in this module.)
                let mark = self.marks.last().copied().unwrap_or(0);
                let count = self.trail[mark..].iter().filter(|k| **k == key).count();
                let vals = self.bound.get(&key).map_or(&[][..], |vals| &vals[vals.len() - count..]);
                let places = (mark..self.trail.len()).filter(|&i| self.trail[i] == key);
                let place = places.zip(vals).filter(|(_, meaning)| **meaning == val).map(|(i, _)| i).last();
                if let Some(place) = place {
                    self.tags[place].exported |= exported;
                    brought.push((key.clone(), val.clone(), self.tags[place]));
                }
                continue;
            }
            let tag = Tag {
                exported,
                alias: true,
                origin: if tag.origin != 0 { tag.origin } else { origin },
                via: origin,
                kind: tag.kind,
            };
            fresh.push((key, val, tag));
        }
        for (key, val, tag) in fresh {
            self.seen[depth].insert((n, key.clone()));
            self.bind(&key, val.clone(), tag);
            brought.push((key, val, tag));
        }
        brought
    }

    /// Exports what `key` means here under the last part of the name.  Was
    /// there anything?
    pub fn export(&mut self, key: &str) -> bool {
        let vals = match self.bound.get(key) {
            Some(vals) => vals.clone(),
            None => return false,
        };
        // the tags of the bindings of the name, the outermost first
        let tags: Vec<Tag> =
            (0..self.trail.len()).filter(|&i| self.trail[i] == key).map(|i| self.tags[i]).collect();
        for (val, tag) in vals.into_iter().zip(tags) {
            self.bind(last_part(key), val, Tag { exported: true, alias: true, ..tag });
        }
        true
    }
}

// ------------------------------------------------------------------- marks

/// A mark, taken apart.
#[derive(Debug, PartialEq)]
pub enum Mark<'a> {
    Mod { k: usize, canon: &'a str },
    /// kind, exported, name
    Decl(Vec<(u8, bool, &'a str)>),
    /// name, bits
    End { k: usize, bits: Vec<(&'a str, &'a str)> },
    Use { n: usize, dst: &'a str, exported: bool, origin: u32, only: Option<Vec<Item<'a>>> },
    Export(Vec<Item<'a>>),
}

/// A name listed in a mark, and whether some stage has found it.
#[derive(Debug, PartialEq, Clone)]
pub struct Item<'a> {
    pub name: &'a str,
    pub found: bool,
}

fn item(text: &str) -> Item<'_> {
    match text.strip_suffix('!') {
        Some(name) => Item { name, found: true },
        None => Item { name: text, found: false },
    }
}

/// Is the word one of the marks that `flatten` makes?
pub fn is_mark(word: &str) -> bool {
    [":mod ", ":decl", ":end ", ":use ", ":export "].iter().any(|m| word.starts_with(m))
}

/// Takes a mark apart.
pub fn mark(word: &str) -> Option<Mark<'_>> {
    let mut parts = word.split(' ');
    let number = |text: Option<&str>| text.and_then(|t| t.parse::<usize>().ok());
    // (an empty prefix is written as a dot)
    fn prefix(text: &str) -> &str {
        if text == "." {
            ""
        } else {
            text
        }
    }
    Some(match parts.next()? {
        ":mod" => Mark::Mod { k: number(parts.next())?, canon: prefix(parts.next()?) },
        ":decl" => Mark::Decl(
            parts
                .map(|p| {
                    let bytes = p.as_bytes();
                    (bytes[0], bytes[1] == b'+', &p[2..])
                })
                .collect(),
        ),
        ":end" => {
            let k = number(parts.next())?;
            let rest: Vec<&str> = parts.collect();
            Mark::End { k, bits: rest.chunks(2).map(|c| (c[0], c[1])).collect() }
        }
        ":use" => {
            let n = number(parts.next())?;
            let dst = prefix(parts.next()?);
            let exported = parts.next()? == "+";
            let origin = number(parts.next())? as u32;
            let only = match parts.next()? {
                "*" => None,
                _ => Some(parts.map(item).collect()),
            };
            Mark::Use { n, dst, exported, origin, only }
        }
        ":export" => Mark::Export(parts.map(item).collect()),
        _ => return None,
    })
}

/// The mark with a `!` after each of its listed names that `found` says
/// has been found.
pub fn note(word: &str, found: &[bool]) -> String {
    let listed = match mark(word) {
        Some(Mark::Use { only: Some(items), .. }) | Some(Mark::Export(items)) => items.len(),
        _ => return word.to_string(),
    };
    let parts: Vec<&str> = word.split(' ').collect();
    let first = parts.len() - listed;
    let mut out: Vec<String> = parts[..first].iter().map(|p| p.to_string()).collect();
    for (part, found) in parts[first..].iter().zip(found) {
        out.push(if *found && !part.ends_with('!') { format!("{}!", part) } else { part.to_string() });
    }
    out.join(" ")
}

// ------------------------------------------------------------------- paths

/// The directory part of a path, with its separator.
fn directory(path: &str) -> &str {
    match path.rfind(['/', '\\']) {
        Some(i) => &path[..i + 1],
        None => "",
    }
}

/// `target` as seen from the file `from`, with `.` and `..` worked out.
/// This is what a file is known by: two imports mean the same file if they
/// come to the same path.
pub fn file_path(from: &str, target: &str) -> String {
    let joined = if target.starts_with('/') {
        target.to_string()
    } else {
        format!("{}{}", directory(from), target)
    };
    let joined = joined.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "." => {}
            ".." if parts.last().is_some_and(|p| !p.is_empty() && *p != "..") => {
                parts.pop();
            }
            "" if !parts.is_empty() => {}
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The name of a file without its directory and without `.par`.
fn stem(path: &str) -> &str {
    let name = &path[directory(path).len()..];
    name.strip_suffix(".par").unwrap_or(name)
}

// --------------------------------------------------------------- flattening

/// A module that can be named: the module, and the names that can be had
/// from it if it was imported in part.
#[derive(Clone, Debug, PartialEq)]
struct Target {
    node: usize,
    only: Option<Vec<String>>,
}

/// A module that is being read.
struct Open {
    node: usize,
    name: String,
    exported: bool,
    canon: String,
    /// how many module names were in scope when it began
    mark: usize,
    /// where in the output its `:decl` mark is
    decl_at: usize,
    decls: Vec<String>,
    /// the names its statements bind, in order, and for each binding
    /// whether it is exported
    binds: Vec<(String, Vec<bool>)>,
    slots: HashMap<String, usize>,
    /// the words it declares types for
    declared: Vec<String>,
}

impl Open {
    fn new(node: usize, name: &str, exported: bool, canon: String, mark: usize, decl_at: usize) -> Open {
        Open {
            node,
            name: name.to_string(),
            exported,
            canon,
            mark,
            decl_at,
            decls: Vec::new(),
            binds: Vec::new(),
            slots: HashMap::new(),
            declared: Vec::new(),
        }
    }

    fn binds(&mut self, name: &str, exported: bool) {
        let slot = match self.slots.get(name) {
            Some(slot) => *slot,
            None => {
                self.slots.insert(name.to_string(), self.binds.len());
                self.binds.push((name.to_string(), Vec::new()));
                self.binds.len() - 1
            }
        };
        self.binds[slot].1.push(exported);
    }
}

/// A file that is being read: the one compiled, or one that is imported.
struct Frame {
    toks: Vec<Tok>,
    pos: usize,
    out: Vec<Tok>,
    path: String,
    /// the modules that are open, the file itself first
    open: Vec<Open>,
    /// the modules that can be named, as `Scoped` has names: by name, the
    /// innermost last; with whether the module that was open exports it and
    /// the number of that module
    mods: HashMap<String, Vec<(Target, bool, usize)>>,
    trail: Vec<String>,
}

/// What `flatten` gives: the tokens of the whole program, and each import
/// as it was written, by its number (the first is 1).
pub struct Flat {
    pub(crate) toks: Vec<Tok>,
    pub imports: Vec<String>,
}

struct Flattener<'l, 'f> {
    loader: &'l mut Loader<'f>,
    frames: Vec<Frame>,
    /// for each module, the modules it exports, by name
    nodes: Vec<Vec<(String, Target)>>,
    /// the files by path: the number of the module, once it has been read
    files: HashMap<String, Option<usize>>,
    /// the files that are done, each before those that import it
    hoisted: Vec<Tok>,
    imports: Vec<String>,
    /// the prefixes that the modules give what they declare
    canons: HashMap<String, usize>,
}

fn word(text: String) -> Tok {
    Tok::Word(text)
}

/// Is the token one of the module words?
fn module_word(tok: &Tok) -> Option<&str> {
    match tok {
        Tok::Word(w) => WORDS.iter().find(|m| *m == w).copied(),
        _ => None,
    }
}

/// Does a program have statements about modules?
pub(crate) fn has_modules(toks: &[Tok]) -> bool {
    toks.iter().any(|t| module_word(t).is_some())
}

fn opens(tok: &Tok) -> bool {
    matches!(
        tok,
        Tok::OpenQuote | Tok::OpenParen | Tok::OpenBlock | Tok::OpenTuple | Tok::OpenVector | Tok::OpenMap
    )
}

fn closes(tok: &Tok) -> bool {
    matches!(tok, Tok::CloseQuote | Tok::CloseParen | Tok::CloseBlock)
}

fn shown(tok: Option<&Tok>) -> String {
    match tok {
        Some(tok) => tok.to_string(),
        None => "EOF".to_string(),
    }
}

/// Does a statement end here?
fn ends(tok: Option<&Tok>) -> bool {
    matches!(tok, None | Some(Tok::Seq | Tok::CloseBlock))
}

impl Frame {
    fn new(toks: Vec<Tok>, path: String) -> Frame {
        Frame { toks, pos: 0, out: Vec::new(), path, open: Vec::new(), mods: HashMap::new(), trail: Vec::new() }
    }

    fn peek(&self, ahead: usize) -> Option<&Tok> {
        self.toks.get(self.pos + ahead)
    }

    /// Puts a mark in the output, as a statement.
    fn emit(&mut self, mark: String) {
        self.out.push(word(mark));
        self.out.push(Tok::Seq);
    }

    /// Ends the statement that the output ends with, if it has not ended.
    fn end_statement(&mut self) {
        if !matches!(self.out.last(), None | Some(Tok::Seq)) {
            self.out.push(Tok::Seq);
        }
    }

    /// A module begins: its `:mod` mark, and the place of its `:decl`.
    fn begin(&mut self, node: usize, name: &str, exported: bool, canon: String) {
        self.emit(format!(":mod {} {}", node, if canon.is_empty() { "." } else { &canon }));
        let decl_at = self.out.len();
        self.emit(":decl".to_string());
        self.open.push(Open::new(node, name, exported, canon, self.trail.len(), decl_at));
    }

    fn bind_module(&mut self, name: &str, target: Target, exported: bool) -> Result<()> {
        let scope = self.open.last().expect("a module is open").node;
        if let Some((old, _, at)) = self.mods.get(name).and_then(|m| m.last()) {
            if *at == scope && *old != target {
                return syntax(format!("Two modules are called {} in one scope", name));
            }
        }
        self.mods.entry(name.to_string()).or_default().push((target, exported, scope));
        self.trail.push(name.to_string());
        Ok(())
    }

    /// The module that is open ends: its marks, and the modules it exports.
    fn finish(&mut self) -> Result<(Open, Vec<(String, Target)>)> {
        let open = self.open.pop().expect("a module is open");
        let mut exports: Vec<(String, Target)> = Vec::new();
        while self.trail.len() > open.mark {
            let name = self.trail.pop().expect("the trail is longer than the mark");
            let (target, exported, _) =
                self.mods.get_mut(&name).and_then(|m| m.pop()).expect("a name on the trail is bound");
            if exported && !exports.iter().any(|(n, _)| *n == name) {
                exports.push((name, target));
            }
        }
        for name in &open.declared {
            if let Some(slot) = open.slots.get(name) {
                let flags = &open.binds[*slot].1;
                if flags.iter().any(|f| *f != flags[0]) {
                    return syntax(format!(
                        "The word {} has a declared type: either all that is called {} in its \
                         module is exported, or none of it",
                        name, name
                    ));
                }
            }
        }
        let mut decl = String::from(":decl");
        for d in &open.decls {
            decl.push(' ');
            decl.push_str(d);
        }
        self.out[open.decl_at] = word(decl);
        let mut end = format!(":end {}", open.node);
        for (name, flags) in &open.binds {
            if flags.contains(&true) {
                end.push(' ');
                end.push_str(name);
                end.push(' ');
                end.extend(flags.iter().map(|f| if *f { '1' } else { '0' }));
            }
        }
        self.end_statement();
        self.emit(end);
        Ok((open, exports))
    }
}

/// The index after the bracket that opens at `toks[at]`, or the end of the
/// tokens.  (Brackets are counted here, whatever their kinds: the parser
/// tells the ones that do not match.)
fn group(toks: &[Tok], at: usize) -> usize {
    let mut depth = 0usize;
    let mut i = at;
    while i < toks.len() {
        if opens(&toks[i]) {
            depth += 1;
        } else if closes(&toks[i]) {
            depth = depth.saturating_sub(1);
        }
        i += 1;
        if depth == 0 {
            break;
        }
    }
    i
}

/// The index after a type written at `toks[at]`: a word or a bracket.
fn after_type(toks: &[Tok], at: usize) -> usize {
    match toks.get(at) {
        Some(Tok::OpenParen) => group(toks, at),
        Some(Tok::Word(_)) => at + 1,
        _ => at,
    }
}

/// What a `#type` at `toks[at]` declares, as items of a `:decl` mark, and
/// the index after the declaration.  A declaration that is not well formed
/// is left to the parser: nothing is told of it, or not all.
fn declaration(toks: &[Tok], at: usize, flag: char, open: &mut Open) -> usize {
    let (name, mut i) = match (toks.get(at + 1), toks.get(at + 2)) {
        (Some(Tok::Word(name)), _) => (name.clone(), at + 2),
        (Some(Tok::OpenParen), Some(Tok::Word(name))) => (name.clone(), group(toks, at + 1)),
        _ => return at + 1,
    };
    match toks.get(i) {
        Some(Tok::Type) => {
            // the type of a word
            open.declared.push(name);
            return after_type(toks, i + 1);
        }
        Some(Tok::OpenBlock) => i += 1,
        _ => return i,
    }
    let mut items: Vec<String> = vec![format!("t{}{}", flag, name)];
    // is the next word the name of a constructor?
    let mut first = true;
    let mut named = false;
    let mut variants = 0;
    // (brackets other than those of types are not part of a declaration;
    // they are counted, so that the end is found)
    let mut depth = 0usize;
    loop {
        let tok = match toks.get(i) {
            Some(tok) => tok,
            // (it has no end)
            None => return i,
        };
        if depth > 0 {
            if opens(tok) {
                depth += 1;
            } else if closes(tok) {
                depth -= 1;
            }
            i += 1;
            continue;
        }
        match tok {
            Tok::Word(w) if toks.get(i + 1) == Some(&Tok::Type) => {
                let item = format!("f{}{}", flag, w);
                if !items.contains(&item) {
                    items.push(item);
                }
                i = after_type(toks, i + 2);
            }
            Tok::Word(w) if first => {
                items.push(format!("c{}{}", flag, w));
                named = true;
                i += 1;
            }
            Tok::Pipe => {
                variants += 1;
                first = true;
                i += 1;
                continue;
            }
            Tok::CloseBlock => {
                i += 1;
                break;
            }
            Tok::OpenParen => i = group(toks, i),
            tok if opens(tok) => {
                depth = 1;
                i += 1;
            }
            _ => i += 1,
        }
        first = false;
    }
    if !named && variants == 0 {
        // fields alone: the constructor is called as the type is
        items.push(format!("c{}{}", flag, name));
    }
    open.decls.extend(items);
    i
}

enum Step {
    Go,
    /// A file is to be read first.
    Read(Frame),
    /// The file is done.
    Done,
}

impl Flattener<'_, '_> {
    fn frame(&mut self) -> &mut Frame {
        self.frames.last_mut().expect("a file is being read")
    }

    /// A prefix for what a module declares that no other module has.
    fn canon(&mut self, wanted: String) -> String {
        let count = self.canons.entry(wanted.clone()).or_insert(0);
        *count += 1;
        if *count == 1 {
            return wanted;
        }
        let other = format!("{}~{}{}", wanted.strip_suffix(SEP).unwrap_or(&wanted), count, SEP);
        self.canon(other)
    }

    fn node(&mut self) -> usize {
        self.nodes.push(Vec::new());
        self.nodes.len() - 1
    }

    /// The module that `name` is in `target`.
    fn inside(&self, target: &Target, name: &str) -> Option<Target> {
        if let Some(only) = &target.only {
            if !only.iter().any(|n| n == name) {
                return None;
            }
        }
        self.nodes[target.node].iter().find(|(n, _)| n == name).map(|(_, t)| t.clone())
    }

    /// The module that a path of names means where the file being read
    /// stands, if its first name is a module there.  `Err` has the name
    /// that is not a module of the one before it, and that one.
    fn path(&self, path: &str) -> Option<std::result::Result<Target, (String, String)>> {
        let frame = self.frames.last().expect("a file is being read");
        let mut parts = path.split(SEP);
        let first = parts.next().unwrap_or(path);
        let mut target = frame.mods.get(first)?.last()?.0.clone();
        let mut before = first.to_string();
        for part in parts {
            target = match self.inside(&target, part) {
                Some(target) => target,
                None => return Some(Err((part.to_string(), before))),
            };
            before = part.to_string();
        }
        Some(Ok(target))
    }

    /// Starts on a file that is imported.
    fn read(&mut self, path: &str, what: &str) -> Result<Frame> {
        let source = match (self.loader)(path) {
            Ok(source) => source,
            Err(_) => return syntax(format!("{}: the file {} cannot be read", what, path)),
        };
        self.files.insert(path.to_string(), None);
        let toks = crate::foreign::expand(strip_comments(tokenize(&source)), path)?;
        let mut frame = Frame::new(toks, path.to_string());
        let node = self.node();
        let canon = self.canon(format!("{}{}", stem(path), SEP));
        frame.begin(node, "", false, canon);
        Ok(frame)
    }

    /// `#import target [{name ...}] [as name]`, at the token after
    /// `#import`.
    fn import(&mut self, start: usize, exported: bool) -> Result<Step> {
        let frame = self.frames.last().expect("a file is being read");
        let mut at = start;
        let tok = |at: usize| frame.toks.get(at);
        let (shown_target, is_file) = match tok(at) {
            Some(Tok::Word(w)) if !w.starts_with('#') => (w.clone(), false),
            Some(Tok::Str(s)) => (format!("\"{}\"", s), true),
            other => {
                return syntax(format!(
                    "#import: expected the name of a module, or of a file as a string, saw '{}'",
                    shown(other)
                ))
            }
        };
        let what = format!("#import {}", shown_target);
        let target_text = match tok(at) {
            Some(Tok::Word(w)) | Some(Tok::Str(w)) => w.clone(),
            _ => unreachable!(),
        };
        at += 1;
        let mut only: Option<Vec<String>> = None;
        if tok(at) == Some(&Tok::OpenBlock) {
            let mut names = Vec::new();
            at += 1;
            loop {
                match tok(at) {
                    Some(Tok::Word(w)) if !w.contains(SEP) => names.push(w.clone()),
                    Some(Tok::CloseBlock) => break,
                    other => {
                        return syntax(format!(
                            "{}: expected a name to import or '}}', saw '{}'",
                            what,
                            shown(other)
                        ))
                    }
                }
                at += 1;
            }
            at += 1;
            only = Some(names);
        }
        let mut alias: Option<String> = None;
        if tok(at) == Some(&Tok::Word("as".to_string())) {
            match tok(at + 1) {
                Some(Tok::Word(w)) if !w.contains(SEP) && !w.starts_with('#') => alias = Some(w.clone()),
                other => {
                    return syntax(format!(
                        "{}: expected a name for the module after 'as', saw '{}'",
                        what,
                        shown(other)
                    ))
                }
            }
            at += 2;
        }
        if !ends(tok(at)) {
            return syntax(format!("{}: expected ';', saw '{}'", what, shown(tok(at))));
        }
        // the module that is meant
        let resolved = if is_file { None } else { self.path(&target_text) };
        let target = match resolved {
            Some(Ok(target)) => target,
            Some(Err((part, before))) => {
                return syntax(format!("{}: the module {} exports no module {}", what, before, part))
            }
            None => {
                let mut parts = target_text.split(SEP);
                let file = match is_file {
                    true => target_text.clone(),
                    false => format!("{}.par", parts.next().unwrap_or(&target_text)),
                };
                let path = file_path(&frame.path, &file);
                let node = match self.files.get(&path) {
                    Some(Some(node)) => *node,
                    Some(None) => {
                        let mut chain: Vec<&str> = self
                            .frames
                            .iter()
                            .map(|f| f.path.as_str())
                            .skip_while(|p| *p != path)
                            .collect();
                        chain.push(&path);
                        return syntax(format!("{}: the files import each other: {}", what, chain.join(" -> ")));
                    }
                    None => {
                        let what = match is_file {
                            true => what,
                            false => format!("{}: there is no module {} in scope", what, file.strip_suffix(".par").unwrap_or(&file)),
                        };
                        return Ok(Step::Read(self.read(&path, &what)?));
                    }
                };
                let mut target = Target { node, only: None };
                let mut before = stem(&path).to_string();
                if !is_file {
                    for part in parts {
                        target = match self.inside(&target, part) {
                            Some(target) => target,
                            None => {
                                return syntax(format!(
                                    "{}: the module {} exports no module {}",
                                    what, before, part
                                ))
                            }
                        };
                        before = part.to_string();
                    }
                }
                target
            }
        };
        // what of it is wanted
        let mut found: Vec<bool> = Vec::new();
        if let Some(names) = &only {
            for name in names {
                if target.only.as_ref().is_some_and(|had| !had.contains(name)) {
                    return syntax(format!("{}: {} was not imported there", what, name));
                }
                found.push(self.inside(&target, name).is_some());
            }
        }
        let wanted = only.or_else(|| target.only.clone());
        self.imports.push(what.clone());
        let origin = self.imports.len();
        let mut text = format!(
            ":use {} {} {} {} {}",
            target.node,
            match &alias {
                Some(name) => format!("{}{}", name, SEP),
                None => ".".to_string(),
            },
            if exported { '+' } else { '-' },
            origin,
            if wanted.is_some() { '=' } else { '*' },
        );
        for (i, name) in wanted.iter().flatten().enumerate() {
            text.push(' ');
            text.push_str(name);
            if found.get(i) == Some(&true) {
                text.push('!');
            }
        }
        // the modules that can be named from now on
        let mut bring: Vec<(String, Target)> = Vec::new();
        match &alias {
            Some(name) => bring.push((name.clone(), Target { node: target.node, only: wanted.clone() })),
            None => {
                for (name, inner) in &self.nodes[target.node] {
                    if wanted.as_ref().map_or(true, |w| w.contains(name)) {
                        bring.push((name.clone(), inner.clone()));
                    }
                }
            }
        }
        let frame = self.frame();
        for (name, target) in bring {
            frame.bind_module(&name, target, exported)?;
        }
        frame.emit(text);
        frame.pos = at;
        Ok(Step::Go)
    }

    /// `#export name ...`, at the first name.
    fn export_list(&mut self, start: usize) -> Result<Step> {
        let mut at = start;
        let mut text = String::from(":export");
        let mut modules: Vec<(String, Target)> = Vec::new();
        loop {
            let frame = self.frames.last().expect("a file is being read");
            let name = match frame.toks.get(at) {
                Some(Tok::Word(w)) if !w.starts_with('#') => w.clone(),
                other if ends(other) && at > start => break,
                other => {
                    return syntax(format!(
                        "#export is followed by a statement, or by the names to export: saw '{}'",
                        shown(other)
                    ))
                }
            };
            text.push(' ');
            text.push_str(&name);
            if let Some(Ok(target)) = self.path(&name) {
                text.push('!');
                modules.push((name, target));
            }
            at += 1;
        }
        let frame = self.frame();
        frame.emit(text);
        for (name, target) in modules {
            // the module is exported under the last part of its name
            let last = last_part(&name).to_string();
            let mut text = format!(":use {} {}{} + 0 {}", target.node, last, SEP, if target.only.is_some() { '=' } else { '*' });
            for name in target.only.iter().flatten() {
                text.push(' ');
                text.push_str(name);
                text.push('!');
            }
            frame.emit(text);
            frame.bind_module(&last, target, true)?;
        }
        frame.pos = at;
        Ok(Step::Go)
    }

    /// A statement of code: copied, with what it binds and declares noted.
    fn statement(&mut self, exported: bool) -> Result<Step> {
        let frame = self.frames.last_mut().expect("a file is being read");
        let inner = frame.open.len() > 1;
        let flag = if exported { '+' } else { '-' };
        let mut depth = 0usize;
        let mut at = frame.pos;
        // is this where a declaration could stand?
        let mut fresh = true;
        loop {
            let tok = match frame.toks.get(at) {
                Some(tok) => tok,
                None => break,
            };
            if let Some(w) = module_word(tok) {
                return syntax(format!(
                    "{} must begin a statement of its own, outside all brackets",
                    w
                ));
            }
            match tok {
                Tok::Word(w) if w == "#type" && depth == 0 && fresh => {
                    let open = frame.open.last_mut().expect("a module is open");
                    let next = declaration(&frame.toks, at, flag, open);
                    frame.out.extend(frame.toks[at..next].iter().cloned());
                    at = next;
                    continue;
                }
                Tok::Seq if depth == 0 => {
                    frame.out.push(Tok::Seq);
                    at += 1;
                    break;
                }
                Tok::CloseBlock if depth == 0 && inner => break,
                Tok::Lambda | Tok::Bind if depth == 0 => {
                    if let Some(Tok::Word(name)) = frame.toks.get(at + 1) {
                        frame.open.last_mut().expect("a module is open").binds(name, exported);
                    }
                }
                tok if opens(tok) => depth += 1,
                tok if closes(tok) => depth = depth.saturating_sub(1),
                _ => {}
            }
            fresh = false;
            frame.out.push(frame.toks[at].clone());
            at += 1;
        }
        frame.pos = at;
        Ok(Step::Go)
    }

    /// Deals with the statement that the file being read is at.
    fn step(&mut self) -> Result<Step> {
        let frame = self.frames.last_mut().expect("a file is being read");
        let mut exported = false;
        if frame.peek(0) == Some(&Tok::Word("#export".to_string())) {
            exported = true;
            match frame.peek(1) {
                Some(Tok::Word(w)) if w == "#mod" || w == "#import" || w == "#type" => {}
                Some(Tok::Lambda | Tok::Bind) => {}
                _ => {
                    let start = frame.pos + 1;
                    return self.export_list(start);
                }
            }
        }
        let at = frame.pos + exported as usize;
        match frame.toks.get(at) {
            None => {
                if frame.open.len() > 1 {
                    let name = &frame.open.last().expect("a module is open").name;
                    return syntax(format!("Expected '}}' to end the module {}, saw 'EOF'", name));
                }
                Ok(Step::Done)
            }
            Some(Tok::CloseBlock) if frame.open.len() > 1 && !exported => {
                let (open, exports) = frame.finish()?;
                frame.pos += 1;
                if !ends(frame.peek(0)) {
                    return syntax(format!(
                        "Expected ';' after the module {}, saw '{}'",
                        open.name,
                        shown(frame.peek(0))
                    ));
                }
                frame.emit(format!(
                    ":use {} {}{} {} 0 *",
                    open.node,
                    open.name,
                    SEP,
                    if open.exported { '+' } else { '-' }
                ));
                frame.bind_module(&open.name, Target { node: open.node, only: None }, open.exported)?;
                self.nodes[open.node] = exports;
                Ok(Step::Go)
            }
            Some(Tok::Seq) if !exported => {
                frame.out.push(Tok::Seq);
                frame.pos += 1;
                Ok(Step::Go)
            }
            Some(Tok::Word(w)) if w == "#mod" => {
                let name = match frame.toks.get(at + 1) {
                    Some(Tok::Word(w)) if !w.contains(SEP) && !w.starts_with('#') => w.clone(),
                    other => {
                        return syntax(format!(
                            "Expected the name of a module after #mod, saw '{}'",
                            shown(other)
                        ))
                    }
                };
                if frame.toks.get(at + 2) != Some(&Tok::OpenBlock) {
                    return syntax(format!(
                        "Expected '{{' after #mod {}, saw '{}'",
                        name,
                        shown(frame.toks.get(at + 2))
                    ));
                }
                let outer = frame.open.last().expect("a module is open").canon.clone();
                frame.pos = at + 3;
                let node = self.node();
                let canon = self.canon(format!("{}{}{}", outer, name, SEP));
                self.frame().begin(node, &name, exported, canon);
                Ok(Step::Go)
            }
            Some(Tok::Word(w)) if w == "#import" => self.import(at + 1, exported),
            Some(_) => {
                frame.pos = at;
                self.statement(exported)
            }
        }
    }
}

/// Makes one program without modules of a program with modules: see the
/// top of this file.  `path` is the file that `toks` are the tokens of,
/// empty if it is not a file.
pub(crate) fn flatten(toks: Vec<Tok>, path: &str, loader: &mut Loader) -> Result<Flat> {
    let mut flattener = Flattener {
        loader,
        frames: Vec::new(),
        nodes: Vec::new(),
        files: HashMap::new(),
        hoisted: Vec::new(),
        imports: Vec::new(),
        canons: HashMap::new(),
    };
    let path = file_path("", path);
    if !path.is_empty() {
        flattener.files.insert(path.clone(), None);
    }
    let mut root = Frame::new(toks, path);
    let node = flattener.node();
    root.begin(node, "", false, String::new());
    flattener.frames.push(root);
    loop {
        match flattener.step()? {
            Step::Go => {}
            Step::Read(frame) => flattener.frames.push(frame),
            Step::Done => {
                let mut frame = flattener.frames.pop().expect("a file is being read");
                if flattener.frames.is_empty() {
                    // the file that is compiled: it stays open to the end
                    let open = frame.open.pop().expect("the file is open");
                    let mut decl = String::from(":decl");
                    for d in &open.decls {
                        decl.push(' ');
                        decl.push_str(d);
                    }
                    frame.out[open.decl_at] = word(decl);
                    let mut toks = flattener.hoisted;
                    toks.append(&mut frame.out);
                    return Ok(Flat { toks, imports: flattener.imports });
                }
                let (open, exports) = frame.finish()?;
                flattener.nodes[open.node] = exports;
                flattener.files.insert(frame.path.clone(), Some(open.node));
                flattener.hoisted.append(&mut frame.out);
            }
        }
    }
}
