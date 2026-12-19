"""Makes programs whose work is done before `main`, by the compiler, of fragments.  Each line of
FILE is a fragment, as the other generators write them; its statements outside all brackets stay
where they are (one that is not a binding has what it leaves bound, as a tuple), and the last of
them, if it is not a binding, is what the program is about.  For
each fragment one line is written, which is one of

  equal    the values that the last statement leaves, made into a tuple and bound; `main` works
           them out again, and its exit status is 0 if the two tuples are equal.  It says whether
           what the compiler made is what the machine makes, for values of any type (two quotes
           written separately are never equal, so with a function among them the status is 1, in
           any build)
  printed  the value bound, and printed by `main`, which then works it out again and prints
           that: for a statement that leaves one number
  kept     the tuple bound and referred to by a `main` that does nothing with it, so that the
           values are in the compiled program for `selfdiff.py` to compare
  alone    the tuple bound, and no `main`

    python3 gen_init.py FILE SEED > programs.txt
    python3 gen_init.py --edges COUNT SEED > programs.txt

With --edges the programs are not made of fragments: each works something out before `main`
that is near an edge of what the machine does, where the compiler in Parles has code of its own
for it: arithmetic near the largest and the smallest number, formats with flags, widths and
precisions, and the message for a key that a map does not have, which shows the key.  `main`
works the same out again and ends with 0 if it finds the same.

`rundiff.py` compares what two builds make of such programs, and `selfdiff.py` what the two
compilers write.  The argument lists are written for a compiler in which the first name is the
top of the stack."""
import random, re, sys

token = re.compile(r'"[^"]*"|#;|#[\[({]|[-+]?\d[\d_]*\.\d[^\s\[\]{}()\\!|:;."]*|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+')
OPEN, CLOSE = {'[', '(', '{', '#[', '#(', '#{'}, {']', ')', '}'}

def statements(toks):
    """The statements outside all brackets, each a list of tokens."""
    out, cur, depth = [], [], 0
    for t in toks:
        if t in OPEN: depth += 1
        elif t in CLOSE: depth -= 1
        if t == ';' and depth == 0: out.append(cur); cur = []
        else: cur.append(t)
    out.append(cur)
    return out

BIG = 9223372036854775807

def number(rnd):
    r = rnd.random()
    if r < 0.3: return rnd.choice([0, 1, -1, 2, -2, 3, 7, 10, 16, 255, 256, -255])
    if r < 0.55: return rnd.choice([BIG, -BIG, BIG - 1, 1 - BIG, BIG // 2, BIG // 2 + 1, -(BIG // 2) - 1,
                                    3037000499, 3037000500, -3037000500, 4294967296, -4294967296, 2147483648])
    if r < 0.8: return rnd.randrange(-BIG, BIG)
    return rnd.randrange(-100000, 100000)

def written(n):
    """A number as code: the smallest one cannot be written as it is."""
    return '(- %d 1)' % (n + 1) if n == -BIG - 1 else str(n)

def text(rnd):
    return '"%s"' % ''.join(rnd.choice(['a', 'B', ' ', "'", '\\\\', '\\n', '\\t', '\\0', 'λ', 'é', '%%', '\x7f', '\u00ad',
                                            'x', '9']) for _ in range(rnd.randrange(0, 7)))

def directive(rnd):
    """A directive and the code of its argument."""
    flags = ''.join(f for f in '-0+ #' if rnd.random() < 0.25)
    width = rnd.choice(['', '', '1', '3', '8', '20', '03'])
    precision = rnd.choice(['', '', '', '.', '.0', '.1', '.3', '.12'])
    conv = rnd.choice('diixXoocss')
    if conv == 's': arg = text(rnd)
    elif conv == 'c': arg = str(rnd.choice([65, 955, 0, 9, 128512, 55295, 55296, 57343, 57344, 1114111, 1114112, -1, 48]))
    else: arg = written(rnd.choice([number(rnd), -BIG - 1]) if rnd.random() < 0.9 else 0)
    return '%' + flags + width + precision + conv, arg

def key(rnd, depth=0):
    """The code of a key and of another key of its type."""
    r = rnd.random()
    if depth > 1 or r < 0.25:
        n = number(rnd) % 1000
        return str(n), str(n + 1)
    if r < 0.5:
        t = text(rnd)
        return t, '"%sz"' % t[1:-1]
    k, other = key(rnd, depth + 1)
    wrap = rnd.choice(['#[ %s ]', '#( %s 1 )', '(some %s)', '#{ %s 5 }', '(iter #[ %s ])', '(iter #{ %s 5 })'])
    return wrap % k, wrap % other

def edge(rnd):
    r = rnd.random()
    if r < 0.4:
        op = rnd.choice(['+', '-', '*', '*', '/', '%', '/%'])
        code = '%s %s %s' % (op, written(number(rnd)), written(number(rnd)))
        if rnd.random() < 0.3: code = '%s %s %s' % (rnd.choice('+-*'), code, written(number(rnd)))
    elif r < 0.8:
        parts = [directive(rnd) for _ in range(rnd.randrange(1, 4))]
        code = '"%s" %s' % ('|'.join(d for d, _ in parts), ' '.join(a for _, a in parts))
    else:
        k, other = key(rnd)
        code = 'get #{ %s 1 } %s' % (other, k)
    return ("#type (opt 'a) {none | some 'a} ; \\result #( %s ) ; \\main [argv argc -> if = result #( %s ) [0] [1]]"
            % (code, code))

if len(sys.argv) < 3: sys.exit(__doc__)
if sys.argv[1] == '--edges':
    rnd = random.Random(int(sys.argv[3]))
    for _ in range(int(sys.argv[2])): print(edge(rnd))
    sys.exit(0)
rnd = random.Random(int(sys.argv[2]))
for line in open(sys.argv[1], encoding='utf-8', errors='replace'):
    parts = statements(token.findall(line))
    last = ' '.join(parts[-1])
    # (a statement on the way that is not a binding may leave something: it is bound too)
    head = [' '.join(p) if not p or p[0] in ('\\', '#type', '#;') else r'\s%d #( %s )' % (i, ' '.join(p))
            for i, p in enumerate(parts[:-1])]
    if not last or parts[-1][0] in ('\\', '#type', '#;'):
        head.append(last)
        head.append(r'\main [argv argc -> 0]')
    else:
        r = rnd.random()
        if r < 0.45:
            head.append(r'\result #( %s )' % last)
            head.append(r'\main [argv argc -> if = result #( %s ) [0] [1]]' % last)
        elif r < 0.75:
            head.append(r'\result %s' % last)
            head.append(r'\main [argv argc -> print "%%d" result ; print "%%d" %s ; 0]' % last)
        elif r < 0.9:
            head.append(r'\result #( %s )' % last)
            head.append(r'\main [argv argc -> \keep [result] ; 0]')
        else:
            head.append(r'\result #( %s )' % last)
    print(' ; '.join(head))
