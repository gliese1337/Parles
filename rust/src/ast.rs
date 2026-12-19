//! The syntax tree, and the flattened form the code generator works from.

use crate::types::Type;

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
    /// A number that only `u64` has, or one of that type (the type checker
    /// says which numbers are: `set_types`).
    Nat(u64),
    /// A number with a fraction, as the 64 bits of an `f64`.
    Float(u64),
    Str(String),
    /// A string with printf directives (see format.rs).  It is not a value
    /// but code: it takes one argument for each directive and leaves the
    /// formatted string.
    Fmt(String),
}

#[derive(Clone, Debug)]
pub struct Literal {
    pub val: Lit,
    /// the type declared for it (`5 : i64`), if one was
    pub ty: Option<Type>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    /// `[args -> body]`: a function value.
    Quote,
    /// `(args -> body)`: runs in place and may not reach below itself.
    Paren,
    /// `{args -> body}`: runs in place.
    Block,
    /// The value of a field in `#struct name {field : value}`: runs in
    /// place, may not reach below itself and leaves exactly one value.
    Value,
    /// `#(...)`: runs in place, may not reach below itself, and what it
    /// leaves is made into one value, a tuple.
    Tuple,
    /// `#[...]`: likewise, a vector; the values all have one type.
    Vector,
    /// `#{...}`: likewise, a map; the values are keys and what they stand
    /// for, by turns.
    Map,
}

impl ScopeKind {
    /// Is this the contents of a literal, `#(...)`, `#[...]` or `#{...}`?
    pub fn literal(self) -> bool {
        matches!(self, ScopeKind::Tuple | ScopeKind::Vector | ScopeKind::Map)
    }

    /// The brackets of a literal, as messages show them.
    pub fn brackets(self) -> &'static str {
        match self {
            ScopeKind::Quote => "[ ]",
            ScopeKind::Paren => "( )",
            ScopeKind::Block | ScopeKind::Value => "{ }",
            ScopeKind::Tuple => "#( )",
            ScopeKind::Vector => "#[ ]",
            ScopeKind::Map => "#{ }",
        }
    }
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

/// One arm of a `#match`: the constructor it is for, or `None` for `#else`,
/// and the code, a scope that runs in place.  The scope's arguments are the
/// fields of the value (or, for `#else`, the value itself).
#[derive(Clone, Debug)]
pub struct Arm {
    pub ctor: Option<String>,
    pub body: Scope,
}

/// `#match {ctor [code] | ... | #else [code]}`: takes a value of a declared
/// type off the stack and runs the arm for its constructor.
#[derive(Clone, Debug)]
pub struct Match {
    pub arms: Vec<Arm>,
}

/// The end of `#struct ctor {field : value ...}`: the values are on the
/// stack, that of the field written first on top, and are made into a value
/// of the constructor.  Only the parser's output has this; `alphavary`
/// replaces it with a scope that calls the constructor.
#[derive(Clone, Debug)]
pub struct Build {
    pub ctor: String,
    pub fields: Vec<String>,
}

/// Code with a type declared for it, `code : type`, where the code is not a
/// single word or literal (those keep the type themselves).
#[derive(Clone, Debug)]
pub struct Typed {
    pub node: Box<Node>,
    pub ty: Type,
}

#[derive(Clone, Debug)]
pub enum Node {
    Word(Word),
    Literal(Literal),
    Scope(Scope),
    Sequence(Sequence),
    Match(Match),
    Build(Build),
    Typed(Typed),
}

/// A field of a constructor: `name : type`, or just a type.
#[derive(Clone, Debug)]
pub struct Field {
    pub name: Option<String>,
    pub ty: Type,
}

/// A constructor of a declared type.
#[derive(Clone, Debug)]
pub struct Variant {
    pub name: String,
    pub fields: Vec<Field>,
}

/// `#type name {...}` or `#type (name 'a ...) {...}`.
#[derive(Clone, Debug)]
pub struct TypeDecl {
    pub name: String,
    /// the type parameters, each with its apostrophe
    pub params: Vec<String>,
    pub variants: Vec<Variant>,
}

/// `#type name : (A ... -> B ...)`: the type of a word that is defined
/// somewhere in the program's own line, before or after the declaration.
#[derive(Clone, Debug)]
pub struct WordDecl {
    pub name: String,
    pub ty: Type,
    /// the number of the module that the declaration is a statement of
    /// (see modules.rs); 0 in a program without modules
    pub module: usize,
}

/// A parsed program: its declarations and its code.
#[derive(Debug)]
pub struct Program {
    pub types: Vec<TypeDecl>,
    pub words: Vec<WordDecl>,
    pub code: Option<Node>,
    /// Does the program have modules?  Then its code has the marks of
    /// `modules::flatten` in it.
    pub modular: bool,
    /// The imports as they were written, by their numbers (the first is 1).
    pub imports: Vec<String>,
}

// The parser puts three kinds of word of its own into a program (see
// `parser::Mode`).  A colon cannot occur in a source word, so none of them
// can be written.

/// The first thing a program runs: the stack is empty.
pub const START: &str = ":^";

/// What follows each statement outside all brackets: the stack must be as
/// empty as it was at the start.  The names that the statement binds come
/// after it, each with a space before it.
pub const TOP: &str = ":;";

/// The last thing a program runs: the call of `main`, if there is a word of
/// that name with the type of one.  `alphavary` adds the name that `main`
/// has there, after a space.
pub const ENTRY: &str = ":main";

/// The two words that the call of `main` is made of besides `main`: one
/// pushes the number of arguments and the arguments, and ends the
/// initialisation of the program; the other ends the program with the
/// number that `main` left.
pub const ARGS: &str = ":args";
pub const EXIT: &str = ":exit";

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

    pub fn typed(node: Node, ty: Type) -> Node {
        Node::Typed(Typed { node: Box::new(node), ty })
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
    let mut out = Vec::new();
    let mut work = vec![node];
    while let Some(node) = work.pop() {
        match node {
            Node::Sequence(s) if s.kind == SeqKind::Seq => {
                work.push(&s.right);
                work.push(&s.left);
            }
            _ => out.push(node),
        }
    }
    out
}

// ---------------------------------------------------------------- deep trees
//
// A program of n statements is a tree n levels deep: each `;` nests what
// follows it, and each `\name` nests the rest of its scope in a block.
// Brackets nest as deep as they are written.  The compiler therefore never
// recurses along a tree, in either direction: each pass keeps the nodes it
// is inside of in a list of its own.  The same goes for freeing a tree,
// which the compiler-generated drop code would do by recursion.

/// Does freeing this node take more than a fixed amount of recursion?
fn deep(node: &Node) -> bool {
    match node {
        Node::Sequence(_) => true,
        Node::Scope(s) => s.body.is_some(),
        Node::Match(_) | Node::Typed(_) => true,
        Node::Word(_) | Node::Literal(_) | Node::Build(_) => false,
    }
}

/// Moves a node out of its box, leaving `Node::nothing()` (which owns no
/// memory) in its place.
fn take(node: &mut Node) -> Node {
    std::mem::replace(node, Node::nothing())
}

fn detach(node: &mut Node, work: &mut Vec<Node>) {
    match node {
        Node::Sequence(s) => s.detach(work),
        Node::Scope(s) => s.detach(work),
        Node::Match(m) => {
            for arm in &mut m.arms {
                arm.body.detach(work);
            }
        }
        Node::Typed(t) => t.detach(work),
        Node::Word(_) | Node::Literal(_) | Node::Build(_) => {}
    }
}

/// Frees nodes without recursion: each node's deep children are moved to the
/// work list before the node itself is dropped.
fn dismantle(mut work: Vec<Node>) {
    while let Some(mut node) = work.pop() {
        detach(&mut node, &mut work);
    }
}

impl Sequence {
    fn detach(&mut self, work: &mut Vec<Node>) {
        for child in [&mut self.left, &mut self.right] {
            if deep(child) {
                work.push(take(child));
            }
        }
    }

    /// The parts of a sequence, by value.  (A type with a `Drop`
    /// implementation cannot be taken apart by pattern matching.)
    pub fn into_parts(mut self) -> (SeqKind, Node, Node) {
        (self.kind, take(&mut self.left), take(&mut self.right))
    }
}

impl Scope {
    fn detach(&mut self, work: &mut Vec<Node>) {
        if self.body.as_deref().map_or(false, deep) {
            work.extend(self.body.take().map(|b| *b));
        }
    }

    /// The parts of a scope, by value.
    pub fn into_parts(mut self) -> (ScopeKind, Vec<Word>, Option<Node>) {
        (self.kind, std::mem::take(&mut self.args), self.body.take().map(|b| *b))
    }
}

impl Typed {
    fn detach(&mut self, work: &mut Vec<Node>) {
        if deep(&self.node) {
            work.push(take(&mut self.node));
        }
    }

    /// The parts of typed code, by value.
    pub fn into_parts(mut self) -> (Node, Type) {
        (take(&mut self.node), std::mem::replace(&mut self.ty, Type::atom("")))
    }
}

impl Drop for Typed {
    fn drop(&mut self) {
        let mut work = Vec::new();
        self.detach(&mut work);
        dismantle(work);
    }
}

impl Drop for Sequence {
    fn drop(&mut self) {
        let mut work = Vec::new();
        self.detach(&mut work);
        dismantle(work);
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        let mut work = Vec::new();
        self.detach(&mut work);
        dismantle(work);
    }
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
    /// The start of a literal, `#(`, `#[` or `#{`: what is on the stack now
    /// is not part of it.
    Mark,
    /// The end of that literal: everything put on the stack since the mark
    /// is taken off and made into one value.
    Collect(ScopeKind),
    /// Take a value of a declared type off the stack and run the arm for
    /// its constructor.
    Match(Vec<FlatArm>),
}

/// An arm of a flattened `#match`.  Its code starts by taking the fields of
/// the value (for `#else`, the value) off the stack, where they are put
/// before it runs.
#[derive(Clone, Debug)]
pub struct FlatArm {
    /// the constructor, or `None` for `#else`
    pub ctor: Option<String>,
    pub body: Vec<Flat>,
}

/// What a function does with one of its variables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Usage {
    /// Nothing refers to it.
    Unused,
    /// Only the function's own code refers to it.
    Local,
    /// A function nested in this one refers to it.
    Captured,
}

/// A function: a quote, or the whole program.  Scopes that are not quotes
/// have been dissolved into the function that contains them.
#[derive(Clone, Debug)]
pub struct Func {
    /// Every variable bound in the function, outside its nested functions.
    pub vars: Vec<Word>,
    /// What becomes of each of them.
    pub usage: Vec<Usage>,
    /// The innermost of the functions around this one that it, or a
    /// function nested in it, uses a variable of: 0 is the whole program,
    /// 1 a quote directly in it, and so on.
    pub access: Option<usize>,
    pub body: Vec<Flat>,
}

/// Functions nest as deep as the quotes of the source, and the arms of
/// `#match` as deep as they are written, so they are freed from a work list
/// and not by recursion.  (Because of this the fields of a `Func` cannot be
/// moved out of it.)
impl Drop for Func {
    fn drop(&mut self) {
        if !self.body.iter().any(|flat| matches!(flat, Flat::Func(_) | Flat::Match(_))) {
            return;
        }
        let mut work = std::mem::take(&mut self.body);
        while let Some(flat) = work.pop() {
            match flat {
                Flat::Func(mut func) => work.append(&mut func.body),
                Flat::Match(arms) => {
                    for mut arm in arms {
                        work.append(&mut arm.body);
                    }
                }
                _ => {}
            }
        }
    }
}
