"""Writes random programs that are well formed and mostly well typed (about 60% compile): every
expression is a number.  They are made of nested closures that capture variables from several
levels out, words with arguments, curried functions, blocks, polymorphic identity words used at
two types, and recursive words that count an argument down and define further words inside.

    python3 gen_typed.py COUNT SEED [RECURSIVE] > programs.txt

RECURSIVE (default 0.42) is how likely a word with arguments is to be recursive; raise it (0.8)
to exercise words defined inside recursive words.  One program per line; pipe through `sort -u`
to drop repeats."""
import random, sys
rnd = random.Random(int(sys.argv[2])); ctr = [0]; REC = float(sys.argv[3]) if len(sys.argv) > 3 else 0.42
def new(p):
    ctr[0] += 1; return '%s%d' % (p, ctr[0])
def E(d, vs, fs):
    r = rnd.random()
    if d > 6 or r < 0.15: return str(rnd.randint(0, 9))
    if r < 0.40 and vs: return rnd.choice(vs)
    if r < 0.52: return rnd.choice(['+', '*', '-']) + ' ' + E(d + 1, vs, fs) + ' ' + E(d + 1, vs, fs)
    if r < 0.62 and fs:
        f, k = rnd.choice(fs); return f + ''.join(' ' + E(d + 1, vs, fs) for _ in range(abs(k)))
    if r < 0.72: return 'call [' + B(d + 1, vs, fs) + ']'
    if r < 0.80:
        x = new('b'); return '{' + x + ' -> ' + B(d + 1, vs + [x], fs) + '} ' + E(d + 1, vs, fs)
    if r < 0.86: return 'if < ' + E(d + 1, vs, fs) + ' ' + E(d + 1, vs, fs) + ' [' + B(d + 1, vs, fs) + '] [' + B(d + 1, vs, fs) + ']'
    if r < 0.93:   # a curried function applied at once
        a, b = new('a'), new('a')
        return 'call call [' + a + ' -> [' + b + ' -> ' + B(d + 2, vs + [a, b], fs) + ']] ' + E(d + 1, vs, fs) + ' ' + E(d + 1, vs, fs)
    if r < 0.95: return '(' + B(d + 1, vs, fs) + ')'
    ps = [f for f, k in fs if k == -1]
    if r < 0.985 and ps: return '{ drop ' + rnd.choice(ps) + ' "s" ; ' + rnd.choice(ps) + ' ' + E(d + 1, vs, fs) + ' }'
    return E(d + 1, vs, fs) + ' | + 1'
def B(d, vs, fs):
    defs, last = parts(d, vs, fs)
    return ' ; '.join(defs + [last])
def parts(d, vs, fs):
    """The definitions of a body and the expression that is its value."""
    out = []; vs = list(vs); fs = list(fs)
    for _ in range(rnd.choice([0, 0, 1, 1, 2, 3]) if d < 6 else 0):
        r = rnd.random()
        if r < 0.4:
            x = new('v'); out.append('\\' + x + ' ' + E(d + 1, vs, fs)); vs.append(x)
        else:
            f = new('f'); k = rnd.randint(0, 2); args = [new('a') for _ in range(k)]
            inner = fs
            r2 = rnd.random()
            if r2 < 0.12:                   # polymorphic: the identity
                x = new('a'); out.append('\\' + f + ' [' + x + ' -> ' + x + ']'); fs.append((f, -1)); continue
            if k and r2 < REC:    # recursive, counting its first argument down; with definitions of its own
                outer = vs + args if rnd.random() < 0.5 else args     # which may not use anything outside
                inner_fs = fs if rnd.random() < 0.5 else [p for p in fs if p[1] == -1]
                defs, last = parts(d + 2, outer, inner_fs)
                body = ''.join(x + ' ; ' for x in defs) + 'if < ' + args[0] + ' 1 [' + last + '] [' + f + ' - ' + args[0] + ' 1' + ''.join(' ' + a for a in args[1:]) + ']'
            else:
                body = B(d + 1, vs + args, inner)
            out.append('\\' + f + ' [' + (' '.join(args) + ' -> ' if args else '') + body + ']'); fs.append((f, k))
    return out, E(d + 1, vs, fs)
for _ in range(int(sys.argv[1])): ctr[0] = 0; print(B(0, [], []))
