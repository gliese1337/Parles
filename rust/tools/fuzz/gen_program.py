"""Makes programs of fragments.  A fragment may leave things on the stack; a program may not, and
is what `parlesc` compiles without `--fragment`.  Each line of FILE is a fragment, as the other
generators write them; for each, one line is written, which is one of

  bound   the fragment with the value of its last statement bound to a name, and a `main` that
          prints it as a number: a program if that statement left one value, and one that runs
          and shows something if the value was a number (as in `gen_typed.py`'s fragments)
  word    the fragment as the body of a word that is never called, and a `main`: a program
          whenever the fragment has a type
  as is   the fragment itself: a program only if it happens to leave nothing

    python3 gen_program.py FILE SEED > programs.txt

The argument lists are written for a compiler in which the first name is the top of the stack."""
import random, re, sys

token = re.compile(r'"[^"]*"|#;|#[\[({]|[-+]?\d[\d_]*\.\d[^\s\[\]{}()\\!|:;."]*|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+')
OPEN, CLOSE = {'[', '(', '{', '#[', '#(', '#{'}, {']', ')', '}'}
MAIN = r'\main [argv argc -> %s 0]'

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

rnd = random.Random(int(sys.argv[2]))
for line in open(sys.argv[1]):
    toks = token.findall(line)
    r = rnd.random()
    if r < 0.2:
        print(' '.join(toks))
    elif r < 0.4:
        print(r'\fragment [ %s ] ; %s' % (' '.join(toks), MAIN % ''))
    else:
        parts = statements(toks)
        last = parts[-1]
        if last and last[0] not in ('\\', '#type', '#;'):
            parts[-1] = ['\\result'] + last
            parts.append((MAIN % 'print "%d" result ;').split())
        else:
            parts.append((MAIN % '').split())
        print(' ; '.join(' '.join(p) for p in parts))
