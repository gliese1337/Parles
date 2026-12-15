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
  they cost the later passes nothing. What is removed is the node after the
  `#;`, or the operator after it, alone.
* `#t`, `#f`, `and`, `or`. The first two are `s = mov #1` and `s = mov #0`;
  the others are the new instructions `and` and `or`.
* Programs of any length. A program of n statements is a tree n levels deep,
  because each `;` and each `\name` nests the code after it. No pass recurses
  along that depth, and none takes more than linear time in it: names and
  types in scope are found in one step instead of by searching a chain of n
  scopes, and the type checker undoes its trial substitutions instead of
  copying the whole substitution. Measured with a 1 MiB stack (the Windows
  default): 100,000 definitions compile in 2 to 7 s, where the first version
  overflowed the stack at 1,000 and, given an 8 MiB stack, took 17 s for
  3,000. A program that mixes definitions with bindings of values no longer
  takes time quadratic in its length either (3,000 statements: 2.1 s
  before, 0.1 s now), because of the levels described below.

* Brackets nested to any depth. Nothing recurses along the nesting of the
  source, in code or in a type declaration: not the parser, not a pass over
  the tree, not a traversal of a type, not the freeing of any of them, and
  not the virtual machine. Each keeps what it is inside of in a list on the
  heap (the parser the lines waiting for a bracket to close, the type
  checker the constructs being inferred and the pairs of types still to be
  matched, the code generator the functions being generated, and so on), so
  the depth of a program is bounded by memory and not by the stack. The same
  goes for chains of pipes and method calls, which nest to the left.

  Time is linear in the depth as well. The changes that made it so:

  * Function types are shared, so copying one takes the same time whatever
    is nested in it, and a polymorphic type remembers which variables are
    written in it and not quantified. A traversal that is after variables
    passes over a closed polymorphic type, which is what the type of a quote
    usually is, in one step.
  * Which variables of a quote's or a word's type can be generalised is
    decided by levels, as in ML compilers, in place of collecting the free
    variables of everything in scope (see "Levels" in `typechecker.rs`; a
    debug build checks the levels against that definition wherever at most
    64 variables of unsettled type are in scope).
  * Names in scope are in one table in the type checker and in the code
    generator, as they already were in `alphavary`.
  * The code generator is told what each function does with each of its
    variables and which enclosing function it reaches into
    (`Func::usage`, `Func::access`); it used to be handed the set of every
    name used in the function and in the functions inside it.
  * The machine reaches the global environment, where the quotations are,
    directly; it used to walk the whole chain of environments to it for
    every closure it made.

  Measured with a 1 MiB stack (the Windows default), compiling programs
  nested 100,000 and 1,000,000 deep; the last column is the deepest that
  compiled before, and what stopped the next size tried:

  | nested                                        | 100,000 | 1,000,000       | before                     |
  |-----------------------------------------------|---------|-----------------|----------------------------|
  | quotes, `[[[1]]]`                             | 0.3 s   | 1.9 s, 1.5 GB   | 300 (time; stack at 800)   |
  | quotes with arguments, `[x -> x [x -> x 1]]`  | 1.1 s   | 17 s, 2.8 GB    | 500 (stack)                |
  | quotes that are called, `call [call [7]]`     | 0.7 s   | 9.4 s, 1.7 GB   | 500 (stack)                |
  | blocks or parens, `{{{1}}}`                   | 0.04 s  | 0.3 s, 0.2 GB   | 1,500 (stack)              |
  | a block that runs first, `+ 1 {+ 1 {0}}`      | 0.4 s   | 5.8 s, 1.2 GB   | 700 (stack)                |
  | a block that runs last, `{{{1} 1} 1}`         | 0.5 s   | 4.6 s, 1.2 GB   | 50,000 (time)              |
  | closures, each using the last one's variable  | 3.5 s   | 91 s, 3.3 GB    | 500 (stack)                |
  | words defined inside words, `\f [\g [\h [7]]]` | 1.9 s   | 20 s, 2.7 GB    | 300 (stack)                |
  | bindings in a value, `\a \b \c 1`             | 0.4 s   | 6.7 s, 0.8 GB   | 100,000 (time)             |
  | pipes, `1 \| + 1 \| + 1`                       | 0.5 s   | 9.9 s, 1.2 GB   | 500 (stack)                |
  | a function type in a declaration              | 0.07 s  | 0.6 s, 0.8 GB   | 100,000 (stack)            |

  The compiled programs run on the same stack (those that are called,
  the closures, the definitions and the pipes were run at 100,000 deep).
  Memory is what bounds the depth now: up to four kilobytes for each level.

  Two things still grow faster than the nesting:

  * A recursive word defined inside a recursive word, where the inner one
    uses a variable of the outer one. The type of a recursive word is found
    by inferring its quote twice, and each time the words defined inside it
    are inferred again, unless their types cannot depend on what is around
    them: a set of words whose quotes refer to nothing outside themselves
    that varies (a variable whose type is not settled, a word whose type is
    only assumed so far, or a word whose type was worked out from such
    things) has the same types every time, and they are kept and used again
    (see "Types that do not depend on their surroundings" in
    `typechecker.rs`). Recursive words nested 100,000 deep that use only
    their own arguments, each other and words from outside the nest compile
    in 14 to 24 s, where 16 levels took 3 to 14 s and 20 levels 80 s. Where
    every level uses the argument of the level around it, the time still
    doubles with each level (16 levels: 10 s), as it did.
  * A program that leaves n values on the stack, or takes n, has a type
    with n items, and each step of inference copies the items of the stacks
    it matches: `1 1 1 ...` takes time quadratic in its length. This too is
    as it was, and has to do with the height of the stack, not with nesting.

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

## Changing the compiler without changing what it does

`tools/fuzz` has the generators of programs and the checkers that were used to show that the
rewrites of the passes left the compiled text and the error messages as they were, and the
harness that measured how deep programs can nest. See `tools/fuzz/README.md`.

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
