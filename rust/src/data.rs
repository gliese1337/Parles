//! Declared types: what `#type` declarations say, checked and indexed for
//! the passes that need it.
//!
//! ```text
//! #type point {x : i64  y : i64};
//! #type shape {circle r : i64 | rect w : i64 h : i64 | empty};
//! #type (list 'a) {nil | cons 'a (list 'a)};
//! ```
//!
//! A type has one or more constructors, each with fields.  A constructor is
//! a word that takes its fields, the first on top, and leaves the value.  A
//! named field that every constructor of a type has, with the same type, is
//! also a word: it takes a value of the type and leaves the field.  Several
//! types may have a field of the same name; the word is then the field of
//! whichever of them the value turns out to be (see the type checker).
//!
//! Constructors are numbered through the whole program, and so are the names
//! of fields; the numbers are what compiled code refers to (see program.rs).

use crate::ast::{Field, TypeDecl};
use crate::program::CtorDef;
use crate::types::Type;
use crate::Error;
use std::collections::HashMap;

/// The words that are syntax.  They cannot be bound.
pub const RESERVED: [&str; 6] = ["#type", "#struct", "#match", "#else", "#foreign", "#library"];

/// The types that are built in.
pub const BUILTIN_TYPES: [&str; 12] =
    ["i64", "str", "bool", "i8", "i16", "i32", "u8", "u16", "u32", "u64", "f32", "f64"];

/// The built-in types that are written with types as arguments, as a
/// declared type with parameters is, and how many each takes: `(vec i64)`,
/// `(map str i64)`, `(cursor str i64)`, and `(tuple i64 str ...)`, which
/// takes any number (and is written `tuple` with none); and `(ptr u8)`,
/// the address of something of C's.
pub const BUILTIN_APPS: [(&str, Option<usize>); 5] =
    [("tuple", None), ("vec", Some(1)), ("map", Some(2)), ("cursor", Some(2)), ("ptr", Some(1))];

/// How many arguments the built-in type `name` takes, if it is one that
/// takes arguments: `None` inside for any number.
pub fn builtin_app(name: &str) -> Option<Option<usize>> {
    BUILTIN_APPS.iter().find(|(n, _)| *n == name).map(|(_, params)| *params)
}

pub struct Ctor {
    pub name: String,
    /// the number of its type
    pub ty: usize,
    /// its place among the constructors of its type
    pub tag: usize,
    pub fields: Vec<Field>,
}

pub struct DataType {
    pub name: String,
    /// the type parameters, each with its apostrophe
    pub params: Vec<String>,
    /// the numbers of its constructors
    pub ctors: Vec<usize>,
    /// the fields that can be taken from any value of the type, with the
    /// type of each as it was written
    pub accessors: Vec<(String, Type)>,
}

#[derive(Default)]
pub struct Data {
    pub types: Vec<DataType>,
    pub ctors: Vec<Ctor>,
    type_ids: HashMap<String, usize>,
    ctor_ids: HashMap<String, usize>,
    field_ids: HashMap<String, usize>,
    /// for each field that is a word, the numbers of the types it can be
    /// taken from, in the order of their declarations
    accessors: HashMap<String, Vec<usize>>,
}

fn error<T>(msg: String) -> Result<T, Error> {
    Err(Error::Type(msg))
}

/// Are two types, as written, the same?  (Without recursion: a type is as
/// deep as it was written.)
fn same(a: &Type, b: &Type) -> bool {
    let mut work = vec![(a, b)];
    while let Some(pair) = work.pop() {
        match pair {
            (Type::Atom(x), Type::Atom(y)) | (Type::Var(x), Type::Var(y)) => {
                if x != y {
                    return false;
                }
            }
            (Type::App(x), Type::App(y)) => {
                if x.name != y.name || x.args.len() != y.args.len() {
                    return false;
                }
                work.extend(x.args.iter().zip(&y.args));
            }
            (Type::Func(_), Type::Func(_)) | (Type::Forall(_), Type::Forall(_)) => {
                let (vx, fx, vy, fy) = match pair {
                    (Type::Func(x), Type::Func(y)) => (None, &**x, None, &**y),
                    (Type::Forall(x), Type::Forall(y)) => {
                        (Some(&x.vars), &x.body, Some(&y.vars), &y.body)
                    }
                    _ => unreachable!(),
                };
                if vx != vy {
                    return false;
                }
                for (sx, sy) in [(&fx.input, &fy.input), (&fx.output, &fy.output)] {
                    if sx.row != sy.row || sx.top.len() != sy.top.len() {
                        return false;
                    }
                    work.extend(sx.top.iter().zip(&sy.top));
                }
            }
            _ => return false,
        }
    }
    true
}

impl Data {
    /// Checks the declarations of a program against each other and indexes
    /// them.  The types of the fields are checked by the type checker.
    pub fn new(decls: &[TypeDecl]) -> Result<Data, Error> {
        let mut data = Data::default();
        for decl in decls {
            let reserved = BUILTIN_TYPES.contains(&decl.name.as_str())
                || builtin_app(&decl.name).is_some()
                || decl.name == "any"
                || decl.name == "forall";
            if reserved {
                return error(format!("{} cannot be declared as a type", decl.name));
            }
            let ty = data.types.len();
            if data.type_ids.insert(decl.name.clone(), ty).is_some() {
                return error(format!("Type declared twice: {}", decl.name));
            }
            for (i, param) in decl.params.iter().enumerate() {
                if decl.params[..i].contains(param) {
                    return error(format!(
                        "Type parameter written twice in the declaration of {}: {}",
                        decl.name, param
                    ));
                }
            }
            let mut ctors = Vec::with_capacity(decl.variants.len());
            for (tag, variant) in decl.variants.iter().enumerate() {
                let id = data.ctors.len();
                if data.ctor_ids.insert(variant.name.clone(), id).is_some() {
                    return error(format!("Constructor declared twice: {}", variant.name));
                }
                let mut names: Vec<&String> = Vec::new();
                for name in variant.fields.iter().filter_map(|f| f.name.as_ref()) {
                    if names.contains(&name) {
                        return error(format!(
                            "Field declared twice in {}: {}",
                            variant.name, name
                        ));
                    }
                    names.push(name);
                    let next = data.field_ids.len();
                    data.field_ids.entry(name.clone()).or_insert(next);
                }
                ctors.push(id);
                data.ctors.push(Ctor {
                    name: variant.name.clone(),
                    ty,
                    tag,
                    fields: variant.fields.clone(),
                });
            }
            // the fields that every constructor has, with one type
            let mut accessors = Vec::new();
            let (first, rest) = decl.variants.split_first().expect("a type has a constructor");
            for field in &first.fields {
                let name = match &field.name {
                    Some(name) => name,
                    None => continue,
                };
                let shared = rest.iter().all(|v| {
                    v.fields
                        .iter()
                        .any(|f| f.name.as_ref() == Some(name) && same(&f.ty, &field.ty))
                });
                if shared {
                    accessors.push((name.clone(), field.ty.clone()));
                    data.accessors.entry(name.clone()).or_default().push(ty);
                }
            }
            data.types.push(DataType {
                name: decl.name.clone(),
                params: decl.params.clone(),
                ctors,
                accessors,
            });
        }
        for ctor in &data.ctors {
            if data.accessors.contains_key(&ctor.name) {
                return error(format!(
                    "{} is declared both as a constructor and as a field",
                    ctor.name
                ));
            }
        }
        Ok(data)
    }

    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    /// The number of the type called `name`.
    pub fn type_id(&self, name: &str) -> Option<usize> {
        self.type_ids.get(name).copied()
    }

    /// The number of the constructor called `name`.
    pub fn ctor_id(&self, name: &str) -> Option<usize> {
        self.ctor_ids.get(name).copied()
    }

    pub fn ctor(&self, name: &str) -> Option<&Ctor> {
        self.ctor_id(name).map(|id| &self.ctors[id])
    }

    /// The number of the field name `name`.
    pub fn field_id(&self, name: &str) -> Option<usize> {
        self.field_ids.get(name).copied()
    }

    /// The numbers of the types that the field word `name` can be taken
    /// from, if it is one.
    pub fn accessor(&self, name: &str) -> Option<&[usize]> {
        self.accessors.get(name).map(|types| &types[..])
    }

    /// The names that are field words, each with the types it works on.
    pub fn accessors(&self) -> impl Iterator<Item = (&String, &Vec<usize>)> {
        self.accessors.iter()
    }

    /// The type of the field `name` of the type numbered `ty`, as written,
    /// if the field can be taken from every value of the type.
    pub fn field_type(&self, ty: usize, name: &str) -> Option<&Type> {
        self.types[ty].accessors.iter().find(|(n, _)| n == name).map(|(_, t)| t)
    }

    /// The constructors as the compiled program lists them.
    pub fn defs(&self) -> Vec<CtorDef> {
        self.ctors
            .iter()
            .map(|c| CtorDef {
                name: c.name.clone(),
                tag: c.tag,
                fields: c
                    .fields
                    .iter()
                    .map(|f| f.name.as_ref().and_then(|n| self.field_id(n)))
                    .collect(),
            })
            .collect()
    }
}
