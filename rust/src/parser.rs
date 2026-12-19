//! Tokenizer and parser.
//!
//! Nothing here recurses, so the depth of the source costs memory on the
//! heap and none on the call stack.  There are two kinds of depth:
//!
//!   * a program of n statements parses to a tree n levels deep (each `;`
//!     and each `\name` nests the code that follows it).  The statements of
//!     a scope are collected in a list (`Pending`) and the tree is built from
//!     the far end when the scope closes;
//!   * brackets, the values of `\name` bindings and the right-hand sides of
//!     `|` nest lines inside lines.  The lines that are waiting for an inner
//!     one to end are kept in a list (`Suspended`), and so are the function
//!     types that are waiting for one written inside them (`FuncFrame`).
//!
//! The words that begin with `#` and are syntax (`#type`, `#struct`,
//! `#match`, `#else`) are read here too, by the same means: an arm of a
//! `#match` and the value of a field of a `#struct` are lines like any other.
//! So are the contents of the literals `#(...)`, `#[...]` and `#{...}`, which
//! are scopes of three kinds of their own.

use crate::ast::{
    Arm, Build, Field, Lit, Literal, Match, Node, Program, Scope, ScopeKind, SeqKind, TypeDecl,
    Variant, Word, WordDecl, ENTRY, START, TOP,
};
use crate::data::{builtin_app, BUILTIN_TYPES, RESERVED};
use crate::modules::{self, Loader, Mark, Scoped, Tag, SEP};
use crate::format::{self, Piece};
use crate::types::{article, FuncType, Kind, StackType, Type, VarSet, FLOATS, NUMBERS};
use crate::Error;
use std::fmt;

type Result<T> = std::result::Result<T, Error>;

fn syntax<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Syntax(msg.into()))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    ArgArrow,
    Number(i64),
    /// A number that is not just an integer of 64 signed bits: one that is
    /// larger, one with a fraction, one with the name of its type after it
    /// (`42u8`, `1.5f32`).  The last is the word as it was written.
    Literal(Lit, Option<&'static str>, String),
    Word(String),
    Str(String),
    OpenQuote,
    CloseQuote,
    OpenParen,
    CloseParen,
    OpenBlock,
    CloseBlock,
    /// `#(`, `#[` and `#{`: the start of a tuple, a vector and a map.  Each
    /// ends at the plain closing bracket of its kind.
    OpenTuple,
    OpenVector,
    OpenMap,
    Seq,
    Pipe,
    Method,
    Lambda,
    Bind,
    Type,
    /// `#;`: the node that follows is a comment.  Removed, with that node,
    /// before parsing (see `strip_comments`).
    Comment,
    Eof,
    /// Something that is wrong with the token at this point.  It is reported
    /// when the parser gets here, and not at all if the token is commented
    /// out.
    Bad(String),
    /// A string that the end of the source cuts short.
    Unclosed,
}

impl fmt::Display for Tok {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Tok::ArgArrow => write!(f, "->"),
            Tok::Number(n) => write!(f, "{}", n),
            Tok::Literal(_, _, text) => write!(f, "{}", text),
            Tok::Word(w) => write!(f, "{}", w),
            Tok::Str(s) => write!(f, "{}", s),
            Tok::OpenQuote => write!(f, "["),
            Tok::CloseQuote => write!(f, "]"),
            Tok::OpenParen => write!(f, "("),
            Tok::CloseParen => write!(f, ")"),
            Tok::OpenBlock => write!(f, "{{"),
            Tok::CloseBlock => write!(f, "}}"),
            Tok::OpenTuple => write!(f, "#("),
            Tok::OpenVector => write!(f, "#["),
            Tok::OpenMap => write!(f, "#{{"),
            Tok::Seq => write!(f, ";"),
            Tok::Pipe => write!(f, "|"),
            Tok::Method => write!(f, "."),
            Tok::Lambda => write!(f, "\\"),
            Tok::Bind => write!(f, "!"),
            Tok::Type => write!(f, ":"),
            Tok::Comment => write!(f, "#;"),
            Tok::Eof => write!(f, "EOF"),
            Tok::Bad(m) => write!(f, "{}", m),
            Tok::Unclosed => write!(f, "Unclosed String"),
        }
    }
}

/// Digits, which may be separated by single underscores?
fn digits(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|b| b.is_ascii_digit() || b == b'_')
        && !text.starts_with('_')
        && !text.ends_with('_')
        && !text.contains("__")
}

/// A number: an optional sign, then digits, which may be separated by
/// single underscores; then, for a number with a fraction, a dot and digits,
/// or `e`, an optional sign and digits, or both (`1.5`, `1e9`, `2.5e-3`);
/// then, if its type is said, the name of a number type (`42u8`, `1.5f32`,
/// `1f64`).  `None` if the word is not a number at all.
fn number(wrd: &str) -> Option<Tok> {
    let (sign, rest) = match wrd.as_bytes().first() {
        Some(b'-') => ("-", &wrd[1..]),
        Some(b'+') => ("", &wrd[1..]),
        _ => ("", wrd),
    };
    if !rest.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) {
        return None;
    }
    // the name of a type at the end
    let suffix = NUMBERS.iter().copied().find(|ty| rest.ends_with(ty));
    let body = &rest[..rest.len() - suffix.map_or(0, str::len)];
    // the whole part, the fraction and the exponent
    let (mantissa, exponent) = match body.split_once('e') {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (body, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let power = exponent.map(|e| e.strip_prefix(['-', '+']).unwrap_or(e));
    if !digits(whole) || !fraction.map_or(true, digits) || !power.map_or(true, digits) {
        return None;
    }
    let plain = |text: &str| -> String { text.chars().filter(|c| *c != '_').collect() };
    let float = fraction.is_some() || exponent.is_some() || suffix.is_some_and(|ty| FLOATS.contains(&ty));
    if float {
        if suffix.is_some_and(|ty| !FLOATS.contains(&ty)) {
            return Some(Tok::Bad(format!("A number with a fraction cannot be {}: {}", article(suffix?), wrd)));
        }
        // (the nearest number that there is: one too large to be any is
        // infinite)
        let text = format!("{}{}", sign, plain(body));
        return Some(match text.parse::<f64>() {
            Ok(x) => Tok::Literal(Lit::Float(x.to_bits()), suffix, wrd.to_string()),
            Err(_) => Tok::Bad(format!("Not a number: {}", wrd)),
        });
    }
    let text = format!("{}{}", sign, plain(whole));
    Some(match (text.parse::<i64>(), text.parse::<u64>(), suffix) {
        (Ok(n), _, None) => Tok::Number(n),
        (Ok(n), _, _) => Tok::Literal(Lit::Num(n), suffix, wrd.to_string()),
        (_, Ok(n), _) => Tok::Literal(Lit::Nat(n), suffix, wrd.to_string()),
        _ => Tok::Bad(format!("Number out of range: {}", wrd)),
    })
}

fn checkword(wrd: &str) -> Tok {
    // `→` and `∀`, as whole words, are other ways to write `->` and `forall`
    if wrd == "->" || wrd == "→" {
        return Tok::ArgArrow;
    }
    if wrd == "∀" {
        return Tok::Word("forall".to_string());
    }
    number(wrd).unwrap_or_else(|| Tok::Word(wrd.to_string()))
}

/// The character an escape sequence in a string stands for.
fn escape(c: char) -> Option<char> {
    Some(match c {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        '0' => '\0',
        '\\' => '\\',
        '"' => '"',
        _ => return None,
    })
}

/// Can a dot and digits after the word make it a number with a fraction?
fn whole(wrd: &str) -> bool {
    digits(wrd.strip_prefix(['-', '+']).unwrap_or(wrd))
}

/// Can the character be part of a word?
fn in_word(c: char) -> bool {
    !matches!(
        c,
        '(' | ')' | '[' | ']' | '{' | '}' | ';' | '|' | '.' | '\\' | '!' | ':' | '"' | ' ' | '\t' | '\r' | '\n'
    )
}

pub(crate) fn tokenize(chars: &str) -> Vec<Tok> {
    let mut toks = Vec::new();
    let mut wrd = String::new();
    let mut strmode = false;
    // in a string: was the last character an unfinished backslash?
    let mut escaped = false;
    // in a string: the first thing found wrong with it
    let mut bad: Option<String> = None;
    let all: Vec<char> = chars.chars().collect();
    // a colon to pass over: the second of the two in `a::b`
    let mut joined = false;
    for (at, &c) in all.iter().enumerate() {
        if joined {
            joined = false;
            wrd.push(c);
            continue;
        }
        if strmode {
            if escaped {
                escaped = false;
                match escape(c) {
                    Some(e) => wrd.push(e),
                    None => {
                        bad.get_or_insert_with(|| format!("Unknown escape in a string: \\{}", c));
                    }
                }
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                let text = std::mem::take(&mut wrd);
                toks.push(match bad.take() {
                    Some(msg) => Tok::Bad(msg),
                    None => Tok::Str(text),
                });
                strmode = false;
            } else {
                wrd.push(c);
            }
            continue;
        }
        let stop = match c {
            // `#(`, `#[` and `#{` are one token each, like `#;`
            '(' | '[' | '{' if wrd == "#" => {
                wrd.clear();
                Some(match c {
                    '(' => Tok::OpenTuple,
                    '[' => Tok::OpenVector,
                    _ => Tok::OpenMap,
                })
            }
            '[' => Some(Tok::OpenQuote),
            ']' => Some(Tok::CloseQuote),
            '(' => Some(Tok::OpenParen),
            ')' => Some(Tok::CloseParen),
            '{' => Some(Tok::OpenBlock),
            '}' => Some(Tok::CloseBlock),
            // `#;` is one token; `#` is otherwise an ordinary character
            ';' if wrd == "#" => {
                wrd.clear();
                Some(Tok::Comment)
            }
            ';' => Some(Tok::Seq),
            '|' => Some(Tok::Pipe),
            // a dot between digits is part of a number, if what is before
            // it can be the start of one: `1.5`, but `v.at 0` and `5.neg`
            '.' if all.get(at + 1).is_some_and(|c| c.is_ascii_digit()) && whole(&wrd) => None,
            '.' => Some(Tok::Method),
            '\\' => Some(Tok::Lambda),
            // `λ` where a word would begin is another way to write `\`;
            // after the first character of a word it is part of the word
            '\u{3bb}' if wrd.is_empty() => Some(Tok::Lambda),
            '!' => Some(Tok::Bind),
            // two colons with a word on each side are part of one word,
            // `module::name`; any other colon declares a type
            ':' if !wrd.is_empty()
                && all.get(at + 1) == Some(&':')
                && all.get(at + 2).is_some_and(|&c| in_word(c)) =>
            {
                joined = true;
                None
            }
            ':' => Some(Tok::Type),
            _ => None,
        };
        if let Some(tok) = stop {
            if !wrd.is_empty() {
                toks.push(checkword(&wrd));
                wrd.clear();
            }
            toks.push(tok);
        } else if matches!(c, ' ' | '\t' | '\r' | '\n') {
            if !wrd.is_empty() {
                toks.push(checkword(&wrd));
                wrd.clear();
            }
        } else if c == '"' {
            // a string ends the word before it, like any other delimiter
            if !wrd.is_empty() {
                toks.push(checkword(&wrd));
                wrd.clear();
            }
            strmode = true;
        } else {
            wrd.push(c);
        }
    }
    if strmode {
        toks.push(Tok::Unclosed);
    } else if !wrd.is_empty() {
        toks.push(checkword(&wrd));
    }
    toks
}

// Comments
//
// `#;` comments out what follows it: a word, a number, a string, or a
// bracketed scope with everything in it, together with the type declared for
// it if there is one (`#; x : i64`); a whole `#type name {...}`, `#struct
// name {...}` or `#match {...}`; or an operator (`;`, `|`, `.`, `\`, `!`,
// `:`, `->`), alone.  What follows `#; #;` is whatever follows the comment
// made by the second `#;`, so that comments out two things.
//
// Only a closing bracket and the end of the source cannot be commented out.
//
// Commented-out code has to be made of tokens and its brackets have to
// match; nothing else about it is checked.

/// The index after the bracketed group that opens at `toks[open]`.
fn skip_group(toks: &[Tok], open: usize) -> std::result::Result<usize, String> {
    let mut closers = Vec::new();
    let mut i = open;
    loop {
        let closer = match toks.get(i) {
            Some(Tok::OpenQuote | Tok::OpenVector) => Some(Tok::CloseQuote),
            Some(Tok::OpenParen | Tok::OpenTuple) => Some(Tok::CloseParen),
            Some(Tok::OpenBlock | Tok::OpenMap) => Some(Tok::CloseBlock),
            _ => None,
        };
        match (closer, toks.get(i)) {
            (Some(closer), _) => closers.push(closer),
            (None, Some(tok @ (Tok::CloseQuote | Tok::CloseParen | Tok::CloseBlock))) => {
                let want = closers.pop().expect("a group is open");
                if *tok != want {
                    return Err(format!("Expected '{}', saw '{}' in a comment", want, tok));
                }
                if closers.is_empty() {
                    return Ok(i + 1);
                }
            }
            (None, Some(Tok::Unclosed)) => return Err("Unclosed String".to_string()),
            (None, Some(_)) => {}
            (None, None) => {
                return Err(format!(
                    "Expected '{}', saw 'EOF' in a comment",
                    closers.pop().expect("a group is open")
                ))
            }
        }
        i += 1;
    }
}

/// The index after what a `#;` before `toks[i]` comments out: the node there
/// and its type declaration, or the operator there.
fn skip_node(toks: &[Tok], i: usize) -> std::result::Result<usize, String> {
    let mut next = match toks.get(i) {
        // a declaration, a `#struct` or a `#match` goes as a whole
        Some(Tok::Word(w)) if w == "#type" || w == "#struct" => {
            let named = match toks.get(i + 1) {
                Some(Tok::Word(_)) => Some(i + 2),
                Some(Tok::OpenParen) if w == "#type" => Some(skip_group(toks, i + 1)?),
                _ => None,
            };
            match named {
                Some(j) if toks.get(j) == Some(&Tok::OpenBlock) => skip_group(toks, j)?,
                // `#type name : type`: the type goes too, below
                Some(j) if w == "#type" && toks.get(j) == Some(&Tok::Type) => j,
                _ => i + 1,
            }
        }
        Some(Tok::Word(w)) if w == "#match" && toks.get(i + 1) == Some(&Tok::OpenBlock) => {
            skip_group(toks, i + 1)?
        }
        // a module goes as a whole, and so does an import
        Some(Tok::Word(w)) if w == "#mod" => match (toks.get(i + 1), toks.get(i + 2)) {
            (Some(Tok::Word(_)), Some(Tok::OpenBlock)) => return skip_group(toks, i + 2),
            _ => return Ok(i + 1),
        },
        Some(Tok::Word(w)) if w == "#import" => {
            let mut next = match toks.get(i + 1) {
                Some(Tok::Word(_) | Tok::Str(_)) => i + 2,
                _ => return Ok(i + 1),
            };
            if toks.get(next) == Some(&Tok::OpenBlock) {
                next = skip_group(toks, next)?;
            }
            if toks.get(next) == Some(&Tok::Word("as".to_string())) && matches!(toks.get(next + 1), Some(Tok::Word(_))) {
                next += 2;
            }
            return Ok(next);
        }
        // `#export` goes with the module, the import or the declaration it
        // is written before; before anything else it goes alone, and what
        // it was written before stays, unexported
        Some(Tok::Word(w)) if w == "#export" => match toks.get(i + 1) {
            Some(Tok::Word(w)) if w == "#mod" || w == "#import" || w == "#type" => {
                return skip_node(toks, i + 1)
            }
            _ => return Ok(i + 1),
        },
        Some(Tok::Word(_) | Tok::Number(_) | Tok::Literal(..) | Tok::Str(_) | Tok::Bad(_)) => i + 1,
        // an operator goes alone: what it applied to stays
        Some(
            Tok::Seq | Tok::Pipe | Tok::Method | Tok::Lambda | Tok::Bind | Tok::Type | Tok::ArgArrow,
        ) => return Ok(i + 1),
        Some(
            Tok::OpenQuote
            | Tok::OpenParen
            | Tok::OpenBlock
            | Tok::OpenTuple
            | Tok::OpenVector
            | Tok::OpenMap,
        ) => skip_group(toks, i)?,
        Some(Tok::Unclosed) => return Err("Unclosed String".to_string()),
        Some(tok) => return Err(format!("Nothing to comment out: '#;' before '{}'", tok)),
        None => return Err("Nothing to comment out: '#;' before 'EOF'".to_string()),
    };
    if toks.get(next) == Some(&Tok::Type) {
        next = match toks.get(next + 1) {
            Some(Tok::Word(_)) => next + 2,
            Some(Tok::OpenParen) => skip_group(toks, next + 1)?,
            _ => return Err("Invalid type declaration in a comment".to_string()),
        };
    }
    Ok(next)
}

/// Removes the comments from a token list.  A comment that cannot be
/// delimited becomes a `Bad` token.
pub(crate) fn strip_comments(toks: Vec<Tok>) -> Vec<Tok> {
    if !toks.contains(&Tok::Comment) {
        return toks;
    }
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        if toks[i] != Tok::Comment {
            out.push(toks[i].clone());
            i += 1;
            continue;
        }
        // how many nodes or operators are still to be skipped
        let mut nodes = 1;
        i += 1;
        while nodes > 0 {
            if toks.get(i) == Some(&Tok::Comment) {
                nodes += 1;
                i += 1;
                continue;
            }
            match skip_node(&toks, i) {
                Ok(next) => {
                    i = next;
                    nodes -= 1;
                }
                Err(msg) => {
                    out.push(Tok::Bad(msg));
                    break;
                }
            }
        }
    }
    out
}

/// A string literal: a plain string if it has no directives, and otherwise a
/// format that takes arguments.
fn string(text: &str) -> Result<Node> {
    let pieces = format::parse(text).map_err(Error::Syntax)?;
    let val = match &pieces[..] {
        [] => Lit::Str(String::new()),
        [Piece::Text(plain)] => Lit::Str(plain.clone()),
        _ => Lit::Fmt(text.to_string()),
    };
    Ok(Node::Literal(Literal { val, ty: None }))
}

/// What a line turned out to be.
enum Line {
    /// Code, ended by a closing bracket, a stop token or the end of input.
    Code(Option<Node>),
    /// The argument list of a scope, ended by `->`.
    Args(Vec<Node>),
}

impl Line {
    fn code(self) -> Result<Option<Node>> {
        match self {
            Line::Code(node) => Ok(node),
            Line::Args(_) => syntax("Unexpected '->'"),
        }
    }
}

/// Builds the node for a line of items.  The items of a line apply right to
/// left, so the last one written runs first.
fn nodeify(line: Vec<Node>) -> Option<Node> {
    let mut items = line.into_iter();
    let mut acc = items.next()?;
    for item in items {
        acc = Node::seq(item, acc);
    }
    Some(acc)
}

/// The tokens that end a line, besides a closing bracket and the end of
/// input, which end every line.
#[derive(Clone, Copy)]
enum Stops {
    /// the code of a scope
    Nothing,
    /// the value of a `\name` binding
    Seq,
    /// the right-hand side of a `|`
    SeqOrPipe,
}

impl Stops {
    fn has(self, tok: &Tok) -> bool {
        match self {
            Stops::Nothing => false,
            Stops::Seq => *tok == Tok::Seq,
            Stops::SeqOrPipe => matches!(tok, Tok::Seq | Tok::Pipe),
        }
    }
}

/// A line that is being read.
struct LineState {
    /// the statements before the one being read
    pending: Vec<Pending>,
    stops: Stops,
    /// the items of the statement being read
    items: Vec<Node>,
    /// Is the line the value of a field of a `#struct`, or the value of a
    /// binding or the right-hand side of a `|` directly in one?  Such a line
    /// also ends at the name of the next field (a word followed by `:`).
    field: bool,
    /// how many of the pending statements were there when the last statement
    /// of the program's own line ended (see `Parser::statement_end`)
    since: usize,
}

impl LineState {
    fn new(stops: Stops) -> LineState {
        LineState { pending: Vec::new(), stops, items: Vec::new(), field: false, since: 0 }
    }

    /// A line inside `self` that is not in brackets of its own.
    fn inner(&self, stops: Stops) -> LineState {
        LineState { field: self.field, ..LineState::new(stops) }
    }

    /// The value of a field of a `#struct`.
    fn value() -> LineState {
        LineState { field: true, ..LineState::new(Stops::Nothing) }
    }

    /// What the line is, now that `tok` has ended it.
    fn end(self, tok: &Tok) -> Line {
        if *tok == Tok::ArgArrow {
            Line::Args(self.items)
        } else {
            Line::Code(finish(self.pending, nodeify(self.items)))
        }
    }
}

/// What a line is waiting for, while a line inside it is read.
enum Wait {
    /// The contents of a bracket: its argument list or, if `args` is set or
    /// it turns out to have none, its body.
    Scope { kind: ScopeKind, args: Option<Vec<Node>> },
    /// The value of the `\name` binding of `arg`.
    Lambda { arg: Word },
    /// The right-hand side of a `|`.
    Pipe,
    /// The contents of the quote of an arm of a `#match`, like those of a
    /// bracket.  `arms` are the arms before it and `ctor` is the constructor
    /// it is for (none for `#else`).
    Arm { arms: Vec<Arm>, ctor: Option<String>, args: Option<Vec<Node>> },
    /// The value of the field `field` of a `#struct` of `ctor`; `done` are
    /// the fields before it with their values.
    Field { ctor: String, done: Vec<(String, Node)>, field: String },
}

/// A line that is waiting for a line inside it to end.
struct Suspended {
    line: LineState,
    wait: Wait,
}

/// A function type that is being read: `(` [`forall` vars `.`] stack `->`
/// stack `)`.
struct FuncFrame {
    quantified: Option<VarSet>,
    /// the input stack, once the `->` has been passed
    input: Option<StackType>,
    /// the row variable of the stack being read
    row: String,
    /// its items so far, as written: the top one last
    items: Vec<Type>,
}

impl FuncFrame {
    /// Ends the stack being read.
    fn stack(&mut self) -> StackType {
        StackType::new(&self.row, std::mem::take(&mut self.items))
    }
}

/// The scope that a bracket turned out to hold.  `tok` is the token that
/// ended its last line.
fn scope(kind: ScopeKind, args: Vec<Node>, body: Line, tok: &Tok) -> Result<Node> {
    let (close, shown) = match kind {
        ScopeKind::Quote | ScopeKind::Vector => (Tok::CloseQuote, ']'),
        ScopeKind::Paren | ScopeKind::Tuple => (Tok::CloseParen, ')'),
        ScopeKind::Block | ScopeKind::Value | ScopeKind::Map => (Tok::CloseBlock, '}'),
    };
    if *tok != close {
        return syntax(format!("Expected '{}', saw '{}'", shown, tok));
    }
    let body = body.code()?;
    let mut words = Vec::with_capacity(args.len());
    for arg in args {
        match arg {
            Node::Word(w) if w.val.contains(SEP) => {
                return syntax(format!("{} is a name in a module and cannot be bound", w.val))
            }
            Node::Word(w) => words.push(w),
            _ => return syntax("Invalid argument list: arguments must be names"),
        }
    }
    Ok(Node::scope(kind, words, body))
}

/// `#struct ctor {field : value ...}` as code: the values, each in a scope
/// of its own, run from the last one written to the first, like the
/// arguments of a call, and are then made into a value of the constructor.
fn build(ctor: String, fields: Vec<(String, Node)>) -> Node {
    let (names, values): (Vec<String>, Vec<Node>) = fields.into_iter().unzip();
    let mut items = vec![Node::Build(Build { ctor, fields: names })];
    items.extend(values);
    nodeify(items).expect("there is at least the constructor")
}

/// A name that a declaration or a `#struct` gives to something.
fn plain_name(tok: Tok, what: &str) -> Result<String> {
    match tok {
        Tok::Word(w) if RESERVED.contains(&w.as_str()) => {
            syntax(format!("{} is a reserved word and cannot be {}", w, what))
        }
        Tok::Word(w) if is_value_var(&w) => {
            syntax(format!("{} is a type variable and cannot be {}", w, what))
        }
        Tok::Word(w) => Ok(w),
        tok => syntax(format!("Expected {}, saw '{}'", what, tok)),
    }
}

/// A name that a declaration gives to something of its own: it has no
/// module written before it.
fn own_name(tok: Tok, what: &str) -> Result<String> {
    match plain_name(tok, what)? {
        name if name.contains(SEP) => {
            syntax(format!("{} is a name in a module and cannot be {}", name, what))
        }
        name => Ok(name),
    }
}

/// Why a name cannot be brought into a module by an import: it would mean
/// two things there.
pub(crate) fn clash(what: &str, name: &str, tag: &Tag, other: Tag, imports: &[String]) -> String {
    let import = |number: u32| {
        let written = (number as usize).checked_sub(1).and_then(|i| imports.get(i));
        written.map_or("an import", |i| i.as_str())
    };
    match other.via {
        0 => format!(
            "{} brings in a {} called {}, and the module declares one itself: import it with 'as'",
            import(tag.via),
            what,
            name
        ),
        via => format!(
            "{} and {} both bring in a {} called {}: import one of them with 'as'",
            import(via),
            import(tag.via),
            what,
            name
        ),
    }
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    /// the type declarations read so far
    decls: Vec<TypeDecl>,
    /// the types declared for words so far
    words: Vec<WordDecl>,
    /// Is this a whole program (see `Mode`)?
    program: bool,
    /// Was the last statement of the program's own line the definition of
    /// a word (see `statement_end`)?
    defined: bool,
    /// In a program that has modules (see modules.rs): the names of types
    /// that are in scope, each with the name the type has for the rest of
    /// the compiler.
    types: Option<Scoped>,
    /// The modules that are open, the innermost last: the number of each
    /// and what the names of its declarations begin with.
    open: Vec<(usize, String)>,
    /// The imports as they were written, by their numbers.
    imports: Vec<String>,
}

/// What a `#type` declares.
enum Decl {
    Data(TypeDecl),
    Word(WordDecl),
}

/// What is being parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A program.  The statements outside all brackets may only bind names:
    /// each is followed by a mark (`ast::TOP`) at which the type checker
    /// sees to it that the stack is empty, and the last is followed by the
    /// call of `main` (`ast::ENTRY`).
    Program,
    /// Code that may take from the stack and leave things on it, like the
    /// contents of a bracket: nothing is added to it.
    Fragment,
}

impl Parser {
    fn next(&mut self) -> Result<Tok> {
        let tok = match self.toks.get(self.pos) {
            Some(t) => t.clone(),
            None => return Ok(Tok::Eof),
        };
        self.pos += 1;
        match tok {
            Tok::Bad(msg) => syntax(msg),
            Tok::Unclosed => syntax("Unclosed String"),
            tok => Ok(tok),
        }
    }

    // Type declarations
    //
    //   type  := name | func | app
    //   func  := '(' ['forall' var+ '.'] stack '->' stack ')'
    //   stack := rowvar type*
    //   app   := '(' name type* ')'
    //
    // `app` is a declared type with a type for each of its parameters.  It
    // starts like a function type, and is told from one when the bracket
    // closes with no `->` before it.
    //
    // A stack is written as it is stored (see types.rs): its row variable,
    // which is what lies under the rest, then its items from the bottom one
    // to the top one.  A name beginning with ' is a value type
    // variable; `any` is an anonymous one.  Both are left as atoms here and
    // given their meaning by the type checker, which knows their scope.

    /// The name that a type has for the rest of the compiler, given its
    /// name as written.  Without modules they are the same.
    fn type_name(&self, name: &str) -> String {
        let table = match &self.types {
            Some(table) => table,
            None => return name.to_string(),
        };
        let builtin = is_value_var(name)
            || name == "any"
            || BUILTIN_TYPES.contains(&name)
            || builtin_app(name).is_some();
        match table.get(name) {
            _ if builtin => name.to_string(),
            Some(canon) => canon.clone(),
            None => modules::missing(name),
        }
    }

    /// A type that is a single word.
    fn atom(&self, name: &str) -> Type {
        Type::atom(&self.type_name(name))
    }

    /// What the module being read calls the thing it declares as `name`.
    fn declared_name(&self, name: &str) -> String {
        match self.open.last() {
            Some((_, canon)) => format!("{}{}", canon, name),
            None => name.to_string(),
        }
    }

    /// Acts on a mark of `modules::flatten` as far as the names of types
    /// go.  Returns the mark, with what was found of its names noted.
    fn mark(&mut self, word: &str) -> Result<String> {
        let table = match &mut self.types {
            Some(table) => table,
            None => return Ok(word.to_string()),
        };
        let is_type = |tag: &Tag| tag.kind == b't';
        let mut found: Vec<bool> = Vec::new();
        match modules::mark(word) {
            Some(Mark::Mod { k, canon }) => {
                table.open();
                self.open.push((k, canon.to_string()));
            }
            Some(Mark::Decl(items)) => {
                let canon = self.open.last().map_or("", |(_, canon)| canon.as_str());
                for (kind, exported, name) in items {
                    if kind == b't' {
                        let tag = Tag { exported, kind, ..Tag::default() };
                        table.bind(name, format!("{}{}", canon, name), tag);
                    }
                }
            }
            Some(Mark::End { k, .. }) => {
                table.close(k, &mut |_, _| false, &|_| false);
                self.open.pop();
            }
            Some(Mark::Use { n, dst, exported, origin, only }) => {
                let names: Option<Vec<&str>> =
                    only.as_ref().map(|items| items.iter().map(|i| i.name).collect());
                // what the names meant in this module before
                let brought = table.bring(n, dst, exported, origin, names.as_deref());
                for (key, canon, tag) in &brought {
                    if !is_type(tag) {
                        continue;
                    }
                    let here = table.here(key);
                    if let Some((_, other)) = here.iter().find(|(c, _)| *c != canon) {
                        return Err(Error::Type(clash("type", key, tag, *other, &self.imports)));
                    }
                }
                if let Some(names) = &names {
                    for name in names {
                        let prefix = format!("{}{}", name, SEP);
                        found.push(brought.iter().any(|(key, _, _)| {
                            let key = &key[dst.len()..];
                            key == *name || key.starts_with(&prefix)
                        }));
                    }
                }
            }
            Some(Mark::Export(items)) => {
                for item in items {
                    found.push(table.export(item.name));
                }
            }
            None => {}
        }
        Ok(modules::note(word, &found))
    }

    /// The row variable that a stack starts with.
    fn parse_row(&mut self, first: Option<Tok>) -> Result<String> {
        let first = match first {
            Some(t) => t,
            None => self.next()?,
        };
        match first {
            Tok::Word(w) if !is_value_var(&w) => Ok(w),
            _ => syntax("Missing Row Variable"),
        }
    }

    /// The start of a function type, after its `(`: the quantifier, if there
    /// is one, and the row variable of the input stack.
    fn open_func(&mut self) -> Result<FuncFrame> {
        let mut first = Some(self.next()?);
        let mut quantified: Option<VarSet> = None;
        if first == Some(Tok::Word("forall".to_string())) {
            let mut vars = VarSet::new();
            let mut tok = self.next()?;
            while let Tok::Word(w) = tok {
                let kind = if is_value_var(&w) { Kind::Value } else { Kind::Row };
                vars.insert((kind, w.as_str().into()));
                tok = self.next()?;
            }
            if tok != Tok::Method || vars.is_empty() {
                return syntax("Invalid type declaration: expected 'forall <vars> .'");
            }
            quantified = Some(vars);
            first = None;
        }
        let row = self.parse_row(first)?;
        Ok(FuncFrame { quantified, input: None, row, items: Vec::new() })
    }

    /// A function type, after its `(`.  The function types that one written
    /// inside them is being read for wait in `outer`.
    fn parse_func(&mut self) -> Result<Type> {
        let mut outer: Vec<FuncFrame> = Vec::new();
        let mut func = self.open_func()?;
        loop {
            match self.next()? {
                Tok::Word(w) => func.items.push(self.atom(&w)),
                Tok::OpenParen => {
                    outer.push(func);
                    func = self.open_func()?;
                }
                // anything else ends the stack
                tok => {
                    let ty = match func.input.take() {
                        None if tok == Tok::CloseParen && func.quantified.is_none() => {
                            // no `->`: a declared type and its arguments
                            Type::app(&self.type_name(&func.row), std::mem::take(&mut func.items))
                        }
                        None => {
                            if tok != Tok::ArgArrow {
                                return syntax("Invalid type declaration: expected '->'");
                            }
                            func.input = Some(func.stack());
                            func.row = self.parse_row(None)?;
                            continue;
                        }
                        Some(input) => {
                            if tok != Tok::CloseParen {
                                return syntax("Invalid type declaration: expected ')'");
                            }
                            let ftype = FuncType { input, output: func.stack() };
                            match func.quantified.take() {
                                Some(vars) => Type::forall(vars, ftype),
                                None => Type::func(ftype),
                            }
                        }
                    };
                    func = match outer.pop() {
                        Some(func) => func,
                        None => return Ok(ty),
                    };
                    func.items.push(ty);
                }
            }
        }
    }

    fn parse_type(&mut self) -> Result<Type> {
        match self.next()? {
            Tok::Word(w) => Ok(self.atom(&w)),
            Tok::OpenParen => self.parse_func(),
            tok => syntax(format!("Invalid type declaration: {}", tok)),
        }
    }

    /// The name and declared type of a `\name` binding, and the first token
    /// of its value.
    fn parse_binder(&mut self) -> Result<(Word, Tok)> {
        let mut arg = match self.next()? {
            Tok::Word(w) if RESERVED.contains(&w.as_str()) => {
                return syntax(format!("{} is a reserved word and cannot be bound", w))
            }
            Tok::Word(w) if w.contains(SEP) => {
                return syntax(format!("{} is a name in a module and cannot be bound", w))
            }
            Tok::Word(w) => Word { val: w, ty: None },
            tok => return syntax(format!("Missing lambda argument: {}", tok)),
        };
        let mut tok = self.next()?;
        if tok == Tok::Type {
            arg.ty = Some(self.parse_type()?);
            tok = self.next()?;
        }
        Ok((arg, tok))
    }

    /// Is the next token a `:`?
    fn colon_next(&self) -> bool {
        self.toks.get(self.pos) == Some(&Tok::Type)
    }

    // Type declarations
    //
    //   decl    := '#type' head '{' variant ('|' variant)* '}'
    //            | '#type' name ':' functype
    //   head    := name | '(' name var* ')'
    //   variant := [name] field*
    //   field   := name ':' type | type
    //
    // The first word of a variant is the name of its constructor, unless a
    // `:` follows it: then it is the name of a field, and the constructor,
    // which must be the only one, has the name of the type.

    /// A declaration, after `#type`: of a type or, if a `:` follows the
    /// name, of the type of a word that is defined elsewhere.
    fn parse_decl(&mut self) -> Result<Decl> {
        let mut params = Vec::new();
        let name = match self.next()? {
            Tok::OpenParen => {
                let name = own_name(self.next()?, "the name of a type")?;
                loop {
                    match self.next()? {
                        Tok::Word(w) if is_value_var(&w) => params.push(w),
                        Tok::CloseParen => break,
                        tok => {
                            return syntax(format!(
                                "Invalid #type declaration: expected a type parameter \
                                 (written 'name) or ')', saw '{}'",
                                tok
                            ))
                        }
                    }
                }
                name
            }
            tok => {
                let name = own_name(tok, "the name of a type")?;
                if self.colon_next() {
                    self.pos += 1;
                    let ty = self.parse_type()?;
                    if !matches!(ty, Type::Func(_) | Type::Forall(_)) {
                        return syntax(format!(
                            "Invalid #type declaration: the type declared for the word {} must \
                             be a function type",
                            name
                        ));
                    }
                    let module = self.open.last().map_or(0, |(k, _)| *k);
                    return Ok(Decl::Word(WordDecl { name, ty, module }));
                }
                name
            }
        };
        match self.next()? {
            Tok::OpenBlock => {}
            tok => {
                return syntax(format!(
                    "Invalid #type declaration: expected '{{' after {}, saw '{}'",
                    name, tok
                ))
            }
        }
        let mut variants: Vec<Variant> = Vec::new();
        loop {
            let mut ctor: Option<String> = None;
            let mut fields: Vec<Field> = Vec::new();
            let mut empty = true;
            let end = loop {
                match self.next()? {
                    Tok::Word(w) if self.colon_next() => {
                        let field = own_name(Tok::Word(w), "the name of a field")?;
                        self.pos += 1;
                        let field = self.declared_name(&field);
                        fields.push(Field { name: Some(field), ty: self.parse_type()? });
                    }
                    Tok::Word(w) if empty => {
                        let name = own_name(Tok::Word(w), "the name of a constructor")?;
                        ctor = Some(self.declared_name(&name));
                    }
                    Tok::Word(w) => fields.push(Field { name: None, ty: self.atom(&w) }),
                    Tok::OpenParen => fields.push(Field { name: None, ty: self.parse_func()? }),
                    tok @ (Tok::Pipe | Tok::CloseBlock) => break tok,
                    tok => return syntax(format!("Invalid #type declaration: '{}'", tok)),
                }
                empty = false;
            };
            let last = end == Tok::CloseBlock;
            let ctor = match ctor {
                Some(ctor) => ctor,
                None if empty => {
                    return syntax(format!(
                        "Invalid #type declaration: a constructor of {} is missing",
                        name
                    ))
                }
                // fields alone: a struct, whose constructor is called as the
                // type is
                None if last && variants.is_empty() => self.declared_name(&name),
                None => {
                    return syntax(format!(
                        "Invalid #type declaration: each constructor of {} needs a name",
                        name
                    ))
                }
            };
            variants.push(Variant { name: ctor, fields });
            if last {
                let name = self.declared_name(&name);
                return Ok(Decl::Data(TypeDecl { name, params, variants }));
            }
        }
    }

    /// The start of an arm of a `#match`: the constructor (nothing for
    /// `#else`) and the opening bracket of the code.
    fn arm_header(&mut self, arms: &[Arm]) -> Result<Option<String>> {
        if arms.last().map_or(false, |arm| arm.ctor.is_none()) {
            return syntax("#else must be the last arm of a #match");
        }
        let ctor = match self.next()? {
            Tok::Word(w) if w == "#else" => None,
            Tok::CloseBlock if arms.is_empty() => return syntax("A #match needs at least one arm"),
            tok => Some(plain_name(tok, "the name of a constructor")?),
        };
        match self.next()? {
            Tok::OpenQuote => Ok(ctor),
            tok => syntax(format!("Expected '[' after {} in a #match, saw '{}'", shown(&ctor), tok)),
        }
    }

    /// The start of a field of a `#struct`, whose name is `tok`: the name,
    /// with the `:` after it passed.
    fn field_header(&mut self, tok: Tok) -> Result<String> {
        let field = plain_name(tok, "the name of a field")?;
        match self.next()? {
            Tok::Type => Ok(field),
            tok => syntax(format!("Expected ':' after the field {}, saw '{}'", field, tok)),
        }
    }

    /// Parses the whole source.
    ///
    /// `line` is the line being read and `outer` the lines around it, each
    /// waiting for the one inside it to end.  A line starts at the top of the
    /// program, after an opening bracket, after the `->` of an argument list,
    /// after the name of a `\name` binding and after a `|`.
    /// A statement of the program's own line, the one outside all brackets,
    /// has ended: the statements pending since the one before it are its
    /// parts.  It is followed by a mark that names what it binds, unless it
    /// is nothing at all or just the definition of a word, `\name [...]`,
    /// which leaves the stack as it was whatever the quote is (and after
    /// which a mark would keep the next definition from being in its group).
    ///
    /// The statements after a definition are in the block that binds the
    /// word, where the type checker starts afresh: so that it knows that
    /// the stack is empty there too, the first statement after a definition
    /// that is not one itself has the word that a program starts with
    /// before it.
    fn statement_end(&mut self, line: &mut LineState) {
        if !self.program {
            return;
        }
        let parts = &line.pending[line.since..];
        let definition = match parts {
            [Pending::Lambda { prefline: None, arg, value: Some(Node::Scope(quote)) }] => {
                quote.kind == ScopeKind::Quote
                    && matches!(arg.ty, None | Some(Type::Func(_)) | Some(Type::Forall(..)))
            }
            _ => false,
        };
        // (a mark of `modules::flatten` is taken out again: see alphavary)
        let nothing = parts.iter().all(|part| match part {
            Pending::Seq(None) => true,
            Pending::Seq(Some(Node::Word(w))) => self.types.is_some() && modules::is_mark(&w.val),
            _ => false,
        });
        if definition {
            self.defined = true;
        } else if !nothing {
            let mut mark = String::from(TOP);
            for part in parts {
                if let Pending::Lambda { arg, .. } = part {
                    mark.push(' ');
                    mark.push_str(&arg.val);
                }
            }
            line.pending.push(Pending::Seq(Some(Node::word(&mark))));
            if std::mem::take(&mut self.defined) {
                line.pending.insert(line.since, Pending::Seq(Some(Node::word(START))));
            }
        }
        line.since = line.pending.len();
    }

    fn parse_program(&mut self) -> Result<Option<Node>> {
        let mut outer: Vec<Suspended> = Vec::new();
        let mut line = LineState::new(Stops::Nothing);
        if self.program {
            // the stack that the program starts with is the empty one
            line.pending.push(Pending::Seq(Some(Node::word(START))));
            line.since = 1;
        }
        let mut tok = self.next()?;
        loop {
            // does the token end the line?
            let closes =
                matches!(tok, Tok::CloseQuote | Tok::CloseBlock | Tok::CloseParen | Tok::Eof);
            // (in the value of a field, the name of the next field ends it)
            let field = line.field && matches!(tok, Tok::Word(_)) && self.colon_next();
            if closes || field || line.stops.has(&tok) || tok == Tok::ArgArrow {
                // an argument list is the first thing in its scope
                if tok == Tok::ArgArrow && !line.pending.is_empty() {
                    return syntax("Unexpected '->'");
                }
                // back to the line that was waiting for this one
                let (ended, wait) = match outer.pop() {
                    Some(Suspended { line: waiting, wait }) => {
                        (std::mem::replace(&mut line, waiting), wait)
                    }
                    None => {
                        if self.program && tok == Tok::Eof {
                            // the last statement, and after it the call of
                            // `main`
                            let last = nodeify(std::mem::take(&mut line.items));
                            if last.is_some() {
                                line.pending.push(Pending::Seq(last));
                            }
                            self.statement_end(&mut line);
                            line.items.push(Node::word(ENTRY));
                        }
                        let program = line.end(&tok).code()?;
                        // the line ends at the end of input or at a closing
                        // bracket; here no bracket is open
                        if tok != Tok::Eof {
                            return syntax(format!("Unmatched '{}'", tok));
                        }
                        return Ok(program);
                    }
                };
                if !ended.pending.is_empty() && matches!(wait, Wait::Lambda { .. } | Wait::Pipe) {
                    // The line that ended bound variables of its own, as the
                    // value `\b f x` of `\a` does in `\a \b f x; ...`.  It
                    // is not in brackets, so what runs after it is in their
                    // scope as well: its statements become statements of
                    // this line, and the rest of this line follows them.  (A
                    // binding is the last thing read on such a line, and the
                    // token that ended its value ended the line.)
                    debug_assert!(ended.items.is_empty() && tok != Tok::ArgArrow);
                    let before = nodeify(std::mem::take(&mut line.items));
                    let count = ended.pending.len();
                    if line.pending.is_empty() {
                        // (so that a binding in a value in a value, and so
                        // on, is not moved once for each of them)
                        line.pending = ended.pending;
                    } else {
                        line.pending.extend(ended.pending);
                    }
                    match wait {
                        Wait::Lambda { arg } => {
                            // `arg` takes what is on top of the stack by then
                            line.pending.push(Pending::Lambda { prefline: before, arg, value: None });
                            if tok == Tok::Seq && !line.stops.has(&tok) {
                                if outer.is_empty() {
                                    self.statement_end(&mut line);
                                }
                                tok = self.next()?;
                            }
                        }
                        _ => line.pending.push(Pending::Pipe { left: before, count }),
                    }
                    // if this line is itself a value or the right-hand side
                    // of a `|`, the same token ends it
                    continue;
                }
                match (wait, ended.end(&tok)) {
                    (Wait::Scope { kind, args: None }, Line::Args(_)) if kind.literal() => {
                        return syntax(format!(
                            "Unexpected '->': {} is a literal and has no arguments",
                            kind.brackets()
                        ));
                    }
                    (Wait::Scope { kind, args: None }, Line::Args(args)) => {
                        // that was the argument list; the body is next
                        let wait = Wait::Scope { kind, args: Some(args) };
                        outer.push(Suspended { line, wait });
                        line = LineState::new(Stops::Nothing);
                    }
                    (Wait::Scope { kind, args }, body) => {
                        line.items.push(scope(kind, args.unwrap_or_default(), body, &tok)?);
                    }
                    (Wait::Lambda { arg }, value) => {
                        // the variable's scope is everything that executes
                        // after it: whatever was written to its left on this
                        // line, then the lines that follow the semicolon.
                        let value = Some(value.code()?.unwrap_or_else(Node::nothing));
                        let prefline = nodeify(std::mem::take(&mut line.items));
                        line.pending.push(Pending::Lambda { prefline, arg, value });
                        if tok != Tok::Seq || line.stops.has(&tok) {
                            // the token that ended the value is still to be
                            // dealt with by this line: if the line is a value
                            // or the right-hand side of a `|`, it ends there
                            // too, and the lines that follow the semicolon
                            // are read by the line of the scope
                            continue;
                        }
                        if outer.is_empty() {
                            self.statement_end(&mut line);
                        }
                    }
                    (Wait::Pipe, right) => {
                        line.items =
                            join(SeqKind::Pipe, std::mem::take(&mut line.items), right.code()?);
                        continue;
                    }
                    (Wait::Arm { arms, ctor, args: None }, Line::Args(args)) => {
                        let wait = Wait::Arm { arms, ctor, args: Some(args) };
                        outer.push(Suspended { line, wait });
                        line = LineState::new(Stops::Nothing);
                    }
                    (Wait::Arm { mut arms, ctor, args }, body) => {
                        // the arm is written as a quote and runs in place
                        let (args, body) =
                            match scope(ScopeKind::Quote, args.unwrap_or_default(), body, &tok)? {
                                Node::Scope(s) => {
                                    let (_, args, body) = s.into_parts();
                                    (args, body)
                                }
                                _ => unreachable!("a scope was built"),
                            };
                        let body = Scope { kind: ScopeKind::Block, args, body: body.map(Box::new) };
                        arms.push(Arm { ctor, body });
                        match self.next()? {
                            Tok::Pipe => {
                                let ctor = self.arm_header(&arms)?;
                                let wait = Wait::Arm { arms, ctor, args: None };
                                outer.push(Suspended { line, wait });
                                line = LineState::new(Stops::Nothing);
                            }
                            Tok::CloseBlock => line.items.push(Node::Match(Match { arms })),
                            tok => {
                                return syntax(format!(
                                    "Expected '|' or '}}' after an arm of a #match, saw '{}'",
                                    tok
                                ))
                            }
                        }
                    }
                    (Wait::Field { ctor, mut done, field }, value) => {
                        let value = match value.code()? {
                            Some(value) => value,
                            None => return syntax(format!("Missing value for the field {}", field)),
                        };
                        done.push((field, Node::scope(ScopeKind::Value, Vec::new(), Some(value))));
                        match tok {
                            Tok::CloseBlock => line.items.push(build(ctor, done)),
                            Tok::Word(_) => {
                                let field = self.field_header(tok)?;
                                outer.push(Suspended { line, wait: Wait::Field { ctor, done, field } });
                                line = LineState::value();
                            }
                            tok => return syntax(format!("Expected '}}', saw '{}'", tok)),
                        }
                    }
                }
                tok = self.next()?;
                continue;
            }
            match tok {
                Tok::Word(w) if w == "#type" => {
                    if !outer.is_empty() || !line.items.is_empty() {
                        return syntax(
                            "A #type declaration must be a statement of its own, outside all \
                             brackets",
                        );
                    }
                    match self.parse_decl()? {
                        Decl::Data(decl) => self.decls.push(decl),
                        Decl::Word(decl) => self.words.push(decl),
                    }
                }
                Tok::Word(w) if w == "#match" => {
                    match self.next()? {
                        Tok::OpenBlock => {}
                        tok => return syntax(format!("Expected '{{' after #match, saw '{}'", tok)),
                    }
                    let ctor = self.arm_header(&[])?;
                    let wait = Wait::Arm { arms: Vec::new(), ctor, args: None };
                    outer.push(Suspended { line, wait });
                    line = LineState::new(Stops::Nothing);
                }
                Tok::Word(w) if w == "#struct" => {
                    let ctor = plain_name(self.next()?, "the name of a constructor")?;
                    match self.next()? {
                        Tok::OpenBlock => {}
                        tok => {
                            return syntax(format!(
                                "Expected '{{' after #struct {}, saw '{}'",
                                ctor, tok
                            ))
                        }
                    }
                    match self.next()? {
                        Tok::CloseBlock => line.items.push(build(ctor, Vec::new())),
                        first => {
                            let field = self.field_header(first)?;
                            let wait = Wait::Field { ctor, done: Vec::new(), field };
                            outer.push(Suspended { line, wait });
                            line = LineState::value();
                        }
                    }
                }
                Tok::Word(w) if w == "#else" => {
                    return syntax("#else can only begin the last arm of a #match")
                }
                Tok::Word(w) if modules::is_mark(&w) => {
                    let noted = self.mark(&w)?;
                    line.items.push(Node::word(&noted));
                }
                Tok::Word(w) => line.items.push(Node::Word(Word { val: w, ty: None })),
                Tok::Number(n) => line
                    .items
                    .push(Node::Literal(Literal { val: Lit::Num(n), ty: None })),
                Tok::Literal(val, suffix, _) => {
                    line.items.push(Node::Literal(Literal { val, ty: suffix.map(Type::atom) }))
                }
                Tok::Str(s) => line.items.push(string(&s)?),
                Tok::OpenQuote
                | Tok::OpenParen
                | Tok::OpenBlock
                | Tok::OpenTuple
                | Tok::OpenVector
                | Tok::OpenMap => {
                    let kind = match tok {
                        Tok::OpenQuote => ScopeKind::Quote,
                        Tok::OpenParen => ScopeKind::Paren,
                        Tok::OpenTuple => ScopeKind::Tuple,
                        Tok::OpenVector => ScopeKind::Vector,
                        Tok::OpenMap => ScopeKind::Map,
                        _ => ScopeKind::Block,
                    };
                    let wait = Wait::Scope { kind, args: None };
                    outer.push(Suspended { line, wait });
                    line = LineState::new(Stops::Nothing);
                }
                Tok::Type => {
                    if line.items.is_empty() {
                        return syntax("Nothing to type");
                    }
                    let ty = self.parse_type()?;
                    match line.items.pop() {
                        Some(Node::Word(mut w)) => {
                            w.ty = Some(ty);
                            line.items.push(Node::Word(w));
                        }
                        Some(Node::Literal(mut l)) if l.ty.is_none() => {
                            l.ty = Some(ty);
                            line.items.push(Node::Literal(l));
                        }
                        Some(code) => line.items.push(Node::typed(code, ty)),
                        None => unreachable!("there is something to type"),
                    }
                }
                Tok::Lambda | Tok::Bind => {
                    // the bound value is the rest of this line
                    let (arg, first) = self.parse_binder()?;
                    let value = line.inner(Stops::Seq);
                    outer.push(Suspended { line, wait: Wait::Lambda { arg } });
                    line = value;
                    tok = first;
                    continue;
                }
                Tok::Seq => {
                    let statement = nodeify(std::mem::take(&mut line.items));
                    line.pending.push(Pending::Seq(statement));
                    line.stops = Stops::Nothing;
                    if outer.is_empty() {
                        self.statement_end(&mut line);
                    }
                }
                Tok::Pipe => {
                    let right = line.inner(Stops::SeqOrPipe);
                    outer.push(Suspended { line, wait: Wait::Pipe });
                    line = right;
                }
                Tok::Method => {
                    // the receiver is what is written just before the dot
                    let receiver = match line.items.pop() {
                        Some(node) => node,
                        None => return syntax("Missing method receiver"),
                    };
                    let name = match self.next()? {
                        Tok::Word(w) if RESERVED.contains(&w.as_str()) => {
                            return syntax(format!("{} is a reserved word and cannot be called", w))
                        }
                        Tok::Word(w) => w,
                        _ => return syntax("Missing method name"),
                    };
                    line.items.push(Node::sequence(SeqKind::Method, receiver, Node::word(&name)));
                }
                // the tokens that end a line were dealt with above; the
                // others never leave next() or strip_comments()
                Tok::ArgArrow
                | Tok::CloseQuote
                | Tok::CloseBlock
                | Tok::CloseParen
                | Tok::Eof
                | Tok::Comment
                | Tok::Bad(_)
                | Tok::Unclosed => unreachable!(),
            }
            tok = self.next()?;
        }
    }
}

/// A statement of a scope whose successors are still being read.
enum Pending {
    /// What was written before a `;`.
    Seq(Option<Node>),
    /// `prefline \arg value ;`  There is no `value` when it was a line with
    /// statements of its own, which are the statements before this one.
    Lambda { prefline: Option<Node>, arg: Word, value: Option<Node> },
    /// `left |`, where the right-hand side has statements of its own: they
    /// are the `count` statements before this one, and the right-hand side
    /// runs from the first of them to the end of the scope.
    Pipe { left: Option<Node>, count: usize },
}

/// Builds the code of a scope from its statements: `last`, preceded by the
/// pending ones.
fn finish(pending: Vec<Pending>, last: Option<Node>) -> Option<Node> {
    let after = |first: Option<Node>, rest: Option<Node>| match (first, rest) {
        (None, rest) => rest,
        (Some(first), Some(rest)) => Some(Node::seq(first, rest)),
        (first, None) => first,
    };
    let mut rest = last;
    // the pipes whose right-hand sides are being built, each with the number
    // of the statement its right-hand side starts at
    let mut pipes: Vec<(usize, Option<Node>)> = Vec::new();
    let mut number = pending.len();
    for statement in pending.into_iter().rev() {
        number -= 1;
        rest = match statement {
            Pending::Seq(left) => after(left, rest),
            Pending::Lambda { prefline, arg, value } => {
                let block = Node::scope(ScopeKind::Block, vec![arg], after(prefline, rest));
                match value {
                    Some(value) => Some(Node::seq(value, block)),
                    None => Some(block),
                }
            }
            Pending::Pipe { left, count } => {
                pipes.push((number - count, left));
                rest
            }
        };
        while pipes.last().is_some_and(|(start, _)| *start == number) {
            rest = match (pipes.pop().and_then(|(_, left)| left), rest) {
                (Some(left), Some(right)) => Some(Node::sequence(SeqKind::Pipe, left, right)),
                (left, right) => left.or(right),
            };
        }
    }
    rest
}

/// The line so far, followed by what was written after a `|`.
fn join(kind: SeqKind, line: Vec<Node>, right: Option<Node>) -> Vec<Node> {
    match (nodeify(line), right) {
        (None, None) => Vec::new(),
        (None, Some(right)) => vec![right],
        (Some(left), None) => vec![left],
        (Some(left), Some(right)) => vec![Node::sequence(kind, left, right)],
    }
}

fn is_value_var(name: &str) -> bool {
    name.starts_with('\'')
}

/// The name of an arm of a `#match`.
fn shown(ctor: &Option<String>) -> &str {
    ctor.as_deref().unwrap_or("#else")
}

/// Parses a program or a fragment: its declarations and its code.
pub fn parse_as(input: &str, mode: Mode) -> Result<Program> {
    parse_file(input, mode, "", &mut modules::no_files)
}

/// Parses a program or a fragment that is the file at `path` (empty if it
/// is no file), with the files it imports, which `loader` reads.
pub fn parse_file(input: &str, mode: Mode, path: &str, loader: &mut Loader) -> Result<Program> {
    let mut toks = crate::foreign::expand(strip_comments(tokenize(input)), path)?;
    let mut imports = Vec::new();
    let modular = modules::has_modules(&toks);
    if modular {
        let flat = modules::flatten(toks, path, loader)?;
        toks = flat.toks;
        imports = flat.imports;
    }
    let mut parser = Parser {
        toks,
        pos: 0,
        decls: Vec::new(),
        words: Vec::new(),
        program: mode == Mode::Program,
        defined: false,
        types: if modular { Some(Scoped::default()) } else { None },
        open: Vec::new(),
        imports,
    };
    let code = parser.parse_program()?;
    Ok(Program { types: parser.decls, words: parser.words, code, modular, imports: parser.imports })
}

/// Parses a program: its declarations and its code.
pub fn parse_program(input: &str) -> Result<Program> {
    parse_as(input, Mode::Program)
}

/// Parses the code of a fragment.  An empty one is `None`.
pub fn parse(input: &str) -> Result<Option<Node>> {
    Ok(parse_as(input, Mode::Fragment)?.code)
}
