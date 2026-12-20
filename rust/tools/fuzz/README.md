# Tools for changing the compiler without changing what it does

The compiler has been rewritten pass by pass more than once (the parser, then every other pass,
to stop them recursing; the type checker's generalisation and its handling of words inside
recursive words, for speed). Each time the requirement was that programs compile to the same
text and are rejected with the same messages as before. These are the tools that checked it.
They need Python 3 and nothing else.

All of them but `gen_program.py`, `gen_init.py`, `gen_modules.py`, `gen_rebound.py`, `run_programs.py`, `rundiff.py`, `selfdiff.py`
and the groups `structure`, `init` and `modules` of `gen_mutate.py` work on _fragments_: code that leaves what it works out on the stack, which is
what there is to compare and to look at. Where a tool is given a compiler or a machine, the
command may have arguments, and for fragments it has one: `"target/release/parlesc --fragment"`,
`"target/release/parlesvm --fragment"`. A build from before there were programs takes no such
argument, and compiles what is now called a fragment.

The method:

1. Keep a release build of the compiler from before the change (`cp target/release/parlesc
   /somewhere/old-parlesc`).
2. Generate programs, one per line.
3. Run both builds on every program and compare exit status, output and error text
   (`diff.py`). Any difference is either a bug or a change that was meant.
4. Run the new debug build on the same programs (`crashes.py`). A debug build checks the type
   checker's levels against the definition they stand in for, and panics where they disagree.
5. Reduce whatever turns up to a few tokens (`reduce.py`) and make it a test.

```
cargo build --release && cargo build
python3 tools/fuzz/gen_typed.py 9000 1 0.8 | sort -u > typed.txt
python3 tools/fuzz/gen_mutate.py 12000 1   | sort -u > mutated.txt
python3 tools/fuzz/diff.py "/somewhere/old-parlesc --fragment" "target/release/parlesc --fragment" typed.txt mutated.txt
python3 tools/fuzz/crashes.py "target/debug/parlesc --fragment" typed.txt mutated.txt
```

About 10,000 programs take a minute or two to compare.

## Generators

Each writes one program per line and is repeatable from its seed.

| | what it writes | compile |
|---|---|---|
| `gen_typed.py COUNT SEED [RECURSIVE]` | well-typed programs in which every expression is a number: closures capturing variables from several levels out, words with arguments, curried functions, blocks, polymorphic words used at two types, recursive words with further words defined inside | 60% |
| `gen_loose.py COUNT SEED` | the same kinds of thing put together without regard to types, with type declarations | 9% |
| `gen_mutate.py COUNT SEED [GROUP... \| --seeds FILE]` | token mutations and splices of hand-written seed programs about one part of the type checker (groups `recursion`, `nested`, `declared`, `apart`, `literals`, `collections`, `cursors`, `stacks`, `bindings`, `overload`, `numbers` (the number types: what is written, arithmetic, conversions, formats), `foreign` (foreign words and libraries), `pointers` (the words on pointers), `structs` (structs of C's) and `callbacks` (functions of the program that C calls; all four for the compilers only, since a mutation that compiles may call a C function with what it does not take, or read memory that is not there) and `growing` are built in; an old compiler needs a memory limit for `growing`: `ulimit -v`). The group `structure`, which has to be asked for, is of programs: statements outside all brackets, `main`, types declared for words. The group `init`, likewise, is of programs that do their work in those statements, which the compiler runs: every kind of value made there and used by `main`, and every way of being stopped there. The group `capture`, likewise, is of programs that keep what they print (`capture`, `captured`) and that ask for a program to be made (`native`, of a file that cannot be written: leave those out for `llvmdiff.py`, since the word has something to make programs with in one of the two) | 10% |
| `gen_modules.py COUNT SEED` | programs with modules: `#mod`, `#export` and `#import` in all their forms, nested, with words of one name in several modules, values, declared types and words, and a `main` that uses what is in scope by plain names and by `module::name`; names from a small set, so that many are hidden, exported twice or brought in by two imports | about half |
| `gen_rebound.py COUNT SEED` | programs in which a module binds one name more than once, in a random order: its own values and words, imports of the same module twice and of another, imports of what a module inside it exports of its own, and export lists. What such a module exports is where `parlesc` and the compiler in Parles have differed, and `gen_modules.py` makes few of these | a third |
| `gen_program.py FILE SEED` | a program for each fragment of a file: the fragment with the value of its last statement bound and printed by a `main`, or as the body of a word, or as it is | a quarter of `gen_typed.py`'s |
| `gen_init.py FILE SEED` | a program for each fragment of a file that does the fragment's work before `main`, where the compiler runs it: what the last statement leaves is bound, and `main` works it out again and ends with 0 if the two are equal, or prints both, or only refers to it | half of `gen_typed.py`'s, a third of `gen_data.py`'s |
| `gen_init.py --edges COUNT SEED` | programs that work out, before `main` and again in it, something at an edge of what the machine does: arithmetic near the largest and the smallest number, formats with flags, widths and precisions, a key that a map does not have | all; a third are stopped |
| `gen_apart.py COUNT SEED [DEPTH]` | well-typed programs of recursive words inside recursive words, DEPTH deep (default 5), whose inner words use the arguments, values and words of the ones around them and call them: what the types kept for such words are tested with. Keep DEPTH under 8 for a compiler from before those | 50–70% |
| `../fuzzgen.py` (`python3 tools/fuzzgen.py .. COUNT SEED`) | token mutations of the fragments in `../tests` and in `tests/fragments` | 8% |
| `gen_comments.py PROGRAMS SEED` | the programs of a file with `#;`, operators and brackets put in at random | 6% |
| `gen_soup.py COUNT SEED [literals]` | random token sequences, for parsers; with `literals`, the brackets `#(`, `#[` and `#{` among them | 20% parse |
| `gen_data.py COUNT SEED [typed\|fields]` | programs with declared types: built by type over a fixed set of declarations (`typed`), or mutations and splices of seed programs about fields that several types have (`fields`) | 50%, 16% |

The first is the test of the code generator and the machine, since its programs compile and
run. The second and fourth are for error messages. The third is the one that has found what
the others missed: both mistakes in the rewrite of the type checker were found by mutating a
few dozen programs written about the part being changed (see the regression tests in
`tests/types.rs`). When working on a part of the checker, write seeds for it.

It is worth counting how often the new code is reached, with a temporary `eprintln!` on the
new path and a count of the lines it prints: programs that agree without reaching it show
nothing.

## Checkers

| | |
|---|---|
| `diff.py OLD NEW FILE...` | the programs on which two builds of `parlesc` differ |
| `crashes.py PARLESC FILE...` | the programs a build neither compiles nor rejects (panic, overflow, timeout) |
| `vmdiff.py PARLESC OLD_VM NEW_VM FILE...` | compiled programs on which two builds of `parlesvm` differ |
| `comment_model.py REFERENCE PARLESC FILE` | `#;` comments against a model of them written independently, in Python |
| `reduce.py crash PARLESC FILE`, `reduce.py differ OLD NEW FILE` | the first failing program of a file, cut down to a small one that still fails |
| `selfdiff.py PARLESC PARLESVM PARLESC_CODE [--fragment] [--llvm] FILE...` | the programs (or fragments) on which the compiler and the compiler in Parles differ, in the text or in the message; with `--llvm`, in the LLVM code |
| `rundiff.py OLD_PARLESC OLD_PARLESVM NEW_PARLESC NEW_PARLESVM FILE...` | the programs that do not do the same in two builds: what they print, their status, what stops them (a message of the machine and the same message of the compiler, which runs the statements outside all brackets, count as the same) |
| `run_programs.py PARLESC PARLESVM FILE...` | `sound.py` for programs: the accepted programs that go wrong, when they are run or, in the statements outside all brackets, when the compiler runs those. Printing before `main` and calling a declared word before its definition are not counted: types do not rule them out |
| `sound.py TYPEOF PARLESVM FILE` | the accepted programs that go wrong when run: stopped by the VM for a reason that types should rule out (a number where a function was expected, a missing field, and so on) |
| `typeof.rs` | an example program that prints the type and the compiled form of each program, for `sound.py` (instructions inside) |
| `dump.rs` | an example program that prints syntax trees, for comparing two parsers on `gen_soup.py`'s output (instructions inside) |
| `llvmdiff.py PARLESC PARLESVM LIBRARY [--fragment] FILE...` | the programs that do something else as a binary made of their LLVM code (`parlesc --llvm`, `clang`, the library `target/release/libparles.a`) than on the machine: in what they print, in what they say when they are stopped, or in their status. Needs a `clang` of LLVM 18 or later (`--clang` names it); or, with `-` for the library, neither: the binary is the one that a `parlesc` built with the feature `native` makes by itself (`parlesc -o`). `--opt -O0` is for the other ways the code is made |

| `gen_ints.py COUNT SEED [--check PARLESC PARLESVM]` | programs of arithmetic and conversions on the integer types, some of it before `main`, and what each should print and how it should end, worked out with Python's integers; with `--check`, the programs that the compiler and the machine do something else with |
| `gen_floats.py COUNT SEED [--check PARLESC PARLESVM]` | the same for all ten number types, `u64`, `f32` and `f64` above all: arithmetic, comparison, conversions, the bits and the text of a number, and formats of every kind, some of it before `main` (what would be printed there is made there, by the compiler's own formatting); worked out with Python's integers, floats and `%` formatting. Give a script that runs the compiler in Parles as PARLESC to check that one on its own machine | all but the 4% that are meant to be refused |
| `gen_ffi.py DIR COUNT SEED [--check PARLESC PARLESVM [LIBRARY [CLANG]]]` | a C library of COUNT functions of random types (up to 22 arguments of every type that a foreign word can have, some after `...`), a program that calls each four times as a foreign word, and a C program that makes the same calls; with `--check` it builds them with `cc` and reports where the program, on the machine and as a binary made of its LLVM code at `-O0` and `-O2`, prints something else than the C program | all |
| `gen_mem.py COUNT SEED [--check PARLESC PARLESVM]` | programs that write and read 64 bytes from `alloc` through pointers to numbers of every type, at any place: numbers written and read back as another type, pointers moved by items, pointers kept in the memory itself, `item-size`; what each should print is worked out with a `bytearray` and Python's `struct` | all |
| `gen_struct.py DIR COUNT SEED [--check PARLESC PARLESVM [LIBRARY [CLANG]]]` | COUNT structs of C's of random shapes (numbers, pointers, arrays, structs declared before, inside and in arrays; few field names, so that most are fields of several structs), a C library that fills one of each, a program that prints the size of each, how far in each field is and every number that C wrote, and a C program that prints `sizeof`, `offsetof` and the same numbers; with `--check` it builds them and reports where the program, on the machine and compiled, prints something else | all |

All of them exit with status 1 if they found something.

## Changing what the type checker accepts

The method above shows that a change kept what the compiler does. A change that is meant to
accept new programs (declared types were one) needs a different check: that what is accepted
is right. `sound.py` runs the accepted programs and reports any that the VM has to stop for
a reason the types should have ruled out, and, since it compiles them with a debug build, any
on which the checker's own assertions fail:

```
mkdir -p examples && cp tools/fuzz/typeof.rs examples/ && cargo build --example typeof
cargo build --release
python3 tools/fuzz/gen_data.py 6000 1 typed  > typed.txt
python3 tools/fuzz/gen_data.py 8000 2 fields > fields.txt
python3 tools/fuzz/sound.py target/debug/examples/typeof "target/release/parlesvm --fragment" typed.txt
python3 tools/fuzz/sound.py target/debug/examples/typeof "target/release/parlesvm --fragment" fields.txt
```

For programs:

```
target/release/parlesc ../selfhost/parlesc.par > parlesc.code
python3 tools/fuzz/gen_mutate.py 9000 1 structure | sort -u > structure.txt
python3 tools/fuzz/gen_program.py typed.txt 2 > programs.txt
python3 tools/fuzz/run_programs.py target/debug/parlesc target/release/parlesvm structure.txt programs.txt
python3 tools/fuzz/selfdiff.py target/release/parlesc target/release/parlesvm parlesc.code structure.txt programs.txt
python3 tools/fuzz/gen_modules.py 9000 1 | sort -u > modules.txt
python3 tools/fuzz/gen_mutate.py 6000 1 modules | sort -u >> modules.txt
python3 tools/fuzz/run_programs.py target/debug/parlesc target/release/parlesvm modules.txt
python3 tools/fuzz/selfdiff.py target/release/parlesc target/release/parlesvm parlesc.code modules.txt
```

The compiler runs the statements of a program that are outside all brackets, and writes what
they made. A change to that, or to how a program is compiled at all, is checked by what
programs do, in a build from before and in the new one (`rundiff.py`), on programs that do
their work there:

```
python3 tools/fuzz/gen_mutate.py 12000 1 init | sort -u > init.txt
python3 tools/fuzz/gen_init.py typed.txt 1 > init-typed.txt
python3 tools/fuzz/gen_init.py --edges 6000 1 > edges.txt
python3 tools/fuzz/rundiff.py /old/parlesc /old/parlesvm target/release/parlesc target/release/parlesvm init.txt init-typed.txt edges.txt
python3 tools/fuzz/selfdiff.py target/release/parlesc target/release/parlesvm parlesc.code init.txt init-typed.txt edges.txt
```

Half of what `gen_init.py` writes needs no other build to compare with: `main` works out again
what was worked out before it and ends with status 0 if the two are equal. Mutation makes
statements that never end, which the compiler then never finishes: these tools give it ten
seconds (`PARLES_LIMIT` changes that for `rundiff.py`) and a limit on its memory.

The machine in the compiler in Parles lets go of environments that are no longer in use, once
1,024 more have been made (`x-spare` in `selfhost/parlesc.par`), which few of these programs
make. To test that, compile a copy of `parlesc.par` in which `x-spare` is 1, so that it happens
at every call that makes an environment, and give `selfdiff.py` that:

```
sed 's/^\\x-spare \[1024\];/\\x-spare [1];/' ../selfhost/parlesc.par > stress.par
target/release/parlesc stress.par > stress.code
python3 tools/fuzz/selfdiff.py target/release/parlesc target/release/parlesvm stress.code init.txt init-typed.txt edges.txt
```

For tuples, vectors and maps the programs are `gen_mutate.py COUNT SEED literals` and, for the
words that take them apart, `gen_mutate.py COUNT SEED collections` (about one in eight and one
in twelve compile and run), and for going through them, `gen_mutate.py COUNT SEED cursors` (one
in twenty). A position that a vector does not have, a key that a map does not have and `next`
of a cursor that is at the end stop a program, as division by zero does; `sound.py` does not
count them.

The programs have to run to be of use, so the generator matters more here than for `diff.py`:
of 14,000 programs from the two modes of `gen_data.py`, about 4,500 compile and run.

## Depth and time

`depth.py` writes programs nested to a chosen depth in some two dozen shapes (`--list`), and
with `--run` compiles them at growing depths under a limited stack, reporting time, peak memory
and, where the compiler failed, the last pass that finished:

```
python3 tools/fuzz/depth.py --run target/release/parlesc --sizes 1000,100000 quotes closures words
python3 tools/fuzz/depth.py --run target/release/parlesc --sizes 1000,100000 rec-outer-arg
python3 tools/fuzz/depth.py closures 5
```

The shapes whose names begin `rec-` are recursive words inside recursive words. `rec-outer-arg`
is the case whose time doubled with each level before such words were inferred apart from
their surroundings (never run a compiler that old on it more than 14 deep); `rec-declared` and
`rec-passed` are the two ways of writing it that never did.

The peak memory includes a few megabytes of the harness itself. Every nested shape leaves the
stack no higher at the bottom of the nest than at the top, so that what is measured is the cost
of nesting. The cost of a high stack (a program that leaves n values has a type with n items)
is what the four shapes whose names begin `high-` measure: time and memory used to grow with
the square of n there, and must grow with n.

```
python3 tools/fuzz/depth.py --run target/release/parlesc --sizes 1000,10000,100000 high-values high-computed high-taken high-unknown
```

`passes.py PROGRAM PARLESC...` times each pass of one or more builds on a program, taking the
least of seven runs. Timings on a shared machine vary by a factor of two or more from run to
run, so compare builds within one invocation and do not compare numbers taken at different
times.

A warning from experience: do not compare with an old build on a program that the old build
takes exponential time on (the `rec-` shapes, before words inside recursive words were kept).
`diff.py` gives up on a program after a minute; `passes.py` does not.
