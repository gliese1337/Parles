//! Tokenizer and parser.

use crate::ast::{Lit, Literal, Node, ScopeKind, SeqKind, Word};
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
    Eof,
    /// Something that is wrong with the source at this point.  It is reported
    /// when the parser gets here.
    Bad(String),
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
            Tok::Eof => write!(f, "EOF"),
            Tok::Bad(m) => write!(f, "{}", m),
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

fn tokenize(chars: &str) -> Vec<Tok> {
    let mut toks = Vec::new();
    let mut wrd = String::new();
    let mut strmode = false;
    for c in chars.chars() {
        if strmode {
            if c == '"' {
                toks.push(Tok::Str(std::mem::take(&mut wrd)));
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
            strmode = true;
        } else {
            wrd.push(c);
        }
    }
    if strmode {
        toks.push(Tok::Bad("Unclosed String".to_string()));
    } else if !wrd.is_empty() {
        toks.push(checkword(&wrd));
    }
    toks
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
            tok => Ok(tok),
        }
    }

    fn parse_scope(&mut self, kind: ScopeKind) -> Result<Node> {
        let (close, shown) = match kind {
            ScopeKind::Quote => (Tok::CloseQuote, ']'),
            ScopeKind::Paren => (Tok::CloseParen, ')'),
            ScopeKind::Block => (Tok::CloseBlock, '}'),
        };
        let (first, mut tok) = self.parse_line(None, &[])?;
        let (args, body) = match first {
            Line::Args(args) => {
                let (body, t) = self.parse_line(None, &[])?;
                tok = t;
                (args, body)
            }
            code => (Vec::new(), code),
        };
        if tok != close {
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

    fn parse_stack(&mut self, first: Option<Tok>) -> Result<(StackType, Tok)> {
        let first = match first {
            Some(t) => t,
            None => self.next()?,
        };
        let row = match first {
            Tok::Word(w) if !is_value_var(&w) => w,
            _ => return syntax("Missing Row Variable"),
        };
        let mut typelist = Vec::new();
        loop {
            match self.next()? {
                Tok::Word(w) => typelist.push(Type::atom(&w)),
                Tok::OpenParen => typelist.push(self.parse_func()?),
                tok => {
                    typelist.reverse();
                    return Ok((StackType::new(&row, typelist), tok));
                }
            }
        }
    }

    fn parse_func(&mut self) -> Result<Type> {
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
        let (input, tok) = self.parse_stack(first)?;
        if tok != Tok::ArgArrow {
            return syntax("Invalid type declaration: expected '->'");
        }
        let (output, tok) = self.parse_stack(None)?;
        if tok != Tok::CloseParen {
            return syntax("Invalid type declaration: expected ')'");
        }
        let ftype = FuncType { input, output };
        Ok(match quantified {
            Some(vars) => Type::Forall(vars, Box::new(ftype)),
            None => Type::func(ftype),
        })
    }

    fn parse_type(&mut self) -> Result<Type> {
        match self.next()? {
            Tok::Word(w) => Ok(Type::atom(&w)),
            Tok::OpenParen => self.parse_func(),
            tok => syntax(format!("Invalid type declaration: {}", tok)),
        }
    }

    fn parse_lambda(&mut self, prefline: Option<Node>) -> Result<(Node, Tok)> {
        let mut arg = match self.next()? {
            Tok::Word(w) => Word { val: w, ty: None },
            tok => return syntax(format!("Missing lambda argument: {}", tok)),
        };

        let mut tok = Some(self.next()?);
        if tok == Some(Tok::Type) {
            arg.ty = Some(self.parse_type()?);
            tok = None;
        }

        // the bound value is the rest of this line; the variable's scope is
        // everything that executes after it: whatever was written to its left
        // on this line, then the lines that follow the semicolon.
        let (value, mut tok) = self.parse_line(tok, &[Tok::Seq])?;
        let value = value.code()?.unwrap_or_else(Node::nothing);
        let mut body = prefline;
        if tok == Tok::Seq {
            let (rest, t) = self.parse_line(None, &[])?;
            tok = t;
            body = match (body, rest.code()?) {
                (None, rest) => rest,
                (Some(body), Some(rest)) => Some(Node::seq(body, rest)),
                (body, None) => body,
            };
        }
        let block = Node::scope(ScopeKind::Block, vec![arg], body);
        Ok((Node::seq(value, block), tok))
    }

    fn parse_line(&mut self, tok: Option<Tok>, stops: &[Tok]) -> Result<(Line, Tok)> {
        let mut line: Vec<Node> = Vec::new();
        let mut tok = match tok {
            Some(t) => t,
            None => self.next()?,
        };
        loop {
            if matches!(tok, Tok::CloseQuote | Tok::CloseBlock | Tok::CloseParen | Tok::Eof)
                || stops.contains(&tok)
            {
                return Ok((Line::Code(nodeify(line)), tok));
            }
            match tok {
                Tok::ArgArrow => return Ok((Line::Args(line), tok)),
                Tok::Word(w) => line.push(Node::Word(Word { val: w, ty: None })),
                Tok::Number(n) => {
                    line.push(Node::Literal(Literal { val: Lit::Num(n), ty: Type::atom("num") }))
                }
                Tok::Str(s) => {
                    line.push(Node::Literal(Literal { val: Lit::Str(s), ty: Type::atom("str") }))
                }
                Tok::OpenQuote => line.push(self.parse_scope(ScopeKind::Quote)?),
                Tok::OpenParen => line.push(self.parse_scope(ScopeKind::Paren)?),
                Tok::OpenBlock => line.push(self.parse_scope(ScopeKind::Block)?),
                Tok::Type => {
                    if line.is_empty() {
                        return syntax("Nothing to type");
                    }
                    let ty = self.parse_type()?;
                    match line.last_mut() {
                        Some(Node::Word(w)) => w.ty = Some(ty),
                        Some(Node::Literal(l)) => l.ty = ty,
                        // nothing reads the declared type of other code
                        _ => {}
                    }
                }
                Tok::Lambda | Tok::Bind => {
                    let (node, t) = self.parse_lambda(nodeify(line))?;
                    line = vec![node];
                    tok = t;
                    continue;
                }
                Tok::Seq => {
                    let (right, t) = self.parse_line(None, &[])?;
                    line = join(SeqKind::Seq, line, right.code()?);
                    tok = t;
                    continue;
                }
                Tok::Pipe => {
                    let (right, t) = self.parse_line(None, &[Tok::Seq, Tok::Pipe])?;
                    line = join(SeqKind::Pipe, line, right.code()?);
                    tok = t;
                    continue;
                }
                Tok::Method => {
                    let receiver = match nodeify(line) {
                        Some(node) => node,
                        None => return syntax("Missing method receiver"),
                    };
                    let name = match self.next()? {
                        Tok::Word(w) => w,
                        _ => return syntax("Missing method name"),
                    };
                    line = vec![Node::sequence(SeqKind::Method, receiver, Node::word(&name))];
                }
                // closing brackets and Eof returned above; Bad never leaves next()
                Tok::CloseQuote | Tok::CloseBlock | Tok::CloseParen | Tok::Eof | Tok::Bad(_) => {
                    unreachable!()
                }
            }
            tok = self.next()?;
        }
    }
}

/// The line so far, followed by what was written after a `;` or `|`.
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
    let mut parser = Parser { toks: tokenize(input), pos: 0 };
    let (line, tok) = parser.parse_line(None, &[])?;
    let program = line.code()?;
    // the line ends at the end of input or at a closing bracket; here no
    // bracket is open
    if tok != Tok::Eof {
        return syntax(format!("Unmatched '{}'", tok));
    }
    Ok(program)
}
