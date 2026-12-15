"""Writes random well-typed programs made of recursive words defined inside recursive words, in
which the inner words depend on what is around them in every way there is: on the arguments of
the words outside (numbers, functions that are values, functions that are words), on values
and words defined beside them, and on the words outside themselves, which they call.  Every
expression is a number; 50 to 70% of them compile, fewer at greater depths.

    python3 gen_apart.py COUNT SEED [DEPTH] > programs.txt

DEPTH (default 5) is how deep the words may be nested.  A compiler from before types were kept
for such words (see "Kept types" in typechecker.rs) takes time that doubles with each level,
so keep DEPTH under 8 for programs that it is to be run on.  One program per line; pipe
through `sort -u` to drop repeats."""
import random, sys
if len(sys.argv) < 3: sys.exit(__doc__)
rnd = random.Random(int(sys.argv[2])); DEPTH = int(sys.argv[3]) if len(sys.argv) > 3 else 5
ctr = [0]
def new(p):
    ctr[0] += 1; return '%s%d' % (p, ctr[0])

class Env:
    """What is in scope: numbers, functions held as values (call c E), functions that are
    words (c E), words (name, number of numbers taken, functions taken), identity words."""
    def __init__(self, nums=(), vals=(), funs=(), words=(), ids=()):
        self.nums, self.vals, self.funs, self.words, self.ids = list(nums), list(vals), list(funs), list(words), list(ids)
    def copy(self): return Env(self.nums, self.vals, self.funs, self.words, self.ids)

def fn(env, d):
    """A function from a number to a number, as a value."""
    r = rnd.random()
    if r < 0.4 and env.vals: return rnd.choice(env.vals)
    if r < 0.6 and env.funs: return '[' + rnd.choice(env.funs) + ']'
    x = new('p'); e = env.copy(); e.nums.append(x)
    return '[' + x + ' -> ' + E(e, d + 1) + ']'

def call(env, word, d):
    name, k, fs = word
    return name + ''.join(' ' + E(env, d + 1) for _ in range(k)) + ''.join(' ' + fn(env, d + 1) for _ in range(fs))

def E(env, d):
    r = rnd.random()
    if d > 4 or r < 0.12: return str(rnd.randint(0, 9))
    if r < 0.42 and env.nums: return rnd.choice(env.nums)
    if r < 0.54: return rnd.choice(['+', '*', '-']) + ' ' + E(env, d + 1) + ' ' + E(env, d + 1)
    if r < 0.70 and env.words: return call(env, rnd.choice(env.words), d)
    if r < 0.78 and env.vals: return 'call ' + rnd.choice(env.vals) + ' ' + E(env, d + 1)
    if r < 0.86 and env.funs: return rnd.choice(env.funs) + ' ' + E(env, d + 1)
    if r < 0.89 and env.funs: return E(env, d + 1) + ' | ' + rnd.choice(env.funs)
    if r < 0.92 and env.ids: return '{ drop ' + rnd.choice(env.ids) + ' "s" ; ' + rnd.choice(env.ids) + ' ' + E(env, d + 1) + ' }'
    if r < 0.95: return 'call [' + E(env, d + 1) + ']'
    if r < 0.98: return 'if < ' + E(env, d + 1) + ' 1 [' + E(env, d + 1) + '] [' + E(env, d + 1) + ']'
    x = new('b'); e = env.copy(); e.nums.append(x)
    return '{' + x + ' -> ' + E(e, d + 1) + '} ' + E(env, d + 1)

def recursive(env, level, pair=False):
    """The definition of a recursive word (or of two that call each other), and the word."""
    f = new('f'); k = rnd.randint(1, 2); nums = [new('a') for _ in range(k)]
    shape = rnd.random()
    vals = [new('c')] if shape < 0.25 else []
    funs = [new('w')] if 0.25 <= shape < 0.45 else []
    inner = env.copy() if rnd.random() < 0.85 else Env(ids=env.ids)     # some use nothing outside
    inner.nums += nums; inner.vals += vals; inner.funs += funs
    word = (f, k, len(vals) + len(funs))
    again = ' - ' + nums[0] + ' 1' + ''.join(' ' + a for a in nums[1:] + vals) + ''.join(' [' + w + ']' for w in funs)
    other = None
    if pair:
        other = new('g'); inner.words.append((other, k, len(vals) + len(funs)))
    defs = body(inner, level + 1, [word] + ([(other, k, word[2])] if pair else []))
    args = ' '.join(nums + vals + [w + ' : (A num -> A num)' for w in funs])
    text = '\\' + f + ' [' + args + ' -> ' + defs + 'if < ' + nums[0] + ' 1 [' + E(inner, 2) + '] [' + (other or f) + again + ']]'
    if pair:
        defs = body(inner, level + 1, [word, (other, k, word[2])])
        text += ' ; \\' + other + ' [' + args + ' -> ' + defs + 'if < ' + nums[0] + ' 1 [' + E(inner, 2) + '] [' + f + again + ']]'
    return text, word

def body(env, level, around):
    """Definitions at the start of the quote of a recursive word; `around` is that word (and
    the one defined with it), which the words defined here may call."""
    out = []
    for _ in range(rnd.choice([1, 1, 2, 2, 3, 4]) if level < DEPTH else rnd.choice([0, 0, 1])):
        r = rnd.random()
        if r < 0.2:
            x = new('v'); out.append('\\' + x + ' ' + E(env, 2)); env.nums.append(x)
        elif r < 0.27:
            x = new('q'); out.append('\\' + x + ' ' + fn(env, 2)); env.vals.append(x)
        elif r < 0.33:
            i, x = new('i'), new('p'); out.append('\\' + i + ' [' + x + ' -> ' + x + ']'); env.ids.append(i)
        elif r < 0.55 or level >= DEPTH:        # a word that is not recursive
            h = new('h'); k = rnd.randint(0, 1); args = [new('p') for _ in range(k)]
            e = env.copy(); e.nums += args
            if rnd.random() < 0.3: e.words += around
            out.append('\\' + h + ' [' + (' '.join(args) + ' -> ' if args else '') + E(e, 1) + ']')
            env.words.append((h, k, 0))
        else:
            e = env.copy()
            if rnd.random() < 0.35: e.words += around
            text, word = recursive(e, level, pair=rnd.random() < 0.15)
            out.append(text); env.words.append(word)
    return ''.join(x + ' ; ' for x in out)

for _ in range(int(sys.argv[1])):
    ctr[0] = 0
    text, word = recursive(Env(), 0)
    print(text + ' ; ' + call(Env(), word, 3))
