"""Programs of arithmetic on the integer types (i8 i16 i32 i64 u8 u16 u32), with what each should
print worked out here, apart from both compilers and the machine: Python's integers, which have
no width, and the range of each type.

    python3 gen_ints.py COUNT SEED > programs.txt              the programs, one to a line
    python3 gen_ints.py COUNT SEED --check PARLESC PARLESVM    compile and run each, and report
                                                               those that do something else

A program binds values of written types, does arithmetic on values of one type, converts between
types and prints what it has; some of it before `main`, where the compiler does it.  What is
worked out is what is printed and how the program ends: its status, `integer overflow` or
`division by zero` where arithmetic leaves the type, the message of a conversion that does not
fit, or the compiler's message for a number that is written and is not of its type.  One program
in a few has a number written out of range, or values of two types in one operation, which the
compiler must refuse.  Exits with status 1 if any program differs (with --check)."""
import random, subprocess, sys

TYPES = {'i8': (-2**7, 2**7 - 1), 'i16': (-2**15, 2**15 - 1), 'i32': (-2**31, 2**31 - 1), 'i64': (-2**63, 2**63 - 1),
         'u8': (0, 2**8 - 1), 'u16': (0, 2**16 - 1), 'u32': (0, 2**32 - 1)}
ORDER = ['i8', 'i16', 'i32', 'i64', 'u8', 'u16', 'u32']

class Stop(Exception):
    pass

def article(t): return ('an ' if t[0] == 'i' else 'a ') + t

def literal(rnd, t):
    lo, hi = TYPES[t]
    r = rnd.random()
    if r < 0.25: return rnd.choice([lo, hi, lo + 1, hi - 1, 0, 1])
    if r < 0.6: return rnd.randint(max(lo, -20), min(hi, 20))
    return rnd.randint(lo, hi)

def program(rnd):
    """the text, and what it should do: ('compile', message prefix) or ('run', printed, said, status)"""
    vars = []          # (name, type, value)
    stmts = []; out = []; bad = []; mixed = False
    said = ''; status = 0; stopped = False
    def fit(v, t):
        lo, hi = TYPES[t]
        if not lo <= v <= hi: raise Stop('integer overflow')
        return v
    n = rnd.randint(2, 7)
    for i in range(n):
        name = 'v%d' % i
        t = rnd.choice(ORDER)
        same = [v for v in vars if v[1] == t]
        kind = rnd.random()
        text = None; value = None
        try:
            if kind < 0.3 or not vars:
                value = literal(rnd, t)
                if rnd.random() < 0.04:
                    lo, hi = TYPES[t]
                    value = rnd.choice([lo - 1, hi + 1]) if t != 'i64' else value
                    if not lo <= value <= hi: bad.append((value, ORDER.index(t)))
                text = '%d' % value
            elif kind < 0.75:
                a = rnd.choice(same) if same and rnd.random() < 0.8 else None
                if a is None:
                    lit = literal(rnd, t); a = ('%d' % lit, t, lit)
                b = rnd.choice(same) if same and rnd.random() < 0.5 else None
                if b is None:
                    lit = literal(rnd, t); b = ('%d' % lit, t, lit)
                if rnd.random() < 0.03 and len(vars) > 1:
                    other = rnd.choice(vars)
                    if other[1] != t and a[0].startswith('v'): b = other; mixed = True
                op = rnd.choice('+-*/%')
                text = '%s %s %s' % (op, a[0], b[0])
                if not stopped and not mixed and not bad:
                    x, y = a[2], b[2]
                    if op in '/%' and y == 0: raise Stop('division by zero')
                    value = fit({'+': x + y, '-': x - y, '*': x * y, '/': x // y if y else 0, '%': x % y if y else 0}[op], t)
                    # (the machine works in 64 bits: what leaves those is an overflow before the type is looked at)
            else:
                a = rnd.choice(vars)
                text = '%s %s' % (t, a[0])
                if not stopped and not mixed and not bad:
                    lo, hi = TYPES[t]
                    if not lo <= a[2] <= hi: raise Stop('%s: %d is not one (%d to %d)' % (t, a[2], lo, hi))
                    value = a[2]
        except Stop as e:
            if not stopped: said = str(e); status = 1; stopped = True
        stmts.append('\\%s (%s) : %s' % (name, text, t))
        if value is None: value = 0
        vars.append((name, t, value))
        if rnd.random() < 0.7:
            stmts.append('print "%s %%d" %s' % (name, name))
            if not stopped: out.append('%s %d' % (name, value))
    last = vars[-1]
    if not stopped: status = last[2] % 256 if last[1] in ('u8',) else 0
    result = ('u8' == last[1]) and last[0] or '0'
    # some of it before main, where the compiler does it: then nothing may be printed there
    if rnd.random() < 0.25:
        k = rnd.randint(1, len(stmts))
        before = [s for s in stmts[:k] if not s.startswith('print')]
        printed_before = [s for s in stmts[:k] if s.startswith('print')]
        text = ' ; '.join(before) + ' ; \\main [argv argc -> ' + ' ; '.join(printed_before + stmts[k:] + ['i64 ' + result if result != '0' else '0']) + ']'
        expect = ('main', k)
    else:
        text = '\\main [argv argc -> ' + ' ; '.join(stmts + ['i64 ' + result if result != '0' else '0']) + ']'
        expect = ('main', 0)
    if mixed: return text, ('compile', 'Type error: Cannot unify ')
    if bad:
        v, t = min(bad)
        lo, hi = TYPES[ORDER[t]]
        return text, ('compile', 'Type error: The number %d is not %s: %d to %d' % (v, article(ORDER[t]), lo, hi))
    return text, ('run', ''.join(line + '\n' for line in out), said, status, expect[1], stmts)

def check(parlesc, vm, text, expect):
    c = subprocess.run([parlesc], input=text.encode(), capture_output=True, timeout=20)
    err = c.stderr.decode(errors='replace')
    if expect[0] == 'compile':
        return c.returncode != 0 and err.startswith(expect[1]), 'refused', err
    _, printed, said, status, k, stmts = expect
    if c.returncode != 0:
        # stopped by the compiler: one of the statements before main stops the program
        ok = k > 0 and said != '' and err.strip() == 'Initialisation error: ' + said
        return ok, 'stopped by the compiler', err
    r = subprocess.run([vm, '-'], input=c.stdout, capture_output=True, timeout=20)
    got = (r.stdout.decode(errors='replace'), r.stderr.decode(errors='replace').strip(), r.returncode)
    want = (printed, 'VM: ' + said if said else '', status)
    return got == want, 'stopped' if said else 'ran', '%r\n      wanted %r' % (got, want)

def main(argv):
    if len(argv) < 2: sys.exit(__doc__)
    count, rnd = int(argv[0]), random.Random(int(argv[1]))
    progs = [program(rnd) for _ in range(count)]
    if '--check' not in argv:
        for text, _ in progs: print(text)
        return
    at = argv.index('--check'); parlesc, vm = argv[at + 1], argv[at + 2]
    kinds = {}; bad = 0
    for text, expect in progs:
        ok, kind, shown = check(parlesc, vm, text, expect)
        kinds[kind] = kinds.get(kind, 0) + 1
        if not ok:
            bad += 1
            if bad <= 5: print(text); print('     ', shown)
    print('%d programs, %d different; %s' % (count, bad, kinds))
    sys.exit(1 if bad else 0)

if __name__ == '__main__':
    main(sys.argv[1:])
