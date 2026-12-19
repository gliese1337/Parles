"""Takes a file of programs (one per line) and writes each with `#;` comments, operators and
brackets put in at random places.

    python3 gen_comments.py PROGRAMS.txt SEED > commented.txt

Check the result with comment_model.py."""
import random, re, sys
rnd = random.Random(int(sys.argv[2]))
tok = re.compile(r'"[^"]*"|#;|[-+]?\d[\d_]*\.\d[^\s\[\]{}()\\!|:;."]*|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+')
OPS = [';', '|', '.', '\\', '!', ':', '->']
extra = ['#;', '#;', '#;', '#;'] + OPS + ['[', ']', '(', ')', '{', '}', 'x', '1', '"s"', 'i64', '(A -> A)', '(A i64 -> A)']
for line in open(sys.argv[1]):
    t = tok.findall(line)
    if not t: continue
    for _ in range(rnd.choice([1, 1, 2, 3])):
        i = rnd.randrange(len(t) + 1)
        r = rnd.random()
        if r < 0.55:
            t.insert(i, '#;')                      # before whatever is there
        elif r < 0.75:
            t[i:i] = ['#;', rnd.choice(OPS)]       # before an operator
        elif r < 0.85:
            j = rnd.randrange(i, len(t) + 1)       # wrap a span in brackets
            o, c = rnd.choice(['[]', '()', '{}'])
            t.insert(j, c); t.insert(i, o)
        else:
            t.insert(i, rnd.choice(extra))
    print(' '.join(t))
