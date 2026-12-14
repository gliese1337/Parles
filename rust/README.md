# Parles in Rust

The Parles compiler and virtual machine, converted from the Python
implementation in the directory above. No dependencies outside the standard
library.

## Build and run

```
cargo build --release
target/release/parlesc < ../tests/test11.par | target/release/parlesvm
```

`parlesc` reads a program from standard input, or from the file named as its
argument, and writes the compiled program to standard output. An error goes
to standard error as `Type error: ...` or `Syntax error: ...`, with exit
status 1.

`parlesvm` reads a compiled program the same way, runs it, and prints
`Final Stack: [...]`, top first. A failure at run time (`VM: division by
zero`, `VM: integer overflow`, `VM: stack underflow`) goes to standard error
after whatever the program printed, with exit status 1.

## Tests

```
cargo test
```

* `tests/types.rs`: the cases of `ParlesTypeTest.py` (inferred type or
  rejection, and the stack the VM leaves), and a few more for syntax errors,
  run-time errors and the cases listed under "Differences" below.
* `tests/programs.rs`: every program in `../tests`, through the two binaries,
  against its `.expected` file. `PARLES_UPDATE=1 cargo test` rewrites the
  `.expected` files.

## Layout

| Rust                 | Python                          |                                             |
|----------------------|---------------------------------|---------------------------------------------|
| `src/parser.rs`      | `ParlesParser.py`               | tokenizer and parser                        |
| `src/ast.rs`         | `ParlesAST.py`                  | syntax tree; flattened form for the back end |
| `src/types.rs`       | `ParlesTypes.py`                | types                                       |
| `src/alphavary.rs`   | `ParlesAlphavary.py`            | unique names; scope of words                |
| `src/simplify.rs`    | `ParlesSimplify.py`             | merging scopes; flattening                  |
| `src/typechecker.rs` | `ParlesTypeChecker.py`          | type inference                              |
| `src/builtins.rs`    | `ParlesBuiltins.py`             | code and types of the built-in words        |
| `src/codegen.rs`     | `ParlesCodegen.py`              | code generation                             |
| `src/program.rs`     | `ParlesStructs.py`              | instructions, quotations, the text format   |
| `src/compiler.rs`    | `ParlesCompiler.py`             | the pipeline, linking                       |
| `src/vm.rs`          | `ParlesVM.py`, `ParlesVMInstructions.py`, `ParlesStructs.py` | the machine and the loader |
| `src/bin/parlesc.rs`, `src/bin/parlesvm.rs` | the two `__main__` blocks | command line        |

## Compatibility with the Python implementation

The compiled program is the same text, byte for byte, and type errors have the
same messages, so the halves can be mixed: `python3 ParlesCompiler.py |
parlesvm` and `parlesc | python3 ParlesVM.py` both work.

`tools/compare.py` checks this. It runs both implementations on the type test
cases, the programs in `../tests` and any files of extra programs (one per
line), and reports every difference in the compiled text, the error message
and what the VMs print. `tools/fuzzgen.py` writes such a file by mutating the
test programs:

```
python3 tools/fuzzgen.py .. 4000 2 > /tmp/fuzz.txt
python3 tools/compare.py .. target/release /tmp/fuzz.txt
```

## Differences

* Numbers are 64-bit signed integers. Python's are unbounded; here arithmetic
  that overflows stops the program with `VM: integer overflow`, and a literal
  that does not fit is a syntax error.
* A closure left on the final stack prints as `<closure>`.
* Errors that are a Python traceback are messages here: syntax errors when
  compiling; division by zero and popping an empty stack when running.
* These compile and run here and crash the Python code generator
  (`Unknown AST Node Type`): the empty program; `\x;`, which binds what is
  already on the stack; a block with arguments and no body at the start of
  another scope.
* These are syntax errors here. In Python they build a malformed tree, which
  usually crashes later: a `->` that does not end an argument list, and an
  argument that is not a name. (Python happens to accept a string literal as
  an argument.)
* The VM frees environments by reference counting. The environment of a scope
  that defines a recursive word refers to itself through that word's closure
  and is kept until the VM exits.
