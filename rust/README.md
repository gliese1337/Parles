# Parles in Rust

The Parles compiler and virtual machine. It began as a conversion of the
first implementation, which was in Python (see "The Python implementation"
below), and is now where the language is developed. No dependencies outside
the standard library; to make a program of the system out of a Parles
program, `clang` is needed as well (see "LLVM code"), or the compiler is
built with LLVM to carry and makes the program by itself (`cargo build
--features native`, see "A compiler that makes the program by itself"); and
so does the compiler in Parles, once it has been made a program that way.

## Build and run

```
cargo build --release
target/release/parlesc tests/programs/forward.par | target/release/parlesvm
```

`parlesc [--fragment] [--llvm] [program.par]` reads a program from standard
input, or from the file named as its argument, and writes the compiled
program to standard output: the program for the machine, or with `--llvm`
the same program as LLVM code (see "LLVM code" below). A `parlesc` that was
built with the feature `native` also makes the program of the system, with
nothing else: `parlesc [--fragment] [-O0|-O1|-O2|-O3] [-c] -o program
[program.par]` (see "A compiler that makes the program by itself"). The
options are in any order, before the name of the program or after. The files that the program imports (`#import`, see
"Modules" below) are looked for from where that file is, or from the
working directory if the program comes from standard input, and are
compiled into the one program that is written. An error goes to standard error as `Type error: ...` or
`Syntax error: ...`, with exit status 1. The compiler runs the statements of
a program that are outside all brackets (see "Initialised values" below), so
what would stop the program there stops the compiler, in the same way:
`Initialisation error: division by zero`, or `Initialisation failed: ` and
the message of the program's own `fail`.

`parlesvm [program [input [argument ...]]]` reads a compiled program the
same way and runs it. Its exit status is the number that the program's
`main` left, as much of it as the system takes, or 0 if the program has no
`main`. A failure at run time (`VM: division by zero`, `VM: integer
overflow`) goes to standard error after whatever the program printed, with
exit status 1. So does the message
of the program's own `fail`, without the `VM:`.

What the program gets from `read` is the file named as the input, or else
what is left of standard input. That is nothing when the program itself was
piped in, so a program that reads is run from a file, or with `-` for the
program and a file for the input:

```
target/release/parlesc tests/programs/scan.par > scan.code
target/release/parlesvm scan.code < tests/programs/scan.input
target/release/parlesc tests/programs/scan.par | target/release/parlesvm - tests/programs/scan.input
```

The arguments of `main` are the command line from the name of the program
on, as it was written: `parlesvm args.code - alpha beta` gives it 4, the
strings `args.code`, `-`, `alpha` and `beta`.

With `--fragment` as their first argument both work on a fragment: code that
may leave things on the stack, with no `main`, as programs were before they
had one (see "Programs" in the top-level README, and "Programs and
fragments" below). `parlesvm --fragment [program [input]]` prints the stack
the fragment leaves as `Final Stack: [...]`, top first (a stack in a type is
written the other way, top last):

```
target/release/parlesc --fragment < ../tests/test11.par | target/release/parlesvm --fragment
```

With the environment variable `PARLES_TIME` set, `parlesc` reports the time
each pass took on standard error, running the program's statements
(`initialise`) among them.

## Tests

```
cargo test
```

The tests of the language itself are of fragments (`parles::compile_fragment`
and the `run` functions of `vm.rs` that return the stack): they say what
type a piece of code has and what it leaves. `tests/structure.rs`, the
programs of `tests/programs`, `tests/initialise.rs` and part of
`tests/selfhost.rs` are of programs.

* `tests/types.rs`: the cases of the type tests that the Python
  implementation had (inferred type or
  rejection, and the stack the VM leaves), and a few more for syntax errors,
  run-time errors and the cases listed under "Differences" below.
* `tests/structure.rs`: programs. What the statements outside all brackets
  may do, with the message for each way of doing something else; `main`,
  its arguments and its status, and the words called `main` that are not
  called; printing and reading before `main`; and the types declared for
  words with `#type`: each program with what it prints and its status, how
  it is stopped, or the compiler's message.
* `tests/initialise.rs`: what the compiler makes of the statements outside
  all brackets, which it runs. Some sixty programs that do all their work
  there (`tests/initialise.cases`: values of every kind made there and used
  by `main`, and everything that can stop a program), each with what it
  prints and its status, which are what they were when the machine ran the
  statements, or the compiler's message; the text of the values, object by
  object; and what the machine says to values that no compiler writes.
* `tests/syntax.rs`: the syntax that the first implementation did not have
  (see "Beyond the first implementation"): type, final stack and output of each
  program, or the compiler's message.
* `tests/bindings.rs`: bindings in the value of a binding
  (`\a \b f x; ...`), in the same form.
* `tests/data.rs`: declared types (`#type`, constructors, fields, `#struct`,
  `#match`), in the same form, and the compiled form of a `#match`.
* `tests/literals.rs`: tuples, vectors and maps (`#(...)`, `#[...]`,
  `#{...}`), in the same form; their compiled form; and what the machine
  does with a literal that is not well formed.
* `tests/collections.rs`: the words that take them apart (`at`, `get`,
  `has`, `size`, `#0`, `#1`, ...) and `put`, in the same form; their
  compiled form; maps made from one another with `put`;
  what the machine does when they are given something else; and keys found
  among many.
* `tests/cursors.rs`: going through a vector or a map (`iter`, `done`,
  `next`), in the same form; the compiled form; what the machine does when
  the words are given something else; a map of 20,000 keys gone through in
  order; and cursors inside what cursors go through, 100,000 deep.
* `tests/overloading.rs`: several words of one name: which one a use means,
  by the types and the number of the arguments, a written type and the
  result; uses that wait; words of one name that use each other; and the
  messages for a use that nothing fits or that is ambiguous.
* `tests/modules.rs`: `#mod`, `#export` and `#import`, with files that are
  imported: what is in scope where and under what name, words of one name
  from several modules, types and constructors of modules, the one `main` of
  a program, and the messages; modules in fragments; and 2,000 modules.
* `tests/io.rs`: `read`, `length`, `char-at`, `slice`, `=` and `fail`: each
  program with its input, and what it leaves and prints or how it stops.
* `tests/selfhost.rs`: the compiler written in Parles (see "The compiler in
  Parles" below) against this one, on the test programs and fragments, on
  some fifty programs about what `tests/structure.rs` is about, on the
  programs of `tests/initialise.cases`, and on fragments that are rejected,
  each as a fragment and as a program; and, in a release build only, on
  itself.
* `tests/deep.rs`: programs of 10,000 statements, compiled and run on a
  thread with a 512 KiB stack; and stacks 100,000 values high (4,000 in a
  debug build).
* `tests/programs.rs`: every program in `tests/programs`, and every
  fragment in `../tests` and in `tests/fragments` (with `--fragment`),
  through the two binaries, against its `.expected` file. A program with an
  `.input` file beside it reads that, and the lines of an `.args` file are
  its arguments; a status that is not 0 is the last line of what is
  expected. `PARLES_UPDATE=1 cargo test` rewrites the `.expected` files.
  The fragments in `../tests` are those of the first implementation; the
  ones that use anything newer are in `tests/fragments`.
* `tests/llvm.rs`: programs as LLVM code (see "LLVM code" below). The code
  that the compiler in Parles writes with `--llvm` is what this one writes,
  for the test programs and fragments, for some two dozen programs about
  what the code is made of, and in a release build for the compiler in
  Parles itself; what the code of small programs says, line by line; and,
  where there is a `clang` of LLVM 18 or later (`PARLES_CLANG` names
  another one), every test program and fragment compiled, linked and run
  against its `.expected` file, each thing that stops a compiled
  program with what it says, and programs about what the code does by
  itself (numbers at their ends and of both signs, a stack higher than its
  first room, registers and variables that hold one value after another,
  variables five scopes out) against what the machine does with them.
  Without a `clang` those three tests pass and say that they compiled
  nothing.
* `tests/native.rs`: programs that the compiler makes by itself, which are
  tests only of a crate built with the feature (`cargo test --features
  native`). Every test program and fragment made with `parlesc -o`, with
  `-O0` and as it is made when nothing is said, and run against its
  `.expected` file; what stops such a program, at each `-O`; the options,
  and what is said of those that do not go together and of a file that
  cannot be written; that the compiler leaves no file of its own behind;
  and, where there is a `clang` of the LLVM that the compiler has
  (`PARLES_CLANG`), that the object file of each test program is to the
  byte the one that `clang -c` writes of the code, at `-O0`, `-O1` and
  `-O2`. Then programs that make programs: one that gives its arguments to
  `native` makes the program and the object file that `parlesc` makes, to
  the byte, says why when it cannot, and on the machine has nothing to make
  them with; and (release build) the compiler in Parles, made a program,
  writes of itself what `parlesc` writes of it, makes itself to the byte,
  and makes of every test program and fragment the program that `parlesc`
  makes, to the byte, or says what `parlesc` says. Without the feature,
  `tests/llvm.rs` has what such a compiler says of `-o`.
* Unit tests in `src/format.rs`: each directive against what C prints.

## Layout

| | |
|---|---|
| `src/parser.rs`      | tokenizer and parser                        |
| `src/ast.rs`         | syntax tree; flattened form for the back end |
| `src/types.rs`       | types                                       |
| `src/modules.rs`     | modules: taking them out of the tokens, reading imported files; the names in scope that the marks left behind act on |
| `src/alphavary.rs`   | unique names; scope of words; the candidates of overloaded references |
| `src/simplify.rs`    | merging scopes; flattening                  |
| `src/typechecker.rs` | type inference                              |
| `src/data.rs`        | declared types: constructors, fields, their numbers |
| `src/builtins.rs`    | code and types of the built-in words        |
| `src/codegen.rs`     | code generation                             |
| `src/program.rs`     | instructions, quotations, initialised values, the text format |
| `src/format.rs`      | printf directives: parsing and formatting   |
| `src/compiler.rs`    | the pipeline, linking, running the statements of a program |
| `src/vm.rs`          | the machine, writing down and making the initialised values, and the loader |
| `src/llvm.rs`        | a compiled program as LLVM code, and the operations that the code does by itself |
| `src/vm/rt.rs`       | what a program compiled to LLVM code runs on: the stack, and the machine's operations as functions of a library |
| `tools/llinline.py`  | writes the operations that the code does by itself from `src/llvm.rs` into the compiler in Parles |
| `src/native.rs`      | programs of the system made without `clang`: the load (the library and LLVM, as bytes), loading LLVM from it, the object file and the program of the LLVM code, where the system keeps what a program is linked with |
| `native/shim.cpp`    | the two things that are asked of LLVM and of its linker, in C++ as they are: with the feature `native`, part of the load |
| `build.rs`           | with the feature: makes the load (links `native/shim.cpp`, LLVM and LLD into a shared library, and builds the library of compiled programs); nothing without it |
| `src/bin/parlesc.rs`, `src/bin/parlesvm.rs` | command line           |

## Beyond the first implementation

The top-level README describes these; the first implementation, in Python,
had none of them.

* Strings have escapes and `printf` directives. A literal with directives
  compiles to the instruction `s = fmt "<format>`, which pops one value for
  each directive (the first directive's first) and pushes the result. A
  literal without directives is still `s = mov "<text>`.
* `read`, `length`, `char-at`, `slice` and `fail` (instructions `read`, `len`,
  `char`, `slice` and `fail`; `slice rN rM` takes the string and the first
  position from its arguments and pops the second position from the stack),
  and `=` on values of any one type, where it used to be for
  numbers; the instruction is still `eq`. The machine keeps a string as
  UTF-8. The first time a string that is not all ASCII is measured or
  indexed, the offset of each of its characters is noted, so `char-at` takes
  the same time at any position: a loop over every character of a 4,000,000
  character input takes 4.1 s, ASCII or not, and 1.0 s for 1,000,000.
  Comparing values of declared types does not recurse (two lists of
  1,000,000 items compare with a 1 MiB stack).
* `#;` comments. They are removed from the token list before parsing, so
  they cost the later passes nothing. What is removed is the node after the
  `#;`, or the operator after it, alone.
* `#t`, `#f`, `and`, `or`. The first two are `s = mov #1` and `s = mov #0`;
  the others are the new instructions `and` and `or`.
* Declared types: `#type`, `#struct`, `#match`. See "Declared types" below.
* Tuples, vectors and maps: `#(...)`, `#[...]`, `#{...}`. See "Literals"
  below.
* Tail calls from every branch. A call is a tail call if nothing but jumps
  to the end of the quotation follows it, which is the case for a call that
  ends either branch of an `if`, or an arm of a `#match`, that ends a
  function. (Only a call that was the very last instruction used to be one,
  and in the code of `if` that is the one in the else branch: a loop that
  recursed in its then branch kept a frame for every round. Three million
  rounds: 658 MB before, 2 MB now.)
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

  One thing still grows faster than the nesting, and one no longer does:

  * A recursive word defined inside a recursive word. The type of a
    recursive word is found by inferring its quote twice, and each time the
    words defined inside it would be inferred again: time that doubles with
    each level. They are not. A set of words whose quotes refer to nothing
    outside themselves that varies (a variable whose type is not settled, a
    word whose type is only assumed so far, or a word whose type was worked
    out from such things) has the same types every time, and they are kept
    and used again. A set that does refer to such things is inferred apart
    from them the second time it is met, with stand-ins for the types of
    what it refers to, and its types are kept together with what they were
    worked out from; they are used again wherever the surroundings have
    types of the same form (see "Kept types" in `typechecker.rs`).
    Recursive words nested 100,000 deep compile in 7 to 14 s and 0.8 to
    1.1 GB, whether they use only their own arguments, words from outside
    the nest, or the argument of the word around them; that last case took
    0.7 s at 14 levels and doubled with each level before.
  * A program that leaves n values on the stack, or takes n, has a type
    with n items, and each step of inference used to copy the items of the
    stacks it matched and look through them: `1 1 1 ...` took time and
    memory quadratic in its length. That had to do with the height of the
    stack, not with nesting, and is gone: see "High stacks" below.

  One kind of program had no bound at all. The type of a recursive word
  without a declared type is found by assuming one, inferring the quote,
  and assuming what was found if that is something else, up to eight times.
  Where a word is applied to its own result (`\f [c -> if c [f f]]`) the
  type found has the type assumed at every row variable of the type
  assumed, so its size is the square of the size before: 25, 77, 561 and
  24,677 characters as written for a word found by mutating programs, and
  the fifth pass ran until the machine was out of memory. No type is that
  big for a reason: the types of ordinary code are as big as the stack is
  high or the brackets are deep. So while a word's type is one that a pass
  found, a type that is made of more than 131,072 types, and 4 more for
  each word, literal and bracket of the program, ends the inference with
  the message that the eighth pass would give, "Cannot infer a type for the
  recursive word(s) f; declare one" (`GUESSED_SIZE` in `typechecker.rs`).
  Types are counted as they are copied, looked through for variables and
  matched, since most of such a type is never written out: it is in the
  values of variables that are each used in many places. The programs above
  are rejected in 0.02 to 0.15 s and 16 to 32 MB. A program that is 1,200,000
  quotes deep inside a recursive word, whose type is as deep, compiles as
  before, which is what the part of the bound that grows with the program
  is for.

## Programs and fragments

A program's statements outside all brackets only bind names, and its `main`
is called when they have run; a fragment is code like the contents of a
bracket. The language is in the top-level README ("Programs"). The compiler
has both as modes of one pipeline (`compiler::compile` and
`compile_fragment`, `parser::Mode`), which differ in three words that the
parser puts into a program. A source word cannot have a colon in it, so they
cannot be written, and they are found only in the code outside all brackets.

* **The parser** puts `:^` before the first statement, a word `:; names`
  after each statement outside the brackets, `names` being what the
  statement binds, and `:main` at the end. No word follows a statement that
  is nothing but the definition of a word, `\name [...]`: a quote that is
  bound leaves the stack as it was whatever is in it, and a word between two
  definitions would part the group they make (see "Recursion"). Since the
  statements after a definition are inside the block that binds the word,
  where inference starts on a stack it knows nothing about, the first
  statement after a definition that is not another has `:^` before it.
  `#type name : type` goes on a list of its own, `ast::Program::words`.
* **`alphavary`** finds the definitions outside the brackets of the words
  with a declared type before it renames anything: a statement that binds a
  name is a block that holds the statements after it, so the program's own
  line is what runs last at each level. Such a word has its new name from
  the start, with the program's first statement in its scope; its binder is
  given the declared type, which makes it a signature like any other. The
  parser's `:main` becomes `:main name`, with the name that `main` has
  where the program ends, if it has one.
* **The type checker** looks a name up among the declared words after the
  variables in scope and before the built-in words, so nothing else changes
  for a word used before its definition: the declared type is closed, like a
  built-in word's, and the definition is checked against it when its group
  is reached.

  The stack that the program starts with is a row variable, the _ground_.
  `:^` takes any stack and leaves the ground. `:; names` takes whatever
  stack there is, which is noted, and leaves the ground, so each statement
  starts from the empty stack whatever the one before it did, and one
  mistake is one message. If the ground has been given items by then, the
  statement before took something (`... takes values from the stack`). What
  a statement _left_ is not looked at there but when the whole program has
  been inferred, by going through the noted stacks in order (`grounded`): a
  statement that binds names is its value followed by a block of everything
  after it, and the value is joined to the block, and so to the names, only
  when the block is done. The stack noted should then be the ground: more
  items is a statement that left values, fewer one with a name and no value
  for it.

  `:main name` is the call of that word on the ground, with a `i64` and a
  `(vec str)` on it, to leave a `i64` on top of any stack at all (a new
  row variable, not the ground: what `main` leaves under its number is not
  looked at, and stays on the stack when `exit` ends the program), inferred
  as any call is. If it does not fit, or fits only by taking items from the
  ground, what it changed is undone (`undo`) and the program has no `main`. Afterwards the words are
  replaced in the tree: `:^` and `:;` by nothing, `:main` by `:args name
  :exit`, or by nothing.
* **The machine** has two instructions for the call. `n = args` pushes the
  number of arguments and then the arguments, and ends the initialisation:
  until it, a program that comes to `print` or `read` is stopped. `n = exit
  rN` ends the run with the status in the register. Reading a variable that
  has not been bound gives nothing, as it always did, and calling nothing is
  how a word with a declared type is found to have been called before its
  definition was reached. Run as a fragment (`run`, `run_program`,
  `run_with`), the machine is as it was, and returns the stack.

```text
s = clos [0]0        \main [argv argc -> 0]
r2 = pop
n = args             the number of arguments and the arguments
n = call r2
r0 = pop
n = exit r0
```

That is the code the code generator makes. It is not what `parlesc` writes:
the compiler runs it as far as `args`, and writes what is there then.

### Initialised values

The last pass of the compiler, for a program, is to run it
(`compiler::initialised`, `vm::initialise`): the code above, on the machine,
in a mode in which `args` ends the run. Up to there the program is being
initialised, so a `print` or a `read` stops it, as does anything else that
stops a program, and that is the compiler's error (`Error::Init`, or
`Error::Failed` for the program's own `fail`). A fragment is not run.

At `args` the instruction that follows is the call of `main`, and its
argument is `main`: a closure. What is written is that closure and
everything that can be reached from it (`vm::Shot`), as lines of two kinds
(see `program.rs` for all of it):

```text
2                    \limit 10; \squares #[1 4 9]; \square [n -> * n n]; \big square limit;
e 1 0 @0 #100 @1     \show [i -> print "%d of %d" (squares.at i) big]; \main [argv argc -> show 2; 0]
o v #1 #4 #9
o c 0 1
o c 1 1
q 3 0 0              show
...
q 2 0 0              main
...
q 1 0 0              the quotation to start in
n = args
n = call @2
r0 = pop
n = exit r0
```

* An **object** (`o`) is a closure, a value of a declared type, a tuple, a
  vector, a map or a cursor. Objects are numbered in the order of their
  lines, and each refers to the ones before it by number (`@0`); numbers
  and strings are written where they are used. A value is written down
  after everything in it. Values cannot be changed, so nothing can tell two
  that are equal apart, and there is one object for them: a vector that is
  in a tuple twice is written once, and so is one that was made twice. So a
  value that holds itself forty times over, `\a1 #[a0 a0]; \a2 #[a1 a1]`
  and so on, is forty lines and not 2^40. (This is done by the address of a
  value, which is quick, and then by what is in it.) A map is its keys and
  what they stand for, in the order of the keys, not the shape of its tree.
* An **environment** (`e`) is the variables that a call left behind for the
  closures made during it: here the program's own, with `squares`, `big`
  and `show` (`limit` and `square` are in registers, which are gone).
  Environments can be changed, and closures made in them see the change, so
  each is itself and is written once, with its number, its access link and
  its variables. The number is the place of the environment among all that
  the machine has made (`Env::id`; the global one, which holds the
  quotations, is 0). That is new: functions that are the keys of a map used
  to be in the order of their addresses, which meant nothing and could not
  be written down, and are now in the order of their quotations and then of
  these numbers, which is the same when the program is run as it was when
  it was compiled. A machine that starts from such values goes on numbering
  after the greatest of them. An environment that is reached is written
  for its place among the access links, with as many variables as it has,
  but a variable has its value there only if code that is left can refer to
  it; the others are written `-`, as variables that were never bound, and
  what only they held is not in the program (see "Variables that nothing
  refers to" below).
* The **quotations** are those that can still be called: the ones that the
  closures among the objects are of, and the ones that those make closures
  of, and so on. They keep their order and get new numbers, in the `clos`
  instructions and in the objects (`square` was number 0). After them comes
  a new one, which is where the program starts: `args`, the call of the
  object that is `main` (`@N`, a new kind of argument), and `exit`.
* A program without a `main` has nothing that can be reached, and is one
  empty quotation, whatever its statements worked out.

`vm::restore` makes the values again when the machine starts, objects first
and then what the environments hold, from an image that it uses up
(`run_main_once`, which is what `parlesvm` calls), so that a large one is
not in memory twice.

Everything here is done from a list of what is still to do and not by
recursion, as in the rest of the machine: a list of a million items is a
million objects, each referring to the one before.

What it costs and saves, measured (release build, one machine): a program
that makes a list of 1,000,000 numbers and a map of 200,000 strings in its
statements took 1.9 s and 168 MB every time it was run. It now takes 2.3 s
and 450 MB to compile, to a text of 25 MB, and 0.7 s and 300 MB to run. A
program whose statements do little is where it was: the compiler in Parles,
whose statements are four tables and its words, is one environment and 677
objects, 644 of them the words.

#### Variables that nothing refers to

A scope keeps a variable in its environment because some quote in it refers
to the variable. When the statements have run, many of those quotes can no
longer be called: a word that was only used to work something out, and with
it everything that only that word referred to. In

```
\tmp #[1 2 3]; \helper [* 2]; \n helper size tmp; \unused [x -> helper x];
\main [argv argc -> n]
```

`helper` is in the environment because `unused` refers to it, and `main`
can reach the environment, since `n` is there. But nothing that is left
calls `unused`, so nothing refers to `helper`: the program is `e 1 0 - #6`,
the closure of `main` and its quotation, where it used to have `helper` as
an object and a quotation too.

`vm::reached` finds the variables that count. The code that can still run
is that of `main` and of the closures which that code makes, and of the
closures that are the values of the variables it refers to, or are in those
values, and so on from there: a closure is reached through such a variable
and through nothing else. Which variables a quotation refers to is in its
instructions (`[links]index`: so many access links up from the environment
it runs in), and where it runs is known: in the environment of its closure,
or in a new one linked to that, and the closures it makes are linked `dskip`
links up from there in turn. So code is looked through as a quotation, an
environment that exists, and the number of environments not yet made that
it runs below that one, each such triple once; a variable of a new
environment is of no concern, and one of an existing environment is
written with its value, which is then looked through for closures. All the
instructions of a quotation count, whether or not they can be reached.
Nothing else changes: the environments keep their numbers, their links and
their lengths, so the code refers to the variables as it did, and the
quotations that are left are found as before, from what was written.

Measured on the programs of `tools/fuzz` that compile (the build before
against this one): of 3,163 programs that do the work of a generated
fragment before `main`, 1,171 are smaller, and the texts together are 79%
of what they were, with 36,764 quotations for 46,369; of 2,579 that bind
what a fragment leaves and print it, 1,040 are smaller, together 31%; of
2,332 with modules, 224, together 98%. None is larger. The compiler in
Parles is what it was, to the byte: `main` reaches every word of it.

What was checked: `rundiff.py`, the build before against this one, on
38,133 programs (those above, mutations of the seed programs of `init`,
`structure` and `modules`, to which two dozen about this were added, and
the programs at the edges): all do what they did, but for 2 whose
statements never end, which ran out of time in one build and out of memory
in the other. And the compiler in Parles, which does the same (see "The
compiler in Parles"), writes the same text for each.

#### What was checked

With `tools/fuzz` (see its README):

* That a program does what it did. `rundiff.py` runs each program through
  the build from before this (which ran the statements each time the program
  started) and through this one, and compares what is printed, the status
  and what stops it, a message from the old machine counting as the same
  message from the new compiler. On 39,330 programs,
  of which 8,967 run, 2,655 are stopped (nearly all before `main`) and 11
  never end: none differs.
* That the values are written as the compiler in Parles writes them, which
  runs the statements on a machine of its own (see "The compiler in
  Parles"): `selfdiff.py`, on the same 39,330. For the 8,984 that
  compile the two texts are the same, byte for byte, and for the 2,639 that
  are stopped the two messages are.
* That a fragment is compiled as it was: `diff.py` with `--fragment` on 18,911 fragments
  gives the text or the message of the build before for every one.
* That nothing accepted goes wrong: `run_programs.py` with a debug build of
  the compiler, on 30,399 of the programs: none is stopped, before `main`
  or after, for a reason that types rule out, and no assertion fails.

The programs are of three kinds: mutations of some sixty programs written
about this (`gen_mutate.py COUNT SEED init`: every kind of value made before
`main` and used by it, and every way of being stopped); programs made of the
generators' fragments by binding what the last statement leaves and having
`main` work it out again and compare (`gen_init.py`), which is a test that
needs no other build, since the status says whether the two were equal; and
programs at the edges of arithmetic, formats and the messages that show a
value (`gen_init.py --edges`), where the compiler in Parles has code of its
own for what the machine does.

The fragments are what the tests of the language and the tools in
`tools/fuzz` work on, since a fragment shows what it worked out: compiled as
a fragment, a source gives the text it gave before there were programs
(checked on 13,881 fragments from the generators: one differs, in the
message for `#type p : x`, which used to be a syntax error of another kind).
`gen_program.py` makes programs of fragments, `gen_mutate.py ... structure`
writes programs about all this, `run_programs.py` runs what is accepted and
`selfdiff.py` compares this compiler with the one in Parles; see
`tools/fuzz/README.md`.

### Words of one name

Words of one name and different types do not hide each other (see
"Overloaded words" below). They meet programs in three places.

* **`main`.** `:main` is given every word called `main` that is in scope
  where the program ends, the innermost first: the candidates that a
  reference to `main` there would have (`alphavary::candidates`). With one,
  the call is tried as described above. With several, each is tried in the
  same way, and what the trial found out is forgotten again: none can be
  called so, and the program has no `main`; one can, and it is the `main`;
  more than one, and the program is rejected (`A program has one main: 2
  words called main can be called ...`), whether or not one of them takes
  what another takes or is the more specific. A program has one `main`,
  with what its imports bring in counted (see "Modules"). So a `main` of
  another type is no more in the way of the program's than it is in the way
  of anything else, and can itself be called from it. A value called `main`
  hides the words, as values do.
* **Declared words.** A word with a declared type is a candidate like any
  other definition, and one whose type is known from the start, in every
  pass over a set of recursive words. It has one declaration and one
  definition outside the brackets, so it is not yet one of several words of
  its name there: `#type show : ...; \show [...]; \show [...]` is "defined
  more than once", though inside a bracket a word of the same name stands
  beside it. The rule that fits the rest is a declaration for each word,
  told apart as the words are, by what they take, with each definition
  belonging to the declaration that takes the same; "declared twice" and
  "defined more than once" would then be errors only for the same input
  stack. That is not done.
* **The stack outside the brackets.** A use that waits because the depth of
  the stack is not known is settled when the program ends, as before, and
  the ground is by then what is under it. The statements' stacks are
  therefore looked at twice (`grounded`): before the end is settled, when
  a stack of which nothing is known yet is passed over, and after, when it
  is held to the ground. (Looked at once, before, a statement `f` with two
  words `f` was told that no `f` takes nothing and leaves nothing; it is
  now told that it leaves a value.)

## Declared types

The language is described in the top-level README. This is how it is
compiled.

* **The parser** reads a declaration into a list of its own (`ast::TypeDecl`);
  it is not part of the code. An arm of a `#match` and the value of a field
  of a `#struct` are lines like the contents of a bracket, read by the same
  loop. `#struct c {f : v ...}` becomes the values, each in a scope of its
  own (`ScopeKind::Value`: takes nothing from outside, leaves one value),
  followed by `ast::Build`, which `alphavary` replaces with a block that
  binds the values and calls the constructor: `{f.. -> c f..}`.
* **`data.rs`** checks the declarations against each other and numbers the
  constructors and the field names.
* **The type checker** gives a declared type the form `Type::App`: a name
  and a type for each parameter, equal to another if both are. Constructors
  and the fields that one type has are words in the outermost environment,
  beside the built-in ones. A field name that several types have has no type
  of its own: a reference to it takes a value of an unknown type and leaves
  another, and the two are put on a list. Wherever types are generalised the
  list is gone through; if the first type is known by then, the second is
  that type's field, and otherwise both stay ungeneralised (one type for
  every use) until something settles them. What is still unsettled at the
  end of the program is an error. The arms of a `#match` are inferred like
  scopes that run in place, each given the fields of its constructor, and
  all made to leave the same stack.
* **The code generator** puts the arms in the function they are written in:

  ```text
  r0 = pop              the value
  n = jtag r0           skip as many instructions as its constructor's place
  n = jmp #2            to the arm for the first constructor of the type
  n = jmp #7            to the arm for the second, and so on
  r2 = fld r0 #0        an arm: the fields that it binds go to its variables,
  s = fld r0 #1         the others on the stack
  ...
  n = jmp #7            to the end (not after the last arm)
  ```

  With one arm there is no table. A constructor is `s = new #C`, which pops
  the fields, and a field word is `r0 = pop`, `s = get r0 #F`, where `F` is
  the number of the field's name: where the field is kept is looked up in
  the constructor of the value, which is what lets one word serve several
  types.
* **The compiled program** lists the constructors after its first line, one
  `d name place fields...` for each, a field being the number of its name or
  `-`. A program that declares no types has no such lines and is the text it
  always was. `Compiled::serialize`, `vm::load_program` and
  `vm::run_program` handle both kinds; `serialize`, `vm::load` and `vm::run`
  are for programs without declared types.
* **The VM** keeps a value as its constructor and its fields
  (`Value::Data`), reference counted. Values cannot be changed and so never
  form cycles. They are freed, with the environments, from one work list: a
  list is as deep as it is long. The final stack shows a value as
  `(cons 1 (cons 2 nil))`.

Measured with a 1 MiB stack: `#match` in an arm of `#match`, `#struct` in a
field of `#struct`, and a type in a type (`(opt (opt ...))`, in a declaration
and as the type of `some some ... none`), each 100,000 deep, compile in 0.2
to 11 s and run; a list of a million items is built, counted, printed and
freed in 2 to 3 s.

`tools/fuzz/sound.py` checks the type checker from the outside: it compiles a
file of programs with a debug build, in which the checker's own assertions are
on, runs every program that was accepted, and reports any that the VM stops
for a reason that types should rule out. `tools/fuzz/gen_data.py` writes such
files. See `tools/fuzz/README.md`.

## Literals

`#(...)`, `#[...]` and `#{...}` are described in the top-level README. This
is how they are compiled.

* **The tokenizer** makes one token of `#(`, `#[` and `#{`, as it does of
  `#;`: only where the `#` is the whole of the word before the bracket, so
  `# (` and `x#(` are what they were. **The parser** reads the contents as it
  reads those of any bracket, into a scope of a kind of its own
  (`ScopeKind::Tuple`, `Vector`, `Map`), which ends at the plain closing
  bracket and has no argument list.
* **`merge`** leaves these scopes alone. (It moves the arguments of a block
  that runs first in a scope to that scope; here they would be taken from
  outside the literal, and the type checker is to find that.)
* **The type checker** infers the contents like those of a block and then
  looks at their effect (`Checker::collect`): they may take nothing, and
  what they leave must be known to be so many values on top of the stack
  they began with. Each value is given a type variable of its own, as an
  argument of a constructor is, so that a quote in a literal has a single
  type; for a vector the variables are made equal, for a map every other
  one. The types are `Type::App`, like declared types, under the names
  `tuple` (with any number of arguments), `vec` and `map`, which is why
  those names cannot be declared.
* **The code generator** knows nothing of types, so it is not told how many
  values there are. The contents are code of the function they are written
  in, between two instructions:

  ```text
  n = mark              note how high the stack is
  s = mov #2            the contents
  s = mov #1
  s = vec               make a vector of what is above the mark: #[1 2]
  ```

  `tup` and `map` are the other two. Literals nest and call functions that
  have literals of their own, so the machine keeps the marks in a list.
* **The VM** keeps a tuple and a vector as a list of values that cannot be
  changed (`Value::Group`), reference counted, in the order they are written
  in, which is the order of the stack from the top down. A map
  (`Value::Map`) is a balanced search tree (AVL) of its keys, each with its
  value, in an order over all values of one type (`order` in `vm.rs`), with
  each key once. Its nodes are reference counted and cannot be changed
  either: `put` copies the nodes on the way from the top to the key, a
  couple of dozen for a million keys, and the map it leaves shares every
  other node with the map it was given (`insert`, with `Rc::make_mut`). So
  `key`, `has` and `put` take a number of steps that grows with the number
  of digits of the size of the map, and the maps a program makes from one
  another take little more room than the last of them. Two maps with the
  same keys and values need not be the same tree: `=` and the order of maps
  go through the keys of both in order. Building a map from a literal sorts
  its pairs; the sort keeps equal keys in the order of the stack, and the
  first of them stays. Functions have an order too (by where they are in
  memory), which means nothing but lets them be keys. Comparing, ordering,
  showing and freeing these values is done from work lists, as for the
  values of declared types; the nodes of a tree are freed from the same
  list, since what a key stands for can be a map again, to any depth.

Measured with a 1 MiB stack: tuples nested 100,000 deep compile in 0.7 s,
vectors in 1.6 s and maps in 1.8 s, in 100 to 210 MB, and run in 0.1 to
0.2 s; at 1,000,000 deep tuples take 9 s and 0.8 GB and vectors 19 to 33 s
and 1.0 GB. A program that compares two vectors nested 100,000 deep, and makes them
two keys of one map, runs in 0.5 s.

A literal with many values leaves them all on the stack before they are
gathered up. That took time and memory that grew with the square of their
number; see "High stacks" below for what it takes now.

### The words that take them apart

`at`, `get`, `has` and `put` are built-in words with types like any other
(`builtins.rs`). `size` and the words `#0`, `#1`, ... are built in too, but
have no one type: `size` takes a tuple, a vector or a map, and what `#1`
leaves is whatever the tuple it is given has in that place. The type checker
treats them as it treats a field name that several declared types have
(`Taken`, `Pending`, `settle_fields` in `typechecker.rs`): a use takes a
value of a type not yet known and leaves one of another, and is settled
when the first turns out to be a type that will do, where types are
generalised or at the end of the program; one that nothing settles is an
error. They are found after the variables, constructors and fields of the
program (`Checker::collection_word`), so a program that had those names for
something of its own is what it was.

In compiled code each is one instruction, after the pops that bring its
operands to the registers. `#1` is `at` with the position in the
instruction:

```text
r0 = pop
r1 = pop
s = at r0 r1          the item of the vector in r0 at the position in r1
s = key r0 r1         what the key in r1 stands for in the map in r0
s = has r0 r1         whether the map has the key
s = put r0 r1         the map with the key standing for a value popped from the stack
s = size r0           how many items, or keys
s = at r0 #1          #1: the second item of the tuple in r0
```

(`get` is `key` there because `get` is the instruction that takes a field
of a declared type. `put` has three operands, and takes the last from the
stack itself, as `slice` does.) A map's keys are in a search tree, so `key`,
`has` and `put` find one by going down it, with the order that sorted them. `at` with a position that the
vector does not have, and `key` with a key that the map does not have, stop
the program: `at: no item 3 in a vector of 3 items`, `get: the map has no
key 'c'`.

### Cursors

`iter` makes a cursor at the start of a vector or a map, `done` says whether
a cursor is at the end, and `next` leaves the key and the value at its place
and a cursor at the place after. The type is `(cursor 'k 'v)`, a fourth
built-in type that takes arguments (`BUILTIN_APPS` in `data.rs`).

`done` and `next` have types like any other word. `iter` has none of its
own: it leaves a `(cursor i64 'a)` for a `(vec 'a)`, whose keys are its
positions, and a `(cursor 'k 'v)` for a `(map 'k 'v)`. It is a third kind of
`Taken`, settled as `size` is: when the type of its value is known, the
cursor type that goes with it is related to the type the use was given.

```text
r0 = pop
s = iter r0           a cursor at the start of the vector or the map in r0
s = done r0           whether the cursor in r0 is at the end
n = next r0           pushes a cursor at the place after, the value, the key
```

(`next` leaves its three results itself, as `dmod` leaves its two.)

In the VM a cursor is what it goes through and how many places are behind it
(`Value::Cursor`, `Cursor` in `vm.rs`), and cannot be changed: `next` makes
another. For a vector the place is the position. For a map it is the place
in the order of the keys, and the key there is found from the top of the
tree (`nth`): each node already had the count of the keys under it, for
`size`. So a step in a map takes as many steps of the machine as `get`
does, nothing is kept besides the map and a number, and a cursor is equal
to another, has a place in the order of values and is shown by way of those
two. A cursor holds the map it was made from, which `put` never changes, so
going through a map while making others from it goes through what was
there. `next` at the end stops the program: `next: the cursor is at the
end`. Cursors are freed from the work list like the other values that hold
values.

Measured (times in this build environment vary by a quarter from run to
run; each pair was run together): going through a map of 1,000,000 keys
with `next` and adding up the values takes 1.7 s, and looking each key up
with `get` 2.5 s; a vector of 200,000 numbers gone through ten times takes
2.2 s with `next` and 2.7 s with `at` and a counter. The compiler in Parles
compiles itself in the time it took before (13.8 s and 13.7 s). Of 33,000
programs made by `gen_mutate.py` from the group `cursors`, 1,926 compile:
none goes wrong when run, the debug build's checks hold on all of them, and
the compiler in Parles writes the same code for each; it gives the same
message for 9,800 rejected ones. On 19,844 older programs the compiler does
what it did, but for four that used `next` without binding it (the message
is another), and the machine runs the 3,467 of them that it was tried on as
before.

## Overloaded words

Several words may have one name; a use means the one that fits the stack it
is used on, and the most specific of those that do (README, "Overloaded
Words"). Nothing is looked up when the program runs: the compiler puts the
name of the word that is meant where the reference was.

* `alphavary` already knew the bindings in scope under each name. For a
  reference it now collects the definitions among them, out to the first
  variable that is not one, and adds the name itself if a constructor, a
  field or a built-in word has it. Where that is more than one word the
  reference is renamed `name::N` and the candidates are handed to the type
  checker (`Overloads`).
* In the type checker such a reference takes and leaves stacks that are not
  known yet, and goes on the list of uses to settle (`Pending`), as a use of
  a field that several types have does. `overlay` finds whether what a
  candidate takes can be laid on what the use is given, and whether that
  needs anything more to be known; it changes nothing and looks no further
  down the stack than the candidate reaches, so a use on a high stack costs
  what one on a low stack does. `decide` is the rule: none could fit, an
  error; one could, that one; otherwise one that fits and is more specific
  than every other that could, and until there is one the use waits.
* A use that waits is looked at again when one of the variables that the
  answer was found to depend on is given a value (`watch`, from the list of
  variables given values that `undo` uses), and wherever types are
  generalised, and at the end. Since a decision is only made when nothing
  that can still be found out would change it, when a use is looked at makes
  no difference to what it means.
* The words of a set that is being inferred have no types in the first pass.
  A reference that could mean one of them is left open in that pass, which
  then only supplies guesses; from the second pass on the guesses are the
  candidates' types. A set with overloaded references may take 16 passes
  where another may take 8.
* `set_types`, which gives the binders their types for the code generator,
  writes the chosen names. The back end and the machine know nothing of it.

`tests/overloading.rs` has the cases. The compiler in Parles does the same
with the plain algorithm, going through every waiting use after each piece
of code, and gives the same code and the same messages: on 35 fragments
written for this and 17,784 made from them by `gen_mutate.py` (group
`overload`; 2,411 compile, none goes wrong when run, and the debug build's
checks hold on all of them), on 10,759 older fragments, and on 9,744
programs (4,464 of the group `structure` and 5,280 about words of one name
in programs, `main` among them). On 15,594 older generated programs the compiler does what it did
before overloading for all but 107: 91 are rejected with another message, 10
that were rejected are accepted, one compiles to other code (a definition
with the name of a constructor), and five that were accepted are rejected,
each because an earlier word of the name of a later one also fits, or might.

The compiler in Parles, with 38 of its own definitions given 11 names (`ftv`
for types, lists of types and stacks, and so on), compiles to the same code
as it does under their 38 names, with the type of an argument declared in
two places and nothing else. This crate takes up to twice as long over that
version as over the other (0.16 s against 0.08 s). The compiler in Parles
takes seven to nine times as long over it (58 s against 9 s on a quiet
machine), most of it over uses that wait for a long time, which it looks at
again after every piece of code; it does not have the `watch` list. Over a
program without overloaded words both take what they took.

The time grows with the number of uses and no faster: 64,000 uses of an
overloaded word take five times as long as 64,000 uses of a word with one
definition where each leaves a value on the stack (1.2 s against 0.2 s),
six times where none does, and twelve times where they all wait for the
type of one argument.

## Modules

`#mod`, `#export`, `#import` and the names written `module::name` (see
"Modules" in the top-level README for what they mean). A module is a matter
of names and of nothing else: the statements of `#mod m { ... }` are
statements of the program where they are written, and the type checker, the
code generator and the machine know nothing of modules. Two places do.

**`src/modules.rs`, on tokens, before the parser** (`flatten`). The braces
of the modules are taken away; the files that are imported are read (by a
function that the caller gives: `compile_file`, and `parlesc` gives one that
reads the file system) and put in front of the program, each once and each
before the files that import it, so that a file sees nothing of its
importers; and the module statements become _marks_, statements of one word
that begins with a colon, which no source word does:

```
:mod k canon            the statements of module number k begin; what it
                        declares has names that begin with canon
:decl t+name c-name ..  the types, constructors and fields it declares,
                        exported (+) or not (-)
:end k name bits ..     they end; for each name that its statements bind and
                        export, a bit for each binding of it
:use n dst x origin * | = name ..
                        what module n exports comes into scope with dst
                        before each name; all of it, or what is listed
:export key ..          the names listed are exported under their last part
```

Paths of modules (`#import a::b`, and whether `geom` is a module in scope
or the file `geom.par`) are followed there, since which modules a module
exports can be told from the tokens. A file is known by its path as it is
written from the importing file, with `.` and `..` worked out (not by what
the file system says it is), so that the compiler in Parles, which has no
more than the text of a path, means the same file. A program with none of
the three words is not touched: it has no marks, and is compiled exactly as
before there were modules.

**Where names are looked up**, by a table of the names in scope that the
marks act on (`modules::Scoped`: a name's meanings, the innermost last, and
the order they were bound in). There are three of them: in the parser for
the names of types, and in `alphavary` for variables (the table it always
had) and for constructors and fields. `:end` takes the names bound since
`:mod` out of scope and keeps the exported ones as the module's; `:use`
binds what a module kept, under a prefix, which is all that `m::name` after
a module, `#import m` and `#import m as n` are. What a declaration in a
module declares has a name of its own for the rest of the compiler, the path
of its module and its name (`geom::shape`, `geom::circle`), which is also
how messages name it; in the file that is compiled that is the plain name.
A name that is looked for and not in scope is passed on as one that nothing
has (`name::`), so that it cannot be found by what happens to be the name of
something in a module that was not exported or imported.

What else changed:

* A word may have `::` in it, between two of its parts (`tokenize`); such a
  name cannot be bound or declared.
* The name that `alphavary` gives an overloaded reference is `name!N` (it
  was `name::N`).
* Two imports that bring words of one name which take the same: each
  candidate of a reference has the number of the import that first brought
  it out of a module (`alphavary::Origins`), a candidate does not hide one
  that another import brought, and a use that would mean one of the two is
  an error (`Verdict::Clash` in the type checker).
* A program has one `main` (`find_main`): each word called `main` is tried,
  and more than one that can be called is an error. Before, the call chose
  among them as a call of an overloaded word does.
* `read-file`, the instruction `file`: for the compiler in Parles, which
  reads the files that a program imports with it.

Nothing here recurses on the depth of modules in modules or of imports, and
each file is a list of tokens gone through once (`tests/modules.rs` has 2,000
modules one inside the other, and 2,000 one after the other).

What there is not: separate compilation (a program is compiled whole, with
all it imports, and a file without a `main` compiles to a program that does
nothing but its initialisation); `#mod` and `#import` inside brackets; a
name for the built-in words.

## High stacks

Code that leaves n values on the stack (a literal of n values, `1 1 1 ...`,
n statements that each leave something) has a type with n items, and the
type checker joins the effect of each piece of code to the effect of all
those before it: what they leave is matched with what the piece takes, and
the rest becomes the value of the piece's row variable. It used to go
through that rest every time, to copy it, to look for the row variable in
it and to lower the levels of the variables in it. A vector of 1,000
numbers compiled in 0.07 s, of 4,000 in 1.1 s and 190 MB, of 8,000 in 5.4 s
and 755 MB. Now ("High stacks" in `typechecker.rs`):

* Two stacks are matched from the top down, as far as both have items, and
  what is under them is not looked at. The value of a row variable is what
  was left as it was found, a few items on another row variable, and not a
  copy of the whole stack; where what is left is part of the value of a row
  variable (a word that leaves n values, which are then taken one by one),
  that variable is made two of.
* The row variable of the piece is not looked for in its value where it
  cannot be: it was made after the piece was begun, everything written in
  the value was made before, and nothing made before has come to stand for
  it since. The checker keeps the least variable that was given a value
  with a younger variable in it; if there is such a one, it looks through
  the values that the old variables were given since the piece was begun,
  if they are few. Otherwise it looks, as before.
* Levels are lowered only as far down the stack as there can be any to
  lower: nothing in the value of a variable is above the variable's level.
* A second cost of the same size had nothing to do with stacks. A variable
  of the program whose type is not known where it is used (`\x 5;` is one
  until the end of its scope) is made equal to a new variable at every use
  that takes anything, and those came to stand each for the next: n
  variables in a row, gone along from the start each time. `\x 5; #[x x x
  ...]` with 16,000 uses took 8 s for that alone. Now a variable in such a
  row has a short cut to one further along ("Short cuts").

Which variable is given which value is exactly what it was, so the types
found are the same down to the names of their variables, and the messages
too: of 53,000 programs from the generators in `tools/fuzz`, none compiles
to anything else or is rejected with another message than before (but for
the ones that used a word that is now built in). In a debug build the
checker also does what it now leaves out, in programs that are not long,
and stops if anything comes of it.

Measured (user time, peak memory):

| | before | now |
|---|---|---|
| a vector of 8,000 numbers | 2.3 to 5.4 s, 755 MB | 0.05 s, 7 MB |
| of 100,000 | | 0.5 s, 56 MB |
| of 1,000,000 | | 6 s, 0.6 GB |
| `\x 5; #[x x x ...]`, 16,000 | 8.5 s, 2.3 GB | 0.04 s, 12 MB |

and 20,000 of each of these in 0.05 to 1.1 s and 15 to 85 MB: strings,
sums, tuples, brackets, quotes, calls of a word, constructors, `#struct`s,
the pairs of a map, `dup`s, values dropped or added up one by one after
they were pushed, and the values that one word leaves, dropped one by one.
`tools/fuzz/depth.py` has four shapes for this (`high-values`,
`high-computed`, `high-taken`, `high-unknown`), and `tests/deep.rs` compiles
100,000 of each kind.

What still grows with the square of the height: a piece of code that is
not new (a word whose type is only assumed, in its own definition, or a
function held in a variable) joined to a high stack is looked for in it as
before, and so is one that many old variables were given values in.

## The compiler in Parles

`../selfhost/parlesc.par` is the compiler again, written in Parles: one file
of definitions and a `main`, which reads a program with `read` and prints
the compiled program a line at a time, or stops with `fail` and the message
that `parlesc` gives. It is run by `parlesvm`; the arguments `--fragment`
and `--llvm` after the name of its input, in either order, are to it what
they are to `parlesc`:

```
target/release/parlesc ../selfhost/parlesc.par > parlesc.code
target/release/parlesvm parlesc.code program.par > program.code
target/release/parlesvm parlesc.code fragment.par --fragment > fragment.code
target/release/parlesvm parlesc.code program.par --llvm > program.ll
```

`program.code` is what `parlesc program.par` writes. The name of the input
is also where the files that the program imports are looked for from, which
the compiler in Parles reads with `read-file`; so a program that imports
files is not given as `-`. One thing is different there: a file that cannot
be read stops it (`VM: read-file: the file geom.par cannot be read`), where
`parlesc` has a message of its own (`Syntax error: #import geom: there is no
module geom in scope: the file geom.par cannot be read`). A Parles program
has no way to find out whether a file can be read but to read it.

It has the passes of this crate in the same order, and each part of the file
names the file here that it follows: the tokenizer, comments and the parser
(a literal translation of the parser's loop, so that the same thing is found
wrong first), declared types, unique names, merging, type inference,
flattening, code generation with the same peephole pass, the machine that
runs the statements of a program, and the text form.
What is different is what Parles does not have:

* Nothing can be changed, so what a pass knows is a value handed from each
  word to the next. Every table in it is a map, and one with something more
  in it is made with `put`: the names in scope, the declared types and their
  constructors and fields, what the type variables stand for (they are
  numbers there), the homes of the variables in the code generator, the
  places that jumps lead to. The tables that never change are map literals:
  the types and the code of the built-in words, and the characters that the
  tokenizer breaks words at. (Until there was `put` the tables were trees
  written in Parles, a search tree in the order of the hashes of the keys
  for names and a tree of binary digits for numbers; three quarters of the
  steps of the machine went into them.) Tuples are used for one thing, the
  pairs of a short list that has to be gone through as well as looked up
  in; there is no use for a vector in it, since all there is to do with one
  is to write it down and take it apart.
* A set is a map too, of its members to anything: the free variables of a
  type, the variables a word is polymorphic in where one is looked for among
  them, the names bound in one scope, the words of a group that a definition
  refers to. Where its members are wanted it is gone through with a cursor
  (`iter`, `done`, `next`), which meets them in order, so nothing is sorted.
  (Until there were cursors a set that had to be gone through was a list,
  looked along for every member added: a word of 400 arguments took 11
  million steps and takes 2 million, twice what one of 200 takes, and 200
  definitions inside a function of 200 arguments took 162 million and take
  17 million. Going through a map with a cursor takes about twice the steps
  of going along a list, so for the two or three variables of an ordinary
  type nothing is gained: compiling itself took 2% fewer steps.)
* There are no exceptions, so matching two types gives back either what is
  now known or a message, and everything else that goes wrong is a `fail`.
* It cannot run code, so it has the machine in it (the parts "the machine"
  and "initialised values"), as far as a program can get before its `main`:
  every instruction but `print` and `read`, which stop it. The values of
  the program are values of a declared type there; the frames, the
  environments and the registers are lists and maps handed on from each
  instruction to the next; and a jump is a number of instructions dropped
  from the list of those to come. Three things had to be the machine's to
  the letter, since what it writes is compared with what `parlesc` writes.
  The order of the keys of a map: a value of the program is made so that
  the order of the values that stand for them here is the order the machine
  has them in (a vector is its items by position, in a map; a cursor is how
  far through it is before what it goes through), and a map of the program
  is then a map here. Which values are one object: nothing in Parles can
  tell whether two values are the same one, so each value made of others
  carries a mark, a number of its own, by which it is known again however
  often it is reached, and is compared, and used as a key, without its
  marks; an object whose line is that of one already written is that one.
  And where the machine stops: adding, multiplying and dividing look first
  whether the machine could, formats are put together from the plain
  directives with the padding done by hand, and the messages show a value
  as the machine shows it.
* Its machine lets go of the environments that are no longer in use. They
  are in a map by number, since they can be changed and nothing in Parles
  can; and nothing says when the last closure that refers to one is gone.
  So when as many have been made as a limit says, the ones that can still
  be reached are found, from the stack, the stacks put aside by the
  literals under way, the registers and the environments of the calls under
  way, and the environment the call about to be made is linked to
  (`x-collect`), and the map is made again of those. The next limit is as
  many again as were kept, or a quarter of what was gone through to find
  them, and never fewer than 1,024 (`x-spare`): the work is then a few
  steps for each environment made, and what is held is a few times what is
  in use, not what was ever made. To find the closures in a value without
  going through all of it, the mark of a value made of others is below 0 if
  there is no closure anywhere in it, which is known when it is made, from
  what it is made of: a list of a million numbers is passed over in one
  step. (The machine in Rust counts references, and so keeps the
  environment of every scope that defines a recursive word; this one does
  not.) A program whose statements call a word 100,000 times that makes a
  closure each time took the compiler in Parles 75 MB, and 276 MB for
  400,000 times; it takes 9 MB for both. In steps of the machine underneath
  that costs 1.2% (45.2 to 45.8 million for 10,000 times), and compiling
  itself 1.3%; with a limit of 1, when the environments are gone through at
  every call that makes one, the first is 15% more.
* It finds the variables that the code which is left refers to as `parlesc`
  does (`x-reached`; see "Variables that nothing refers to"), and writes the
  others as `-`: what is written is the same text.
* It recurses along the tree. The machine keeps its frames on the heap, so
  the depth of a program is bounded by memory there too.
* The type checker is the plain algorithm: the variables of a quote's or a
  word's type that can be generalised are found from the types of what is in
  scope (the definition that a debug build of this crate checks its levels
  against), and nothing is kept between the passes over a recursive word. So
  it accepts and rejects the same programs with the same messages, but takes
  time that grows faster than the program where this crate was made linear:
  with the depth of nested quotes (quadratic) and with recursive words nested
  in recursive words (doubling for each level).
* It does not go through a high stack for every value put on it either (see
  "High stacks" above): the row variable of a new piece of code is not
  looked for in the stack under it where it cannot be, and variables that
  stand each for the next are given what they lead to as their value. It
  keeps the least old variable that was given something younger, as the
  crate does, but does not look through the values given since: where there
  is one it looks for the row variable, as before. A vector of 4,000 numbers
  took it 12 s and takes 2 s; 2,000 uses of a variable whose type is not
  known yet took 78 s and take 1 s; in steps of the machine, each of these
  now doubles (and a little, for its tables) when the program does. Row
  variables that stand each for the next (a function held in a variable,
  called thousands of times in one function) are still gone along there.
* It has the same bound on types worked out from the guessed type of a
  recursive word (see above). Its types are values, so a type is measured
  before it is copied or looked through, not while. It gives up on the same
  programs with the same message, in 1 to 4 s for the simple ones and up to
  a minute or so where such words are inside other recursive words.

Measured (release build) in steps of the machine, which are the same on
every run, and in time on one machine for both: it compiles itself, 2,750
lines, in 148 million steps, 10 s and 87 MB, to the text it was run from.
With its tables written in Parles that took 623 million steps, 40 s and
189 MB there (the 14 s it was first measured at were on a faster machine).
A program of 8,000 one-line definitions takes 164 million steps and 11 s,
four times what 2,000 take (41 million, 2.6 s), and a quarter of what it
took before; a vector of 4,000 numbers takes 14 million, a third. Quotes
nested 2,000 deep take 1,374 million: that is the algorithm, not the
tables, and is little changed.

Checked against `parlesc` on 16,000 programs from the generators in
`tools/fuzz` and the programs of the tests here: where `parlesc` compiles a
program this writes the same text, byte for byte, and where it does not this
stops with the same message; and the type it finds for each of the 2,500
accepted programs is the same. After its tables became maps it was checked
again on 20,000 programs, a quarter of them about maps and `put`: the same
text or the same message for all but 8 that it takes more than a minute
over, as it did before (recursive words inside recursive words whose
guessed types grow).

As a program, with `main`, declared words and the statements outside the
brackets held to binding names: 3,180 lines; it compiles itself to the text
it was run from in the time it took before, within what one run differs
from the next on a busy machine (10 to 14 s for both), and 96 MB where it
was 88. Checked against `parlesc` on 21,770 programs (mutations of 36
programs about the statements outside the brackets, declared words and
`main`; and programs made from the generators' fragments) and 2,700
fragments: the same text or the same message for every one. (That was
before this compiler had words of one name that do not hide each other, with
those turned off in `parlesc`; for the two compilers on such words see
"Overloaded words".)

With the machine in it, to run the statements of a program as `parlesc`
does: 4,550 lines. It compiles itself to the text it was run from, of which
the statements it ran are one environment and 677 objects, in the time it
took before (9 to 15 s for both, measured in turn, on a busy machine) and
149 MB where it was 127. Its machine takes about 9 microseconds for an
instruction, a hundred times what the machine it runs on takes: a list of
100,000 numbers and a map of 20,000 strings made before `main` take it 24 s
and 350 MB (`parlesc`: 0.2 s), and time grows with the instructions run,
twice the loop being twice the time. (Since its machine lets go of
environments and looks for the variables still referred to, a program like
that takes 3% more steps, 483 million for 469, and 249 MB where it took
340.) Checked against `parlesc`
as described under "Initialised values": the same text or the same message
for 39,330 programs.

## LLVM code

With `--llvm`, `parlesc` writes a program as LLVM code and not as the text
that the machine loads, and `clang` makes a program of the system of it:

```
cargo build --release
target/release/parlesc --llvm tests/programs/scan.par > scan.ll
clang -O1 -Wno-override-module scan.ll target/release/libparles.a -o scan -lpthread -ldl -lm
./scan tests/programs/scan.input
```

The code is the text form of LLVM's code, for LLVM 18 or later (it has
pointers of one type only, `ptr`). It names no processor and no system, so
`clang` compiles it for the one it runs on and says so, unless
`-Wno-override-module` tells it not to. `libparles.a` is this crate as a
library (`crate-type` in `Cargo.toml`), which `cargo build` writes beside
the binaries; what a compiled program uses of it is `src/vm/rt.rs` and the
machine's values. The libraries after it are the ones that Rust's own
library needs from the system, which differ from one system to another:

```
cargo rustc --release --lib --crate-type staticlib -- --print native-static-libs
```

lists them. On Windows the library is `target\release\parles.lib`, and the
line should be this, or this with the list that the command above gives:

```
clang -O1 -Wno-override-module scan.ll target\release\parles.lib -o scan.exe -lkernel32 -ladvapi32 -lntdll -luserenv -lws2_32 -ldbghelp -lbcrypt
```

(That line has not been run: the code was compiled here for
`x86_64-pc-windows-msvc`, `aarch64-unknown-linux-gnu` and
`arm64-apple-macosx` with `clang -c --target=...`, which shows that LLVM
takes it for those, and it was linked and run on Linux for x86-64 only.)
With `-s -Wl,--gc-sections` as well, the program of a few lines is half a
megabyte and not seven.

`parlesc --fragment --llvm` does the same for a fragment, whose program
prints the stack it leaves, as `parlesvm --fragment` does.

### What the program is

What is compiled is the program that the machine would be given: the
compiler does everything it did before, the running of the statements
outside all brackets included, and `--llvm` only changes how the result is
written (`llvm::llvm`, where the form of the code is described with an
example). Each quotation is a function, each instruction a block of it, and
each operation of the machine a call of a function that does what the
machine does, on the machine's own values. Most are functions of the library
(`parles_op_put`, `parles_op_fld`, ...): the maps, the cursors, the formats,
equality, the order of keys and every message are the machine's code. The
operations on the stack, on numbers and on variables are functions of the
code itself (see "What the code does by itself" below). Jumps are branches,
a `jtag` is a `switch`, and a call is a call of the processor, which leaves
its frame first if nothing follows it in the quotation (`musttail`), so a
loop written as a word that calls itself last runs in constant room, as on
the machine. The constructors and the initialised values are in the code as
the lines `d`, `e` and `o` of the program text, which the library reads when
the program starts, as the machine reads them.

The program takes the arguments that `parlesvm` takes after the name of the
program, and `main` is given the same: `./args - alpha beta` gives it 4, its
own name, `-`, `alpha` and `beta`. What it reads with `read` is the file
that is its first argument, or the standard input if that is `-` or there is
none. It differs from the machine running the same program in these ways:

* What stops it is said with `Run-time error:` where the machine says `VM:`
  (`Run-time error: division by zero`). The message of `fail` is the same.
* Its calls are on a stack of the processor, of 1024 megabytes, or as many
  as the environment variable `PARLES_STACK` says. The machine keeps its
  frames where it keeps everything else, so a program that calls a few
  million deep without ending (not by a call that is last in a word: that
  takes no room) runs on the machine as long as there is memory, and
  compiled is stopped when its stack is full: `Run-time error: the stack of
  calls is full (PARLES_STACK is its size in megabytes)`. A word that calls
  itself 3,000,000 deep runs in the 1024; the room is taken as it is used.
* The file to read is opened when the program first reads, where `parlesvm`
  opens it before it starts. A first argument that is not a file is
  therefore no trouble to a program that does not read.
* The name of the program, argument 0, is that of the binary.

### What the code does by itself

Every program begins with some thirty short functions in LLVM code
(`INLINE` in `src/llvm.rs`), which are what the instructions call for

* the stack: pushing (`slot` and `pushed`, or `push`) and `pop`. The stack is
  the library's, and the code reads and moves its top (`parles_sp`); the
  result of an operation that leaves the stack alone is written straight
  into the stack's next place;
* numbers: `add`, `sub`, `mul`, `div`, `mod`, `dmod`, `lt`, `gt`, `eq`,
  `not`, `and`, `or`, and the test of a `jz`;
* variables: `var` follows the links from the environment of the call to
  the one that has the variable; `enter` is the environment of a call that
  has no variables of its own; and `mov` copies a number where it stands,
  and calls `copy`, which is LLVM code too, to count one more use of a value
  that is held elsewhere.

With `-O1` or more, `clang` makes them part of the functions that call them,
so that nothing is called for a number that is added or a value that is
popped; with `-O0` they stay calls. Each does what is common and calls the
library for the rest, which is the same function as before
(`parles_op_add`, `parles_var`, `parles_enter`, ...): for whatever stops the
program (an overflow, a division by zero, a pop from an empty stack), so the
messages are the library's; for an argument that is not a number; for more
room for the stack; for a new environment; and for a result that goes where
a value is which has to be let go of.

For this the code and the library agree on more than they did. A value is
three words, the first of which says what it is; the environment begins with
where its variables are and how many, its links and its depth (`Env` in
`src/vm.rs` has a fixed layout); and a value that is held elsewhere is a
pointer to the count of its uses. The last is how Rust's `Rc` is made, which
Rust does not promise, so the library looks before the program starts
(`laid_out` in `src/vm/rt.rs`) and stops with `invalid program: this library
was built with a Rust whose values are not where the code looks for them` if
it is otherwise. The code says which form it is of (2), and a library of
another form does not run it: code written by an earlier `parlesc` has to be
written again.

The compiler in Parles prints the same functions, line for line.
`tools/llinline.py` writes them into `selfhost/parlesc.par` from
`src/llvm.rs` (`--check` says whether they are the same), which is to be run
after `INLINE` is changed.

### The compiler in Parles

`selfhost/parlesc.par` writes the same code when `--llvm` follows the name
of its input (the part "LLVM code" of the file, which follows
`src/llvm.rs`): byte for byte, which is what `tests/llvm.rs` checks. So the
compiler in Parles compiles itself to a program of the system, which then
needs neither `parlesc` nor `parlesvm`:

```
target/release/parlesc --llvm ../selfhost/parlesc.par > parlesc.ll
clang -O1 -Wno-override-module parlesc.ll target/release/libparles.a -o parlesc-in-parles -lpthread -ldl -lm
./parlesc-in-parles program.par > program.code
./parlesc-in-parles program.par --llvm > program.ll
./parlesc-in-parles ../selfhost/parlesc.par --llvm > again.ll
```

`again.ll` is `parlesc.ll`.

### A compiler that makes the program by itself

`clang` is a second program to run, and it has to be told where the library
is. A `parlesc` that is built with the feature `native` needs neither: it
has LLVM, LLVM's linker and the library with it.

```
cargo build --release --features native
target/release/parlesc -o scan tests/programs/scan.par
./scan tests/programs/scan.input
```

`parlesc [--fragment] [-O0|-O1|-O2|-O3] [-c] -o FILE [program.par]` writes
the program `FILE`, and nothing else anywhere. `-O` is what it is for
`clang`, and `-O1` if it is not given: `-O0` makes the program in a fraction
of the time, with the operations of the code as calls. With `-c` the file is
the object file, not linked. `parlesc --version` says which LLVM it has, and
for what system it makes programs: the one it runs on. A compiler built
without the feature has the options, and says of `-o` that it was built
without LLVM. `--llvm` is as it was, with or without the feature, and `-o`
does not go with it.

What the compiler does is what the two commands at the top of this part do,
in one program (`src/native.rs`, `native/shim.cpp`):

* It writes the LLVM code as it does for `--llvm`, as text, and gives the
  text to LLVM's own reader. The code is therefore still the one that the
  compiler in Parles writes.
* LLVM makes the object file, with the passes and the options that `clang`
  has for the `-O` that is asked for. The file is, to the byte, the one that
  `clang -c` writes of the same code (in a file of the same name, which is
  in it): `tests/native.rs` compares them.
* LLD, which is LLVM's linker, links the object file and the library as
  `ld.lld` would, with what `clang` tells a linker and, besides,
  `--gc-sections --strip-debug`: what the program does not use of the
  library is not in it, nor is what a debugger would read. The program of a
  few lines is 0.8 megabytes, where the `clang` line above makes one of 7.4.

What it does this with is the *load*: two files, one after the other, that
the compiler carries as bytes (`build.rs` makes it, and `parlesc` is built
with it inside).

* The library, `libparles.a`. It is written to a directory of the
  compiler's own, with the object file, under the system's directory for
  such files, and the directory is gone when the compiler is done.
* LLVM and LLD as one shared library, which has the functions of
  `native/shim.cpp` and nothing else to be seen from outside. The compiler
  loads it from memory when it is asked for a program (from a file that is
  only in memory, `memfd_create`; or, where there are none, from one in
  that directory). So nothing of LLVM is linked into `parlesc`, and a
  `parlesc` that is asked for the program of the machine, or for the LLVM
  code, never loads it.

No other program is run, and nothing of Parles has to be on the machine
where the compiler is used. What does have to be there is what every
program of the system is made with: the C library with the files that begin
and end a program (`Scrt1.o`, `crti.o`, `crtn.o`: the package is `libc6-dev`
or `glibc-devel`), and those of GCC (`crtbeginS.o`, `crtendS.o`, `libgcc`).
They are looked for where the C compilers look, in `/usr/lib/x86_64-linux-gnu`,
`/usr/lib64` and `/usr/lib`, and in the directory of the latest GCC under
`/usr/lib/gcc`; if they are not found, the message says which are missing.
The program needs what a program made by `clang` needs when it runs: the C
library, and `libgcc_s`. The compiler needs those, and when it makes a
program the libraries of the system that LLVM uses (`libz`, `libzstd`,
`libtinfo`).

To build such a compiler (`build.rs`), there must be

* LLVM 18 or later with its static libraries and those of LLD, and its
  `llvm-config`: the environment variable `LLVM_CONFIG` names it, or else
  `llvm-config`, `llvm-config-18` and so on are tried. On Debian and Ubuntu
  the packages are `llvm-18-dev`, `liblld-18-dev` and `libpolly-18-dev`
  (with the libraries that `llvm-config --link-static --system-libs`
  names);
* a C++ compiler (`CXX`, or `c++`), which compiles `native/shim.cpp` and
  links it with LLVM and LLD into the shared library, the C++ library
  inside it;
* `cargo`, which `build.rs` runs once more to build the library of the
  load: this crate without the feature, in the release profile
  (`PARLES_RUNTIME` names a `libparles.a` to take in its place).

The load is 48 megabytes (the library 2.6, LLVM 46), and `parlesc` with it
is one file of 51 (2 without the feature). The library is 28 megabytes as
`cargo` builds it, and what is carried is what a compiled program can come
to of it, made in two steps (`build.rs`). What is for a debugger, and the
LLVM code that the objects of Rust's own library have beside their code,
are taken out (`trim`: `llvm-objcopy`, which is where `llvm-config` is, or
the system's `objcopy`), which leaves 8 megabytes. Then the compiler goes,
which is the same crate, with the parts of Rust's library that only it
uses (`cut`): the LLD of the load, run as a program, links a program of the
library and of the names that LLVM code can call (`parles_...`), says which
sections it left out as unreached, and then links the library into one
object file without them. (It is not asked to do the two at once, `-r
--gc-sections`: a linker then drops what says how functions are unwound, or
keeps it for functions that are gone. As it is, the object file has all of
that, and the linker of a program drops what belongs to functions that are
not there, as it does of any object file.) `build.rs` has the linker check
that nothing which is left refers to what is gone, and that each of the
names is still there. Only the part of LLVM for the
processor it runs on is there: LLD would have all of them prepared, in case
it is given LLVM code to link, and `build.rs` gives it functions that do
nothing for the others, without which LLVM is twice the size. `parlesvm`,
the library and the tests are the same with the feature and without it; no
crate is added.

This is for Linux so far, on x86-64 (where it was built and run) and on
64-bit ARM (where the names are written down and nothing was run);
`build.rs` stops on another system. There the code that `--llvm` writes is
for `clang`, as before.

### Programs that make programs, and the compiler in Parles

What `parlesc -o` does is there for a Parles program to do as well, in three
words (see "Running" in the top-level README):

* `capture`, of type `(A -> A)`, and `captured`, of type `(A -> A str)`:
  what the program prints after `capture` is kept and not written, and
  `captured` is all of it as one string, every line with its end, after
  which what is printed is written again. (`capture` where printing is
  kept already changes nothing, and `captured` where nothing was kept is the
  empty string.) The instructions are `keep` and `kept`.
* `native`, of type `(A bool i64 str str str -> A str)`: `native file code
  name level linked` makes the program `file` of the LLVM code `code`, which
  goes by the name `name`, as fast as `level` says (0 to 3); or, if `linked`
  is false, the object file. What it leaves is the empty string, or why the
  file was not made, in the words that `parlesc` has after `Cannot make
  FILE:`. The instruction is `native`, which takes the last three from the
  stack itself.

All three are for `main` and what it calls, as `print` is: the compiler,
which runs the statements outside all brackets, stops at them there (`only
main, and what it calls, can capture`).

A program that uses `native` is a compiler, and has to carry the load.
`parlesc -o` (which is to say `native::make`) sees the call of
`parles_op_native` in the code and links the load into the program, as the
bytes they are: an object file that is nothing but those bytes under the
name `parles_payload` (LLVM makes it, of code that says `.incbin`). The LLVM
code of every program has that name for eight bytes of 0, weakly, so that
the linker takes the other when it is given one; the description of the
program (`@parles_program`, whose form is now 3) says where it is, and the
library takes it for its load when the program starts. So such a program
is some 49 megabytes larger than another, and makes programs as `parlesc`
does, of the same bytes; among them programs that use `native`, which it
gives the load it has. On the machine, and in a program that `clang` made,
there is no load: `native` leaves `there is nothing here to make programs
with: ...`.

The compiler in Parles is such a program. After the name of its input it
takes `-o FILE`, `-c` and `-O0` to `-O3` as `parlesc` does (and says how it
is used, with status 1, where `parlesc` does with status 2). For `-o` it
prints the LLVM code as it does for `--llvm`, between `capture` and
`captured`, and gives what was kept to `native`:

```
target/release/parlesc -o parlesc-in-parles ../selfhost/parlesc.par
./parlesc-in-parles tests/programs/scan.par -o scan
./scan tests/programs/scan.input
./parlesc-in-parles ../selfhost/parlesc.par -o again
```

`parlesc-in-parles` is one file that needs nothing of this crate, of LLVM
or of `clang`: the compiler written in Parles, the library, and LLVM. The
program `scan` that it makes is, to the byte, the one that `parlesc -o`
makes; and `again` is `parlesc-in-parles`, to the byte.

### What was measured

When the code was first written (every operation a call of the library):

* The two compilers write the same code: `selfdiff.py --llvm` on 36,840
  generated programs and fragments (`gen_typed.py`, `gen_data.py`,
  `gen_mutate.py` with the groups `literals`, `collections`, `cursors`,
  `structure` and `init`, `gen_init.py` with and without `--edges`,
  `gen_modules.py`), of which 13,254 compile, and on the 36 test sources;
  none differ. The compiler in Parles writes the code of itself that
  `parlesc` writes, when it is run by the machine and when it is run as the
  program made of that code. Without `--llvm` the two write what they
  wrote (`selfdiff.py` on 5,400 of the same programs, and `diff.py`, the
  build before against this one, on 23,507 fragments: all identical).
* A compiled program does what the machine does: `llvmdiff.py`, which
  compiles each program both ways, makes a binary with `clang` and compares
  what is printed, what is said and the status, on 28,327 generated programs
  and fragments (those generators, and `gen_program.py`), of which 4,816
  compile and run; 4,407 end and 409 are
  stopped (division by zero, overflow, a missing key, the program's own
  `fail`), with the same words. The only difference found was the name of
  the program in a `main` that prints it, which the tool now gives both as
  `-`.
* How fast: the compiler in Parles compiling itself took half the time of
  the machine, and a loop that counts down with a word that calls itself a
  third. In a profile of the compiler compiling itself, 7% of the time was
  in the code that `clang` compiled, and of the operations the most in
  `parles_push` (10%), `parles_op_mov` and `parles_op_pop` (5% each).

Since the code does the stack, numbers and variables by itself:

* A compiled program still does what the machine does: `llvmdiff.py` on
  9,939 generated programs and fragments (`fuzzgen.py`, `gen_typed.py`,
  `gen_data.py` both ways, and `gen_program.py` and `gen_init.py` of
  those), of which 3,228 compile and run, 105 of them stopped; and with
  `-O0`, where the functions of the code are called and not made part of
  their callers, on 2,100 of them (793 run). None differ. The two compilers
  write the same code (`selfdiff.py --llvm` on 3,400 of them, 1,351
  compile), the compiler in Parles writes its own code as before, three
  ways, and without `--llvm` both write what they wrote (`diff.py` against
  the build before, 9,939 programs and fragments).
* How fast. The best of five runs of each, taken in turns on a machine that
  was doing other things besides (the same binary differs by a fifth from
  one hour to the next, so the times of one line are to be compared and not
  those of different lines):

  | | machine | every operation a call, `-O1` | now, `-O0` | now, `-O1` |
  |---|---|---|---|---|
  | the compiler in Parles compiling itself | 10.1 s | 4.2 s | 4.1 s | 3.4 s |
  | 30,000,000 times round a word that calls itself, with a product, a remainder and a sum | 17.5 s | 5.3 s | 5.1 s | 2.0 s |

  `-O2` is no faster than `-O1`. So a program of numbers takes two fifths of
  the time it took, and the compiler four fifths: on the machine it runs
  338 million instructions of which 30% are `pop`, 28% `mov`, 3% `jz` and
  3% on numbers, and none of those is a call any more (but `mov` of a value
  that is held elsewhere, which calls `copy` in the code, and one `pop` or
  `mov` in six, 33 million in all, which goes where a value is that has to
  be let go of and is the library's). What is left is not in the code: in a profile of the compiler
  compiling itself (3,854 samples a millisecond apart), 19% of the time is
  in the code that `clang` compiled, 26% in the system's C library
  (allocating, freeing, comparing strings), 18% in letting go of values, 8%
  in `parles_op_fld` and 4% in `parles_op_get` (the fields of a value), 3%
  each in `parles_callee` and `parles_op_new`, and 2% each in
  `parles_enter`, `parles_leave` and `parles_op_clos`.
* A value was moved as two words at once and a third (`movups`), after the
  words had been stored one at a time: the processor then waits for the
  stores. In the loop above, 55% of the samples were in the code that
  `clang` compiled, at the instructions that follow such a move, and 28%
  when the functions were given `noimplicitfloat`, which is why they have
  it.
* How long `clang` takes for the compiler in Parles, which is 8.2 megabytes
  of code in 2,740 functions: 3.8 s with `-O0`, 50 s with `-O1` and 55 s
  with `-O2`, where it took 3.3 s, 10.8 s and 11.6 s when every operation
  was a call. The code that `clang` writes for the instructions is that much
  more: the binary is 12.0 megabytes and was 9.6. So `-O0` makes, in a
  third of the time that `-O1` took before, a program as fast as that one
  was; and `-O1` takes five times as long to make one that is a fifth
  faster. A test program takes a third of a second either way.
* Tried and left out, because nothing was gained: letting go of the value
  that a result replaces in the code and not in the library (the same time
  to run, twice as long for `clang`); and counting the use of a copied value
  in the calling function and not in `copy` (the same time to run, a tenth
  more code).

Since the compiler makes programs by itself (the feature `native`):

* The object file is the one that `clang` writes: compared byte for byte
  for the 10 test programs that are whole in one file, at `-O0`, `-O1` and
  `-O2` (`tests/native.rs`),
  and for the compiler in Parles at `-O0` and `-O1`, where all that differed
  was the name of the file of the code, which is in the object file.
* The programs do what the machine does: `llvmdiff.py` with `-` for the
  library, which has `parlesc -o` make the binary, on 12,676 generated
  programs and fragments (`gen_typed.py`, `gen_data.py`, `gen_init.py` with
  and without `--edges`, `gen_modules.py`, `gen_program.py`, `gen_mutate.py`
  with the groups `structure` and `init`), of which 5,140 compile and run
  (145 are stopped): 2,274 as they are made when nothing is said (`-O1`),
  1,799 with `-O0` and 1,067 with `-O2`. None differ, and no file of the
  compiler's own was left.
* The compiler in Parles, made a program by `parlesc -o` with `-O0` and
  with `-O1`, writes of itself the program and the LLVM code that `parlesc`
  writes of it.
* How long: a test program is made in 0.3 s, where `parlesc --llvm` and
  then `clang` take 0.5 s. The compiler in Parles takes what it takes with
  `clang`, since LLVM does the same work: the object file in 42.0 s here and
  41.8 s there with `-O1`, 2.7 s and 2.4 s with `-O0`; the linker takes a
  tenth of a second. Its program is 5.4 megabytes (`-O1`; 12.0 by the
  `clang` line).

Since programs make programs (`capture`, `captured`, `native`), and the
compiler in Parles is one that does:

* The compiler in Parles, made a program by `parlesc -o`, makes itself: the
  file it writes is the file it is, to the byte (`-O0`; `tests/native.rs`).
* What it makes is what `parlesc` makes: the 37 test sources (test), and
  1,750 generated programs and fragments (`gen_program.py`, `gen_modules.py`,
  `gen_init.py --edges`, `gen_typed.py`, `gen_mutate.py capture`), of which
  773 compile, each made a program by both: the same bytes; and for the
  rest the same words, but for 13 that import a file which is not there,
  which the compiler in Parles is stopped by (as it is on the machine: see
  "Modules").
* The two compilers agree on the three words: `selfdiff.py`, with and
  without `--llvm`, on 5,217 mutations of programs about them (`gen_mutate.py
  capture`; 603 compile, 121 are stopped by the compiler for using them
  outside `main`): no difference. Those that do not ask for a program do as
  a program what they do on the machine (`llvmdiff.py` with `-`: 3,615, of
  which 478 compile and run).
* How long: a test program is made in 0.2 s by `parlesc -o` and by the
  compiler in Parles (itself made with `-O0`) alike; a quarter of that is
  loading LLVM. The compiler in Parles makes itself in 10 s with `-O0`, of
  which LLVM takes 5. It is one file of 53 megabytes.
* The library that is carried, 8 megabytes where it was 28: the load is 54
  megabytes and was 74, `parlesc` 56 and 76, the compiler in Parles 58 and
  78. A program made with the one is the program made with the other but
  for 1.8 kilobytes of names in its table of symbols (the test program: the
  sections that are loaded are the same bytes); the compiler in Parles
  still makes itself to the byte. The time to make a program is the same
  (five runs of each in turns: 0.17 to 0.23 s either way).
* The library cut down to what a compiled program can come to, 2.6
  megabytes where it was 8: the load is 48 megabytes, `parlesc` 51, the
  compiler in Parles 53. A program made with it has what says how its
  functions are unwound, as before (the test program: 896 descriptions
  where there were 890, none that `readelf` objects to), and is 6 kilobytes
  larger (0.8%), since sections of one name are one section in the object
  file, and are kept or left out together. The compiler in Parles still
  makes itself to the byte, and the time to make a program is the same.
  With `-r --gc-sections` the object file is 1.6 megabytes and the test
  program has 22 descriptions: that was tried, and left.
  Programs linked with it do what the machine does (`llvmdiff.py` with `-`
  on 5,015 generated programs and fragments, 1,313 compile and run, some of
  them with `-O0`), and the two compilers make the same bytes (50 programs).

### What it does not do

The fields of a value (`fld`, `get`, `new`, `jtag`), closures and calls
(`clos`, `call`, the end of a call), strings, maps and cursors are calls of
the library, on the machine's values, reference counts and all; the
environment of a scope that defines a recursive word is kept until the
program ends, as on the machine. A register is not known to hold a number,
so each operation looks first; and a value is copied onto the stack and
popped off it where a compiler that knew what is used once would move it.
The profile says what there is to gain: most of the time is now spent
making values, counting their uses and letting go of them.

## Stacks in types

A stack in a type is written from the bottom up, in source and in what the
compilers print: the row variable, then the items with the top one last, so
`if` is `(A (A -> B) (A -> B) bool -> B)`. That is how the language was
first written. From the move to Python 3 until this was put back, all three
compilers read and wrote stacks top first, in the order of a call.
`tools/flipstacks.py src` rewrites the types of a program from either order
to the other; argument lists, the fields of a declared type and the final
stack that `parlesvm` prints are in the order of a call, top first, as they
always were.

What was the one type of numbers, `num`, is `i64`: the types of numbers are
to be C's (see "Number types" below, and `ffi-design.md`), and `i64` is the
same type as `num` was, a signed integer of 64 bits whose overflow stops the
program. `tools/numtypes.py src` rewrites the
types of a program (`num` becomes `i64` where a type is written, and a word
or a variable called `num` is left alone); `msg` does it for a message, and
`lines` for a file of programs, one to a line. A program that still says
`num` is told so: `Unknown type: num (the type that was num is i64:
tools/numtypes.py rewrites a program)`.

## Number types

The types of numbers are the integers `i8`, `i16`, `i32`, `i64`, `u8`, `u16`,
`u32` and `u64`, and the numbers with a fraction `f32` and `f64` (Part 1 of
`ffi-design.md`).

* An integer written in a program is of whatever integer type its use needs,
  and `i64` if nothing says: `\x 200 : u8`, `+ x 55`. One that its type does
  not have is an error of the compiler, `The number 300 is not a u8: 0 to
  255` (of several, the least is the one that is said). A number that only
  `u64` has must be said to be one (`18446744073709551615u64`, or by its
  use): what nothing settles is `i64`, which does not have it.
* A number with a dot between digits, an exponent or both (`1.5`, `1e9`,
  `2.5e-3`) is one with a fraction: of whichever of the two types its use
  needs, and `f64` if nothing says. It is the nearest number to what is
  written, so one too large to be any is infinity (`1e999`), and no error;
  as an `f32` it is the nearest `f32` to that `f64`. An integer is never a
  number with a fraction: `+ x 1` with `x : f64` is `Cannot unify i64 with
  f64`.
* The name of a number type straight after a number says its type: `42u8`,
  `1.5f32`, `7f64` (which is a number with a fraction). `1.5u8` is an error
  of the parser.
* A dot is part of a number only where a digit follows it and what is
  before it can begin a number (a sign and digits): `v.at 0`, `p.x`,
  `5.neg` and `1.5.neg` are calls as they were. `1.5` was `1 . 5` before,
  the call `5 1`, which no program had a use for.
* `+ - * / %`, `<` and `>` take two numbers of one type and stay in it: `+ x
  y` with `x : u8` and `y : i16` is `Cannot unify i16 with u8`. `/%` takes
  integers. An integer result that the type does not have stops the program
  (`integer overflow`), below zero for an unsigned type too, and so does
  division by zero. Numbers with a fraction never stop it: they are IEEE
  754's, with its infinities and NaNs. `%` has the sign of the divisor for
  them as it has for integers.
* `=` on numbers with a fraction is IEEE 754's: `0.0` and `-0.0` are equal,
  a NaN is equal to nothing. (A value made of others is equal to itself
  without being looked through, so a vector with a NaN in it is.) The keys
  of a map are in the total order: `-0.0` before `0.0`, two keys, and a NaN
  a key like any other.
* The name of a type is a word that converts a number of any number type to
  it, `i64 x`, `x.u8`, `f64 n`. To an integer type: the program is stopped
  if the type does not have the number, `u8: 256 is not one (0 to 255)`; a
  number with a fraction loses its fraction first (`i64 -2.9` is -2), and
  is none of any integer type if it is infinite or a NaN. To `f32` or
  `f64`: the nearest number of the type. (So a definition called `i8` or
  `f64` is another word of that name, as one called `+` is, and not the only
  one: a program that had a word `f32`, `f64` or `u64` may now mean the
  conversion where it used it.)
* `%d %x %X %o %c` take a number of any integer type; `%f %e %g` one of
  either type with a fraction, and write what C writes, with its flags,
  width and precision (see `src/format.rs`).
* `str-f64` reads a number from a string and leaves it under whether there
  was one; `f64-bits` and `bits-f64` are the 64 bits of a number as a `u64`
  and back. They are not in `ffi-design.md`: the compiler in Parles needs
  them, to read the numbers of a program and to write them into the code,
  and so will other programs.
* The type of a number that nothing has settled is one type, to be known
  later, and not any type: `\double [x -> + x x]` is a word of one number
  type, the one its uses give it, and `double (5 : u8); double (7 : i16)` is
  an error. What is still open when the whole program has been gone through
  is `i64`, or `f64` if it can only be a number with a fraction. In a
  message such a type is shown as that, so what is said of a number where
  something else was wanted is what was said when numbers had one type
  (`Cannot unify str with i64`).

In the type checker a type that is not known yet and can only be a number's
is a type variable whose name says so (`types::kind_of`: `%` for a number,
`$` for an integer, `^` for a number with a fraction). Such a variable is
given no type but one of its kind (`types::admits`); of two variables the
one that can stand for more is given the other, and one for integers and
one for fractions are an error, which is said as the error of the types
they would be if nothing said (`types::agree`, `default_of`). It is never
generalised (`generalizable`), is among the free variables of a type for
everything but the bookkeeping of `unify` (where a literal of literals of
numbers would otherwise keep sets of them at every level: `plain`,
`numbered`), is copied as one (`fresh_map`, `stand_in`), and for an
overloaded word counts as a number that fits as things are (`l_run`).
`default_numbers` gives the ones that are left their types when the program
has been gone through, before the overloaded uses that are left take their
first candidates. The compiler in Parles writes such a type as a type named
`%`, `$` or `^` of one ordinary variable, which behaves the same (see
`numvar` there): of two that are made one, the variable of the one that can
be more is given the other type.

What a pass over a set of recursive words found a number type to be is kept
when the pass is done again (`undo_but`): such a variable is one type and
never any type, so the next pass would find the same, if it went through
the same code; but it does not go through the words inside whose types
were kept from the pass before, and what a use in one of those said was
lost. (That was a mistake of the integer types as they were first built: in
recursive words three deep, arithmetic on a `u8` could be compiled as
arithmetic on `i64`, without the look at its result. There is a case of it
in `tests/data.rs`.)

In the machine an integer of any type but `u64` is the number of 64 bits
that it was (`Value::Int`), a `u64` is a value of its own (`Value::Nat`),
and a number with a fraction of either type is an `f64` (`Value::Float`).
The two new kinds of value are after the others, so the code that compiled
programs do by themselves (`llvm.rs`, `INLINE`), which knows the first two,
is as it was and leaves these to the library. Arithmetic and comparison do
what the values they are given say (`vm::arith`, `less`, `quotient`), so
the only thing in the code is the width of a narrow type: arithmetic on a
type narrower than the machine's is the machine's operation followed by
`fit`, which stops the program if an integer result is not a number of the
type and rounds a number with a fraction to the nearest `f32` (`+` on `u8`
compiles to `r0 = add r0 r1` and `s = fit r0 #5`: the types are numbered in
the order above, from 1), and a conversion is `to`, which is given a number
of any kind. (An `f32` is therefore an `f64` that happens to be one; the
arithmetic of `f64` rounded once more is the arithmetic of `f32`, for these
five operations.) `to` with 11 and 12 is `f64-bits` and `bits-f64`, and
`flt` is `str-f64`, which pushes its two results itself.

The type checker notes the type that it finds for each use of a word of
arithmetic and for each number written (`note_number`, by the place of the
node; in Parles, by a number that each use and each number is given before
the types are found: `number-uses`), and when it is done the word says
which type it is on if that is a narrow one (`+:u8`, `*:f32`), which is
what the code generator looks up, and a number written is made the kind of
value that its type has (`Lit::Nat` for a `u64`, an `f32` rounded). So the
code of a program that has only `i64` in it is the code it was.

In the text of a program a `u64` is `#5u` and a number with a fraction is
`#f` and the 64 bits of the `f64` in 16 hexadecimal digits, as arguments of
instructions and among the initialised values; in LLVM code they are the
constants `{ i64 9, i64 N, i64 0 }` and `{ i64 10, i64 BITS, i64 0 }`.

What the machine shows of a number with a fraction, in the final stack of a
fragment and in a message (`get: the map has no key 2.5`), is the shortest
of what `%.1g` to `%.17g` make of it that reads back as the same number,
with `.0` after it if it would look like an integer (`vm::shortest`): the
compiler in Parles, which runs the statements before `main` on a machine
of its own, has formats to write a number with and nothing else, and says
the same. That machine keeps numbers as its host's numbers. What a
directive makes of a number with a fraction it works out from the 800
digits that its host's `%.800e` writes, which are all the digits an `f64`
has, rounding them as the directive asks (`x-float`), since the precision
of a directive of its own cannot be worked out when the program runs.

What was measured (against 1df694c, "More numeric types"):

* `tools/fuzz/gen_floats.py` writes programs of arithmetic, comparison,
  conversions, bits, text and formats on all ten types, some of it before
  `main`, and works out with Python's integers, floats and `%` formatting
  what each should print and how it should end. `parlesc`: 6,000 programs,
  none different (4,114 run to their end, 1,319 are stopped by an overflow,
  a division by zero or a conversion, 339 are stopped by the compiler where
  that happens before `main`, 228 are refused). The compiler in Parles,
  whose machine and formatting those before `main` are run by: 3,400
  programs, none different. The one thing found on the way was that Python
  pads `inf` with zeros and C does not.
* The two compilers write the same program for 3,000 of those and for
  1,500 of `gen_ints.py`, and the same LLVM code for the 3,000; the same
  program or message for 4,322 mutations of the seeds about numbers
  (`gen_mutate.py`, group `numbers`), and for all but 1 of 8,436 mutations
  of all the seeds and all but 2 of 8,248 of the seeds about recursive
  words inside recursive words mixed with those about numbers. The 3 are
  refused by both with different messages, about an overloaded word; all 3
  differ in the same way at 1df694c. A fourth was the mistake above, which
  the compiler in Parles did not make.
* The compiler of before and this one, on 12,910 mutations of the seeds of
  before, 2,785 loose programs, 3,958 mutations of the tests and 1,996
  programs with declared types: the same code and the same messages. On
  3,789 programs of `gen_typed.py`: the same but for 8, which define words
  called `f32` and `f64` (268 do).
* A program made of the LLVM code does what the machine does: 700 programs
  of `gen_floats.py` (626 compile and run; 450 with `-O0`, 250 with `-O1`).
* A debug build, which checks the type checker against its definitions,
  on 12,570 mutations about numbers and nested words: no panic.
* How long: the compiler in Parles compiling itself takes 12.9 s where it
  took 11.9 s (8% more: the source is 5% longer, and the same source takes
  it 6% longer); `parlesc` on it takes what it took (0.2 s), and the
  machine runs the compiler of before as fast as it did.

Not built, and not measured: anything on a machine whose bytes are in the
other order (the constants in LLVM code are written for the order of
x86-64 and AArch64).

## Foreign words

`#foreign name ["symbol"] : type;` makes a C function a word, and `#library
[static] "name";` names a library that the program needs (Part 2 of
`ffi-design.md`; the language is described in "Calling C" in the README at
the top). The types a foreign word can take and give are the ten number
types, `bool`, `str` and pointers (see "Pointers" and "Structs of C"
below).

**In the compilers** (`src/foreign.rs`; the section "foreign words" of
`parlesc.par`). Both statements are dealt with in the tokens of a file,
before modules and the parser see them (`foreign::expand`, `fx-expand`). A
foreign word becomes the definition of a word with its declared type, whose
body is one word of the compiler's own that says all there is to say of
the function: its C name, how many parameters C names (`-` if all), the
result (`-` if none), and the arguments, C's first parameter first:

    #foreign printf : (A f64 ... str -> A i32);
    \printf : (A f64 str -> A i32) [:c printf 1 i32 str f64]

So everything that is true of a definition is true of a foreign word with
nothing more written: it is in scope from its statement on, a module keeps
it or exports it, a definition of the same name is another word of that
name, and it can be passed about in a quote. (`ffi-design.md` has a foreign
word in scope in the whole program, as a word with a `#type` declaration
is; this is the one place where what was built differs from it on purpose,
because such a word can have only one definition, and one C function at
several types is several.) What is wrong with the statement itself is said
here, as a syntax error that begins `#foreign name:`. The type checker gives
the word inside the type that it says (`own_word`), and the code generator
makes it the instruction `ccall`, whose argument is that text until the
statements outside the brackets have been run and the code that is left is
known; then the functions still called are numbered in the order they are
met in (`foreign::number`, `fx-num-quots`), and the program has a line for
each (see `src/program.rs`).

`#library` becomes a word that does nothing, a statement of its own at the
start of the file's tokens (so it parts no group of definitions); the
libraries of a program are the ones found in its tree, each once, in the
order of their kinds and names (`foreign::libraries`, `fx-libs`). A library
that is a file is written as the path from where the compiler runs.

**On the machine** (`src/vm/ffi.rs`). The libraries are loaded at the first
call, with `dlopen`: `NAME` as `libNAME.so`, in the directories of
`PARLES_LIBRARY_PATH` and then where the system looks, and then as the
first `libNAME.so.*` in those and the system's directories (the plain name
is not there without the package that a C compiler needs, and for `libm`
it is a text for the linker). A function is found with `dlsym` in those
libraries, then in what the machine itself is linked with, then in `libm`.
It is called through one type that fits every function on x86-64 with the
System V conventions: six integers, eight numbers with a fraction, and 16
places on the stack for what finds no register, in order, the function
being called as one that takes `...` (which costs nothing, and is what a
function that does take `...` needs). Each argument goes where C would put
one of its type, an `f32` as its 32 bits; the result is cut to the width of
its type, so a C function that leaves the rest of the register as it was
does no harm. A function that needs more than the 16 places is not called
(`the machine gives a C function 6 integers and ...`). On any other system
the machine says that it cannot call C. A library that is asked for as an
archive is taken as the shared one, with a note on standard error; one
that is a file `.a` cannot be called into, and the machine says so.

**In a compiled program** (`llvm.rs`, `foreign`). Each C function is
declared once by its name, `declare void @"\01pow"(...)`: whatever its
type, since the type is said where it is called, which lets one function
be called at several; and with the name as it is written, since the code
has functions of its own called `add` and `pop`. For each line of the table
there is a function `@cN` that takes the arguments from the stack through
the library (`parles_c_int`, `parles_c_f64`, `parles_c_f32`,
`parles_c_str`), calls the C function directly with its real types
(`signext` and `zeroext` on the integers narrower than a register, the
named parameters and `...` where C names not all), has `errno` noted
(`parles_c_end`) and pushes the result (`parles_c_push...`); `ccall #N` is
`call void @cN()`. The libraries are comment lines at the head of the code
(`; library m`, `; library static z`, `; library file lib/x.a`), which
`native.rs` reads when the compiler makes the program by itself (`-lm`;
`-Bstatic -lz -Bdynamic`; the file), looking in the directories of
`PARLES_LIBRARY_PATH` first. With `parlesc --llvm` and clang they are
`-l` on clang's command line.

What the program prints and what C prints come out in the order they were
printed: the program's own output is written before a C function is
called, and C's (`fflush`) before the program next prints.

**Before `main`** a call is `Initialisation error: only main, and what it
calls, can call C functions`, in both compilers; `errno` there is 0.

What was measured (against cb1caba, "FLoating-point support"):

* `tests/ffi/`: a C library with a function of every type, called with
  the edges of each type, more arguments than the registers hold of either
  kind and of both by turns, functions with `...`, strings both ways, a
  function without a result, `errno`, and C's printing between the
  program's. The program prints what a C program making the same calls
  prints: on the machine; compiled by clang at `-O0` and `-O2` with the
  shared library and with its archive; with no shared library at all
  (`-static`); made by `parlesc -o` alone with the library shared, `static`
  and as a file (the dynamic section has `libffitest.so` in the first case
  only), and by the compiler in Parles made a program, which writes the
  same bytes.
* `tools/fuzz/gen_ffi.py`: 2,060 C functions of random types, each called
  four times, 8,240 calls: the machine and the programs made at `-O0` and
  `-O2` print what C prints, with none different.
* The two compilers write the same program and the same LLVM code for the
  test program, for 2 of those sets of 250 functions, and for the cases of
  `tests/ffi.rs` (the same message for those that are refused); and the
  same program or message for all but 3 of 8,692 mutations of seeds about
  foreign words (`gen_mutate.py`, group `foreign`, alone and mixed with
  the groups about overloaded words, declared types and numbers). The 3
  are refused by both; what differs is how a number that is not settled is
  shown in `No ... fits`, which is so at cb1caba for words that are not
  foreign.
* The compiler of before and this one write the same code and say the same
  of 38,008 fragments and 4,500 programs of the collections of before.
* A debug build on the 8,692 mutations: no panic.
* How long a call takes, from a loop of 2,000,000 calls of `labs` against
  the same loop without: about 100 ns on the machine and 20 ns in a
  compiled program. The compiler in Parles compiling itself takes 5% longer
  (14.8 s against 14.1 s).

Not built: the machine calling C on AArch64 and on Windows. (The options
of "Static linking" are in the section of that name below.)
Not measured: anything on another system than x86-64 Linux.

## Pointers

`(ptr 'a)` is the address of something of C's, and there are words to make
room, to read and write what a pointer points to, and to move strings to
and from C (Part 3 of `ffi-design.md`; the table of the words is in
"Pointers" in the README at the top). A foreign word can take and give
pointers: `(ptr u8)`, `(ptr (ptr i32))`, `(ptr 'a)`.

**The type** is a built-in type with one argument, like `vec` (`data.rs`,
`BUILTIN_APPS`), and the words have ordinary types in the table of
built-in words (`builtins::typetable`): so a pointer is passed about, kept
in a tuple, compared with `=` and used as the key of a map like any value
(two pointers are equal if they are one address, and are in the order of
their addresses), and a definition called `load` or `offset` is another
word of that name, as for every built-in word.

**What a pointer points to.** Five words need to know it when the code is
made: `load` and `store` what kind of number is there, `alloc`, `offset`
and `item-size` how many bytes it is. They are dealt with as arithmetic on
a narrow type is (see "Number types"): where the word is used, the type
checker notes the type that says it (what `load` leaves; the pointer that
`store` and `item-size` are given and that `alloc` and `offset` leave:
`pointed`), and when all types are known the word is given the name of
what the pointer points to, `load:u8`, `store:f32`, `alloc:ptr` (`point`,
in `set_types`; in Parles `number-uses`, `note-word`, `pointee-of` and
`narrowed`), which is what the code generator looks up (`builtins::ops`).
If the type is still not known then, or is no number and no pointer, the
program is refused: `load: the type of what the pointer points to is not
known here; say it, as in (alloc 16) : (ptr u8)`; `alloc: what a pointer
points to is a number, a pointer or a foreign struct`. (Of several such errors the one whose message is first as
strings are ordered is said, after a number that its type does not have,
so that both compilers say the same.)

That is the rule of `ffi-design.md`, "its type must be settled at the
use", and it is stricter than what arithmetic does: a word such as `\get
[p -> load p]` has the type `(A (ptr 'a) -> A 'a)` for any `'a`, so nothing
ever says what its `load` reads, and it is refused; with a number, as in
`[p -> + 1 load p]`, it is a word of one number type, which its uses
settle. A use of an overloaded `load` whose candidates do not all take and
leave as many values is refused in the same way, since there is nothing to
note the type by.

**In the machine** a pointer is a value of its own (`Value::Ptr`, after the
others, as `u64` and the numbers with a fraction are), and the words are
instructions (see `src/program.rs`): `load` and `store` have the number of
the type in them (a number type's own, or 11 for a pointer), `alloc` the
size of an item; `offset` is the machine's multiplication by the size and
then `offset` in bytes; `item-size` is the size itself, and `cast` is no
code at all. `address` and `pointer` are `to` with 13 and 14. What the
instructions do is in `src/vm/ffi.rs`, for the machine and for the library
of a compiled program alike: `calloc` (of at least one byte, so that room
for nothing is still a pointer of its own), `free`, reads and writes that
do not ask for the address to be aligned, and a null pointer refused by
`load`, `store`, `ptr-str` and `ptr-str-n` (`load: a null pointer`). In
a compiled program each is a call of the library, as every instruction
that is not arithmetic on `i64` is.

**Before `main`** the only pointer is `null`, which is written into the
program as `#0p`; `alloc`, `free`, `load`, `store`, `offset`, `ptr-str`,
`ptr-str-n`, `str-ptr`, `address` and `pointer` are errors there (`only
main, and what it calls, can alloc`), in both compilers. `cast`,
`item-size` and `byte-length` are not, though `ffi-design.md` has every
word but `null` an error: the first two are no instruction of their own,
and the third has nothing to do with addresses.

**In a foreign word** a type in brackets that begins with `ptr` is a
pointer, whatever follows (`foreign::items`, `fx-items`): the type written
is the word's type, and C is given the address. After `...` a pointer is
allowed. The word that says the function has `ptr` for it (`f frexp - f64
f64 ptr`), the machine passes it as an integer, and the code of a compiled
program takes it from the stack with `parles_c_ptr` and gives a result
back with `parles_c_push_ptr`.

What was measured (against 3f005d6, "FFI"):

* `tools/fuzz/gen_mem.py` writes programs that write numbers of every type
  into 64 bytes at any place, read them back as other types, move pointers
  by items, keep pointers in the memory and ask for sizes, and works out
  what each should print with a `bytearray` and Python's `struct`: 2,000
  programs through `parlesc` and 1,500 through the compiler in Parles, none
  different; 300 more do the same as programs made of the LLVM code.
* `tools/fuzz/gen_ffi.py`, with pointers among the types of the C
  functions (given, given back, and after `...`): 1,580 functions, 6,320
  calls; the machine and the programs made at `-O0` and `-O2` print what C
  prints, with none different.
* `tests/ffi/` has C functions that read an array, fill one, give back
  memory to be freed, swap through two pointers, give a pointer to
  pointers, and take pointers after `...`: the program prints what the C
  program prints on the machine and compiled, as before; and
  `tests/programs/pointers.par` is run every way the other test programs
  are.
* The two compilers write the same program and the same LLVM code for
  those, and the same program or message for all but 6 of 9,593 mutations
  of seeds about pointers (`gen_mutate.py`, group `pointers`, alone and
  mixed with the groups about foreign words, overloaded words, numbers and
  declared types). The 6 are refused by both with different `No ... fits`
  messages; 4 of them have no pointer in them and differ in the same way
  at 3f005d6, and the other 2 differ in how a number that is not settled
  is shown there, as before.
* The compiler of before and this one write the same code and say the same
  of 38,008 fragments of the collections of before; of 8,692 mutations
  about foreign words they differ on 960, all of them syntax errors of
  `#foreign` whose wording changed with pointers.
* A debug build on the 9,593 mutations: no panic.
* How long: a `store` and a `load` together take about 40 ns on the
  machine and 25 ns in a compiled program (a loop of 2,000,000 against the
  same loop without); the compiler in Parles compiling itself takes 5%
  longer (13.4 s against 12.7 s).

Not built here: words that do
arithmetic without stopping or work on bits, which code that reads C's
memory soon wants. Not measured: a machine whose bytes are in the other
order, or whose pointers are not 64 bits.

## Structs of C

`#foreign #struct name {field : type ...};` says how a struct of C's is laid
out, and makes each field a word on a pointer to the struct that leaves a
pointer to the field (Part 4 of `ffi-design.md`; the language is described
in "Structs of C" in the README at the top).

**In the tokens** (`foreign::structure`; `fx-struct` in `parlesc.par`), as
`#foreign` is, the statement becomes the declaration of a type and the
definitions of the words of the fields:

    #foreign #struct box {lo : pt  tag : (array u8 4)};

    #type box {:s.box pt (array u8 :4)};
    \lo [:f 0 : (A (ptr box) -> A (ptr pt))];
    \tag [:f 1 : (A (ptr box) -> A (ptr u8))]

The type is a declared type like any other for the modules, the parser and
the type checker (its name is in scope where a type's is, a module keeps or
exports it, a second one of the name is `Type declared twice`); the one
constructor has a name that cannot be written, by which `Data::new` and
`make-data` know the type for a struct of C's: they make no constructor of
it, so there is no word of that name and no value of the type, and keep the
types of its fields, which have no names there, to lay it out. The words of
the fields are definitions: so one name can be a field of several structs,
which the types tell apart as they do any words of one name, and a field
can have the name of any other word. If the statement is exported, the type
and every word are. The body of such a word is one word of the compiler's
own, `:f` and the number of the field, with the type of the word written on
it. (The count of an array is written as a name after a colon, since a type
has no numbers in it; `array` is a built-in type of two arguments that only
a struct's fields are of.)

**The layout** is worked out when the declarations are gone through
(`Data::lay_out`, `Layout`; `struct-layout`), each struct after the ones
inside it: C's rule for machines of 64 bits, the same on x86-64 Linux,
AArch64 and Windows x64. A field that is no number, pointer, struct of C's
or array of those is an error there (`Field 2 of the foreign struct s is
not a number, a pointer, a foreign struct or an array of those`), and so is
a struct that has itself inside it (`The foreign struct s has itself inside
it: only a pointer to it can be, (ptr s)`). (The compiler in Parles keeps
no table of layouts: it works one out from the declarations each time it
is asked, which is a few times a struct.)

**How far in a field is** is not known where the tokens are dealt with: a
struct inside may be declared in another file. It is found as what a
pointer points to is found for `load` (see "Pointers"): the type checker
notes the type of the pointer that the word `:f N` is given, which the type
written on it makes a pointer to the struct, and when the types are known
the word becomes `:f=` and the number of bytes (`point`; `field-far`),
which the code generator makes `offset` by that number, or nothing for the
first field. So a field word costs the call of a word and one instruction.
In the same place `alloc`, `offset` and `item-size` on a pointer to a
struct are given its size in place of a type's name (`alloc:56`), and
`load` and `store` are refused (`load: only a number or a pointer is read
or written through a pointer`).

Nothing is new in the machine, in the library of a compiled program or in
the LLVM code.

What was measured (against 26d34e2, "Pointer support"):

* `tools/fuzz/gen_struct.py` declares structs of random shapes (numbers of
  every type, pointers, arrays, structs declared before, inside and in
  arrays; ten field names among them all, so that most are fields of
  several structs), has C fill one of each, and prints the size of each,
  how far in each field is, and every number in it as the words of the
  fields find it: 252 structs, 9,118 lines, the same as what a C program
  prints with `sizeof`, `offsetof` and the fields themselves, on the
  machine and compiled.
* `tests/ffi/` has C functions that read a struct with an array of structs
  in it, change one, and follow a list of them; `tests/programs/structs.par`
  has no C in it and is run every way the other test programs are.
* The two compilers write the same program and the same LLVM code for
  those, for 6 sets of 5 random structs, and for the cases of
  `tests/ffi.rs` (the same message for those that are refused); and the
  same program or message for all but 2 of 7,807 mutations of seeds about
  structs (`gen_mutate.py`, group `structs`, alone and mixed with the
  groups about pointers, foreign words and declared types). The 2 are
  refused by both with different `No ... fits` messages, as some
  overloaded words with numbers were before.
* The compiler of before and this one write the same code and say the same
  of 46,700 fragments of the collections of before (those about foreign
  words among them); of 9,593 mutations about pointers they differ on 2,
  where the message about what a pointer points to has changed.
* A debug build on the 7,807 mutations: no panic.
* How long: a field word takes about 140 ns on the machine and 30 ns in a
  compiled program (a loop of 2,000,000 with two of them, against the same
  loop on a plain pointer; the times of that machine vary by a third). The
  compiler in Parles compiling itself takes about 4% longer. It is slow,
  as it was, on a program with many words of one name: one of the
  generated programs, 921 lines in which each of ten field names is a field
  of several of twelve structs, takes it 130 s, and `parlesc` 1.4 s.

Not built: unions, bit-fields, packed structs; a struct given to C or had
from it other than by pointer; `bool` as the type of a field (`u8` is its
layout). Not measured: any other machine than x86-64 Linux, though the rule
of the layout is said to be the same on the others of 64 bits.

## Functions that C calls

A foreign word can take a function of the program, which C calls
(`ffi-design.md` left this for later, as "callbacks"; the language is
described in "Functions that C calls" in the README at the top). Two
things were decided when it was built: a function is C's for the call that
it is given to, unless the type says `kept` before it, and there is no
limit on how many C holds.

**In the compilers** nothing is new but in `foreign.rs` and the section
"foreign words" of `parlesc.par`: among what a foreign word takes, a type
in brackets that does not begin with `ptr` and has an arrow in it is a
function that C calls (`called`, `fx-called`). The tokens of the type stay
in the type of the word, so the type checker checks what is given as it
checks any function given to a word; and in the word that says the C
function, the argument is said as `&` (or `@` after `kept`), what the
function gives (`-` for nothing) and what it takes, C's first parameter
first, with commas between:

    #foreign qsort : (A (A (ptr i32) (ptr i32) -> A i32) u64 u64 (ptr i32) -> A);
    \qsort : (...) [:c qsort - - ptr u64 u64 &i32,ptr,ptr]

**How C calls it** (`src/vm/ffi.rs`, "Callbacks"; the same code on the
machine and in the library of a compiled program). When the foreign word
is called, the closure is given a place in a table (`Entry`), and C is
given the address of 24 bytes of code made for that place, a _thunk_: it
loads the address of the entry and jumps to one piece of code that every
thunk shares (`parles_callback_entry`, in assembly), which puts the six
registers of integers and the eight of numbers with a fraction in a row and
calls `parles_callback` with the entry, the row, and where the arguments
are that found no register. That takes each argument from where C puts one
of its type, as the entry's types say, has the closure run, and gives back
what it left in both of the registers where C looks for a result, so that
one piece of code serves functions that give an integer and functions that
give a number with a fraction.

The thunks are in memory that can be both written and run, which is asked
of the system (`mmap`) 64 KiB at a time, as they are needed: that is what
"no limit" costs, and it is why nothing here is a fixed table of functions
compiled in advance. A system that gives no such memory gives the program
an error that says so.

**For how long.** A function given plainly is let go of when the call
that it was given to returns (`State::finish`; in a compiled program
`parles_c_end`, which lets go of what was given since the `parles_c_begin`
of the same call, so that a call of C made by a function that C called
does not let go of the outer call's): the closure is dropped, and the
entry is free for another. Its thunk stays where it is, and if C calls it
before the entry has been given to another function, the program is
stopped with a message. The free entries are used again oldest first, so
that this is likely; once an entry has another function, a late call would
call that one. A function that is `kept` has an entry for the rest of the
run, found again by its quotation and the environment it was made in, so
keeping the same closure a second time makes nothing new.

**Who runs it.** On the machine, the run that called the C function is in
the middle of an instruction. `execute` was made into two parts for this:
what a run has in common with the runs inside it (`Shared`: the program,
the values it starts with, the count of environments, the output, what is
captured, the C side) and `run_calls`, which has the calls under way and
the stack to itself. A function that C calls is run by a `run_calls` of
its own (`reenter`), with the arguments as its stack. The parts in common
are behind a pointer and are found again at each instruction, never held
across a call of C; the machine is as fast as it was (the compiler in
Parles compiling itself takes the same time to within what the timings
vary by). If the function stops the program, that cannot be passed up
through C: it is kept (`stopped`), every later call from C returns at once
with nothing run, and the machine stops with it when C returns. In a
compiled program the library pushes the arguments, calls the closure as
any closure is called, and pops the result (`run_for_c`); what stops the
program stops it there.

Who runs the functions is said for the thread, around each call of C
(`ffi::runner`). C calling a function of the program when no call of C is
under way (from another thread, or after the machine has ended) cannot be
served: the process says so and ends.

What was measured (against 62044d7, "Basic structs"):

* `tests/ffi/`: C functions that take functions of every kind (two
  integers; numbers with a fraction; an `f32`; a `bool` from a `u8`;
  strings; pointers taken and given back; 22 arguments of both kinds, some
  of which find no register; a function that calls C, which calls a
  function; two that C keeps), given words, quotations and closures: the
  program prints what the C program prints, on the machine and compiled at
  `-O0` and `-O2`, and made by `parlesc -o`.
* `tests/ffi.rs`, `functions_that_c_calls`, on the machine and compiled: a
  function that stops the program (`fail`, a division by zero); C calling
  a function after the call it was given for; 100,000 different closures
  kept at once, and the right one called; 300,000 given for one call each.
* `tools/fuzz/gen_ffi.py`, which now gives one argument in eight of its
  random C functions the type of a function that C calls (up to 20 numbers
  and booleans taken, any number type, `bool` or nothing given, `kept` or
  not), called once by the C function: 2,560 functions on the machine and
  440 compiled (`-O0` and `-O2`), all printing what C prints.
* The two compilers write the same program and the same LLVM code for the
  test program and for two of those sets, and the same program or message
  for all but 1 of 7,850 mutations of seeds about such functions
  (`gen_mutate.py`, group `callbacks`, alone and mixed with the groups
  about structs, pointers, foreign words and overloaded words); the 1 has
  no C in it and is one of the differences in `No ... fits` that were
  there before.
* The compiler of before and this one write the same code and say the same
  of 38,008 fragments of the collections of before; of 26,092 mutations
  about foreign words, pointers and structs they differ on 774, all of them
  syntax errors of `#foreign` whose wording changed.
* A debug build on the 7,850 mutations: no panic.
* How long: a call by C of a function of the program takes about 280 ns on
  the machine and 150 ns in a compiled program (a C function that calls
  one 1,000,000 times); giving C a new closure for one call, the call and
  the function called once, about 1.4 µs and 0.5 µs.

Not built: a function that C calls taking or giving another function, or
taking `...`; a C function giving a function (it gives a pointer, and the
program cannot call that); any of this on a system other than x86-64 Linux,
where the program is told that it cannot be done. Not measured: a system
that refuses memory that is both written and run (the error is written,
and has not been seen).

## Static linking

How a program of the system is linked is said to the compiler
(`ffi-design.md`, "Static linking"; the options are described in "Calling
C" in the README at the top, and at the head of `src/bin/parlesc.rs`).

* `-L directory` adds a place to look for the libraries that the program
  names, before those of `PARLES_LIBRARY_PATH` and the system's.
* `--static-library name` has `libname` taken from its archive: as
  `#library static "name"` does, whether the program says `#library
  "name"` or does not name the library at all.
* `-static` makes a program with no shared library in it and no need of
  the system's loader: every library is taken from its archive, the C
  library included.
* `--shared-library archive.a -o library.so` makes a shared library of an
  archive, for `parlesvm`.

**Where they go.** The first three change nothing in how a program is
compiled: they are lines at the head of the LLVM code, after the lines of
the libraries (`llvm.rs`; `foreign::Table` has them for it, and `ll-libs`
in `parlesc.par`), which is why they are for `-o` and `--llvm` and a usage
error otherwise:

    ; library m
    ; library static z
    ; search lib
    ; link static

`native.rs` reads them from the code it is given (`Link::of`) before LLVM
sees it. So the word `native` and its five arguments are what they were,
the compiler in Parles takes the same options after the name of the
program and prints the same lines, and a program that it makes is the
program that `parlesc` makes, byte for byte. With `--llvm` the lines are
written and it is for whoever links the code to do as they say (`clang
-static`, `-L`, `-l`).

**The link.** The libraries of the program are given to the linker after
the code, as one group (`--start-group`), so that the order they are named
in does not matter; one that is to be its archive is between `-Bstatic`
and `-Bdynamic`. With `-static` the program is made static and able to be
loaded anywhere (`-static -pie --no-dynamic-linker`, with `rcrt1.o` in
place of `Scrt1.o` and `libgcc_eh` in place of the shared `libgcc_s`): the
code is made for that already. If the C library's files for it are not on
the machine (`rcrt1.o`, `libc.a`; GCC's `libgcc_eh.a`), the compiler says
which and what package has them. A library that has no archive is an error
of the linker that names it (`unable to find library -lz`). A program
that uses the word `native` is refused (`a program that makes programs
(the word native) cannot be made without shared libraries`): it loads LLVM
when it runs.

**A shared library of an archive** is everything in the archive
(`--whole-archive`) with what it calls of its own bound to itself
(`-Bsymbolic`), and the C library's two halves named if it uses them
(`Linux::shared`). Only `parlesc` has the option, since it compiles no
program.

What was measured:

* With the linker inside the compiler (LLD 18), which `ffi-design.md` had
  only measured GNU ld for: a static program that can be loaded anywhere
  links and runs, with the library of this crate in it. An archive that
  was compiled for a shared library (`-fPIC`) is made one; an archive that
  was not is refused by LLD (`relocation R_X86_64_32 cannot be used
  against local symbol; recompile with -fPIC`), with or without `-z
  notext`, where GNU ld made a library of it. LLD says nothing of the C
  library's functions that still want shared libraries in a static program
  (looking up hosts and users), which GNU ld warns of: the warning that
  `ffi-design.md` meant to pass on is not there to pass.
* `tests/native.rs`, `the_libraries_of_a_program_are_linked`: the test
  program of `tests/ffi/`, which asks for its library plainly, made with
  `-L` (it runs with the shared library and not without), with
  `--static-library` (it runs without), and with `-static` (it runs
  without, and `readelf` shows no library that it needs, where the other
  needs some; with only the shared library to be found it is not made); a
  program that uses `native` is refused; and the shared library made of the
  archive is what `parlesvm` then runs the same program with. All print
  what the C program prints.
* `tests/ffi.rs`, `how_a_program_is_linked`: both compilers write the same
  lines for the same options, and both refuse the options without `--llvm`
  or `-o`. The compiler in Parles, made a program, makes the same bytes as
  `parlesc` with `-static`, with `--static-library` and with `-L`.
* A program that prints one line is 2.0 MB made with `-static` and 0.85 MB
  without; the test program 2.2 MB and 1.05 MB. Making either takes the
  same time (0.7 to 0.9 s).
* Nothing else changed: 30,812 fragments of the collections of before
  compile to the same code with the same messages.

Not built: `parlesvm` has no `-L` of its own (`PARLES_LIBRARY_PATH` is
what it looks at); the compiler in Parles has no `--shared-library`. Not
measured: AArch64, where the names of the files are written and nothing
was run.

## The Python implementation

Parles was first implemented in Python: a compiler and a machine for
fragments, in the top directory. This crate began as a conversion of it,
and for as long as it was there the two were kept in step: for a fragment
that used nothing newer, the compiled text was the same byte for byte and
the messages were the same. It has been removed; it is in the history of
the repository, with the tool that compared the two (`tools/compare.py`).
What is left of it here is its tests: the fragments in `../tests`, and the
cases of `tests/types.rs`. `tools/fuzzgen.py` writes mutations of those
fragments, one to a line, as it did for the comparison:

```
python3 tools/fuzzgen.py .. 4000 2 > /tmp/fuzz.txt
```

## Changing the compiler without changing what it does

`tools/fuzz` has the generators of programs and the checkers that were used to show that the
rewrites of the passes left the compiled text and the error messages as they were, and the
harness that measured how deep programs can nest. See `tools/fuzz/README.md`.

## Differences

These are the differences from the Python implementation, for programs that
both accept or ought to. The syntax under "Beyond the first implementation" also changes
what three kinds of old program mean: a backslash or a `%` in a string is now
an escape or a directive, and `#;` is now a comment (it used to be the word
`#` followed by `;`).

* The value of a binding ends at the next `;` even when there are bindings
  in it, and their scope does not end there: `\a \b f x; rest` binds two of
  the values that `f x` leaves (the top one to `b`) and `rest` can use both.
  The same goes for a binding after a `|` in the value of a binding
  (`\a x | \b f; rest`). In Python `rest` is part of the value of `a`,
  inside the scope of `b` and outside that of `a`, and so it was here. The
  parser keeps the statements of such a value (`Pending`) and hands them to
  the line the value was written on, which costs the same for each binding
  however many are written one after another. A `#type` declaration can
  follow such a line; it used to be taken to be inside the value.
* The receiver of a method call is the one thing before the dot, so that
  `+ p.x p.y` is `+ (x p) (y p)`. In Python it is everything to the left,
  back to the last `;`, `|` or opening bracket, and so it was here.
* A type declared for code where it is used (`5 : str`, `x : i64`,
  `(f 1) : i64`) is checked against the code. Python takes the declared type
  of a literal on trust, whatever it is, and ignores the others; so did this
  implementation.
* A name written as a type must be `i64`, `str`, `bool` or a declared type.
  Python takes any word for a type (`[x : foo -> x]`), and so did this
  implementation before it had declared types.
* Brackets without an arrow in a type, `(A i64)`, are a declared type and
  its arguments. They used to be the syntax error `expected '->'`; now what
  is wrong, if anything, is found later (`Unknown type: A`).
* `#type`, `#struct`, `#match` and `#else` are syntax. They used to be
  ordinary words.
* `#(`, `#[` and `#{` begin literals. They used to be the word `#` followed
  by a bracket, as `# (` with a space still is.
* `tuple`, `vec` and `map` are types. They could be declared with `#type`
  before, and were an `Unknown type` otherwise.
* `λ` where a word would begin is the operator `\` (`λx 5` is `\x 5`). After
  the first character of a word it is part of the word, as every `λ` is in
  Python, where `λx` is an ordinary name.
* The words `→` and `∀` are `->` and `forall`. In Python they are ordinary
  words.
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
* A definition does not hide a word of the same name that takes something
  else: both are that name, and a use means the one that fits (see
  "Overloaded words"). In Python, and here before, the later definition was
  the only one from there on. A program that relied on that still means the
  same where the earlier word does not fit the later one's uses.
* The VM frees environments by reference counting. The environment of a scope
  that defines a recursive word refers to itself through that word's closure
  and is kept until the VM exits.
