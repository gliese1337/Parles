#!/usr/bin/env python3
"""Programs with declared types (#type, #struct, #match, fields), one per line, for sound.py.

    python3 gen_data.py COUNT SEED [typed|fields]

typed    programs built by type over a fixed set of declarations, so that most compile and
         run; every other one has a few words changed.  About half compile.
fields   changed and spliced copies of small programs about fields that several types have,
         recursion and words defined inside words (the part of the type checker that puts
         off deciding which type a field belongs to).  About a sixth compile.
"""
import random, re, sys

if len(sys.argv) < 3: sys.exit(__doc__)
N, SEED = int(sys.argv[1]), int(sys.argv[2])
MODE = sys.argv[3] if len(sys.argv) > 3 else 'typed'
R = random.Random(SEED)


def typed():
    DECLS = ("#type point {x : num y : num}; #type size {x : num y : num}; #type box {x : str}; "
             "#type shape {circle r : num | rect w : num h : num | empty}; "
             "#type (list 'a) {nil | cons 'a (list 'a)}; #type (opt 'a) {none | some 'a}; "
             "#type (pair 'a 'b) {fst : 'a snd : 'b}; #type fn {run : (forall A . A num -> A num)}; ")
    PRELUDE = ("\\len [#match {nil [0] | cons [h t -> + 1 len t]}]; "
               "\\sum [#match {nil [0] | cons [h t -> + h sum t]}]; "
               "\\map [f l -> #match {nil [nil] | cons [h t -> cons call f h map f t]} l]; "
               "\\orelse [d -> #match {none [d] | some []}]; ")
    BASE = ['num', 'str', 'bool', 'point', 'size', 'box', 'shape']
    def rtype(d=2):
        r = R.random()
        if d > 0 and r < 0.15: return ('list', rtype(d-1))
        if d > 0 and r < 0.25: return ('opt', rtype(d-1))
        if d > 0 and r < 0.32: return ('pair', rtype(d-1), rtype(d-1))
        return R.choice(BASE)
    def show(t):
        return t if isinstance(t, str) else '(' + ' '.join([t[0]] + [show(a) for a in t[1:]]) + ')'
    count = [0]
    def fresh():
        count[0] += 1; return 'v%d' % count[0]
    def gen(t, d, env):
        """an expression of type t that takes nothing from the stack"""
        vs = [v for v, vt in env if vt == t]
        r = R.random()
        if vs and r < 0.25: return R.choice(vs)
        if d <= 0: return leaf(t, env)
        if r < 0.33:  # bind a value
            t2 = rtype(1); v = fresh()
            return '{%s -> %s} %s' % (v + (' : ' + show(t2) if R.random() < 0.5 else ''), gen(t, d-1, env + [(v, t2)]), paren(gen(t2, d-1, env)))
        if r < 0.40:
            return 'if %s [%s] [%s]' % (gen('bool', d-1, env), gen(t, d-1, env), gen(t, d-1, env))
        if r < 0.50:  # match on a shape
            return '#match {circle [r -> %s] | rect [%s] | empty [%s]} %s' % (
                gen(t, d-1, env + [('r', 'num')]),
                ('w h -> ' + gen(t, d-1, env + [('w', 'num'), ('h', 'num')])) if R.random() < 0.7 else gen(t, d-1, env) + ' drop drop',
                gen(t, d-1, env), paren(gen('shape', d-1, env)))
        if r < 0.57:  # match with #else
            v = fresh()
            return '#match {circle [%s drop] | #else [%s -> %s]} %s' % (gen(t, d-1, env), v, gen(t, d-1, env + [(v, 'shape')]), paren(gen('shape', d-1, env)))
        if r < 0.64:  # match on a list
            et = rtype(1); h, tl = fresh(), fresh()
            return '#match {nil [%s] | cons [%s %s -> %s]} %s' % (gen(t, d-1, env), h, tl, gen(t, d-1, env + [(h, et), (tl, ('list', et))]), paren(gen(('list', et), d-1, env)))
        if r < 0.70:  # match on an option, the field left on the stack
            return '#match {none [%s] | some []} %s' % (gen(t, d-1, env), paren(gen(('opt', t), d-1, env)))
        if r < 0.76:  # a field of a pair
            t2 = rtype(1)
            return ('fst %s' % paren(gen(('pair', t, t2), d-1, env))) if R.random() < 0.5 else ('snd %s' % paren(gen(('pair', t2, t), d-1, env)))
        if r < 0.80:  # a function
            v = fresh(); t2 = rtype(1)
            return 'call [%s -> %s] %s' % (v + (' : ' + show(t2) if R.random() < 0.3 else ''), gen(t, d-1, env + [(v, t2)]), paren(gen(t2, d-1, env)))
        return node(t, d, env)
    def paren(e):
        return '(' + e + ')'
    def leaf(t, env):
        if t == 'num': return str(R.randint(0, 9))
        if t == 'str': return R.choice(['"a"', '"b"', '"%d" 3'])
        if t == 'bool': return R.choice(['#t', '#f'])
        if t == 'point': return 'point %d %d' % (R.randint(0, 9), R.randint(0, 9))
        if t == 'size': return 'size 1 2'
        if t == 'box': return 'box "s"'
        if t == 'shape': return R.choice(['empty', 'circle 2', 'rect 3 4'])
        if t[0] == 'list': return 'nil'
        if t[0] == 'opt': return 'none'
        if t[0] == 'pair': return 'pair %s %s' % (paren(leaf(t[1], env)), paren(leaf(t[2], env)))
    def node(t, d, env):
        g = lambda u: paren(gen(u, d-1, env))
        r = R.random()
        if t == 'num':
            c = R.randint(0, 9)
            if c == 0: return '+ %s %s' % (g('num'), g('num'))
            if c == 1: return '* %s %s' % (g('num'), g('num'))
            if c == 2: return '%s %s' % (R.choice(['x', 'y']), g(R.choice(['point', 'size'])))
            if c == 3: return 'r {s : shape -> #match {circle [r -> s] | #else []} s} %s' % g('shape') if False else 'len %s' % g(('list', rtype(1)))
            if c == 4: return 'sum %s' % g(('list', 'num'))
            if c == 5: return '%s.%s' % (gen(R.choice(['point', 'size']), d-1, env), R.choice(['x', 'y']))
            if c == 6: return 'call run %s %s' % (g('fn') if False else '(fn [+ %d])' % R.randint(0, 5), g('num'))
            if c == 7: return 'orelse %s %s' % (g('num'), g(('opt', 'num')))
            return leaf(t, env)
        if t == 'str':
            if r < 0.3: return 'x %s' % g('box')
            if r < 0.5: return '"%%d-%%s" %s %s' % (g('num'), g('str'))
            return leaf(t, env)
        if t == 'bool':
            if r < 0.4: return '< %s %s' % (g('num'), g('num'))
            if r < 0.6: return 'not %s' % g('bool')
            return leaf(t, env)
        if t == 'point':
            if r < 0.4: return 'point %s %s' % (g('num'), g('num'))
            if r < 0.8:
                fs = [('x', g('num')), ('y', g('num'))]; R.shuffle(fs)
                return '#struct point {%s}' % ' '.join('%s : %s' % (n, v[1:-1]) for n, v in fs)
            return leaf(t, env)
        if t == 'size':
            if r < 0.5: return 'size %s %s' % (g('num'), g('num'))
            fs = [('x', g('num')), ('y', g('num'))]; R.shuffle(fs)
            return '#struct size {%s}' % ' '.join('%s : %s' % (n, v) for n, v in fs)
        if t == 'box':
            return 'box %s' % g('str') if r < 0.5 else '#struct box {x : %s}' % g('str')
        if t == 'shape':
            if r < 0.3: return 'circle %s' % g('num')
            if r < 0.6: return 'rect %s %s' % (g('num'), g('num'))
            if r < 0.8: return '#struct rect {h : %s w : %s}' % (g('num'), g('num'))
            return 'empty'
        if t[0] == 'list':
            if r < 0.6: return 'cons %s %s' % (g(t[1]), g(t))
            if r < 0.75 and t[1] == 'num': return 'map [+ 1] %s' % g(t)
            if r < 0.85:
                u = rtype(1); v = fresh()
                return 'map [%s -> %s] %s' % (v, gen(t[1], d-1, env + [(v, u)]), g(('list', u)))
            return 'nil'
        if t[0] == 'opt':
            return 'some %s' % g(t[1]) if r < 0.7 else 'none'
        if t[0] == 'pair':
            if r < 0.5: return 'pair %s %s' % (g(t[1]), g(t[2]))
            return '#struct pair {snd : %s fst : %s}' % (g(t[2]), g(t[1]))
    def word(i, env):
        """a definition: name, argument types, result type, text"""
        n = R.randint(0, 2); args = [(fresh(), rtype(1)) for _ in range(n)]; res = rtype(1)
        body = gen(res, 3, env + args)
        ann = R.random() < 0.3
        text = '\\w%d [%s%s]' % (i, ''.join('%s%s ' % (a, ' : ' + show(t) if ann else '') for a, t in args) + ('-> ' if args else ''), body)
        return text
    def program():
        count[0] = 0
        parts = [DECLS, PRELUDE]
        for i in range(R.randint(0, 2)):
            parts.append(word(i, []) + '; ')
        for _ in range(R.randint(1, 2)):
            parts.append(gen(rtype(2), R.randint(1, 4), []) + '; ')
        return ''.join(parts).rstrip('; ')
    WORDS = ['x', 'y', 'r', 'fst', 'snd', 'point', 'size', 'cons', 'nil', 'some', 'none', '1', '"s"', 'drop', 'dup', 'swap', 'call', 'run', 'box', 'empty', 'len', 'map', 'sum', 'orelse', 'circle', 'rect', 'w', 'h', 'pair', 'fn', '#t', 'num', 'str', 'shape']
    def mutate(src):
        """changes a few words of the code after the declarations; brackets stay matched"""
        head = len(DECLS + PRELUDE)
        toks = re.findall(r'"[^"]*"|[\[\](){}|;:.\\]|->|[^\s\[\](){}|;:.\\"]+|\s+', src[head:])
        words = [i for i, t in enumerate(toks) if not re.match(r'\s|[\[\](){}|;:.\\]$|->$|#match$|#struct$|#else$', t)]
        if not words: return src
        for _ in range(R.randint(1, 3)):
            i = R.choice(words); j = R.choice(words); k = R.random()
            if k < 0.35: toks[i] = toks[j]
            elif k < 0.5: toks[i] = ''
            elif k < 0.7: toks[i], toks[j] = toks[j], toks[i]
            else: toks[i] = R.choice(WORDS)
        return src[:head] + ''.join(toks)
    for n in range(N):
        p = program()
        print(mutate(p) if n % 2 else p)


def fields():
    DECLS = ("#type point {x : num y : num}; #type size {x : num y : num}; #type box {x : str}; "
             "#type tag {x : str y : num}; #type (cell 'a) {x : 'a}; #type (opt 'a) {none | some 'a}; "
             "#type (list 'a) {nil | cons 'a (list 'a)}; #type sh {ci x : num | sq x : num side : num}; ")
    SEEDS = r'''
    \f [p -> x p]; f point 1 2
    \f [p -> x p]; f point 1 2; f size 3 4
    \f [p -> x p]; f box "s"
    \f [p : point -> x p]; f point 1 2
    \f [p : size -> + x p y p]; f size 1 2
    \f [p q -> + x p y q]; f point 1 2 size 3 4
    \f [p q -> + x p y q]; f point 1 2 tag "a" 4
    \f [p -> + 1 x p]; f box "s"
    \f [p -> + 1 x p]; f cell 5
    \f [p -> x x p]; f cell point 1 2
    \f [p -> x x p]; f cell cell 3
    \f [n p -> if = n 0 [x p] [f - n 1 p]]; f 3 point 7 8
    \f [n p -> if = n 0 [x p] [f - n 1 p]]; f 3 box "b"
    \f [n p -> if = n 0 [y p] [g - n 1 p]]; \g [n p -> if = n 0 [x p] [f - n 1 p]]; f 2 point 1 2
    \ap [g v -> call g v]; ap [x] point 1 2
    \ap [g v -> call g v]; ap [x] box "s"; ap [y] size 1 2
    \ap [g : (A point -> A num) v -> g v]; ap [x] point 1 2
    \tw [g : (forall A 'q . A (cell 'q) -> A 'q) -> g cell 1 g cell "s"]; tw [x]
    \tw [g : (forall A . A point -> A num) -> g point 1 2]; tw [p -> x p]
    \outer [n -> \inner [p -> + n x p]; inner point 1 2]; outer 5
    \outer [n q -> \inner [p -> + x q x p]; inner point 1 2]; outer 5 size 1 2
    \outer [n -> if = n 0 [0] [\inner [p -> x p]; + inner point 1 2 outer - n 1]]; outer 3
    \outer [n -> if = n 0 [0] [\inner [m p -> if = m 0 [x p] [inner - m 1 p]]; + inner 2 size 4 5 outer - n 1]]; outer 3
    [p -> x p]; \h; call h point 1 2
    [p -> x p]; \h; call h point 1 2; call h size 1 2
    {h -> call h box "s"} [p -> x p]
    {p -> x p} point 1 2; {p -> x p} box "s"
    x point 1 2; x box "s"; x cell #t; y tag "s" 1
    \f [o -> #match {none [0] | some [v -> x v]} o]; f some point 1 2
    \f [o -> #match {none [0] | some [v -> x v]} o]; f some box "s"
    \f [#match {none [0] | some [x]}]; f some size 5 6
    \f [#match {ci [] | sq [a b -> a]}]; f ci 1; x sq 2 3; side sq 2 3
    \f [l -> #match {nil [0] | cons [h t -> + x h f t]} l]; f cons point 1 2 cons point 3 4 nil
    \f [l -> #match {nil [0] | cons [h t -> + x h f t]} l]; f cons point 1 2 cons size 3 4 nil
    \f [l -> #match {nil [nil] | cons [h t -> cons x h f t]} l]; f cons box "a" nil
    \get [x]; get point 1 2
    \get [x]; get point 1 2; get box "s"
    \get : (A point -> A num) [x]; get point 1 2
    \get : (A 'p -> A num) [x]; get point 1 2
    \mk [v -> #struct point {y : x v x : y v}]; mk size 1 2
    \mk [v -> #struct cell {x : x v}]; x mk box "q"
    \sw [p -> #struct tag {y : x p x : "s"}]; \p sw point 1 2; + y p x point 3 4
    '''.split('\n')
    SEEDS = [seed.strip() for seed in SEEDS if seed.strip()]
    TOK = r'"[^"]*"|[\[\](){}|;:.\\]|->|[^\s\[\](){}|;:.\\"]+'
    VOCAB = ['x', 'y', 'side', 'point', 'size', 'box', 'tag', 'cell', 'some', 'none', 'cons', 'nil', 'ci', 'sq', 'p', 'q', 'v', 'h', 'n', 'f', 'g', '1', '"s"', '+', 'call', 'drop', 'dup', 'swap', 'num', 'str', 'A', "'q", 'if', '=', '#t']
    def toks(s): return re.findall(TOK, s)
    def is_word(t): return not re.match(r'[\[\](){}|;:.\\]$|->$|#match$|#struct$|#else$', t)
    def mutate(src):
        ts = toks(src)
        words = [i for i, t in enumerate(ts) if is_word(t)]
        for _ in range(R.randint(1, 3)):
            i = R.choice(words); k = R.random()
            if k < 0.3: ts[i] = ts[R.choice(words)]
            elif k < 0.45: ts[i] = ''
            elif k < 0.6:
                j = R.choice(words); ts[i], ts[j] = ts[j], ts[i]
            elif k < 0.8: ts[i] = R.choice(VOCAB)
            else:
                other = [t for t in toks(R.choice(SEEDS)) if is_word(t)]
                ts[i] = R.choice(other)
        return ' '.join(t for t in ts if t)
    def statements(s):
        return s.split('; ')
    for n in range(N):
        k = R.random()
        if k < 0.1: p = R.choice(SEEDS)
        elif k < 0.6: p = mutate(R.choice(SEEDS))
        else:
            # the definitions of one, the uses of another
            a, b = statements(R.choice(SEEDS)), statements(R.choice(SEEDS))
            p = '; '.join(a[:R.randint(1, len(a))] + b[R.randint(0, len(b) - 1):])
            if R.random() < 0.5: p = mutate(p)
        print(DECLS + p)


{'typed': typed, 'fields': fields}[MODE]()
