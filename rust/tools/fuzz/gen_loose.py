"""Writes random programs that are well formed but only sometimes well typed (under 10% compile):
nested quotes, captured variables, definitions (some recursive, some in groups), blocks, pipes
and type declarations, thrown together without regard to types.  Good for type errors and their
messages.

    python3 gen_loose.py COUNT SEED > programs.txt

One program per line; pipe through `sort -u` to drop repeats."""
import random, sys
rnd = random.Random(int(sys.argv[2])); ctr = [0]
def new(p):
    ctr[0] += 1; return '%s%d' % (p, ctr[0] % 7)
TY = ['num', 'str', 'bool', "'t", 'any', '(A -> A num)', '(A num -> A num)', '(forall A . A -> A num)',
      "(forall A 't . A 't -> A 't 't)", '(A num num -> A num)', '(A (A -> A num) -> A num)', '(forall B . B (B -> B num) -> B)']
def val(d, vs, fs):
    r = rnd.random()
    if d > 5 or r < 0.22: return rnd.choice(['1', '2', '7', '"s"', '#t', '0'])
    if r < 0.40 and vs: return rnd.choice(vs)
    if r < 0.48 and fs: return rnd.choice(fs) + ' ' + val(d + 1, vs, fs)
    if r < 0.58: return rnd.choice(['+', '*', '-', '<', '=']) + ' ' + val(d + 1, vs, fs) + ' ' + val(d + 1, vs, fs)
    if r < 0.64: return 'if ' + val(d + 1, vs, fs) + ' [' + body(d + 1, vs, fs) + '] [' + body(d + 1, vs, fs) + ']'
    if r < 0.74: return 'call ' + quote(d + 1, vs, fs, 0)
    if r < 0.82: return quote(d + 1, vs, fs, rnd.randint(0, 2))
    if r < 0.88:
        x = new('b'); return '{' + x + ' -> ' + body(d + 1, vs + [x], fs) + '} ' + val(d + 1, vs, fs)
    if r < 0.92: return '(' + body(d + 1, vs, fs) + ')'
    if r < 0.96: return rnd.choice(['dup', 'drop', 'swap', 'not', 'print']) + ' ' + val(d + 1, vs, fs)
    return val(d + 1, vs, fs) + ' | ' + rnd.choice(['+ 1', 'dup', '"%d"', 'call'])
def quote(d, vs, fs, nargs):
    args = [new('a') for _ in range(nargs)]
    decl = ' '.join(a + (' : ' + rnd.choice(TY) if rnd.random() < 0.2 else '') for a in args)
    return '[' + (decl + ' -> ' if args else '') + body(d, vs + args, fs) + ']'
def body(d, vs, fs):
    out = []; vs = list(vs); fs = list(fs)
    for _ in range(rnd.choice([0, 0, 0, 1, 1, 2, 3]) if d < 5 else 0):
        r = rnd.random()
        if r < 0.35:
            x = new('v'); out.append('\\' + x + (' : ' + rnd.choice(TY) if rnd.random() < 0.15 else '') + ' ' + val(d + 1, vs, fs)); vs.append(x)
        elif r < 0.85:
            f = new('f'); rec = fs + [f] if rnd.random() < 0.5 else fs
            later = [new('f')] if rnd.random() < 0.25 else []      # a word defined straight after, usable before
            out.append('\\' + f + (' : ' + rnd.choice(TY[5:]) if rnd.random() < 0.15 else '') + ' ' + quote(d + 1, vs, rec + later, rnd.randint(0, 2)))
            fs.append(f)
            if later:
                out.append('\\' + later[0] + ' ' + quote(d + 1, vs, fs + later, rnd.randint(0, 2))); fs.append(later[0])
        else: out.append(val(d + 1, vs, fs))
    out.append(' '.join(val(d + 1, vs, fs) for _ in range(rnd.choice([1, 1, 1, 2]))))
    return ' ; '.join(out)
for _ in range(int(sys.argv[1])): print(body(0, [], []))
