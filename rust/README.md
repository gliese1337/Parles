# Parles in Rust

The Parles compiler and virtual machine. It began as a conversion of the
Python implementation in the directory above and is now where the language is
developed. No dependencies outside the standard library.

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

With the environment variable `PARLES_TIME` set, `parlesc` reports the time
each pass took on standard error.

## Tests

```
cargo test
```

* `tests/types.rs`: the cases of `ParlesTypeTest.py` (inferred type or
  rejection, and the stack the VM leaves), and a few more for syntax errors,
  run-time errors and the cases listed under "Differences" below.
* `tests/syntax.rs`: the syntax that only this implementation has (see
  "Beyond the Python implementation"): type, final stack and output of each
  program, or the compiler's message.
* `tests/deep.rs`: programs of 10,000 statements, compiled and run on a
  thread with a 512 KiB stack.
* `tests/programs.rs`: every program in `../tests` and in `tests/programs`,
  through the two binaries, against its `.expected` file. `PARLES_UPDATE=1
  cargo test` rewrites the `.expected` files. Programs that the Python
  implementation cannot compile belong in `tests/programs`.
* Unit tests in `src/format.rs`: each directive against what C prints.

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
| `src/format.rs`      |                                 | printf directives: parsing and formatting   |
| `src/compiler.rs`    | `ParlesCompiler.py`             | the pipeline, linking                       |
| `src/vm.rs`          | `ParlesVM.py`, `ParlesVMInstructions.py`, `ParlesStructs.py` | the machine and the loader |
| `src/bin/parlesc.rs`, `src/bin/parlesvm.rs` | the two `__main__` blocks | command line        |

## Beyond the Python implementation

The top-level README describes these; the Python implementation has none of
them.

* Strings have escapes and `printf` directives. A literal with directives
  compiles to the instruction `s = fmt "<format>`, which pops one value for
  each directive (the first directive's first) and pushes the result. A
  literal without directives is still `s = mov "<text>`.
* `#;` comments. They are removed from the token list before parsing, so
  they cost the later passes nothing.
* `#t`, `#f`, `and`, `or`. The first two are `s = mov #1` and `s = mov #0`;
  the others are the new instructions `and` and `or`.
* Programs of any length. A program of n statements is a tree n levels deep,
  because each `;` and each `\name` nests the code after it. No pass recurses
  along that depth, and none takes more than linear time in it: names and
  types in scope are found in one step instead of by searching a chain of n
  scopes, and the type checker undoes its trial substitutions instead of
  copying the whole substitution. Measured with a 1 MiB stack (the Windows
  default): 100,000 definitions compile in 5 to 12 s, where the version
  before overflowed the stack at 1,000 and, given an 8 MiB stack, took 17 s
  for 3,000.

  Recursion still follows the nesting of brackets, which is as deep as the
  programmer wrote it: 400 quotes nested inside each other compile with a
  1 MiB stack, 500 do not.

## Compatibility with the Python implementation

For a program that uses none of the above, the compiled program is the same
text, byte for byte, and type errors have the same messages, so the halves
can be mixed: `python3 ParlesCompiler.py | parlesvm` and `parlesc | python3
ParlesVM.py` both work. The Python VM does not have the instructions `fmt`,
`and` and `or`.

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

These are the differences for programs that both implementations accept or
ought to. The syntax under "Beyond the Python implementation" also changes
what three kinds of old program mean: a backslash or a `%` in a string is now
an escape or a directive, and `#;` is now a comment (it used to be the word
`#` followed by `;`).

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
* A string that follows a word without a space, `foo"bar"`, is the word and
  then the string. In Python the word becomes the beginning of the string.
* The VM frees environments by reference counting. The environment of a scope
  that defines a recursive word refers to itself through that word's closure
  and is kept until the VM exits.
