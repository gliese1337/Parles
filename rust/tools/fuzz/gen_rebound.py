"""Writes programs in which a module binds one name more than once: by its own statements, by
imports of the same module (which do nothing when they are repeated) and of others, by imports of what a module inside it exports of its
own, and by lists of names to export, in a random order.  What such a module exports under the
name, and which word is meant where two take the same, is what the two compilers have differed
on; `gen_modules.py` makes few of these.  All of them parse, about a third compile.

    python3 gen_rebound.py COUNT SEED > programs.txt

One program per line, for `selfdiff.py`."""
import random, sys

if len(sys.argv) != 3: sys.exit(__doc__)
count, rng = int(sys.argv[1]), random.Random(int(sys.argv[2]))
# the statements of the module b (INNER: a module that exports what v means there, and an import
# of it; EXPORTED INNER: the same with the import exported)
POOL = ['#import a', '#export #import a', '#import a { v }', '#export #import a { v }', '#import c',
        '#export #import c', '\\v 0', '#export \\v 7', '\\v [b : bool -> 5]', '#export \\v [b : bool -> 5]',
        '\\v [n : num -> 8]', '#export \\v [n : num -> 9]', '#export v', '#import a as q', '#export q::v',
        'INNER', 'EXPORTED INNER', '#import a', '#export v', '#import q', '#export #import q', '#import c',
        '#import a', '#export #import a']
MAINS = ['b::v', 'b::v 1', 'b::v "s"', 'b::v #t', '0', '+ b::v 1 b::v "s"']
out = set()
while len(out) < count:
    pre = []
    if rng.random() < 0.3: pre.append('\\v 9')
    a = '#mod a { #export \\v 3'
    if rng.random() < 0.3: a += ' ; #export \\v [n : num -> 1]'
    if rng.random() < 0.25: a = '#mod a { #export \\v [n : num -> 1]'
    pre.append(a + ' }')
    pre.append('#mod c { #export \\v [s : str -> 2] }')
    body, inner = [], 0
    for _ in range(rng.randint(1, 6)):
        s = rng.choice(POOL)
        if s.endswith('INNER'):
            inner += 1
            body.append('#mod d%d { #export v }' % inner)
            body.append(('#export ' if s.startswith('EXPORTED') else '') + '#import d%d' % inner)
        else:
            body.append(s)
    out.add(' ; '.join(pre + ['#mod b { ' + ' ; '.join(body) + ' }', '\\main [argv argc -> ' + rng.choice(MAINS) + ']']))
for line in sorted(out): print(line)
