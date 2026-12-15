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

use crate::ast::{Lit, Literal, Node, ScopeKind, SeqKind, Word};
use crate::format::{self, Piece};
use crate::types::{FuncType, Kind, StackType, Type, VarSet};
use crate::Error;
use std::fmt;

type Result<T> = std::result::Result<T, Error>;

fn syntax<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Syntax(msg.into()))
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    ArgArrow,
    Number(i64),
    Word(String),
    Str(String),
    OpenQuote,
    CloseQuote,
    OpenParen,
    CloseParen,
    OpenBlock,
    CloseBlock,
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
            Tok::Word(w) => write!(f, "{}", w),
            Tok::Str(s) => write!(f, "{}", s),
            Tok::OpenQuote => write!(f, "["),
            Tok::CloseQuote => write!(f, "]"),
            Tok::OpenParen => write!(f, "("),
            Tok::CloseParen => write!(f, ")"),
            Tok::OpenBlock => write!(f, "{{"),
            Tok::CloseBlock => write!(f, "}}"),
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

/// An integer literal: an optional sign, then digits, which may be separated
/// by single underscores.  `None` if the word is not a number at all.
fn integer(wrd: &str) -> Option<Tok> {
    let (sign, digits) = match wrd.as_bytes().first() {
        Some(b'-') => ("-", &wrd[1..]),
        Some(b'+') => ("", &wrd[1..]),
        _ => ("", wrd),
    };
    if digits.is_empty()
        || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'_')
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    let text: String = sign.chars().chain(digits.chars().filter(|c| *c != '_')).collect();
    Some(match text.parse::<i64>() {
        Ok(n) => Tok::Number(n),
        Err(_) => Tok::Bad(format!("Number out of range: {}", wrd)),
    })
}

fn checkword(wrd: &str) -> Tok {
    if wrd == "->" {
        return Tok::ArgArrow;
    }
    integer(wrd).unwrap_or_else(|| Tok::Word(wrd.to_string()))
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

fn tokenize(chars: &str) -> Vec<Tok> {
    let mut toks = Vec::new();
    let mut wrd = String::new();
    let mut strmode = false;
    // in a string: was the last character an unfinished backslash?
    let mut escaped = false;
    // in a string: the first thing found wrong with it
    let mut bad: Option<String> = None;
    for c in chars.chars() {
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
            '.' => Some(Tok::Method),
            '\\' => Some(Tok::Lambda),
            '!' => Some(Tok::Bind),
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
// it if there is one (`#; x : num`); or an operator (`;`, `|`, `.`, `\`, `!`,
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
            Some(Tok::OpenQuote) => Some(Tok::CloseQuote),
            Some(Tok::OpenParen) => Some(Tok::CloseParen),
            Some(Tok::OpenBlock) => Some(Tok::CloseBlock),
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
        Some(Tok::Word(_) | Tok::Number(_) | Tok::Str(_) | Tok::Bad(_)) => i + 1,
        // an operator goes alone: what it applied to stays
        Some(
            Tok::Seq | Tok::Pipe | Tok::Method | Tok::Lambda | Tok::Bind | Tok::Type | Tok::ArgArrow,
        ) => return Ok(i + 1),
        Some(Tok::OpenQuote | Tok::OpenParen | Tok::OpenBlock) => skip_group(toks, i)?,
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
fn strip_comments(toks: Vec<Tok>) -> Vec<Tok> {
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
    Ok(Node::Literal(Literal { val, ty: Type::atom("str") }))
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
}

impl LineState {
    fn new(stops: Stops) -> LineState {
        LineState { pending: Vec::new(), stops, items: Vec::new() }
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
    /// its items so far, as written: top first
    items: Vec<Type>,
}

impl FuncFrame {
    /// Ends the stack being read.
    fn stack(&mut self) -> StackType {
        let mut items = std::mem::take(&mut self.items);
        items.reverse();
        StackType::new(&self.row, items)
    }
}

/// The scope that a bracket turned out to hold.  `tok` is the token that
/// ended its last line.
fn scope(kind: ScopeKind, args: Vec<Node>, body: Line, tok: &Tok) -> Result<Node> {
    let (close, shown) = match kind {
        ScopeKind::Quote => (Tok::CloseQuote, ']'),
        ScopeKind::Paren => (Tok::CloseParen, ')'),
        ScopeKind::Block => (Tok::CloseBlock, '}'),
    };
    if *tok != close {
        return syntax(format!("Expected '{}', saw '{}'", shown, tok));
    }
    let body = body.code()?;
    let mut words = Vec::with_capacity(args.len());
    for arg in args {
        match arg {
            Node::Word(w) => words.push(w),
            _ => return syntax("Invalid argument list: arguments must be names"),
        }
    }
    Ok(Node::scope(kind, words, body))
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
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
    //   type  := name | func
    //   func  := '(' ['forall' var+ '.'] stack '->' stack ')'
    //   stack := rowvar (name | func)*
    //
    // A stack is written top first, like the arguments of a call, and stored
    // bottom first (see types.rs).  A name beginning with ' is a value type
    // variable; `any` is an anonymous one.  Both are left as atoms here and
    // given their meaning by the type checker, which knows their scope.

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
                Tok::Word(w) => func.items.push(Type::atom(&w)),
                Tok::OpenParen => {
                    outer.push(func);
                    func = self.open_func()?;
                }
                // anything else ends the stack
                tok => match func.input.take() {
                    None => {
                        if tok != Tok::ArgArrow {
                            return syntax("Invalid type declaration: expected '->'");
                        }
                        func.input = Some(func.stack());
                        func.row = self.parse_row(None)?;
                    }
                    Some(input) => {
                        if tok != Tok::CloseParen {
                            return syntax("Invalid type declaration: expected ')'");
                        }
                        let ftype = FuncType { input, output: func.stack() };
                        let ty = match func.quantified.take() {
                            Some(vars) => Type::forall(vars, ftype),
                            None => Type::func(ftype),
                        };
                        func = match outer.pop() {
                            Some(func) => func,
                            None => return Ok(ty),
                        };
                        func.items.push(ty);
                    }
                },
            }
        }
    }

    fn parse_type(&mut self) -> Result<Type> {
        match self.next()? {
            Tok::Word(w) => Ok(Type::atom(&w)),
            Tok::OpenParen => self.parse_func(),
            tok => syntax(format!("Invalid type declaration: {}", tok)),
        }
    }

    /// The name and declared type of a `\name` binding, and the first token
    /// of its value.
    fn parse_binder(&mut self) -> Result<(Word, Tok)> {
        let mut arg = match self.next()? {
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

    /// Parses the whole source.
    ///
    /// `line` is the line being read and `outer` the lines around it, each
    /// waiting for the one inside it to end.  A line starts at the top of the
    /// program, after an opening bracket, after the `->` of an argument list,
    /// after the name of a `\name` binding and after a `|`.
    fn parse_program(&mut self) -> Result<Option<Node>> {
        let mut outer: Vec<Suspended> = Vec::new();
        let mut line = LineState::new(Stops::Nothing);
        let mut tok = self.next()?;
        loop {
            // does the token end the line?
            let closes =
                matches!(tok, Tok::CloseQuote | Tok::CloseBlock | Tok::CloseParen | Tok::Eof);
            if closes || line.stops.has(&tok) || tok == Tok::ArgArrow {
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
                        let program = line.end(&tok).code()?;
                        // the line ends at the end of input or at a closing
                        // bracket; here no bracket is open
                        if tok != Tok::Eof {
                            return syntax(format!("Unmatched '{}'", tok));
                        }
                        return Ok(program);
                    }
                };
                match (wait, ended.end(&tok)) {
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
                        let value = value.code()?.unwrap_or_else(Node::nothing);
                        let prefline = nodeify(std::mem::take(&mut line.items));
                        line.pending.push(Pending::Lambda { prefline, arg, value });
                        if tok != Tok::Seq {
                            // the token that ended the value is still to be
                            // dealt with by this line
                            continue;
                        }
                        // those lines run to the end of the scope, whatever
                        // this line was to stop at
                        line.stops = Stops::Nothing;
                    }
                    (Wait::Pipe, right) => {
                        line.items =
                            join(SeqKind::Pipe, std::mem::take(&mut line.items), right.code()?);
                        continue;
                    }
                }
                tok = self.next()?;
                continue;
            }
            match tok {
                Tok::Word(w) => line.items.push(Node::Word(Word { val: w, ty: None })),
                Tok::Number(n) => line
                    .items
                    .push(Node::Literal(Literal { val: Lit::Num(n), ty: Type::atom("num") })),
                Tok::Str(s) => line.items.push(string(&s)?),
                Tok::OpenQuote | Tok::OpenParen | Tok::OpenBlock => {
                    let kind = match tok {
                        Tok::OpenQuote => ScopeKind::Quote,
                        Tok::OpenParen => ScopeKind::Paren,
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
                    match line.items.last_mut() {
                        Some(Node::Word(w)) => w.ty = Some(ty),
                        Some(Node::Literal(l)) => l.ty = ty,
                        // nothing reads the declared type of other code
                        _ => {}
                    }
                }
                Tok::Lambda | Tok::Bind => {
                    // the bound value is the rest of this line
                    let (arg, first) = self.parse_binder()?;
                    outer.push(Suspended { line, wait: Wait::Lambda { arg } });
                    line = LineState::new(Stops::Seq);
                    tok = first;
                    continue;
                }
                Tok::Seq => {
                    let statement = nodeify(std::mem::take(&mut line.items));
                    line.pending.push(Pending::Seq(statement));
                    line.stops = Stops::Nothing;
                }
                Tok::Pipe => {
                    outer.push(Suspended { line, wait: Wait::Pipe });
                    line = LineState::new(Stops::SeqOrPipe);
                }
                Tok::Method => {
                    let receiver = match nodeify(std::mem::take(&mut line.items)) {
                        Some(node) => node,
                        None => return syntax("Missing method receiver"),
                    };
                    let name = match self.next()? {
                        Tok::Word(w) => w,
                        _ => return syntax("Missing method name"),
                    };
                    line.items = vec![Node::sequence(SeqKind::Method, receiver, Node::word(&name))];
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
    /// `prefline \arg value ;`
    Lambda { prefline: Option<Node>, arg: Word, value: Node },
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
    for statement in pending.into_iter().rev() {
        rest = match statement {
            Pending::Seq(left) => after(left, rest),
            Pending::Lambda { prefline, arg, value } => {
                let block = Node::scope(ScopeKind::Block, vec![arg], after(prefline, rest));
                Some(Node::seq(value, block))
            }
        };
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

/// Parses a program.  An empty program is `None`.
pub fn parse(input: &str) -> Result<Option<Node>> {
    Parser { toks: strip_comments(tokenize(input)), pos: 0 }.parse_program()
}
