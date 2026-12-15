"""Writes token mutations and splices of small hand-written programs about one part of the type
checker.  Most of the results are errors; the point is the odd ones that are not, and the error
messages.  This is the generator that found the mistakes the others missed.

    python3 gen_mutate.py COUNT SEED [GROUP... | --seeds FILE] > programs.txt

GROUP names one of the sets of seed programs below (default: all of them); --seeds FILE takes the
seed programs from FILE, one per line.  When working on a part of the checker, write a dozen
programs about it, with the variations that matter, and mutate those.  One program per line;
pipe through `sort -u` to drop repeats."""
import random, re, sys

SEEDS = {
    # types declared for code where it is used (`code : type`), and method calls
    'declared': r'''
5 : num ; "s" : str ; + 1 5 : num
\x 1 ; + x : num 2 ; x : any
\f [+ 1] ; f : (A num -> A num) 2
\five [5] ; + five : num 1
dup : (A num -> A num num) 1 ; dup : (A 'x -> A 'x 'x) "s"
[+ 1] : (A num -> A num) ; \h ; call h 2
[x -> x] : (forall A 'x . A 'x -> A 'x) ; \h ; call h 2
(+ 1 2) : num ; {* 2 3} : num
{+ 1} : (A num -> A num) 2
\inc [+ 1] ; + 5.inc 10.inc ; 5.inc.inc : num
\x 4 ; * x.dup ; #t.not.not : bool
"%d" : (A num -> A str) 5 ; "s".print
print "%s is %d" : (A str num -> A str) "x" 1 ; "100%%" : str ; "%d" : str
\twice [f : (A -> A) -> f f] ; twice [+ 1] : (A num -> A num) 5
[x : num -> x : num] 3 ; \g ; call g 1
\k [x -> [x] : (A -> A num)] ; call k 5
if < 1 2 [1] : (A -> A num) [2] ; (if #t ["a"] ["b"]) : str
''',
    # recursion, captured variables, values taken from the stack, groups of words, declared
    # types with `any`, polymorphic arguments
    'recursion': r'''
[ \v ; \f [a -> [[ \w v ; \g [\h []] w ] f ]] ; f 1 ]
\v 5 ; \f [a -> if < a 1 [[v]] [f - a 1]] ; call f 3
\ev [n -> if < n 1 [1] [od - n 1]] ; \od [n -> if < n 1 [0] [ev - n 1]] ; ev 4
\id [x -> x] ; id 1 id "s"
[x -> \loop [i acc -> if = i x [acc] [loop + i 1 + acc i]] ; loop 0 0]
\mk [a -> [b -> + a b]] ; \add2 mk 2 ; call add2 5
\f : (A any -> A any) [x -> x] ; f 1
\twice [f : (forall A . A num -> A num) -> f f] ; twice [+ 1] 5
\ap [f : (A num -> A num) x -> f x] ; ap [* 2] 4
\f [x -> \g [y -> if < y 1 [x] [g - y 1]] ; g x] ; f 3
\f [n -> if < n 1 [[n]] [f - n 1]] ; \g [call f 2] ; g
{ a -> \v a ; \f [b -> if < b 1 [v] [f - b 1]] ; f a } 3
\v ; \f [x -> if x [v] [f #t]] ; f #f
\f [x -> [y -> if < y 1 [x] [call f x - y 1]]] ; call f 1 2
\len [n acc -> if < n 1 [acc] [len - n 1 + acc 1]] ; \tw [g : (A -> A num) -> + g g] ; tw [len 3 0]
\p [a -> \q [b -> \r [c -> if < c 1 [+ a b] [r - c 1]] ; r b] ; q a] ; p 2
\k [x -> [y -> x]] ; \s [f -> [g -> [x -> call call f x call g x]]] ; call call call s k k 7
\f [x : 't -> \g [y : 't -> y] ; g x] ; f 1 f "s"
\f : (A any any -> A any) [x y -> if < 1 2 [x] [f y x]] ; f 1 2
\g : (forall A . A any -> A any any) [dup] ; \h [x -> g x] ; h 1 h "s"
\w [f : (forall A 't . A 't -> A 't) -> f 1 f "s"] ; w [x -> x]
\p : (A (A any -> A any) any -> A any) [f x -> f x] ; p [+ 1] 2
\r : (A num -> A any) [n -> if < n 1 [0] [r - n 1]] ; \s [r 3] ; + s 1
[k -> \a : (A any -> A) [drop] ; \b [x -> a x a k b x] ; b]
''',
    # words defined inside recursive words: which types can be kept from one pass to the next
    'nested': r'''
\f [n -> \g [m -> if < m 1 [0] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \g [m -> if < m 1 [n] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \i [x -> x]; drop i "s"; if < n 1 [i 7] [f - n 1]]; f 2
\f [n -> \ap [g : (A num -> A num) x -> g x]; if < n 1 [ap [+ 1] 1] [f - n 1]]; f 2
\f [n -> \h [\v 5; \w [+ v]; w 1]; if < n 1 [h] [f - n 1]]; f 3
\f [n -> \ev [k -> if < k 1 [1] [od - k 1]]; \od [k -> if < k 1 [0] [ev - k 1]]; if < n 1 [ev 4] [f - n 1]]; f 2
\f [n -> \g [m -> \h [k -> if < k 1 [m] [h - k 1]]; if < m 1 [h 2] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \g [m -> if < m 1 ["s"] [g - m 1]]; if < n 1 [g 3] [+ 1 f - n 1]]; f 2
\f [n -> \g [m -> \h [k -> \j [q -> if < q 1 [0] [j - q 1]]; if < k 1 [j 1] [h - k 1]]; if < m 1 [h 2] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\v 4; \f [n -> \g [m -> if < m 1 [v] [g - m 1]]; \i [x -> x]; if < n 1 [i g 3] [f - n 1]]; f 2
\f [n a -> \g [m -> if < m 1 [[a]] [g - m 1]]; \k [x -> [y -> x]]; if < n 1 [call call k 1 2] [f - n 1 a]]; f 2 5
\f : (A num -> A any) [n -> \g [m -> if < m 1 [0] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \tw [g : (forall A . A num -> A num) -> g g]; \s [m -> if < m 1 [0] [s - m 1]]; if < n 1 [tw [+ 1] s 2] [f - n 1]]; f 2
\f [n -> \g [m -> if < m 1 [f 0] [g - m 1]]; if < n 1 [0] [g n]]; f 2
\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; \f [n g -> \h [m -> if < m 1 [ap g] [h - m 1]]; if < n 1 [h 1] [f - n 1 g]]; f 1 [+ 1]
''',
}

def main(argv):
    if len(argv) < 2: sys.exit(__doc__)
    count, rnd, rest = int(argv[0]), random.Random(int(argv[1])), argv[2:]
    if rest[:1] == ['--seeds']:
        seeds = [line.strip() for line in open(rest[1]) if line.strip()]
    else:
        for group in rest:
            if group not in SEEDS: sys.exit('no group %s; the groups are %s' % (group, ', '.join(SEEDS)))
        seeds = [line for group in rest or SEEDS for line in SEEDS[group].strip().split('\n')]
    token = re.compile(r'"[^"]*"|#;|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+')
    corpus = [token.findall(s) for s in seeds]
    vocab = sorted({t for c in corpus for t in c}) + ['[', ']', ';', '\\', '->', 'call', 'if', 'dup', 'drop', 'swap', '1', '#t']
    for _ in range(count):
        t = list(rnd.choice(corpus))
        r = rnd.random()
        if r < 0.25:                         # one program after another
            t = t + [';'] + list(rnd.choice(corpus))
        elif r < 0.40:                       # one program inside a quote in another
            u = list(rnd.choice(corpus)); i = rnd.randrange(len(u) + 1)
            t = u[:i] + ['call', '['] + t + [']'] + u[i:]
        elif r < 0.50:
            t = ['['] + t + [']']
        for _ in range(rnd.choice([0, 1, 1, 2, 2, 3])):
            op = rnd.choice(['del', 'dup', 'swap', 'rep', 'ins']); i = rnd.randrange(len(t))
            if op == 'del' and len(t) > 1: del t[i]
            elif op == 'dup': t.insert(i, t[i])
            elif op == 'swap': j = rnd.randrange(len(t)); t[i], t[j] = t[j], t[i]
            elif op == 'rep': t[i] = rnd.choice(vocab)
            else: t.insert(i, rnd.choice(vocab))
        print(' '.join(t))

main(sys.argv[1:])
