"""Writes mutated versions of the test fragments, one per line.
    python3 fuzzgen.py DIR COUNT SEED > programs.txt
DIR is the top of the repository: the fragments are those of DIR/tests and
of DIR/rust/tests/fragments."""
import os, random, re, sys
top, count, seed = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
srcs = []
for tdir in (os.path.join(top, 'tests'), os.path.join(top, 'rust', 'tests', 'fragments')):
    srcs += [open(os.path.join(tdir, n), encoding='utf-8').read()
             for n in sorted(os.listdir(tdir)) if n.endswith('.par')]
tok = re.compile(r'"[^"]*"|[-+]?\d[\d_]*\.\d[^\s\[\]{}()\\!|:;."]*|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+')
corpus = [tok.findall(s) for s in srcs]
vocab = sorted({t for c in corpus for t in c}) + ['forall', "'x", "'y", 'any', ':', '->', '|', '.', ';',
         '\\', '!', '[', ']', '{', '}', '(', ')', '0', '1', '-3', '7', '"s"', 'i64', 'str', 'bool',
         'A', 'B', 'x', 'y', 'f', 'g', 'call', 'dup', 'swap', 'drop', 'if', 'not', '/%', 'print']
rnd = random.Random(seed)
for _ in range(count):
    t = list(rnd.choice(corpus))
    if rnd.random() < 0.15:
        t = t + [';'] + list(rnd.choice(corpus))
    for _ in range(rnd.choice([1, 1, 1, 2, 2, 3, 4])):
        op = rnd.choice(['del', 'dup', 'swap', 'rep', 'ins', 'ins'])
        i = rnd.randrange(len(t)) if t else 0
        if not t: op = 'ins'
        if op == 'del': del t[i]
        elif op == 'dup': t.insert(i, t[i])
        elif op == 'swap':
            j = rnd.randrange(len(t)); t[i], t[j] = t[j], t[i]
        elif op == 'rep': t[i] = rnd.choice(vocab)
        else: t.insert(i, rnd.choice(vocab))
    # keep loops short
    t = ['50' if x == '100000' else x for x in t]
    print(' '.join(t))
