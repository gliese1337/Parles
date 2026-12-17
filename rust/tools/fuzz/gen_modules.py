"""Writes programs with modules: `#mod`, `#export` and `#import` in all their forms, nested, with
words of one name in several modules, values, declared types and declared words, and a `main`
that uses what is in scope where it stands, by plain names and by `module::name`.  Names are
taken from a small set, so that many of them are in scope, hidden, exported twice or brought in
by two imports; about half of the programs are rejected, which is as much the point as the ones
that are not.  None imports a file.

    python3 gen_modules.py COUNT SEED > programs.txt

One program per line, for `selfdiff.py` and `run_programs.py`; repeatable from the seed."""
import random, sys

WORDS = ['f', 'g', 'show']
VALUES = ['v', 'w']
MODS = ['a', 'b', 'c']
TYPES = ['t', 'u']

class Scope:
    """What a generated module is known to export, for writing uses that are likely to mean
    something: words (with what they take), values, types with their constructors, modules."""
    def __init__(self):
        self.words, self.values, self.ctors, self.mods = [], [], [], {}

def pick(rnd, xs):
    return rnd.choice(xs) if xs else None

def use(rnd, scope, prefix=''):
    """An expression that leaves a number, from what is in scope."""
    r = rnd.random()
    if r < 0.12 or not (scope.words or scope.values or scope.ctors or scope.mods):
        return str(rnd.randrange(10))
    if r < 0.30 and scope.mods:
        name = pick(rnd, sorted(scope.mods))
        return use(rnd, scope.mods[name], prefix + name + '::')
    if r < 0.55 and scope.values:
        return prefix + pick(rnd, scope.values)
    if r < 0.65 and scope.ctors:
        ctor, field = pick(rnd, scope.ctors)
        return '(%s%s %d).%s%s' % (prefix, ctor, rnd.randrange(10), prefix, field)
    if scope.words:
        name, takes = pick(rnd, scope.words)
        arg = {'num': str(rnd.randrange(10)), 'str': '"s"', 'none': ''}[takes]
        if rnd.random() < 0.1: arg = '"s"' if takes == 'num' else '1'
        return ('%s%s %s' % (prefix, name, arg)).strip()
    return str(rnd.randrange(10))

def body(rnd, scope):
    """The quote of a word, and what the word takes."""
    takes = rnd.choice(['num', 'num', 'str', 'none'])
    inner = use(rnd, scope) if rnd.random() < 0.6 else str(rnd.randrange(10))
    if takes == 'num': return '[n : num -> + n %s]' % inner, takes
    if takes == 'str': return '[s : str -> + length s %s]' % inner, takes
    return '[%s]' % inner, takes

def statements(rnd, scope, depth, count):
    """Statements of a module, with the scope after them and what the module exports."""
    out, exported = [], Scope()
    declared = None
    for _ in range(count):
        x = rnd.random() < 0.6
        ex = '#export ' if x else ''
        r = rnd.random()
        if r < 0.25:
            name = rnd.choice(WORDS)
            quote, takes = body(rnd, scope)
            out.append('%s\\%s %s' % (ex, name, quote))
            scope.words.append((name, takes))
            if x: exported.words.append((name, takes))
        elif r < 0.37:
            name = rnd.choice(VALUES)
            out.append('%s\\%s %s' % (ex, name, use(rnd, scope)))
            scope.values.append(name)
            scope.words = [w for w in scope.words if w[0] != name]
            if x: exported.values.append(name)
        elif r < 0.45:
            name = rnd.choice(TYPES)
            ctor, field = 'mk' + name, 'n' + name
            if rnd.random() < 0.3: ctor = 'mk'
            out.append('%s#type %s {%s %s : num}' % (ex, name, ctor, field))
            scope.ctors.append((ctor, field))
            if x: exported.ctors.append((ctor, field))
        elif r < 0.50 and declared is None:
            declared = rnd.choice(WORDS)
            out.append('#type %s : (A num -> A num)' % declared)
            out.append('%s\\%s [n -> + n %s]' % (ex, declared, use(rnd, scope)))
            scope.words.append((declared, 'num'))
            if x: exported.words.append((declared, 'num'))
        elif r < 0.68 and depth < 3:
            name = rnd.choice(MODS)
            inner = Scope()
            inner.words, inner.values, inner.ctors, inner.mods = list(scope.words), list(scope.values), list(scope.ctors), dict(scope.mods)
            stmts, ex_inner = statements(rnd, inner, depth + 1, rnd.randrange(1, 5))
            out.append('%s#mod %s { %s }' % (ex, name, ' ; '.join(stmts)))
            scope.mods[name] = ex_inner
            if x: exported.mods[name] = ex_inner
        elif r < 0.88 and scope.mods:
            name = pick(rnd, sorted(scope.mods))
            target, path = scope.mods[name], name
            if rnd.random() < 0.3 and target.mods:
                inner = pick(rnd, sorted(target.mods))
                target, path = target.mods[inner], path + '::' + inner
            names = [w[0] for w in target.words] + target.values + [c[0] for c in target.ctors] + sorted(target.mods)
            only = ''
            if rnd.random() < 0.3 and names:
                chosen = sorted(set(rnd.sample(names, rnd.randrange(1, min(3, len(names)) + 1))))
                if rnd.random() < 0.1: chosen.append('zz')
                only = ' { %s }' % ' '.join(chosen)
                picked = Scope()
                picked.words = [w for w in target.words if w[0] in chosen]
                picked.values = [v for v in target.values if v in chosen]
                picked.ctors = [c for c in target.ctors if c[0] in chosen]
                picked.mods = {m: s for m, s in target.mods.items() if m in chosen}
                target = picked
            if rnd.random() < 0.35:
                alias = rnd.choice(MODS + ['q'])
                out.append('%s#import %s%s as %s' % (ex, path, only, alias))
                scope.mods[alias] = target
                if x: exported.mods[alias] = target
            else:
                out.append('%s#import %s%s' % (ex, path, only))
                for dest in [scope] + ([exported] if x else []):
                    dest.words += target.words; dest.values += target.values
                    dest.ctors += target.ctors; dest.mods.update(target.mods)
        elif r < 0.95:
            names = [w[0] for w in scope.words] + scope.values + sorted(scope.mods)
            if names:
                chosen = sorted(set(rnd.sample(names, rnd.randrange(1, min(3, len(names)) + 1))))
                out.append('#export ' + ' '.join(chosen))
                exported.words += [w for w in scope.words if w[0] in chosen]
                exported.values += [v for v in scope.values if v in chosen]
                exported.mods.update({m: s for m, s in scope.mods.items() if m in chosen})
        else:
            out.append(rnd.choice(['#import zz', '#export', '#mod', '\\a::b 1', 'f 1', '#import a as', '#mod a { \\x 1', '}']))
    return out, exported

def program(rnd):
    scope = Scope()
    stmts, _ = statements(rnd, scope, 0, rnd.randrange(2, 8))
    uses = ' ; '.join('print "%%d" %s' % use(rnd, scope) for _ in range(rnd.randrange(1, 5)))
    stmts.append('\\main [argv argc -> %s ; 0]' % uses)
    return ' ; '.join(stmts)

def main(argv):
    if len(argv) != 2: sys.exit(__doc__)
    rnd = random.Random(int(argv[1]))
    for _ in range(int(argv[0])):
        print(program(rnd))

main(sys.argv[1:])
