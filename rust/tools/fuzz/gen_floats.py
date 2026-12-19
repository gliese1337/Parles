"""Programs of arithmetic on all the number types, u64 and the types of numbers with a fraction
(f32 f64) above all, with what each should print worked out here, apart from both compilers and
the machine: Python's integers, which have no width, its floats, which are IEEE 754 doubles, and
its `%` formatting, which is C's.

    python3 gen_floats.py COUNT SEED > programs.txt              the programs, one to a line
    python3 gen_floats.py COUNT SEED --check PARLESC PARLESVM    compile and run each, and report
                                                                 those that do something else

A program binds values of written types, does arithmetic on values of one type, compares them,
converts between types, takes numbers apart into their bits and reads them back from text, and
prints what it has through formats of every kind; some of it before `main`, where the compiler
does it (so the compiler in Parles is checked on its own machine and its own formatting: give a
script that runs it as PARLESC).  What is worked out is what is printed and how the program ends:
`integer overflow` or `division by zero` where arithmetic leaves an integer type, the message of
a conversion that does not fit, or the compiler's message for an integer that is written and is
not of its type.  One program in a few has such a number, or values of two types in one
operation, which the compiler must refuse.  Exits with status 1 if any program differs (with
--check)."""
import math, random, struct, subprocess, sys

INTS = {'i8': (-2**7, 2**7 - 1), 'i16': (-2**15, 2**15 - 1), 'i32': (-2**31, 2**31 - 1), 'i64': (-2**63, 2**63 - 1),
        'u8': (0, 2**8 - 1), 'u16': (0, 2**16 - 1), 'u32': (0, 2**32 - 1), 'u64': (0, 2**64 - 1)}
ORDER = ['i8', 'i16', 'i32', 'i64', 'u8', 'u16', 'u32', 'u64', 'f32', 'f64']
FLOATS = ('f32', 'f64')
# (the new types are met more often than the old)
WEIGHTED = ORDER + ['u64'] * 4 + ['f32'] * 5 + ['f64'] * 7
INT_FORMATS = ['%d', '%5d', '%x', '%o', '%-6d|', '%+d', '%020d', '%X']
FLOAT_FORMATS = ['%g', '%.17g', '%e', '%f', '%.3f', '%10.4f', '%-14.5e|', '%+g', '%#g', '%.0f', '%#.0e', '%020.10f',
                 '%.9g', '%.1g', '%.0g', '% .2e', '%12g', '%.30f', '%.25e', '%#.3g', '%.12g', '%08.2f', '%-8.1f|']

class Stop(Exception):
    pass

def article(t): return ('an ' if t[0] in 'if' else 'a ') + t

def single(x):
    """the nearest f32 to a float, as a float"""
    if math.isnan(x) or math.isinf(x): return x
    try: return struct.unpack('f', struct.pack('f', x))[0]
    except OverflowError: return math.copysign(math.inf, x)

def single_of_int(n):
    """the nearest f32 to an integer: rounded once, not by way of a double"""
    m = abs(n); bits = m.bit_length()
    if bits > 24:
        shift = bits - 24
        q, rem, half = m >> shift, m & ((1 << shift) - 1), 1 << (shift - 1)
        if rem > half or (rem == half and q & 1): q += 1
        m = q << shift
    return math.copysign(float(m), n) if n else 0.0

def remainder(x, y):
    """what the machine's % makes of two floats: the sign of the divisor"""
    if math.isnan(x) or math.isnan(y) or math.isinf(x) or y == 0: return math.nan
    r = x if math.isinf(y) else math.fmod(x, y)
    return r + y if r != 0 and (r < 0) != (y < 0) else r

def divide(x, y):
    if y == 0:
        if x == 0 or math.isnan(x): return math.nan
        return math.copysign(math.inf, x) * math.copysign(1, y)
    return x / y

def times(x, y):
    try: return x * y
    except OverflowError: return math.inf

def int_literal(rnd, t):
    lo, hi = INTS[t]
    r = rnd.random()
    if r < 0.25: return rnd.choice([lo, hi, lo + 1, hi - 1, 0, 1])
    if r < 0.6: return rnd.randint(max(lo, -20), min(hi, 20))
    return rnd.randint(lo, hi)

def float_literal(rnd):
    """the text of a number with a fraction"""
    r = rnd.random()
    if r < 0.2: return rnd.choice(['0.0', '-0.0', '1.0', '0.5', '0.1', '2.5', '1e9', '1e-9', '3.14159', '1e40', '-1e40',
                                   '1e400', '4.9e-324', '1e-400', '16777217.0', '9007199254740993.0', '1.5e300',
                                   '0.30000000000000004', '123456.789', '1e22', '1e23', '5e-1', '2.5e+3', '1_000.5',
                                   '18446744073709551615.0', '9223372036854775807.0', '255.5', '-128.9', '0.000001'])
    if r < 0.5: return '%d.%d' % (rnd.randint(-50, 50), rnd.randint(0, 999))
    if r < 0.75: return '%.*f' % (rnd.randint(1, 12), rnd.uniform(-1e6, 1e6))
    return '%.*e' % (rnd.randint(0, 16), rnd.uniform(-10, 10) * 10.0 ** rnd.randint(-30, 30))

def value_of(text): return float(text.replace('_', ''))

def program(rnd):
    """the text, and what it should do: ('compile', message prefix) or ('run', printed, said, status, k, stmts)"""
    vars = []          # (name, type, value)
    stmts = []; out = []; bad = []; mixed = False
    said = ''; stopped = False
    def fit(v, t):
        lo, hi = INTS[t]
        if not lo <= v <= hi: raise Stop('integer overflow')
        return v
    def literal(t):
        """a number of the type as it is written, and its value"""
        if t in FLOATS:
            text = float_literal(rnd); v = value_of(text)
            if rnd.random() < 0.2: text = text + t
            return text, single(v) if t == 'f32' else v
        v = int_literal(rnd, t)
        return ('%d%s' % (v, t) if rnd.random() < 0.2 else '%d' % v), v
    n = rnd.randint(2, 8)
    for i in range(n):
        name = 'v%d' % i
        t = rnd.choice(WEIGHTED)
        same = [v for v in vars if v[1] == t]
        kind = rnd.random()
        text = None; value = None
        def operand(chance):
            if same and rnd.random() < chance: return rnd.choice(same)
            lit, v = literal(t)
            return (lit, t, v)
        try:
            if kind < 0.25 or not vars:
                if t in FLOATS:
                    text, value = literal(t)
                else:
                    value = int_literal(rnd, t)
                    if rnd.random() < 0.05:
                        lo, hi = INTS[t]
                        value = rnd.choice([lo - 1, hi + 1])
                        if -2**63 <= value < 2**64: bad.append((value, ORDER.index(t)))
                        else: value = lo
                    text = '%d' % value
            elif kind < 0.65:
                a = operand(0.8); b = operand(0.5)
                if rnd.random() < 0.03 and len(vars) > 1:
                    other = rnd.choice(vars)
                    if other[1] != t and a[0].startswith('v'): b = other; mixed = True
                op = rnd.choice('+-*/%')
                text = '%s %s %s' % (op, a[0], b[0])
                if not stopped and not mixed and not bad:
                    x, y = a[2], b[2]
                    if t in FLOATS:
                        value = {'+': lambda: x + y, '-': lambda: x - y, '*': lambda: times(x, y),
                                 '/': lambda: divide(x, y), '%': lambda: remainder(x, y)}[op]()
                        if t == 'f32': value = single(value)
                    else:
                        if op in '/%' and y == 0: raise Stop('division by zero')
                        value = fit({'+': x + y, '-': x - y, '*': x * y, '/': x // y if y else 0, '%': x % y if y else 0}[op], t)
            elif kind < 0.9:
                a = rnd.choice(vars)
                text = '%s %s' % (t, a[0])
                if not stopped and not mixed and not bad:
                    x = a[2]
                    if t in FLOATS:
                        if a[1] in FLOATS: value = single(x) if t == 'f32' else x
                        else: value = single_of_int(x) if t == 'f32' else float(x)
                    else:
                        lo, hi = INTS[t]
                        if a[1] in FLOATS:
                            whole = None if math.isnan(x) or math.isinf(x) else math.trunc(x)
                            if whole is None or not lo <= whole <= hi:
                                raise Stop('%s: %s is not one (%d to %d)' % (t, '%g' % x, lo, hi))
                            value = whole
                        else:
                            if not lo <= x <= hi: raise Stop('%s: %d is not one (%d to %d)' % (t, x, lo, hi))
                            value = x
            elif t == 'f64':
                # through its bits, or through its text, and back
                a = rnd.choice([v for v in vars if v[1] == 'f64'] or [('1.5', 'f64', 1.5)])
                if rnd.random() < 0.5 or math.isnan(a[2]):
                    text = 'bits-f64 f64-bits %s' % a[0]
                else:
                    text = 'drop str-f64 "%%.17g" %s' % a[0]
                value = a[2]
            elif t == 'u64':
                a = rnd.choice([v for v in vars if v[1] == 'f64'] or [('1.5', 'f64', 1.5)])
                text = 'f64-bits %s' % a[0]
                value = struct.unpack('Q', struct.pack('d', a[2]))[0]
                if math.isnan(a[2]): value = None; text = '7'
            else:
                text, value = literal(t)
        except Stop as e:
            if not stopped: said = str(e); stopped = True
        stmts.append('\\%s (%s) : %s' % (name, text, t))
        if value is None: value = 7 if t not in FLOATS else 7.0
        vars.append((name, t, value))
        if rnd.random() < 0.75:
            f = rnd.choice(FLOAT_FORMATS if t in FLOATS else INT_FORMATS)
            stmts.append('print "%s %s" %s' % (name, f.replace('%', '%%').replace('%%', '%'), name))
            if not stopped:
                shown = value
                if t not in FLOATS and f[-1] in 'xXo' and value < 0: shown = value + 2**64
                made = (f % shown).replace('-nan', 'nan')
                if t in FLOATS and (math.isnan(value) or math.isinf(value)) and '0' in made:
                    # (C does not pad what is no number with zeros, as Python does)
                    made = (f.replace('%0', '%') % shown).replace('-nan', 'nan')
                out.append('%s %s' % (name, made))
        if same and rnd.random() < 0.3:
            a = rnd.choice(same); op = rnd.choice('<>=')
            stmts.append('print if %s %s %s ["%s %s %s"] ["not"]' % (op, name, a[0], name, op, a[0]))
            if not stopped:
                yes = {'<': value < a[2], '>': value > a[2], '=': value == a[2]}[op]
                out.append('%s %s %s' % (name, op, a[0]) if yes else 'not')
    # some of it before main, where the compiler does it: then nothing may be printed there
    if rnd.random() < 0.4:
        k = rnd.randint(1, len(stmts))
        # (but what would be printed is made there, by the compiler's own formatting, and printed in main)
        before = []; printed_before = []
        for s in stmts[:k]:
            if s.startswith('print "'):
                before.append('\\p%d (%s)' % (len(printed_before), s[6:]))
                printed_before.append('print p%d' % len(printed_before))
            elif s.startswith('print'): printed_before.append(s)
            else: before.append(s)
        text = ' ; '.join(before) + ' ; \\main [argv argc -> ' + ' ; '.join(printed_before + stmts[k:] + ['0']) + ']'
    else:
        k = 0
        text = '\\main [argv argc -> ' + ' ; '.join(stmts + ['0']) + ']'
    if mixed: return text, ('compile', 'Type error: Cannot unify ')
    if bad:
        v, t = min(bad)
        lo, hi = INTS[ORDER[t]]
        return text, ('compile', 'Type error: The number %d is not %s: %d to %d' % (v, article(ORDER[t]), lo, hi))
    return text, ('run', ''.join(line + '\n' for line in out), said, 1 if said else 0, k, stmts)

def check(parlesc, vm, text, expect):
    c = subprocess.run([parlesc], input=text.encode(), capture_output=True, timeout=120)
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
