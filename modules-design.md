Modules for Parles: design, as settled
=====

Status: finished. `#mod`, `#export`, `#import` and `module::name` are in both compilers (`rust/` and `selfhost/parlesc.par`), with tests and documentation ("Modules" in `README.md`, and in `rust/README.md` for how it is done). This file keeps what was asked, what was decided, and what was measured. Written against 72b6a9f ("Full overloading implementation"); argument lists in the examples are in that commit's order (the first name is the top of the stack).

What was asked
-----

`#mod name { ... }` isolates all bindings created in its scope unless they are marked `#export`. Exported words are reached as `modname::word`. Nested modules can be exported too, giving `outer::inner::word` outside. The top level of a file is a module scope from which things can be exported. `#import modname` / `#import filename` brings all exported names into the current scope; `#import ... as mod` brings them in with the `mod::` prefix.

Your decisions
-----

1. A `#mod` sees the names of the scopes around it, as a block does. A file sees only the built-in words and what it imports.
2. Two unqualified imports that bring words of one name which take the same: a type error at the use, naming both imports (not "the later hides the earlier"). Types and constructors of one name from two imports: an error at the second import.
3. A `#type` in a module belongs to the module; `#export #type` exports the name, the constructors and the fields together; a type that is not exported may be what exported words take and leave (opaque outside).
4. `#import geom` is the module `geom` in scope, else the file `geom.par` beside the importing file; `#import "lib/geom.par"` is always a file. A file runs once; files that import each other are an error.
5. Passing on what was imported, finely: both an export list (`#export name other::name module;`, each under the last part of its name) and imports of some names (`#import geom {area circle}`), with `#export #import ...` for an import that is passed on whole. A plain `#import` is private to the module it is in.
6. The built-in `read-file : (A str -> A str)`, for the compiler in Parles.
7. A program has one `main`. After imports are resolved, more than one word `main` of type `(U num (vec str) -> U num)` that is in scope by that name where the compiled file ends is an error; two in one file are too (no hiding, no "more specific"). A `main` of another type, one inside a `#mod`, a qualified one, and an unexported one in an imported file do not count. A program with no such `main` compiles and ends with status 0, for now. Later: such a file should compile to an object that can be linked and not run (separate compilation; not done).

8. A name bound again to the value it already means stays exported if it was (decided when the two compilers were found to differ on `#mod b { #export #import a; #import a }`; see "With the statements run by the compiler").
9. Repeated imports have no effect: what an import has brought into a module, another import of the same module there does not bind again under the same name. (As built, a repeated import that is exported still exports what the first one brought: `#import a; #export #import a`.)

The idea
-----

A module is a matter of names and of nothing else. The statements of `#mod m { ... }` are statements of the program, where they are written; inside the braces a binding has its plain name, after them an exported one is `m::name` and the others have none. A file that is imported is a module whose braces are the file. So modules are taken out before the type checker: it sees a flat program, and the code generator and the VM are as they were.

How it is done is in `rust/README.md` ("Modules"): a pass over tokens that removes the braces, puts the imported files in front and leaves marks, and tables of names in scope, in the parser (types) and in `alphavary` (words; constructors and fields), that the marks act on.

Choices I made that you did not rule on
-----

- **What a name exports where it is bound more than once**: what the name means where the module ends, as far as that is exported. `#export \v [...]; \v 7; #export \v [...]` exports the last word only, since the value hides the first there too. (The two compilers keep names in scope differently, and this is the rule both could be held to.)
- **A name with a declared type** (`#type f : ...`) is exported or not as a whole: `#export \f [...]` beside an unexported value `f` in the same module is an error.
- **A type listed in an import or an export list is the type alone**; its constructors and fields are names of their own. That is what gives a type exported by name without what makes it.
- **Within one module a type name and a constructor name mean one thing**: an import that brings a type the module declares itself is an error too, like two imports. Outer modules' types are simply hidden by inner ones.
- **Files run before the files that import them** (all imported files, in the order they are first needed, then the compiled file), not at the place of the first import. Initialisation has no I/O, so the difference shows only in which failing statement fails first; and it is what makes a file blind to its importers at no cost.
- **A file is known by its path as written** from the importing file, with `.` and `..` worked out, not by what the file system says; the compiler in Parles has only the text.
- **`#mod`, `#import` and `#export` begin statements of their own outside all brackets**, and a `#mod` between two definitions keeps them from being mutually recursive, as a value does (a `#type` does not).
- **Two modules of one name in one scope are an error**, and so is `as` with the name of a module declared there.
- **`#;`** takes a module or an import as a whole; before `#export` it takes the `#export` with a module, import or type declaration, and otherwise the `#export` alone.
- **Messages name a type by its path** (`geom::shape`). An imported file's path begins with the file's name (`geom`), with `~2` after it if another module has that path.
- The name `alphavary` gives an overloaded reference is now `name!N`: `name::N` would be a name that can be written.

One difference between the compilers
-----

A file that is imported and cannot be read: `parlesc` says `Syntax error: #import geom: there is no module geom in scope: the file geom.par cannot be read`; the compiler in Parles is stopped by the machine, `VM: read-file: the file geom.par cannot be read`. A Parles program cannot find out whether a file can be read but by reading it.

What was measured
-----

On release builds, 72b6a9f against the finished change; `parlesc.par` is the compiler in Parles compiled by `parlesc`.

| | |
|---|---|
| Tests of the crate | 89 pass in a release build (84 before; `tests/modules.rs` has 154 programs, with imported files); 86 and 3 ignored in a debug build |
| Programs without modules, old compiler against new | 23,100 fragments: identical text and messages. 10,104 programs: 184 differ, every one by decision 7 (183 are now rejected for two `main`s; in 1 the only `main` that fits is now called, where the later one, which does not fit, hid it) |
| `parlesc` against `parlesc.par`, programs with modules | 15,949 generated programs (`gen_modules.py`, 7,421 of them compile) and 5,468 mutants of 70 hand-written ones: identical |
| the same, programs and fragments without modules | 18,902: identical |
| Accepted module programs, run | 5,981 ran; stopped only for what a type checker need not rule out (a declared word called before its definition); 56 do not end |
| Debug build (the checker's assertions on) | 22,851 programs, no abnormal exit |
| Fixed point | `parlesc.par` compiles itself to the text it was run from, in 8.8 s (6.8 s before, on the same machine: it is 1,089 lines longer) |
| 3,000 modules one in the other / one after the other, `parlesc` | 0.1 s / 0.4 s |
| The compiler in Parles on 800 modules | 43 s, against 33 s for the same 1,600 statements without modules: it is quadratic in the statements of a program, and was |

Found by the comparison of the two compilers: a name that a module exports again after importing it more than once must carry the number of the import that brought it last, or two words that one import brought look like the work of two.

With the statements run by the compiler
-----

Modules were written against a compiler that left the statements outside the brackets to the program; they now stand on the one that runs them itself (README, "Programs"). Nothing in the design changes. The statements of an imported file are run by the compiler with all the others, before those of the file that imports it, and only what `main` can reach of what they made is in the program; `read-file`, like `read`, is for `main` and what it calls (`Initialisation error: only main, and what it calls, can read-file`); and a declared word of a module that is called before its definition stops the compiler, not the program. The numbers above are those of the first build.

Checked again on the joined build, `parlesc` against `parlesc.par`, on programs with modules: 37,481 from `gen_modules.py` and from mutating the seed programs, and 31,000 of a generator written for this, `gen_rebound.py`, in which a module binds one name several times over (its own statements, imports of one module twice, what a module inside it exports of the module's own, export lists) in a random order: the same text or the same message for every one, in the end. That found the places where the two compilers exported something else from each other, all about a name that comes into a module more than once:

- A value that comes into a module more than once. In `#mod b { #export #import a; #import a }`, `parlesc` took the second import to hide the first, as a binding of a value does, so that `b` did not export `a`'s value; the compiler in Parles went by any import of that value that was exported, however long before. Decisions 8 and 9 settle it. A repeated import binds nothing (`Scoped::bring`, `bring-vars` and `bind-new` in `parlesc.par`: each keeps, for the module that is open, which module's names have been brought into it), so the question is left for a value that comes back another way, from a module inside: a name bound again to the value that is all it means keeps what it was and is exported if it was or is now; a value that hides something else, and a word that a value had hidden and that comes back, are exported or not as they are bound then (`Scoped::close`; `als-behind`).
- Which of two exported words that take the same is meant outside the module: the one bound last, as inside it. `parlesc` put a word that was bound first, exported, and brought in again later from a module inside (not exported that time) where it was first, so that `module::name` meant the other one outside and this one inside. It now goes by the last binding, as the compiler in Parles did.
- A list of names to export, `#export v`, after a value and words of that name had come from an import: the compiler in Parles lost the number of the import for the words, and did not see that two imports had brought words taking the same.
- A word that a statement of the module bound and that comes in again from a module inside it, `#mod a { #export \show [...]; #mod c { #export show }; #import c }`, is exported if either says so. The compiler in Parles took it for an imported word only, and counted the module's own words wrongly after it.

Not done
-----

Separate compilation (decision 7's "later"); `#mod` and `#import` inside brackets; a name for the built-in words, so that a local `print` could be got around; the Python implementation and `semantics.rkt`, which know nothing of modules.
