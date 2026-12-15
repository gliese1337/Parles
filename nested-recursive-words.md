# Nested recursive words that use their surroundings: compile time doubles per level

Status: open. Written against commit `12d7e9b` ("Typechecker efficiency improvements"), Rust implementation only (`rust/src/typechecker.rs`).

## Summary

When a recursive word is defined inside the quote of another recursive word and uses a variable of that outer word, the inner word is type-checked twice for every time the outer one is. With d such levels the innermost quote is inferred 2^d times. Every other shape of nesting now compiles in time linear in its depth; this is the one that does not.

It is a cost problem only. The types found are right, nothing overflows, and two source-level workarounds make it linear today (see "Workarounds"). A nest of two or three such levels costs 4 to 8 times the work on small bodies, which is not noticeable; the problem shows from about 12 levels.

The fix proposed here is to infer each set of words once, in isolation from its surroundings, record what it requires of the outer variables it uses, and replay that requirement wherever the words are needed again.

## The scenario

```
\outer [n ->
    \inner [m -> if < m 1 [n] [inner - m 1]];
    if < n 1 [inner 3] [outer - n 1]];
outer 2
```

Three things have to hold at a level for it to double the work beneath it:

1. the word is recursive (its quote refers to it);
2. it is defined inside the quote of the next word out;
3. its quote refers to something outside itself whose type varies: here `inner` uses `n`, an argument of `outer`.

A level where any of the three fails stops the multiplication for everything inside it.

### Reproducing it

Save as `nest.py`:

```python
import sys
kind, n = sys.argv[1], int(sys.argv[2])
sig = ' : (A num -> A num)' if kind == 'declared' else ''
last = lambda i: 'f%d 1' % (i + 1) if i < n - 1 else '0'
if kind == 'passed':      # the outer argument is handed to the inner word
    head = ''.join('\\f%d [x%d y%d -> ' % (i, i, i) for i in range(n))
    tail = ''.join('if = x%d 0 [+ y%d %s] [f%d - x%d 1 y%d]]; ' % (i, i, last(i) + (' x%d' % i if i < n - 1 else ''), i, i, i)
                   for i in reversed(range(n)))
    print(head + tail + 'f0 3 0')
else:                     # 'uses' (the scenario), 'declared', or 'own' (uses nothing from outside)
    head = ''.join('\\f%d%s [x%d -> ' % (i, sig, i) for i in range(n))
    then = lambda i: last(i) if i == 0 or kind == 'own' else '+ x%d %s' % (i - 1, last(i))
    tail = ''.join('if = x%d 0 [%s] [f%d - x%d 1]]; ' % (i, then(i), i, i) for i in reversed(range(n)))
    print(head + tail + 'f0 3')
```

`python3 nest.py uses 3` prints the scenario three levels deep:

```
\f0 [x0 -> \f1 [x1 -> \f2 [x2 -> if = x2 0 [+ x1 0] [f2 - x2 1]];
                       if = x1 0 [+ x0 f2 1] [f1 - x1 1]];
           if = x0 0 [f1 1] [f0 - x0 1]]; f0 3
```

Then:

```
python3 nest.py uses 14 > u14.par
PARLES_TIME=1 target/release/parlesc u14.par > /dev/null
```

`PARLES_TIME` prints the time of each pass; all of the time is in `typecheck` (1.3 s of 1.3 s at 14 levels).

### Measurements

Release build, 1 MiB stack. The machine these were taken on varied by a factor of two to four between runs, so the ratios matter more than the numbers.

| levels | `uses` (the scenario) | `own` (uses nothing outside) | `declared` | `passed` |
|---|---|---|---|---|
| 8 | 0.02 s | | | |
| 12 | 0.3 s | 0.02 s | 0.02 s | 0.02 s |
| 14 | 1.3 s | | | |
| 16 | 6 to 10 s | 0.02 s | 0.01 s | 0.02 s |
| 18 | 50 s | | | |
| 100,000 | not reachable | 14 s | 15 s | 16 s |

`uses` grows about 2.2 times per level.

## Workarounds

Both are measured in the table above.

- **Declare the type of the word** (`declared`): `\f : (A num -> A num) [...]`. A word with a declared type is checked against it in one pass and never inferred twice, so nothing inside it is repeated.
- **Hand the outer variable to the inner word as an argument** (`passed`) in place of letting the inner quote refer to it. The inner word then depends on nothing outside itself and its type is kept (next section).

## Background: how the type of a recursive word is found

See the comment on `Checker::component`, and `Checker::pass` and `Checker::settle`.

The words of a group that depend on each other are a `Component`. A word without a declared type starts with the guess "takes anything, leaves anything". Each pass (`Checker::pass`) brings the words into scope with their declared or guessed types, infers every quote, and then (`Checker::settle`) compares what was found with what was assumed. A word that was never referred to is not recursive and is done after one pass. A recursive word's first pass yields a candidate type, the second confirms it; up to `RECURSION_PASSES` (8) are allowed, two is the normal number.

Every pass starts by putting the substitution and the variable levels back as they were before the first one (`Checker::undo`). Everything learnt in a pass is forgotten, and every variable bound inside the quote, the word's own arguments included, is a new binding with a new type variable in the next pass.

Whatever is defined inside the quote is met again in every pass, so a set of words inside the quote is solved once per pass of the word around it. That is the factor of two per level.

## What is already avoided: kept types

See the comment "Types that do not depend on their surroundings", and `Kept`, `Checker::keep`, `Checker::define`, `Binding::varies`, `Binding::floor`, `Checker::reach`, `Component::place`.

A set of words whose quotes refer to nothing outside the set that *varies* has the same types every time it is inferred. A binding varies if its type has free variables or if it is one of the assumed types of a pass in progress. Every binding also has a `floor`: the place, in the list of names in scope, of the outermost varying binding its type was worked out from. While a component is inferred, `Checker::reach` is the least floor (or own place, for a binding that varies) of everything looked up in `Checker::leaf`. If at the end that is not below `Component::place`, nothing outside was involved: the types are stored in `Checker::kept` under the identity of the first binder, along with the binders met inside the quotes (`Record::Kept`, a shared `Chunk`), and the `Frame::Group` arm of `Checker::resume` uses them in place of starting the component the next time.

This is why `own` is linear. It does not cover the scenario, because there the inner quote looks up `n`, whose type is a free variable.

### Other things that count as depending on the surroundings today

All of these are re-inferred in every pass of the enclosing word, some of them needlessly:

- a variable bound to a value outside the words, even one whose type is obvious (`\v 5;` then `v` inside an inner word): the binding's type is written as a variable, and nothing records what the value was worked out from;
- a word defined beside the inner word, not itself recursive, that uses the outer argument: its type has that argument's type free in it, and so does the type of anything that calls it;
- the outer word itself, called from the inner word: this one is a real dependence (see "What this cannot fix").

## Why the present scheme cannot reuse the inner word

In the example, `inner` has the type `(R num -> R T)` where `T` is the type of `n`. Two things tie that to the pass it was found in:

- **The type mentions a variable of the pass.** In the next pass `n` is a different binding with a different variable. The stored type would refer to a variable that no longer means anything. (The same hazard had to be handled for guesses carried between passes: see the comment in `Checker::pass` about lowering their levels.)
- **Inferring the inner word can change what is known outside it.** If the inner quote did `+ n 1`, the pass would learn that `n` is a number. That is an effect on the surroundings, not part of the inner word's type, and it would be lost if the word were not inferred again.

So the result of inferring `inner` is not a type. It is a statement of the form: *if `n` has type S, then `inner` has type τ*, where S records everything the inner quote needs of `n`. The checker has nowhere to put S.

## Proposed fix: infer in isolation, keep the requirement

### The idea

Give a component a *typing* in place of a type: its words' types together with a list of requirements on the outside variables it uses.

1. **Infer in isolation.** While the component is inferred, a lookup of an outside variable that varies does not use the variable's real type. It uses a placeholder: a fresh type variable, one per outside name, held in the component.
2. **At the end, the placeholders have become the requirements.** Whatever the quotes needed of `n` has been unified into its placeholder: S. The words' types τ mention the placeholders' variables where they mention the outside types.
3. **Apply the typing to the real surroundings.** Unify each requirement with the real type of the name it is for. This is where the effect on the surroundings happens, and it turns τ into the types the words have here.
4. **Keep the typing, not the applied result.** The typing mentions no variable of any pass. To use it again, copy it with fresh variables (as `Checker::instantiate` does for a polymorphic type, but over the placeholder variables and everything reachable from them) and apply the copy as in step 3.

With this, a component is inferred once in the whole compilation unless it depends on an assumed type. Using it again costs a copy of its types and one unification per outside name. The scenario becomes linear: each level is inferred in its two passes once, and in the second pass of the level around it the stored typing is applied.

The kept types of today are the special case with no requirements.

### What has to be built

**Kinds of dependence.** `Binding::varies` is one bit. It needs to say why: the type has free variables (can be a placeholder), or it is assumed (cannot). `floor` has to carry the worst kind among what a type was worked out from, since a type derived from an assumed type is as unstable as the assumed type.

**Placeholders.** A map in `Component` from outside name to placeholder, filled lazily in `Checker::leaf` when a lookup finds a binding below `Component::place` that varies by free variables. Nested components each get their own: the inner one's placeholder for `n` is, when its typing is applied, unified with whatever the outer one is using for `n`, which may itself be a placeholder.

**Levels.** A placeholder must never be generalised inside the component, by a quote literal or by `Checker::settle`. Creating it at the level outside the component does that with the existing machinery (`Checker::generalizable` compares levels). After application the usual lowering in `Checker::unify` takes over.

**Storing.** `Kept` gains the requirements: (name, type) pairs. The words' types are no longer closed; the condition "all `lets` are not varying" in the `Frame::Component` arm of `Checker::resume` goes, replaced by "no dependence of the assumed kind".

**Using again.** Collect the free variables of the requirements and of the words' types, map each to a fresh variable (`Checker::copy_func` with a map does the copying), look each name up in the current scope, unify. The variables of a stored typing must never be given a value themselves: only copies are unified.

**The binders on record.** The types of the binders met inside the quotes are written back to the tree at the end of `typecheck` for the code generator, and they can now mention placeholders (a variable inside the inner word bound to `n` has `n`'s type). A shared `Chunk` cannot be used as it is. Copying it on every use is linear in the size of the component for each use, which makes a deep nest quadratic. Better: record the chunk together with the map from the typing's variables to the copies (`Record::Kept(Rc<Chunk>, Rc<map>)`), and compose the maps when the lists are walked at the end of `typecheck`. Each binder is then resolved once, when it is finally written.

**The `used` marks.** A pass decides whether a word is recursive by whether its assumed binding was looked up. Lookups skipped by using a stored typing cannot set that mark; this is safe only because dependence on an assumed binding rules a typing out. Keep it that way.

### Stages

1. **Outside variables that are values** (not words): the scenario, and the `\v 5;` case. One placeholder variable per name is enough, because a value has one type.
2. **Outside words whose types have free variables** (the helper beside the inner word that uses the outer argument). The requirement on such a word is a polymorphic type with free variables, not a single type, and applying it means checking that the word's type now is the one the typing was made with, up to the renaming of the placeholders. Leave these as "inferred again" in stage 1.

## What this cannot fix

An inner word that refers to the word around it, or to anything worked out from an assumed type. The assumed type of the outer word really is different in each pass (anything, then the candidate), and what the inner word's type is can depend on it. Such a component has to be inferred in every pass. A nest in which every level calls the level around it will still double.

## Hazards

These are the places where inferring in isolation and inferring in place could give different answers. The fix must give byte-identical results to the present compiler, messages included, so each needs either an argument that it cannot happen or a fallback to inferring in place.

**Polymorphic arguments make inference depend on order.** `Checker::subsume` does different things with a type according to what is known about it at that moment: an unknown type met where a polymorphic function is wanted *becomes* that polymorphic type; a known function type is *checked* against it and can fail. Measured at this commit, with `\ap [f : (forall A . A num -> A num) -> f 1 f 2 3];` in front:

```
[g -> drop call g 1 ap g]     compiles      (g is handed to ap first: lines run right to left)
[g -> ap g drop call g 1]     Type error: (R num -> R num) is not as polymorphic as
                              (forall S . S num -> S num): its type is fixed by its surroundings.
```

In isolation a placeholder is always "unknown", whatever the surroundings already know about the variable. So a component that hands an outside variable to something expecting a polymorphic function can be accepted in isolation and rejected in place, or the reverse. Proposed rule: a typing may be used only if no requirement contains a polymorphic type, and the real type it is unified with (resolved at that moment) contains none either; otherwise infer in place. Whether "contains none" is enough, or whether function types need the same caution because of the direction in `subsume_func`, should be settled by an argument and then by the differential test below.

**Error messages.** A type error found in isolation would show placeholders where the present message shows what is known (`'a` for `num`). On any error in isolation, or when applying a typing fails, throw the attempt away, put the substitution back (`Checker::undo`), and infer the component in place so that the error and its text come from the existing path.

**Pipes and method calls** compare the *known heights* of stacks (`Checker::height`) when they are met. A value occupies one place on the stack whatever its type, so placeholders for values should not change a height; this needs checking for stage 1 and is a real concern for stage 2, where a word's effect is what is unknown.

**Fresh variable numbering.** Variable names appear nowhere in output directly, but sets of variables are ordered by name. No visible effect of numbering was found when the checker was rewritten (113,920 programs compared), and none is expected here; the differential test would show one.

## A smaller step, and why it is not enough alone

Treating an outside value as fixed when its type is fully known at the moment it is looked up (`\v 5;`: `num`) would cover that case without placeholders. It is sound only if what the value's type was worked out from is tracked too: `\v outer 1;` has an unknown type in the first pass of `outer` and `num` in the second, and could be something else in a third. That needs a `floor` for value bindings, taken from `Checker::reach` over the code that produced the value. It does nothing for the scenario itself, where the variable is an argument and its type is unknown when the inner word is inferred.

## Verifying a fix

The method that validated the present checker, and caught two errors in it, was differential testing against the previous build. The tools are in `rust/tools/fuzz` (see its README):

1. Keep a release build of the commit before the change.
2. Generate programs, one per line, and require identical exit status, output and error text from both builds (`diff.py`). Generators that proved useful:
   - token mutations of the type test cases and the test programs (`rust/tools/fuzzgen.py`);
   - random well-typed programs in which every expression is a number, with nested closures, words with arguments, and recursive words that count an argument down and define further words inside, about half of them using variables from outside (`gen_typed.py COUNT SEED 0.8`);
   - token mutations and splices of a few dozen hand-written programs about the feature under test (`gen_mutate.py`, group `nested`). For this fix the seeds should be nests like the scenario: inner words using outer arguments, outer values, sibling words, the outer word itself, polymorphic arguments (`forall`) and declared types with `any`; the built-in group has a start on these and should be added to. This kind found both of the earlier errors.
3. Count how often the new path is taken (a temporary `eprintln!` where a typing is applied), so that agreement is known to be agreement of the new code: in the last round about a quarter of the nested-recursion programs used a kept type.
4. Run the same programs through a debug build (`crashes.py`). It asserts that the levels agree with the definition of generalisation (`Checker::generalizable`), which is where a wrongly levelled placeholder would show.

The old build takes exponential time on the scenario, so keep nests of that kind shallow in programs that both builds are run on. `depth.py` has the scenario and its relatives as the shapes `rec-outer-arg`, `rec-declared`, `rec-passed`, `rec-own` and `rec-outer-word`; `nest.py` above is the same thing in one file.
5. `cargo test` in debug and release. Add the scenario at depth to `tests/deep.rs` beside the 2,000-level nest of independent recursive words, and cases for each kind of dependence to `words_inside_recursive_words` in `tests/types.rs`.

## Done when

- `python3 nest.py uses 100000` compiles in time comparable to `own` (tens of seconds, 1 MiB stack), and `uses 16` in hundredths of a second;
- output and error text are identical to commit `12d7e9b` on the fuzzed programs, with the new path shown to be exercised;
- ordinary programs are no slower (the 30,000-definition programs used so far are a fair check);
- the README's list of what still grows faster than the nesting (`rust/README.md`, "Two things still grow faster than the nesting") is updated: the remaining entry would be a nest in which every level calls the level around it.
