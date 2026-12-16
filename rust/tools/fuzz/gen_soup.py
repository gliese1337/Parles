"""Writes random sequences of tokens: brackets, bindings, pipes, method calls, arrows and type
declarations, some of them then damaged.  Most are syntax errors.  For comparing two parsers:

    python3 gen_soup.py COUNT SEED [literals] | sort -u > soup.txt

and then the syntax trees or error messages the two builds give for each line (see dump.rs).
With `literals` the brackets of literals, `#(`, `#[` and `#{`, are among the tokens."""
import random, sys
rnd = random.Random(int(sys.argv[2]))
literals = sys.argv[3:4] == ['literals']
brackets = [('[', ']'), ('(', ')'), ('{', '}')] + ([('#(', ')'), ('#[', ']'), ('#{', '}')] if literals else [])
atoms = ['a', 'b', 'c', '1', '-2', '"s"', '"%d"', '+', 'dup', 'x', 'y']
types = ['num', 'str', "'t", 'any', '(A -> A)', '(A num -> A num)', '(forall A . A -> A)', "(forall A 't . A 't -> A)",
         '(A (B -> B num) -> A)', '(A num', '(forall . A -> A)', '(-> A)', "('t -> A)", '(A -> A', '(A (A (A -> A) -> A) (A -> A) -> A)']
def code(d):
    out = []
    for _ in range(rnd.randint(0, 4)):
        r = rnd.random()
        if r < 0.30 or d > 4: out.append(rnd.choice(atoms))
        elif r < 0.50:
            o, c = rnd.choice(brackets)
            args = (rnd.sample(['x', 'y', 'z'], rnd.randint(0, 2)) + ['->']) if rnd.random() < 0.4 else []
            out += [o] + args + code(d + 1) + [c]
        elif r < 0.62: out += [rnd.choice(['\\', '!']), rnd.choice(['x', 'f', 'g'])] + ([':', rnd.choice(types)] if rnd.random() < 0.3 else [])
        elif r < 0.72: out.append(';')
        elif r < 0.80: out.append('|')
        elif r < 0.86: out += ['.', rnd.choice(['m', 'dup'])]
        elif r < 0.93: out += [':', rnd.choice(types)]
        else: out.append('->')
    return out
junk = [';', '|', '.', '\\', '!', ':', '->', '[', ']', '(', ')', '{', '}', 'a', '1', 'forall', 'A', "'t"]
if literals: junk += ['#(', '#[', '#{', '#;', '#']
for _ in range(int(sys.argv[1])):
    t = code(0) + code(0)
    if rnd.random() < 0.5:
        for _ in range(rnd.randint(1, 3)):
            i = rnd.randrange(len(t) + 1)
            if t and rnd.random() < 0.4: del t[min(i, len(t) - 1)]
            else: t.insert(i, rnd.choice(junk))
    print(' '.join(t))
