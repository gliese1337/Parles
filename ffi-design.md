A foreign function interface for Parles: design
=====

Status: Parts 1 to 4 and callbacks are built, in both compilers. Part 1, number types: `num` is called `i64` everywhere (`rust/tools/numtypes.py` converts a program), and all ten number types are there, with literals, suffixes, arithmetic, conversions and the formats `%f %e %g` (see "Number types" in `rust/README.md`). Part 2, foreign words: `#foreign`, `#library`, `...` and `errno`, on the machine (x86-64 Linux) and in compiled programs ("Foreign words" there). Part 3, pointers: `(ptr 'a)` and the words of the table ("Pointers"). Part 4, C structs: `#foreign #struct`, with `(array type count)` ("Structs of C"). Callbacks, which this text left for later: a function type among what a foreign word takes, `kept` before one that C keeps ("Functions that C calls"). Each of those sections says what was built, where it differs from this text, and what was measured. Not built: of "Static linking", the options (`-L`, `--static-library`, `-static`, `--shared-library`; `#library static` and a library that is a file are built); the machine calling C, and any program being called by C, on anything but x86-64 Linux. Written against 0885e14 ("Reduce linked runtime size"). Types are written as they are at that commit, bottom of the stack first and the top last; argument lists and calls with the first argument on top.

What was asked
-----

"Design an FFI for calling C library functions."

Your decisions
-----

1. `parlesvm` calls C functions too, with `dlopen`/`dlsym` and no new crate, so that a program with foreign words can still be compared on the VM and as a native program.
2. Floating point: "Replace the `num` type with u8, u16, u32, u64, i8, i16, i32, i64, f32, and f64." This is a change to the language of its own, and the larger half of this design (Part 1).
3. Memory: both a pointer type with unsafe words that read and write memory, and declared C structs whose layout the compiler works out.
4. Callbacks (a quotation given to C as a function pointer): later. The syntax is kept free for them.
5. Static linking is allowed for as well as dynamic (asked after the first draft). I read it as both things the words can mean: one C library linked into the program from its archive, and a whole program with no dynamic parts. See "Static linking".

What was measured
-----

On the sandbox (x86-64 Linux, gcc 11.4, `-O0` and `-O2`, same results at both). The probes are C programs that call through `dlsym` the way the VM would have to; they are in `ffi-probe/` beside this file. There was no Rust or LLVM in the sandbox, so nothing here is measured on the compilers themselves.

| Question | Result |
|---|---|
| Can a function be called through one fixed signature of six integers, without knowing its type? | Yes: `strlen`, `getenv`, `atoi`, an 8-argument function (through eight integers), `snprintf`. |
| Does the result come back ready to use? | No. `int` −5 comes back as `0xfffffffb`, `short` −3 as `0xfffffffd`, `unsigned char` 0xff as `0x1ff` at `-O0`. The caller must cut the result to the declared C width and extend it. So a declaration has to give exact widths. |
| Integers and floating point mixed? | Yes, through one signature of 6 integers + 8 doubles: `pow`, `ldexp(double, int)`, `mix(int, double, long, float, double)`. An `f32` goes as its 32 bits in the low half of a double's slot, and comes back the same way. |
| More arguments than registers? | Yes, with the signature continued by a variadic tail: a 9th double, a 7th integer, and a function of 8 integers and 10 doubles interleaved (2 + 2 on the stack) all arrive, the stack words in the order the function declares them. |
| Variadic C functions with floating point? | `snprintf("%d %.2f %s")` is right when the cast signature is itself variadic (the compiler then sets `%al`). Through a non-variadic cast it was also right, but by luck. |
| `dlopen("libNAME.so")` to find a library? | Not enough. `libm.so` fails ("invalid ELF header": it is a linker script), `libsqlite3.so` does not exist without the `-dev` package; `libm.so.6` and `libsqlite3.so.0` load. |
| One library static, the rest dynamic (`-Bstatic -lz -Bdynamic`)? | Works: the program runs, `ldd` shows no `libz` and still shows `libc.so`; 25 KB against 16 KB. |
| A whole program static? | Works both as `-static` (909 KB for a C program with zlib) and as `-static-pie` (958 KB). The files it needs are on the machine with the ones the compiler already asks for: `rcrt1.o`, `crtbeginT.o`, `libc.a`, `libm.a`, `libpthread.a`, `libdl.a`, `libgcc_eh.a`. |
| Does an archive say what it needs? | No. An archive that uses `sqrt` and `cbrt`, linked without `-lm`: undefined references. With `-lm` written before it: the same, with GNU ld. Only with `-lm` after it does it link. |
| Can the VM, which can only `dlopen`, get at an archive? | Not directly. Made into a shared library with `--whole-archive`, `libz.a` and a `-fno-pic` archive of mine are both refused ("recompile with -fPIC"); with `-Bsymbolic` added both link, load and give right answers, with no text relocations. `libm.a` is refused either way (it reaches into the C library's insides), but `libm` is always there as a shared library. This needs a linker, which `parlesvm` does not have. |
| `dlopen` from a wholly static program? | Works with glibc, with the linker's warning that the same glibc's shared libraries must be there when it runs. |
| Names I propose, in `selfhost/parlesc.par` and the tests | No word, constructor or field is called `null alloc load store offset cast address pointer errno byte-length`, or `u8 i32 f64`. `free` is a local variable twice in `parlesc.par` (a value hides a word, so no harm). |
| How much says `num` today | 1,280 lines in `rust/src` and `rust/tests`, 325 in `parlesc.par`, 78 in `README.md`. |
| `1.5` today | `.` is a delimiter, so `1.5` is `1 . 5`, the call `5 1`. |

Not measured, and to be measured before the parts that lean on them are built: the same calls on AArch64 and on Windows x64; every link above with the embedded LLD in place of GNU ld; the Rust run-time library in a wholly static program; the cost of ten number types in the type checker of the compiler in Parles.

The design in short
-----

    #library "m";
    #foreign pow    : (A f64 f64 -> A f64);
    #foreign ldexp  : (A i32 f64 -> A f64);
    #foreign getenv : (A str -> A (ptr u8));
    #foreign c-write "write" : (A u64 (ptr u8) i32 -> A i64);
    #foreign printf : (A f64 ... str -> A i32);

    #foreign #struct timeval {tv_sec : i64  tv_usec : i64};
    #foreign gettimeofday : (A (ptr u8) (ptr timeval) -> A i32);

    \main [argv argc ->
        \tv (alloc 1) : (ptr timeval);
        drop gettimeofday tv null;
        drop printf "%%f seconds\n" + f64 tv.tv_sec.load / f64 tv.tv_usec.load 1e6;
        free tv;
        0]

(The `%%` is Parles's: a string literal with a directive in it is a format of its own, so a C format is written with its percent signs doubled.)

A foreign word is a word with a declared type and no body. Its type is written with Parles types, which after decision 2 are C's types: `i32` is `int`, `f64` is `double`. A call reads as it does in C (`ldexp x exp`), and the type reads as every Parles type does, so C's first parameter is the last one listed. In a native program the call is a direct `call` in the LLVM code; on the VM it goes through `dlsym` and one fixed signature; at initialisation it is an error, as `print` is.

The work is four parts that can be built and delivered one after another: number types, foreign words, pointers and memory, C structs.

Part 1: number types
-----

`num` is no longer a type. The types of numbers are `i8 i16 i32 i64 u8 u16 u32 u64 f32 f64`. Where the language itself said `num` it says `i64`: `length`, `char-at`, `slice`, `at`, `size`, the positions of a cursor over a vector (`(cursor i64 'a)`), `%c`, the level of `native`, and `main`, which becomes `(U i64 (vec str) -> V i64)`. So a program of today becomes a program of tomorrow by writing `i64` for `num` in its types, and a program with no written types does not change at all. A tool does it (`rust/tools/numtypes.py`, as `flipstacks.py` did for the order of types).

**Literals.** `42` is an integer of whatever integer type its use needs, and `i64` if nothing says. `1.5` and `1e9` are `f64` unless the use needs `f32`. A type can be written on the literal as on any code (`42 : u8`) or as a suffix (`42u8`, `1.5f32`). A literal that does not fit its type is a compile error. `1.5` becomes one token: digits, a dot and digits with nothing between are a float, and `v.at 0`, `p.x` and `5.neg` stay calls.

**Arithmetic.** `+ - * / %`, `<` and `>` take two numbers of one type; there is no silent conversion (`+ x 1` with `x : u8` makes the `1` a `u8`; `+ x y` with `x : u8`, `y : i32` is a type error). Integers that overflow stop the program, as `i64` does today, at every width and for unsigned types below 0. Floats follow IEEE 754 and never stop the program. `/%` is for integers.

**How the type of a use is found.** As for overloaded words, by the rulings you gave there: a use whose type is not known when its definition is generalised stays one type until something settles it (ruling 1), a result that cannot fit rules a type out (ruling 5), and what is still open when the program ends takes the first, `i64` or `f64` (ruling 6). So `\double [x -> + x x]` is a word of one number type, the one its uses give it; for two, write two definitions with their types, and they overload as words do now. I would not run this through the overloading machinery itself (ten candidates for every `+` and every literal): measured when overloading was built, 64,000 overloaded uses took 1.2 to 2.9 s against 0.2 s, and the compiler in Parles went from 9 s to 58 s on a heavily overloaded source. A type variable marked "a number" (or "an integer", "a float") with those three rules is the same behaviour at the cost of an ordinary variable.

**Conversion.** The name of a number type is also a word that converts to it from any number type: `i32 x`, `x.u8`, `f64 n`. Integer to integer stops the program if the value does not fit; float to integer cuts toward zero and stops if it does not fit or is not a number; integer to float and `f64` to `f32` round to nearest.

**Formats.** `%d %x %X %o %c` take any integer type, `%f %e %g` (new) any float type; each directive is a number literal's kind of variable, `i64` or `f64` if nothing says.

**Equality and order.** `=`, `<`, `>` on floats are IEEE (`NaN` equals nothing, `0.0 = -0.0`). The order of map keys is the total order, so a map of floats is well behaved whatever is in it.

**In the machine (a sketch).** A value keeps its three words. Integers up to 64 signed bits stay `Value::Int`; `u64` and floats get shapes of their own (new tags after the present ones, so the inlined LLVM operations on tag 1 stay valid), because `=` on unknown types, map order and what is shown need to tell them apart. The width is not in the value but in the instruction: narrow arithmetic is the `i64` operation followed by a `fit TYPE` that stops the program if the result is outside the type; `u64` and floats have their own operations; `f32` is a float operation followed by rounding to single. About twenty new operations, not a hundred. The image that initialisation writes gets items for the two new shapes (a float as its 64 bits in hexadecimal, so both compilers write the same text), and the machine written in Parles gets the same shapes and uses the host's arithmetic.

Part 2: foreign words
-----

**Declaration.** `#foreign name : type;` or `#foreign name "symbol" : type;`, a statement of its own outside all brackets, like `#type name : type`. `name` is the Parles word; the symbol is the C name and is `name` if not written (needed for C names that Parles has taken, such as `read`, and for calling one function at several types). The word is in scope in the whole program, belongs to the module it is written in, can be exported (`#export #foreign ...`), and overloads with other words of its name as any word does.

**The type** is a function type with the same row on both sides and at most one result. C's first parameter is the top of the stack, so it is written last: `double ldexp(double x, int exp)` is `(A i32 f64 -> A f64)` and is called `ldexp x exp`. What may be written:

| Parles | C | Crossing |
|---|---|---|
| `i8` … `u64` | `int8_t` … `uint64_t` (`int` is `i32`; `long` and `size_t` are `i64`/`u64` on Linux and macOS, `i32`/`u64` on Windows) | extended to the width the ABI wants going in, cut and extended coming back |
| `f32`, `f64` | `float`, `double` | as they are |
| `bool` | `bool` (`_Bool`) | 1 or 0 in; anything but 0 is `#t` coming back |
| `str` as an argument | `const char *` | a copy ending in a 0 byte, UTF-8, that lives until the function returns; a string with a 0 character in it stops the program |
| `str` as the result | `char *` that C keeps | copied up to the 0 byte; a null pointer, or bytes that are not UTF-8, stop the program |
| `(ptr 'a)` | any pointer | the address |
| no result | `void` | |
| `...` | `...` | see below |

Anything else is an error that says why: a tuple, vector, map, value of a declared type or a type variable (C has no such thing), a struct by value (see Part 4), a function type ("callbacks are not supported yet").

A result that may be null, or that the caller must free, is declared `(ptr u8)` and read with `ptr-str` (Part 3).

**Variadic functions.** `...` in the arguments stands between the parameters C names (above it, nearer the top) and one shape of what follows: `#foreign printf : (A f64 ... str -> A i32)` is `printf(fmt, double)`. Other shapes are other declarations of the same symbol, and can share the Parles name, since words of distinct types do not hide each other. After `...` only `i32`, `i64`, `u32`, `u64`, `f64`, `str` and pointers are allowed: C would widen anything smaller.

**Libraries.** `#library "sqlite3";` says the program needs `libsqlite3`, shared or static as the linker finds it. `#library static "sqlite3";` asks for the archive, and a name with a `/` in it or ending in `.a` or `.so` is a file, looked for from the source file as an import is. A `#library` counts for the whole program wherever it is written, imported files included. The C library and `libm` need no statement. See "Static linking".

**`errno`.** The run-time support allocates between a C call and the next Parles word, so C's `errno` would not survive. Every foreign call notes it on return, and the word `errno : (A -> A i32)` gives the one noted by the last foreign call.

**Initialisation.** Calling a foreign word outside `main` and what it calls is an error at compile time, `Initialisation error: only main, and what it calls, can call C functions`. This follows from what is already decided: initialisation runs in the compiler, the compiler in Parles runs it on a machine written in Parles that cannot call C, and an address cannot be written into the program.

**What is not checked.** The compiler does not read C headers. A declaration that does not match the function is undefined behaviour, as a wrong prototype is in C; the program may crash with a signal and no Parles message.

Part 3: pointers and memory
-----

`(ptr 'a)` is a new built-in type, an address of an `'a`. `'a` is a number type, another pointer, or a C struct (Part 4). All these words are unsafe in C's way, and all but `null` are errors at initialisation.

| Word | Type | |
|---|---|---|
| `null` | `(A -> A (ptr 'a))` | the null pointer; `= p null` tests for it |
| `alloc` | `(A i64 -> A (ptr 'a))` | room for that many `'a`, zeroed, from C's `malloc`; the type must be known at the use (`(alloc 16) : (ptr u8)`) |
| `free` | `(A (ptr 'a) -> A)` | C's `free`; also frees what C allocated |
| `load` | `(A (ptr 'a) -> A 'a)` | reads a number or a pointer: `p.load` |
| `store` | `(A 'a (ptr 'a) -> A)` | writes one: `p.store 5` |
| `offset` | `(A i64 (ptr 'a) -> A (ptr 'a))` | `p.offset n` is C's `p + n`, in items |
| `cast` | `(A (ptr 'a) -> A (ptr 'b))` | the same address as another type |
| `address`, `pointer` | `(A (ptr 'a) -> A u64)`, `(A u64 -> A (ptr 'a))` | to and from a number |
| `item-size` | `(A (ptr 'a) -> A i64)` | C's `sizeof *p` |
| `ptr-str` | `(A (ptr u8) -> A str)` | copies a C string into a `str` (null or not UTF-8 stops the program) |
| `ptr-str-n` | `(A i64 (ptr u8) -> A str)` | the same for a given number of bytes |
| `str-ptr` | `(A str -> A (ptr u8))` | a C string copy from `malloc`, to be freed |
| `byte-length` | `(A str -> A i64)` | bytes of the UTF-8 text (`length` counts characters) |

`load`, `store`, `alloc`, `offset` and `item-size` need the size of `'a`, so its type must be settled at the use; if it is not, that is an error asking for the type, as for `size` on an unknown collection.

Part 4: C structs
-----

    #foreign #struct timeval {tv_sec : i64  tv_usec : i64};
    #foreign #struct rect {origin : point  extent : point  tag : (array u8 16)};
    #foreign #struct file {};

A foreign struct is a layout, not a kind of value: there are no values of type `timeval`, only `(ptr timeval)`. Fields are in C's order and are number types, pointers, other foreign structs (laid out inside), and `(array T n)`. A struct with no fields is an opaque C type: it can be pointed at and nothing more (`(ptr file)` for `FILE *`).

Layout is C's for the 64-bit targets: each field at the next multiple of its alignment, a number's alignment being its size and a pointer's 8, the struct's alignment the largest of its fields', its size rounded up to that. That rule is the same on x86-64 Linux, AArch64 and Windows x64, so it is written once in each compiler and does not depend on the target. No unions, bit-fields or packed structs.

A field's name is a word on a pointer to the struct that gives a pointer to the field: `tv.tv_sec` is a `(ptr i64)`, so `tv.tv_sec.load` reads it and `tv.tv_sec.store 5` writes it, `r.origin.x.load` reaches into a struct inside, and `r.tag.offset 3` into an array. A field name shared by several structs is resolved from the receiver's type, as fields of declared types are. One word per field, no second naming rule for writing, and in native code it is an addition of a constant.

Structs are passed to C by pointer only. By value they cannot be supported cheaply: LLVM leaves the C rules for structs in registers to the front end, and the VM's fixed signature cannot express them. A function that takes or returns a struct by value needs two lines of C around it.

How a call is made
-----

**The program text** (what `parlesc` writes for the VM, and what the LLVM code is made from) gets a table of foreign functions, one line each with the symbol, the result and the argument types and where `...` falls, lines for the libraries, and one instruction that calls an entry with its arguments from the stack. The memory words are ordinary instructions.

**Native programs.** For each foreign function a `declare` with the exact LLVM types, `signext`/`zeroext` on integers narrower than the register (clang-compiled functions assume it), and `...` where declared. The call pops the arguments into registers of the machine, takes the numbers out (the type checker has already guaranteed the shapes, so there is no test of tags), makes C strings through the run-time library, does a plain C `call`, notes `errno`, and pushes the result. LLVM does the calling convention for every scalar, on every target it supports. Both compilers print the same text, built from the instruction's index as the rest is.

**The VM.** Libraries are loaded at the first foreign call, not at start, so a program that calls none needs none. A library is looked for as `libNAME.so` and then as `libNAME.so.*` in the loader's directories (measured: the first alone fails for `libm` and for any library without its `-dev` package). The symbol is found with `dlsym`, and called through one signature per platform, the measured one on x86-64 Linux: six integers, eight doubles, and a variadic tail for the words that go on the stack. The VM extends each argument to its declared width, places it by class, and cuts the result. Limits there: 6 integer and 8 float arguments in registers and a fixed number of stack words (16, say); a call beyond that is a VM error that names the limit, not a wrong call. AArch64 has the same shape (8 + 8 registers) and Windows x64 a different one (four positions shared by both classes); neither is measured, and until one is, the VM on that platform says it cannot call C. No new crate: `src/native.rs` already declares and calls `dlopen` itself.

**Initialisation.** Both the VM in the compiler and the machine written in Parles stop at the instruction with the message above.

**Linking.** `parlesc -o` and the compiler in Parles have to hand the libraries, and how each is wanted, to the linker inside. They go at the head of the LLVM code as comment lines (`; library z`, `; library static hy`, `; library file /path/libfoo.a`, `; link static`), which `native.rs` reads from the text it is given before LLVM sees it. So the word `native` and its five arguments do not change, both compilers still print the same text, and the fixed point holds. (The first draft proposed LLVM's `!llvm.dependent-libraries`; it can name a library but cannot say "static", so it is dropped.) With `parlesc --llvm` and clang, the user writes `-lNAME` and `-static` as for any C program. A new option `-L directory` in both compilers adds a place to look for libraries.

Static linking
-----

A native program calls C directly, with no `dlsym`, so nothing in the design stands in the way of static linking; what it needs is a way to ask, and an answer for the VM.

**One library from its archive.** `#library "z";` is the linker's ordinary `-lz`: the shared library if there is one, else `libz.a`. `#library static "z";` takes `libz.a` only, and is an error at the link if there is none. `#library "lib/libfoo.a";` is that file. Whether a library the source does not mark is taken static can also be said when compiling, `parlesc -o prog --static-library z prog.par`, since it is often a decision of the build and not of the program.

**What an archive needs.** An archive does not record the libraries it uses (measured), so the program names them too: `#library static "hy"; #library "m";`. The libraries go on the linker's line in the order written, inside one group that the linker searches until nothing is left unresolved, so the order they are written in never matters (measured that with GNU ld it otherwise does).

**A whole program static.** `parlesc -static -o prog prog.par`, and the same option in the compiler in Parles. Every library is then taken from its archive, the C library included, and one that has no archive is an error that names it. The program is made static and position-independent (`-static-pie`: the object code is already made that way, and the measured cost over plain `-static` was 5%). The compiler looks for `rcrt1.o`, `crtbeginS.o`, `libc.a` and `libgcc_eh.a` in the places it already looks for `Scrt1.o`, and says which package is missing if they are not there.

Two limits on a whole static program. With glibc, a C library that looks up hosts or users, or loads plug-ins, still needs glibc's shared libraries when it runs; the linker warns, and the compiler passes the warning on. And a program that uses the word `native` (the compiler in Parles itself) cannot be made static: it loads LLVM with `dlopen`, which does work from a static program (measured) but only beside the very glibc it was linked with, which is what `-static` is asked for to escape. That is an error and not a warning.

**The VM and a static library.** `parlesvm` can only load shared libraries. For `#library static "z"` it looks for a shared `libz` as for any other, on the reasoning that it is the same code, and a note on standard error says once that it did. If there is only an archive, the VM cannot call into it and says so, naming the way out: `parlesc --shared-library libfoo.a -o libfoo.so`, which has the linker inside make a shared library of the archive (measured with GNU ld: needs `-Bsymbolic`, then works even for an archive that was not compiled for it), and which the VM then finds by `-L` or `PARLES_LIBRARY_PATH`. With `-static` the VM runs the program as it runs any other; the option is about how a native program is linked.

Callbacks, later
-----

A function type among a foreign word's arguments is reserved and rejected for now. When they are wanted: the compiler writes, for each such argument type, a C-callable function that pushes its arguments on the Parles stack and re-enters the machine; a word defined outside all brackets needs nothing more, and a closure needs either a C `void *user` parameter to ride in or code made at run time. The VM would need the second in any case. That is why they are a step of their own.

Choices I made that you did not rule on
-----

- **A foreign type is a Parles type, so C's parameters are listed last-first.** It keeps one rule for every type in the language, and the call reads as C. The other way would be a C-order list just for `#foreign`; it is easier to copy from a header and is the only place the two orders would meet.
- **`i64` wherever the language said `num`**, including `main`'s arguments and exit status (C has `int`). It makes the change to existing programs a rename.
- **No C names for types whose width depends on the target** (`long`, `size_t`): a declaration is exact, and a program that must run on both Linux and Windows declares such a function twice. Aliases that the compiler resolves per target can come when a second target exists.
- **Numbers without silent conversion, overflow stops the program at every width**; no wrapping arithmetic and no bit operations in this design, though C interfaces will soon want both (flags, hashes).
- **Number types settle like overloaded words but are not built as them**, for the measured cost.
- **A field word gives the field's address**, not its value.
- **`str` results are copied and never freed**; anything with ownership goes through `(ptr u8)`.
- **Float equality is IEEE, map order is total.**
- **Static linking can be asked for in the source and on the command line.** The source says what a library needs to be (`#library static`), the command line what this build wants (`--static-library`, `-static`).
- **On the VM a static library is replaced by its shared one** if there is one, with a note, and is not an error; the other choice is to refuse, which would make the VM useless for most programs that ask for static linking.
- **A whole static program is `-static-pie`**, not `-static`.
- **A static compiler in Parles is refused.**
- **The names**: `#foreign`, `#library`, `static`, `ptr`, `array`, the options, and the words of Part 3.

What the design does not cover
-----

Callbacks; structs by value, unions, bit-fields; C macros and constants (they have to be written as Parles values); global variables of a library (reachable through a C function only); threads started by C calling back; Windows and macOS, where the native back end does not exist yet; and safety: a foreign word can break every guarantee the type checker gives.

Order of work, and how each step would be checked
-----

1. **Number types.** Both compilers, the VM, the image, formats, the machine in Parles, the conversion tool, documentation. Checked as the order-of-stacks change was: the old compiler on a program against the new one on the converted program must give the same code and output (everything of today is `i64`); Rust against `parlesc.par` on the fuzz corpus, text and `.ll`; a new fuzz group for the other nine types against a reference written apart from both (Python integers and `struct` for the floats); the fixed point; self-compile time before and after, since the checker in Parles is the risk.
2. **Foreign words**, scalars and strings, VM on x86-64 Linux and native. Checked with a small C library built by the tests (as the probes here), each function called with edge values of every type, VM against native by `llvmdiff.py`, and both against the C program that makes the same calls. The test library is built both shared and as an archive, and the same program is made four ways (dynamic, that library static, `-static`, and run on the VM); all four must print the same, and `readelf` must show the dynamic section each should have, or none.
3. **Pointers and memory words.**
4. **Foreign structs**, checked against `offsetof` and `sizeof` printed by a C program generated from the same declarations.

Each step is a patch of its own against the HEAD of its day. Step 1 touches nearly every file; steps 2 to 4 are small beside it.
