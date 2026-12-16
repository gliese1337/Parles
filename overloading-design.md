Ad-hoc polymorphism for Parles: design, as settled
=====

Status: the design is settled and the change is finished: `parles-overloading.patch`, against d8706f3 ("Program structure updates"), turns the committed prototype into the finished thing in both compilers, with tests and documentation. The figures under "What the prototype showed" below are the prototype's; the finished change's are in the last section and in `rust/README.md` ("Overloaded words").

Types are written top last. Argument lists in the examples are in HEAD's order, where the first name is the top of the stack; the pending stack-order patch changes how they read, not this design.

Your decisions
-----

1. A use whose argument type is unknown when its word is generalised stays one type until settled, as shared fields do.
2. A later definition with the same inputs hides the earlier one.
3. Arguments and value bindings keep hiding words of their name.
4. The types of mutually recursive words of one name are inferred; no signatures are required.

5. A candidate whose result cannot be what the use leaves is out.
6. At the end of the program, a use still waiting takes the most specific candidate that could fit.
7. The limit on passes is 16 in programs with overloaded references.

All seven are implemented in the prototype. Decisions 5 to 7 are rules I proposed because the measurements required them; what each costs is set out below.

The rules as they now stand
-----

**Candidates.** A reference can mean every word of its name in scope: definitions here and in the scopes around, the other definitions of its group, constructors, fields and built-in words. The candidates are collected outwards as far as the first argument or value binding of that name, which hides the rest. A name with one candidate is treated exactly as today.

**Hiding.** Of two candidates that take the same input stack, up to the names of variables, only the later (or inner) one counts.

**Choosing.** The context is the stack at the use as far as it is known. A candidate *fits* if its input stack, with its own variables filled in, is the top of the context. It *could fit* if learning more could make that so. One candidate is *more specific* than another if its input stack is an instance of the other's; a longer stack is more specific than a shorter one with the same top.

- If no candidate could fit, it is a type error.
- If exactly one could, it is the one.
- Otherwise a candidate is chosen once it fits and is strictly more specific than every other that could still fit.
- If several fit and no candidate that could fit is at least as specific as all of them, it is an ambiguity error.
- Otherwise the use waits.

**What every remaining candidate agrees on is known at once.** If they all take three items and leave one, so does the use. If they all take a `tc` in the second place, the value there is a `tc`. This is what makes `[show]` behave as `[x -> show x]`, and it turned out to be essential for code that threads a state argument through overloaded words (below).

**Waiting.** For an unknown type: the use is carried past generalisation, the types it waits for are not generalised, and the word works for the one type it turns out to be used with. For the depth of the stack: only until the row is generalised, or the brackets it is in are closed (parentheses, `#( )`, `#[ ]`, `#{ }`, a `#struct` value), or the program ends. After that, candidates that need more than is known to be there are dropped.

**A type written on the use** selects by that type's input stack, with the variables written in it standing for themselves: `show : (A any -> A str) 5` is the general `show`.

**Recursion (decision 4).** The checker already finds the types of recursive words by passes: nothing is assumed in the first, and each later pass assumes what the one before found. Overloading fits into that as follows. In the first pass, a reference that could mean a word of the set being inferred is left open: it takes and leaves anything. That pass therefore finds what each definition takes from its own body: its argument list, what it matches on, the other words it calls. From the second pass on, those findings are the candidates' types, and references are settled by the rule above. A pass that left a reference open is never the accepting one. A reference depends on every candidate of its group when the group is split into recursive sets.

**Running.** Every use becomes a reference to one definition at compile time. The VM is unchanged.

Rules 5 to 7: why they are there and what they cost
-----

These go beyond the original request. You accepted all three.

**5. A candidate whose result cannot be what the use leaves is out.** You asked for resolution by the input stack, and ranking is still by input alone. But when the input does not decide, the result may. Merging `sprune` and `vprune` under one name failed without this, because the code reads `#match {cstk [...]} prune s st`: `s` is an argument of unknown type, and only the match on the result says which `prune` it is. With it, that merge and the `fits` merge compile unaided. Cost: the outcome can depend on what is known when. A use is decided from its input as soon as that suffices, since code is checked in execution order; if the chosen word's result then does not suit, it is a type error, even where a less specific candidate's result would have suited. It never silently becomes another word.

**6. At the end of the program, a use still waiting takes the most specific candidate that could fit, if there is one.** Uses are taken in source order. Without this, 9 previously accepted programs of the fuzz corpus were rejected; with it, 5. The typical case is a word of two arguments defined after one of one argument and called as `f 2 nil`: the element type of `nil` is known from nothing but this call, so the strict rule waits forever. Cost: an unknown type is settled in favour of the most specific word. Where there is no most specific one, it is still the error you asked for.

**7. The limit on passes is 16, instead of 8, in programs with overloaded references.** A set of candidates that take different numbers of items leaves the stack after an unsettled use unknown, and each such layer costs a pass. Merging `annot-opt` (4 arguments) with `annot` (5) needed 9 passes for the `infer` words, against 5 for the unchanged source.

What the prototype showed
-----

**The self-hosted compiler with its families merged.** `selfhost/parlesc.par` was rewritten by renaming only, and compiled with the prototype; the result was compared with the compiled form of the unchanged source.

- 23 definitions under 7 names (`copy` 4, `ftv` 4, `fw` 3, `closed` 3, `sh` 3, `show` 3, `annot` 3), 331 overloaded references: byte-identical output (278,838 bytes), with no signature and no annotation, in the same 5 passes the unchanged source takes.
- 38 definitions under 11 names (adding four more `show`, `annot-opt`, `room` 3, `qo` 3, `prune` 2, `fits` 2), 591 references: byte-identical output with two argument annotations and nothing else, in 6 passes.

The two annotations are on the two `fits`. Once `room-stack` is called `room`, their bodies are the same text, so nothing in the program says which is for types and which for stacks. Without them the message is "Cannot tell which room is meant ((R tc num cstk -> R num), (R tc num (list typ) -> R num), (R tc num typ -> R num)); declare the type of the value". That is the ambiguity error working as intended, though it names `room` and not `fits`.

**New programs.** 35 hand-written programs (`overload-seeds.txt`) covering unrelated types, general and special cases, overlap, different arities, built-ins, fields, constructors, nested scopes, annotations and recursion all give the intended results. Of 17,736 token mutations of them, 2,362 are accepted and 2,121 run; none goes wrong for a reason the types should rule out, none panics a debug build with its assertions on, and none makes the compiler exit abnormally. (Two earlier versions of the prototype did loop on mutants; both were mistakes in the prototype's matcher, found this way.)

**Existing programs.** The 77 tests of the crate pass. On the 15,594 generated programs used before, 15,487 give byte-identical output or the same message. Of the 4,142 that HEAD accepts, 4,136 compile to the same code, 1 to different code, and 5 are now rejected; 10 that HEAD rejects are accepted; 91 are rejected with a different message. The five and the one are the kinds of change to expect:

- A user word `box` beside the constructor `box`: the constructor is now used where a string is given (different code).
- A general `\f [p -> x p]` defined after `\f [p : point -> x p]`: the new one waits for its type, the old one fits, and neither can be chosen.
- An older word of four arguments of any type also fits what happens to be on the stack under the argument of a newer word of one argument: ambiguous.
- A helper inside a recursive word, with that word's name: its uses can now mean the outer word, and the types no longer converge.
- A user `iter` that takes nothing beside the built-in one, applied where the type of the stack top comes from the program's own input: undecided.
- A candidate that takes a `forall` argument: see the limits.

Limits, measured
-----

**One type per unsettled use (decision 1).** `show` for lists, written with `show h` for the elements, works for one element type: after `show cons 1 cons 2 nil`, `show cons "a" nil` is "No show takes R str (list str): there are (R (list num) -> R str), ...", and a list of lists is rejected likewise. Getting more would need the choice to be passed in at run time, which this design does not do.

**Different numbers of arguments.** `area 3 4` is the two-argument word and `+ (area 3) 4` the one-argument word, but `+ area 3 4` is the two-argument one with nothing left for `+`. The longest fit wins wherever it fits. Such sets also cost passes in recursive code (rule 7).

**Whatever is on the stack counts.** A word that takes several items of any type fits almost anywhere, so it makes later words of its name ambiguous in places that have nothing to do with it.

**`forall` arguments.** While a use waits, a quote given to it has one type, so a candidate declared with a `forall` argument is then refused ("is not as polymorphic as"). Writing the type on the use avoids it, since that settles the use before the quote is looked at.

**Speed of the prototype.** It re-examines every waiting use after each piece of code: 2,990 decisions for the 331 references, 19,131 for the 591. On a loaded machine the unchanged source compiled in about the same time as with HEAD, the 23-definition version in two to three times that, and the 38-definition version in about twelve times. A real implementation has to look at a use again only when something it waits for changes, and compare candidates once per set.

**Not exercised.** Overloaded references inside nested recursive words that are inferred apart from their surroundings and kept; the fuzz corpora produce few of them.

**Not in the prototype.** `size` of a tuple and `#0`, `#1`... as candidates beside user words of those names; candidates compared when both take `forall` arguments; the model in `overload-model/resolve.py` covers the choosing rule only, not rules 5 and 6.

The finished change
-----

What the patch does, beyond the prototype:

- **Both compilers.** `selfhost/parlesc.par` has the same rules. It goes through every waiting use after each piece of code, where the Rust checker only looks again at a use when a variable its answer depends on is given a value; the answers are the same.
- **One rule changed.** Brackets that nothing reaches out of (parentheses, literals, `#struct` values) now close every overloaded use met since they were opened. In the prototype `(area area 3)` could still take an argument from outside the parentheses.
- **Words added to the rule set.** `size` of a tuple stands beside a user's `size`; candidates with `forall` arguments are compared; the program's `main` is chosen among several words called `main`, and overloaded uses inside it are settled once it is known to be the `main`.
- **Messages** say which definition the use is in: "Cannot tell which room is meant in fits (...); declare the type of the value".
- **Speed.** A use on a high stack costs what one on a low stack does, and time grows in proportion to the number of uses (64,000 uses: five to twelve times the time of 64,000 uses of an ordinary word).
- **`PARLES_NO_OVERLOAD` is gone**, with the debugging switches.

Measured on the finished change:

- 84 tests pass in a release build, 81 in a debug build (3 are release-only).
- The two compilers give the same code or the same message on 17,784 fragments about overloading, 10,759 older fragments and 9,744 programs.
- Of 2,411 accepted fragments about overloading none goes wrong when run for a reason the types should rule out, and the debug build's checks hold on all 17,784.
- Against the compiler before overloading, 107 of 15,594 older fragments differ: 91 other messages, 10 newly accepted, 1 other code, 5 newly rejected (the kinds listed above).
- The self-hosted compiler with 38 of its definitions under 11 names compiles to the same code, with two argument types declared. The Rust compiler takes up to twice as long over that version; the self-hosted compiler takes seven to nine times as long, because it has no watch list.

Left as it is: a word whose type is declared with `#type` still has one definition outside the brackets (the rule of the program-structure work); the self-hosted compiler is slow on heavily overloaded sources; the limits in "Limits, measured" stand, and are in the README.

Files
-----

- `parles-overloading.patch`: 16 files, 6 of them new (`rust/tests/overloading.rs`, `rust/tests/fragments/overloading.par` and `.expected`, `rust/tests/programs/overloading.par`, `.args` and `.expected`). `git apply` reports one whitespace warning, for a line of expected output that ends in a space.
- `overload-model/`: the model of the choosing rule and the seed programs, as before.
