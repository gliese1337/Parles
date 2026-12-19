//! Parles: a compiler and a virtual machine for a typed concatenative
//! language.
//!
//! The pipeline is
//!
//! ```text
//! source --parser--> AST --alphavary, merge--> AST --typechecker--> AST
//!        --flatten--> Func --codegen--> quotations --link--> program
//! ```
//!
//! and the program, serialized as text, is what the virtual machine loads.
//! The same program written as LLVM code ([`llvm::llvm`]) is what `clang`
//! makes a program of the system of, with this crate as its library
//! ([`vm::rt`]); or what the compiler itself makes one of, when it carries
//! LLVM ([`native`]).
//! For a program there is one more step: the compiler runs its statements
//! outside all brackets on the machine ([`vm::initialise`]), and the
//! program that is serialized is what they made, with the call of `main`.
//! The two halves are the binaries `parlesc` and `parlesvm`:
//!
//! ```text
//! parlesc < program.par | parlesvm
//! ```
//!
//! What is compiled is a program ([`compile`]), whose statements outside all
//! brackets only bind names and whose `main` the machine calls with the
//! program's arguments ([`vm::run_main`]), or a fragment
//! ([`compile_fragment`]), which is code that may leave things on the
//! stack, the stack being what the machine returns ([`vm::run_with`]).

pub mod alphavary;
pub mod ast;
pub mod base64;
pub mod builtins;
pub mod codegen;
pub mod compiler;
pub mod data;
pub mod foreign;
pub mod format;
pub mod llvm;
pub mod modules;
pub mod native;
pub mod parser;
pub mod program;
pub mod simplify;
pub mod typechecker;
pub mod types;
pub mod vm;

use std::fmt;

/// Why a program could not be compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The source is not well formed.
    Syntax(String),
    /// The source is well formed but does not type check.
    Type(String),
    /// The program was stopped while the compiler ran its initialisation:
    /// what stopped it.
    Init(String),
    /// The program's own `fail` stopped it during its initialisation: the
    /// message.
    Failed(String),
    /// The compiler met something it believes cannot happen.
    Internal(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Syntax(m) => write!(f, "Syntax error: {}", m),
            Error::Type(m) => write!(f, "Type error: {}", m),
            Error::Init(m) => write!(f, "Initialisation error: {}", m),
            Error::Failed(m) => write!(f, "Initialisation failed: {}", m),
            Error::Internal(m) => write!(f, "Internal compiler error: {}", m),
        }
    }
}

impl std::error::Error for Error {}

pub use compiler::{compile, compile_file, compile_fragment, serialize, Compiled};
