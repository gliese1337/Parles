"""Writes token mutations and splices of small hand-written programs about one part of the type
checker.  Most of the results are errors; the point is the odd ones that are not, and the error
messages.  This is the generator that found the mistakes the others missed.

    python3 gen_mutate.py COUNT SEED [GROUP... | --seeds FILE] > programs.txt

GROUP names one of the sets of seed programs below (default: all of them but `structure` and
`init`); --seeds FILE takes the seed programs from FILE, one per line.  The seeds of `structure`
and of `init` are programs, with a `main`, and so are what is made of them; all the others are
fragments, for `parlesc --fragment`.  The compiler runs the statements of a program that are
outside all brackets, and a mutation can make one that never ends: give the compiler a time
limit, as `rundiff.py`, `selfdiff.py` and `run_programs.py` do.  When working on a part of the
checker, write a dozen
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
print "%s is %d" : (A num str -> A str) "x" 1 ; "100%%" : str ; "%d" : str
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
\p : (A any (A any -> A any) -> A any) [f x -> f x] ; p [+ 1] 2
\r : (A num -> A any) [n -> if < n 1 [0] [r - n 1]] ; \s [r 3] ; + s 1
[k -> \a : (A any -> A) [drop] ; \b [x -> a x a k b x] ; b]
''',
    # recursive words without a declared type whose guessed types grow from pass to pass: words
    # applied to their own results, to each other's, inside other recursive words, through
    # quotes and arguments.  None has a type that can be inferred; the point is that the
    # compiler says so, and soon.  (Give an old compiler a memory limit: it has none of its
    # own for these.)
    'growing': r'''
\f [c -> if c [f f]] ; 1
\f [c -> if c [f f f]] ; 1
[x -> \loop [i acc -> if = i x [loop loop + i 1 + acc i]] ; loop 0 0]
\f [c -> if c [g g]] ; \g [c -> if c [f f]] ; 1
\f [c -> if c [g f]] ; \g [c -> if c [g g f]] ; \h [f g] ; 1
\h [n -> \f [c -> if c [f f f f]] ; if < n 1 [0] [h - n 1]] ; h 3
\h [n -> \f [c -> if = c n [f f]] ; if < n 1 [0] [h - n 1]] ; h 3
\f [c -> \g [d -> if d [f g g]] ; if c [g f]] ; 1
\f [c k -> if c [f f k]] ; 1
\f [c -> if c [[f f]] [[f]]] ; 1
\f [c -> if c [call [f f]]] ; f #t
\f [c -> if c [f dup f]] ; 1
\f [c q -> if c [f f q q]] ; f #t [1]
\f [c -> \v [f f] ; if c [call v]] ; 1
\f [n -> if < n 1 [f f + n 1] [f f f n]] ; 1
\f [a b -> if = a b [f f a b] [f b a f]] ; 1
\f [c -> if c [= f f]] ; 1
\tw [g : (A -> A) -> g g] ; \f [c -> if c [tw [f f]]] ; 1
\f : (A bool -> A) [c -> if c [f f]] ; 1
\f [c -> if c [f f] [f]] ; \g [c -> if c [f g g]] ; g #t
#type (lst 'a) {nil | cons 'a (lst 'a)}; \f [c l -> if c [f f cons l nil]] ; 1
''',
    # literals: tuples `#( )`, vectors `#[ ]` and maps `#{ }`.  How many values the contents
    # leave, what they may take, the types of the items, literals in words that are polymorphic
    # or recursive, and the types `(tuple ...)`, `(vec 'a)` and `(map 'k 'v)` written out
    'literals': r'''
#(1 "a") ; #[1 2 3] ; #{"a" 1 "b" 2}
#() ; #[] ; #{}
\v #[1 2] ; = v #[1 2] ; = #(v "s") #(v "t")
\pair [a b -> #(a b)] ; pair 1 "s" ; pair "s" 1
\single [x -> #[x]] ; single 1 ; single "s"
\e [#[]] ; = e #[1] ; = e #["s"]
#[[+ 1] [* 2]] ; #[[dup] [x -> x x]]
#{#(1 2) "a" #(3 4) "b"} ; #[#{} #{1 2}]
#(+ 1 2 * 3 4) ; #[1 ; 2 ; 3] ; #[1 2 | +]
#{\k "key" ; k 1 "%s2" k 2}
\f [n -> if < n 1 [#[]] [f - n 1]] ; f 3
\f [n acc -> if < n 1 [acc] [f - n 1 #(n acc)]] ; 1
\dbl [x -> x x] ; #[dbl 1 dbl 2] ; #(dbl "s")
\f [g : (A -> A num num) -> #(g)] ; f [1 2]
[g -> #(call g)] ; [g : (A -> A num) -> #[call g 1]]
#[1 2 3] : (vec num) ; #(1 "a") : (tuple num str) ; #{} : (map str num)
\m : (map num (vec str)) #{1 #["a"]} ; \t : tuple #() ; m t
[x : (vec 'a) -> #[x x]] ; [x : (tuple num 'a) y : (tuple num 'a) -> = x y]
\w [v : (vec num) -> #(v v)] ; w #[1] ; w #[]
#type p {x : num y : num}; #[p 1 2 p 3 4] ; #{p 1 2 "a"} ; #struct p {x : 1 y : 2} ; \q ; #(q.x q.y)
#type (opt 'a) {none | some 'a}; #[none some 1] ; #match {none [#[]] | some [v -> #[v]]} some 2
#type box {b (vec num)}; b #[1 2] ; #match {b [v -> #(v)]} b #[]
#(1 2) | drop ; dup #[1] ; swap #() #{}
if #t [#[1]] [#[]] ; if #f [#(1)] [#(2)]
#(#(#())) ; #[#[#[1]]] ; #{#{} #{}}
#("%d" 5) ; #["%s-%s" "a" "b" "c"]
#(5 {a -> a}) ; 7 #(drop) ; #[+] 1 2
\x 5 ; #(x ; \x "s" ; x) ; x
\f [#(1 2)] ; \g [#(f f)] ; g
= #{1 "a" 2 "b"} #{2 "b" 1 "a"} ; = #[1 2] #[2 1]
#; #[1 2] 3 ; #(1 #; 2 3) ; #[#; (x)]
#[1 2 3].dup ; (#(1)) : (tuple num)
\f [n -> \g [m -> if < m 1 [#[n]] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n v -> \g [m -> \h [k -> if < k 1 [#(v m)] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 v]]; f 2 #[1]
\f [c -> if c [#[f #f]] [#[]]] ; 1
\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; #[ap [+ 1] ap [* 2]] ; #([+ 1]) ; \t ; t
#{[1] 1 [2] 2} ; #{#t "yes" #f "no"} ; #{"k" #[1] "j" #[]}
\mk [k v -> #{k v}] ; mk 1 "a" ; mk "a" 1 ; = mk 1 2 #{1 2}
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
    # words inside recursive words that depend on what is around them (arguments and values of
    # the words outside, words beside them, the words outside themselves), nested deeply enough
    # for the inner ones to be met more than once: the types kept for them, and when those are
    # used again
    'apart': r'''
\f [n -> \g [m -> \h [k -> if < k 1 [+ m n] [h - k 1]]; if < m 1 [h 2] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \hp [+ n 1]; \g [m -> if < m 1 [hp] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \hp [n]; \g [m -> \h [k -> if < k 1 [hp] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \g [m -> if < m 1 [f - n 1] [g - m 1]]; if < n 1 [0] [g n]]; f 2
\f [n -> \g [m -> \h [k -> if < k 1 [g - m 1] [h - k 1]]; if < m 1 [f - n 1] [h m]]; if < n 1 [0] [g n]]; f 2
\f [n -> \g [m -> \h [k -> \j [q -> if < q 1 [h - k 1] [j - q 1]]; if < k 1 [g - m 1] [j k]]; if < m 1 [f - n 1] [h m]]; if < n 1 [0] [g n]]; f 2
\f [n -> \v + n 1; \g [m -> \h [k -> if < k 1 [v] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n c -> \g [m -> \h [k -> if < k 1 [1 | call c] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 c]]; f 2 [+ 1]
\f [n c -> \v call c 1; \g [m -> \h [k -> if < k 1 [2 | call c] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [+ v g 3] [f - n 1 c]]; f 2 [+ 1]
\f [n c -> \g [m -> \v call c 1; \h [k -> if < k 1 [1 2 | drop call c] [h - k 1]]; if < m 1 [+ v h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 c]]; f 2 [+ 1]
\f [n a b -> \g [m -> drop if #t [a] [b]; \h [k -> if < k 1 [call a 5 | call b] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 a b]]; f 2 [+ 1] [+ 2]
\f [n a b -> \g [m -> \h [k -> if < k 1 [drop if #t [a] [b] call a 5 | call b] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 a b]]; f 2 [+ 1] [+ 2]
\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; \f [n c -> \g [m -> \h [k -> if < k 1 [drop call c 1 ap c] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 1] [f - n 1 c]]; f 1 [+ 1]
\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; \f [n c -> \g [m -> \h [k -> if < k 1 [ap c drop call c 1] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 1] [f - n 1 c]]; f 1 [+ 1]
\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; \f [n c -> \g [m -> drop call c 1; \h [k -> if < k 1 [ap c] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 1] [f - n 1 c]]; f 1 [+ 1]
\f [n c : (A num -> A num) -> \g [m -> \h [k -> if < k 1 [c k] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 [+ n]]]; f 2 [+ 1]
\f [n -> \g : (A num -> A any) [m -> \h [k -> if < k 1 [n] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \g [m -> \h : (A num -> A any) [k -> if < k 1 [+ m n] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \g [m -> \ev [k -> if < k 1 [n] [od - k 1]]; \od [k -> if < k 1 [m] [ev - k 1]]; if < m 1 [ev 4] [g - m 1]]; if < n 1 [g 2] [f - n 1]]; f 2
\f [n x -> \g [m -> \h [k -> if < k 1 [x] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 x]]; drop f 2 "s" ; f 1 5
\f [n -> \g [m -> \h [k -> if < k 1 [[+ m n]] [h - k 1]]; if < m 1 [call h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\a [w -> \b [x -> \c [y -> \d [z -> if < z 1 [+ w + x y] [d - z 1]]; if < y 1 [d 1] [c - y 1]]; if < x 1 [c 1] [b - x 1]]; if < w 1 [b 1] [a - w 1]]; a 1
\f [n -> \g [m -> \h [k -> if < k 1 [+ m "s"] [h - k 1]]; if < m 1 [h 2] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \g [m -> \h [k -> if < k 1 [+ n 1] [h - k 1]]; print n; if < m 1 [h 2] [g - m 1]]; if < 1 2 [g 3] [f n]]; f "s"
\f [n x -> \g [m -> \h [k -> if < k 1 [x] [h - k 1]]; \i [y -> h 1]; if < m 1 [i 0] [g - m 1]]; if < n 1 [g 1] [f - n 1 x]]; f 2 #t
\f [n c -> \g [m -> \h [k -> if < k 1 [call c c] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 c]]; f 2 [drop 1]
call [ \v ; \f [a -> \g [b -> \h [k -> if < k 1 [v] [h - k 1]]; if < b 1 [h 1] [g - b 1]]; if < a 1 [g 1] [f - a 1]] ; f 1 ] 5
[ \v ; \f [a -> \g [b -> [[ \w v ; \h [\i []] w ] g ]] ; [g f] ] ; f 1 ]
\f [n -> \s [x -> + x n]; \g [m -> \t [y -> s + y m]; \h [k -> if < k 1 [t s 1] [h - k 1]]; if < m 1 [h 2] [g - m 1]]; if < n 1 [g 3] [f - n 1]]; f 2
\f [n -> \g [m -> \h [k -> if < k 1 [n] [h - k 1]]; if < m 1 [+ h 1 h 2] [drop h 1 "s" g - m 1]]; if < n 1 [g 1] [f - n 1]]; f 2
\f [n c -> \g [m -> \h [k -> if < k 1 [dup c] [h - k 1]]; if < m 1 [drop drop h 3 0] [g - m 1]]; if < n 1 [g 1] [f - n 1 c]]; f 2 [+ 1]
\f [n -> \g [m -> \h : (forall A . A num -> A num) [k -> if < k 1 [n] [h - k 1]]; if < m 1 [h 3] [g - m 1]]; if < n 1 [g 1] [f - n 1]]; f 2
\f [n -> \g [m -> \h [k -> if < k 1 [drop f 0 m] [h - k 1]]; if < m 1 [n] [h m]]; if < n 1 [0] [g n]]; f 2
\f [n -> \g [m -> \id [x -> x]; \h [k -> if < k 1 [id n] [id h - k 1]]; drop id "s"; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 1] [f - n 1]]; f 2
\f [n -> \g [m -> \mk [a -> [b -> + a + b n]]; \h [k -> if < k 1 [call mk m 1] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 1] [f - n 1]]; f 2
\f [n -> \g [m c -> \h [k -> if < k 1 [m.c] [h - k 1]]; if < m 1 [h 1] [g - m 1 c]]; if < n 1 [g 1 [+ n]] [f - n 1]]; f 2
\f [n -> \g [m -> \h [k -> if < k 1 [m] [h - k 1]] : (A num -> A num); if < m 1 [h 1] [g - m 1]]; if < n 1 [g 1] [f - n 1]]; f 2
#type p {x : num y : num}; #type q {x : str}; \f [n r -> \g [m -> \h [k -> if < k 1 [x r] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 r]]; f 2 p 1 2
#type p {x : num y : num}; #type q {x : str}; \f [n r -> \g [m -> drop y r; \h [k -> if < k 1 [r.x] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 r]]; f 2 p 1 2
#type (opt 'a) {none | some 'a}; \f [n o -> \g [m -> \h [k -> if < k 1 [#match {none [0] | some [v -> + v m]} o] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [g 3] [f - n 1 o]]; f 2 some 4
\f [n -> \g [m -> if < m 1 [print f - n 1 0] [g - m 1]]; if < n 1 [0] [g n]]; f 2
\f [n -> \g [m -> \h [k -> if < k 1 [1 | f] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [0] [g n]]; f 2
\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; \f [n -> \g [m -> \h [k -> if < k 1 [ap [f]] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [0] [g n]]; f 2
\f [n -> \g [m -> \v f - n 1; \h [k -> if < k 1 [call v] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 [[0]] [g n]]; f 2
\f [n -> \g [m -> \h [k -> if < k 1 [+ 1 f - n 1] [h - k 1]]; if < m 1 [h 1] [g - m 1]]; if < n 1 ["s"] [g n]]; f 2
#type (lst 'a) {nil | cons 'a (lst 'a)}; \f [n l -> \g [m -> \h [k acc -> if < k 1 [acc] [h - k 1 cons m acc]]; if < m 1 [h 2 l] [g - m 1]]; if < n 1 [g 1] [f - n 1 cons n l]]; f 2 nil
''',
    # the words that take tuples, vectors and maps apart (`at`, `get`, `has`, `put`, `size`, `#0`,
    # `#1`, ...): the two whose type depends on the value they are given, in words that are
    # polymorphic or recursive, and under variables, constructors and fields of the same names;
    # and the values of the fields of `#struct`, which may take nothing from outside them
    'collections': r'''
#[10 20 30].at 1 ; at #[1 2] 0 ; #{"a" 1 "b" 2}.get "b" ; #{"a" 1}.has "c"
size #[1 2 3] ; size #{1 2} ; size #(1 "a") ; size #()
#(1 "a" #t).#1 ; #0 #(1 "a") ; #2 #(1 "a" #t)
\first [t -> #0 t] ; first #(1 2) ; first #(3 4)
\n [v -> size v] ; n #[1] ; n #[2 3]
\last [v -> v.at - v.size 1] ; last #[1 2 3] ; last #["a"]
\empty [v : (vec 'a) -> = 0 size v] ; empty #[1] ; empty #["a"]
\swap2 [t -> #(#1 t #0 t)] ; swap2 #(1 "a")
\f [m k -> if m.has k [m.get k] [0]] ; f #{"a" 1} "a" ; f #{1 5} 2
(#[#(1 "a") #(2 "b")].at 1).#1 ; #{1 #[1 2]}.get 1 | size
\v #[1 2 3] ; \sum [i acc -> if = i v.size [acc] [sum + i 1 + acc v.at i]] ; sum 0 0
[t : (tuple num str) -> #1 t] ; \g ; call g #(1 "a")
[t -> #0 t] ; [v -> size v] ; [at] ; [get] ; [has]
\size [9] ; size ; \#0 5 ; #0
#type p {size : num}; size p 4 ; size #[1]
#type p {size : num}; #type q {size : str}; size p 4 ; size q "s" ; size #[1]
#type p {x : num y : num}; #struct p {x : {a -> a} y : 2} 7
#type p {x : num y : num}; #struct p {x : (+ 1 2) y : {3}} ; #struct p {y : #0 #(1 2) x : size #[1]}
#type p {x : num y : num}; \mk [a -> #struct p {x : {b -> b} a y : (a)}] ; mk 1 ; \q ; + q.x q.y
\pick [t -> if < #0 t 1 [#1 t] [#2 t]] ; pick #(0 "a" "b")
#{#(1 2) "p"}.get #(1 2) ; #{#[1] 1}.has #[2] ; #[#[1] #[2 3]].at 1 | size
\f [n t -> if < n 1 [#0 t] [f - n 1 t]] ; f 2 #(1 2)
\f [n v -> if < n 1 [size v] [f - n 1 v]] ; f 2 #[1 2]
\f [n -> \g [m t -> if < m 1 [#1 t] [g - m 1 t]]; if < n 1 [g 1 #(n "s")] [f - n 1]]; f 2
\keys [m : (map str num) -> size m] ; keys #{"a" 1}
#0 #1 #(1 #(2 3)) ; #[#[1]].at 0 | at 0 ; #{1 #{2 3}}.get 1 | get 2
#type (opt 'a) {none | some 'a}; \find [m k -> if m.has k [some m.get k] [none]] ; find #{1 "a"} 1 ; find #{"a" 1} "b"
\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; #[ap [+ 1]].at 0 ; #([+ 1] 2) ; \t ; call #0 t #1 t
\m #{"a" 1} ; \m2 m.put "b" 2 ; m2.get "b" ; m.has "b" ; size m2 ; put #{} 1 "x"
\fill [m i -> if = i 0 [m] [fill (m.put i * i i) - i 1]] ; (fill #{} 10).get 3
\count [w m -> m.put w + 1 if m.has w [m.get w] [0]] ; count "a" count "b" count "a" #{} ; [put]
#type st {tab : (map str num) n : num}; \bump [s k -> st (s.tab.put k s.n) + s.n 1] ; (bump (bump (st #{} 0) "a") "b").tab
''',
    # going through a vector or a map with a cursor (`iter`, `done`, `next`): `iter`, whose type
    # depends on the value it is given, in words that are polymorphic or recursive; cursors as
    # values, compared and as keys; and variables, fields and a type of the same names
    'cursors': r'''
iter #[10 20 30] ; done iter #[] ; done iter #{1 2} ; next iter #[10 20] ; next iter #{"a" 1}
\c iter #[1 2] ; next c ; \k ; \v ; \r ; done r ; next r
\sum [c acc -> if done c [acc] [next c ; \k ; \v ; \r ; sum r + acc v]] ; sum iter #[1 2 3] 0 ; sum iter #{"a" 5} 0
\each [f c -> if done c [] [next c ; \k ; \v ; \r ; call f k v ; each f r]] ; each [k v -> print "%s=%d" k v] iter #{"b" 1 "a" 2}
\fold [f : (A 'v 'k 'acc -> A 'acc) acc c -> if done c [acc] [next c ; \k ; \v ; \r ; fold [f] (f acc k v) r]] ; fold [acc k v -> + acc v] 0 iter #[1 2 3]
\keys [c m -> if done c [m] [next c | {k v r -> keys r m.put k #t}]] ; keys iter #{1 "a"} #{}
\it [v -> iter v] ; it #[1] ; it #[2 3]
\it [v : (vec 'a) -> iter v] ; it #[1] ; it #["a"]
\it [m : (map 'k 'v) -> iter m] ; it #{1 "a"} ; it #{"a" 1}
[v -> iter v] ; [done] ; [next] ; [c -> next c]
[c : (cursor num str) -> done c] ; \g ; call g iter #["a"] ; call g iter #{1 "a"}
\f [c : (cursor 'k 'v) -> done c] ; f iter #[1] ; f iter #{"a" 1}
= iter #[1] iter #[1] ; = iter #[1] iter #[2] ; #{iter #[1] 1}.has iter #[1]
\c : (cursor num str) iter #["a"] ; \d : (cursor num str) iter #{0 "a"} ; = c d ; #[c d]
\iter [9] ; iter ; \next 5 ; next ; \done #t ; done
#type p {next : num}; next p 4 ; done iter #[1]
#type p {iter : num}; #type q {iter : str}; iter p 4 ; iter q "s"
#type cursor {c}; c
iter #(1 2) ; iter 5 ; iter "s" ; next 5 ; done #[1]
next iter #[5 6] | {k v r -> next r} ; next iter #[] ; next iter #{}
\m #{1 "a"} ; \c iter m ; \m2 m.put 0 "z" ; next c ; next iter m2
\f [n c -> if < n 1 [done c] [f - n 1 c]] ; f 2 iter #[1 2]
\f [n v -> if < n 1 [iter v] [f - n 1 v]] ; f 2 #[1 2]
\f [n -> \g [m v -> if < m 1 [iter v] [g - m 1 v]]; if < n 1 [g 1 #[n]] [f - n 1]]; f 2
#type (list 'a) {nil | cons 'a (list 'a)}; \to-list [c -> if done c [nil] [next c ; \k ; \v ; \r ; cons v to-list r]] ; to-list iter #[1 2 3] ; to-list iter #{"a" "b"}
#[iter #[1] iter #[2 3]].at 1 | next ; #(iter #{1 2}).#0 | done ; size #[iter #[]]
#type t {leaf | node (cursor num t)}; \nest [n x -> if = n 0 [x] [nest - n 1 node iter #[x]]] ; = nest 3 leaf nest 3 leaf
\last [c k -> if done c [k] [next c | {k2 v r -> last r k2}]] ; last iter #{3 "c" 1 "a"} 0 ; last iter #["x" "y"] -1
''',
    # stacks that are high for a while, and types that are found bit by bit: values pushed one
    # after another and taken one after another, a word that leaves several, a variable whose
    # type is not known yet used many times with words that take anything
    'stacks': r'''
1 2 3 4 5 6 7 8 ; + + + ; drop drop
\f [1 2 3 4 5 6] ; drop drop f ; + + drop f
\f [1 "a" 2 "b"] ; f ; drop ; \x ; drop ; x
\x 5 ; #[x x x x x x x x]
[x -> #(x x x x x x)] ; \g ; call g 1
#type (opt 'a) {none | some 'a}; [x -> #[some x some x some x some x some x some x]]
#type (opt 'a) {none | some 'a}; \x 5 ; #[#(x 1) #(x 2) #(x 3)] ; #[none none none some 1]
\f [a b c d -> d c b a] ; f 1 2 3 4 ; f "a" "b" "c" "d" ; drop drop drop
dup dup dup dup 1 ; swap swap ; drop drop drop
\g [f : (A -> A num num num) -> drop drop f f] ; g [1 2 3]
\f [n -> if < n 1 [1 2 3 4] [f - n 1]] ; drop drop f 2 ; +
(1 2 3) (4 5 6) ; + ; + ; + + +
{a b c -> c b a} 1 2 3 ; {x -> x x x x} 4
1 2 | + ; 1 2 3 | drop | +
[x y -> x y x y x y] ; \h ; h 1 "s" ; drop drop drop
\id [x -> x] ; id id id id id id 1 ; \k [x y -> x] ; k k 1 2 3
\x 1 ; \y x ; \z y ; #[x y z x y z] ; + x + y z
[c -> call c call c call c call c 1] ; \h ; h [+ 1]
[c x -> call c x ; call c x ; call c x ; call c x] ; \h ; h [drop] 1
\f [g x -> g g g g x] ; f [dup] 1 ; drop drop drop drop
''',
    # bindings in the value of a binding (`\a \b f x ;` binds two results) and after a `|`:
    # which code is in whose scope, and which value each name takes
    # several words of one name: unrelated types, a general word and a special case, overlap,
    # different numbers of arguments, built-in words, fields and constructors, nested scopes,
    # written types, results that decide, and words of one name that use each other
    'overload': r'''
\show [n : num -> "%d" n]; \show [s : str -> s]; show 5; show "a"
\show [n : num -> "%d" n]; \show [s : str -> s]; \both [a b -> "%s %s" show a show b]; both 1 "x"
\show [n : num -> "%d" n]; \show [s : str -> s]; \disp [x -> show x]; disp 5
\show [n : num -> "%d" n]; \show [s : str -> s]; \disp [show]; disp "a"
\show [x -> "?"]; \show [n : num -> "%d" n]; show 5; show "a"; show : (A any -> A str) 5
\show [x -> "?"]; \show [n : num -> "%d" n]; \twice [f : (A num -> A str) x -> f x]; twice [show] 1
\f [a : num b -> 1]; \f [a b : num -> 2]; \f [a : num b : num -> 3]; f 1 "a"; f "a" 1; f 1 1
\area [r -> * r r]; \area [w h -> * w h]; area 3 4; (area 3); + (area 2) 4
\area [r -> * r r]; \area [w h -> * w h]; \f [x -> + x area 3]; f 1; f 2
\area [r -> * r r]; \area [w h -> * w h]; #( area 3 area 2 5 ); #[ (area 1) (area 2) ]
\+ [a : str b : str -> "%s%s" a b]; + "a" "b"; + 1 2; \add [+]; add 1 2
\= [a : str b : num -> #f]; = 1 1; = "a" 1; = "a" "a"
#type point {x : num y : num}; #type size {x : num y : num}; \x [s : str -> s]; x point 1 2; x "s"; x size 3 4
#type point {x : num y : num}; \point [s : str -> 0]; point 1 2; point "a"
#type (list 'a) {nil | cons 'a (list 'a)}; \length [#match {nil [0] | cons [h t -> + 1 length t]}]; length cons 1 cons 2 nil; length "abc"
#type (list 'a) {nil | cons 'a (list 'a)}; \show [n : num -> "%d" n]; \show [s : str -> s]; \show [#match {nil [""] | cons [h t -> "%s %s" show h show t]}]; show cons 1 cons 2 nil
#type (list 'a) {nil | cons 'a (list 'a)}; #type tree {leaf num | node (list tree)}; \sum [#match {leaf [n -> n] | node [kids -> sum kids]}]; \sum [#match {nil [0] | cons [h t -> + sum h sum t]}]; sum node cons leaf 1 cons node (cons leaf 2 cons leaf 3 nil) nil
#type (list 'a) {nil | cons 'a (list 'a)}; #type ty {tv num | fn stk stk}; #type stk {stk num (list ty)}; \ftv [t acc -> #match {tv [n -> cons n acc] | fn [i o -> ftv o ftv i acc]} t]; \ftv [items acc -> #match {nil [acc] | cons [h t -> ftv t ftv h acc]} items]; \ftv [s acc -> #match {stk [row items -> ftv items cons row acc]} s]; ftv (fn (stk 1 cons tv 2 nil) (stk 3 nil)) nil
\even [n -> if = n 0 [#t] [odd - n 1]]; \odd [n -> if = n 0 [#f] [even - n 1]]; \even [s : str -> #f]; even 10; even "x"
\f [n -> if = n 0 [0] [f - n 1]]; \f [s : str -> f 3]; f "a"; f 2
\size [s : str -> length s]; size "abc"; size #[1 2]; size #{1 2}
\iter [n : num -> n]; iter 3; done iter #[1 2]
\get [s : str i -> char-at s i]; get "abc" 1; get #{1 2} 1
\f [x : num -> 1]; { \f [x : str -> 2]; f 1; f "a" }; f 3
\f [x : num -> 1]; \g [ \f [x : str -> 2]; f 1 f "a" ]; g
\f [n : num -> \f [s : str -> length s]; + f "abc" if < n 1 [0] [f - n 1]]; f 2
\pair [a : num b : num -> #(a b)]; \pair [a : str b : str -> #(a b)]; #0 pair 1 2; #1 pair "a" "b"
\app [f : (A num -> A num) -> f 1]; \app [s : str -> s]; app [+ 1]; app "a"
\sh [v : (vec num) -> size v]; \sh [m : (map num num) -> size m]; sh #[1 2]; sh #{1 2}
\neg [n : num -> - 0 n]; \neg [b : bool -> not b]; neg 1; neg #t; \both [neg neg]; both 2; if neg #f [1] [2]
#type (list 'a) {nil | cons 'a (list 'a)}; #type box {box num}; \un [b -> #match {box [n -> n]} b]; \un [l -> #match {nil [0] | cons [h t -> h]} l]; \f [x -> #match {box [n -> n]} un2 x]; \un2 [b : box -> b]; un box 1; un cons 2 nil
#type a {a num}; #type b {b num}; \norm [x -> #match {a [n -> a + n 1]} x]; \norm [x -> #match {b [n -> b + n 2]} x]; \use [x -> #match {a [n -> n]} norm x]; use a 1; \use2 [x -> #match {b [n -> n]} norm x]; use2 b 1
\id2 [x : num -> x]; \id2 [x : str -> x]; \f [x -> + 1 id2 x]; f 2; \g [x -> length id2 x]; g "ab"
\mk [n : num -> #[n]]; \mk [s : str -> #{s 1}]; size mk 1; size mk "a"; iter mk 1; iter mk "a"
\t [a : num b : num -> + a b]; \t [a : str -> a]; \t [-> 7]; t 1 2; (t "a"); (t)
''',
    'bindings': r'''
\f [x -> + x 1 * x 2] ; \a \b f 5 ; print "%d %d" a b
\a \b \c 1 "two" 3 ; print "%d %s %d" c b a
\q \r /% 7 2 ; + q r
\a : str \b : num 1 "s" ; print "%s %d" a b
print a print b \a \b "top" "second"
{ print a ; print b } \a \b "top" "second"
\a + 10 \b 1 2 ; + a b
\a \b 1 2 3 ; + a b ; +
\a { \b "x" "y" ; print b } ; print a
\x 1 ; \a + 5 \x 2 ; + a x
\a \f [+ 1] 5 ; f a ; f f a
\f [+ 1] \a 5 ; f a
\a \b 1 | /% 7 ; + a b
\a 7 | /% 2 | \b ; + a b
7 | \a \b /% 2 ; + a b
\a 5 | + b \b 1 ; + a b
[ \a \b /% 7 2 ; + a b ] ; call
[ x -> \a \b x x ; + a b ] ; \h ; h 1
#[ \a \b 1 2 ; a b a ] ; size
#( \a \b 1 "s" ; a b ) ; #0
\a \b \c \d 1 2 3 4 ; \e \f a b ; + c + d + e f
\go [n -> \r \q /% n 2 ; if = q 0 [r] [+ r go q]] ; go 13
\two [x -> x x] ; \a \b two 1 ; \c \d two "s" ; + a b ; print c ; print d
\a \b (1 2) ; \c \d { 3 4 } ; + + a b + c d
#type pt {pt x : num y : num}; \p #struct pt {x : \a \b 1 2 ; + a b y : 3} ; + p.x p.y
#type (opt 'a) {none | some 'a}; \a \b some 1 none ; #match {none [0] | some [n -> n]} a ; b
\a \b dup 1 ; \k [x y -> x] ; k a b ; \c \d swap 1 "s" ; print c
\a if #t [\b 1 2 ; b] [3] ; + a
\a \b 1 2 ; \b \a a b ; - a b
\a 1 \b 2 ; \c + a b \d 3 ; + c d
''',
    # programs: what the statements outside all brackets may do, types declared for words with
    # #type, and main (these are not fragments: compile them without --fragment)
    'structure': r'''
\main [argv argc -> print "%d" argc ; 0]
\x 5 ; \y + x 1 ; \main [argv argc -> print "%d" y ; 0]
\inc [+ 1] ; \x inc 5 ; \main [argv argc -> print "%d" inc x ; argc]
#type even : (A num -> A bool) ; \odd [n -> if = n 0 [#f] [even - n 1]] ; \limit 10 ; \even [n -> if = n 0 [#t] [odd - n 1]] ; \main [argv argc -> if even limit [0] [1]]
#type g : (A -> A num) ; \f [+ 1 g] ; \x 2 ; \g [x] ; \main [argv argc -> f]
#type g : (A -> A num) ; \f [g] ; \y f ; \g [1] ; \main [argv argc -> y]
#type show : (A num -> A str) ; \twice [n -> "%s%s" show n show n] ; \k 3 ; \show ["%d"] ; \main [argv argc -> print twice k ; 0]
#type id : (forall A 'x . A 'x -> A 'x) ; \a id 1 ; \id [x -> x] ; \main [argv argc -> a]
#type len : (A (list 'a) -> A num) ; #type (list 'a) {nil | cons 'a (list 'a)} ; \xs cons 1 cons 2 nil ; \len [#match {nil [0] | cons [h t -> + 1 len t]}] ; \main [argv argc -> len xs]
\a \b /% 17 5 ; \main [argv argc -> + a b]
\a + 10 \b 1 2 ; \main [argv argc -> + a b]
\t #[1 2 3] ; \m #{1 "one" 2 "two"} ; \main [argv argc -> print m.get 1 ; t.size]
\main [argv argc -> print argv.at 0 ; size argv]
\main [argv argc -> if > argc 1 [print argv.at 1 ; 0] [1]]
\main [argv argc -> 0] ; \main [x -> x]
\main [0]
\main 5
\helper [print] ; \main [argv argc -> helper "from main" ; 0]
\x 1 ; print "%d" x ; \main [argv argc -> 0]
\greet [print "hi"] ; greet ; \main [argv argc -> 0]
\src read ; \main [argv argc -> length src]
\main [argv argc -> print read ; 0]
1 2 ; \x ; \main [argv argc -> x]
\x 1 2 ; \main [argv argc -> x]
\x { 1 } ; { \y 2 ; drop y } ; \main [argv argc -> x]
\x fail "no" ; \main [argv argc -> x]
\x 1 | \y ; \main [argv argc -> y]
\f [x -> x] ; \a f 1 ; \b f "s" ; \main [argv argc -> print b ; a]
#type f : (A num -> A num) ; \f [x -> if < x 1 [0] [f - x 1]] ; \r f 3 ; \main [argv argc -> r]
#type f : (A num -> A num) ; \r f 3 ; \f [x -> x] ; \main [argv argc -> r]
#type pt {x : num y : num} ; \p pt 1 2 ; \main [argv argc -> + p.x p.y]
\a 2 | /% 7 | \b ; 2 | \c \d /% 7 ; \main [argv argc -> + a + b + c d]
\e 5 | + g \g 1 ; \main [argv argc -> + e g]
1 | \x | \y dup ; \main [argv argc -> + x y]
\f [1] ; \g [2] ; \x f | + g ; { } ; \h [x] ; \y h ; \main [argv argc -> y]
\f [1] ; drop f ; \g [f] ; ; \x g ; \main [argv argc -> call kept.at 0 ; x] ; \kept #[[x]]
''',
    # programs whose statements outside all brackets do some work, which the compiler runs:
    # values of every kind made there and used by main, and everything that can stop it
    'init': r'''
\sq [n -> * n n] ; \table #[sq 1 sq 2 sq 3] ; \main [argv argc -> table.at 2]
#type (list 'a) {nil | cons 'a (list 'a)} ; \upto [n -> if < n 1 [nil] [cons n upto - n 1]] ; \xs upto 5 ; \sum [acc -> #match {nil [acc] | cons [h t -> sum + acc h t]}] ; \main [argv argc -> sum 0 xs]
\adder [n -> [+ n]] ; \add5 adder 5 ; \add7 adder 7 ; \main [argv argc -> + call add5 1 call add7 1]
\m #{"a" 1 "b" 2} ; \m2 m.put "c" 3 ; \main [argv argc -> + m2.get "c" m.size]
\fill [n m -> if < n 1 [m] [fill - n 1 m.put n * n n]] ; \squares fill 20 #{} ; \main [argv argc -> squares.get argc]
\c iter #[10 20 30] ; \rest \v \k next c ; \main [argv argc -> \r2 \v2 \k2 next rest ; + v v2]
\c iter #{"x" 1 "y" 2} ; \rest \v \k next c ; \main [argv argc -> if done rest [0] [+ v length k]]
\s "%05d|%-4s|%x" 42 "ab" 255 ; \main [argv argc -> print s ; length s]
\t #(1 "two" #[3 4]) ; \main [argv argc -> + t.#0 t.#2.at 1]
#type point {x : num y : num} ; \p point 3 4 ; \q #struct point {y : 1 x : 2} ; \px p.x ; \main [argv argc -> + px q.y]
#type even : (A num -> A bool) ; \odd [n -> if = n 0 [#f] [even - n 1]] ; \limit 10 ; \even [n -> if = n 0 [#t] [odd - n 1]] ; \ok even limit ; \main [argv argc -> if ok [0] [1]]
\v #[1 2 3] ; \a #(v v) ; \b #(a a v) ; \main [argv argc -> if = a.#0 b.#2 [size v] [0]]
\h [x -> x] ; \fs #[[h] [h]] ; \same = fs.at 0 fs.at 1 ; \main [argv argc -> if same [1] [2]]
\f [+ 1] ; \g [+ 2] ; \m #{[f] 1 [g] 2} ; \main [argv argc -> m.get [g]]
\x / 1 0 ; \main [argv argc -> x]
\v #[1 2] ; \x v.at 5 ; \main [argv argc -> x]
\m #{1 2} ; \x m.get 3 ; \main [argv argc -> x]
\m #{"k" 2} ; \x m.get "it's" ; \main [argv argc -> x]
\x "abc".char-at 9 ; \main [argv argc -> x]
\x length "abc".slice 2 1 ; \main [argv argc -> x]
\c iter #[1] ; \r \v \k next c ; \r2 \v2 \k2 next r ; \main [argv argc -> v2]
\big 9223372036854775807 ; \x * big 2 ; \main [argv argc -> x]
\big 9223372036854775807 ; \x - (- 0 big) 2 ; \main [argv argc -> x]
\big 9223372036854775807 ; \x + big 1 ; \y * big -1 ; \main [argv argc -> x]
\big 9223372036854775807 ; \low - (- 0 big) 1 ; \x / low -1 ; \main [argv argc -> x]
\big 9223372036854775807 ; \low - (- 0 big) 1 ; \x * -1 * 1 low ; \main [argv argc -> x]
\big 9223372036854775807 ; \a * 3037000499 3037000499 ; \b * -3037000500 3037000500 ; \c * 4294967296 -2147483648 ; \main [argv argc -> % + a + b c 100]
\x "%c" 55296 ; \main [argv argc -> length x]
\x "%c%c" 955 65 ; \main [argv argc -> print x ; length x]
\noisy [print "x" ; 1] ; \x noisy ; \main [argv argc -> x]
\src read ; \main [argv argc -> length src]
\x if > 1 2 [1] [fail "no %d" 3] ; \main [argv argc -> x]
\count [n -> if < n 1 [0] [+ 1 count - n 1]] ; \x count 500 ; \main [argv argc -> x]
\loop [n acc -> if < n 1 [acc] [loop - n 1 + acc n]] ; \x loop 1000 0 ; \main [argv argc -> % x 256]
\r \q /% -17 5 ; \d / -17 5 ; \e % 17 -5 ; \main [argv argc -> print "%d %d %d %d" q r d e ; 0]
\b and #t not #f ; \c or #f < 1 2 ; \main [argv argc -> if and b c [0] [1]]
#type shape {circle num | rect num num | empty} ; \area [#match {circle [r -> * 3 * r r] | rect [*] | empty [0]}] ; \shapes #[circle 2 rect 3 4 empty] ; \total + area shapes.at 0 + area shapes.at 1 area shapes.at 2 ; \main [argv argc -> + total area shapes.at 1]
#type k {ka | kb num} ; \m #{ka 1 (kb 2) 3 (kb 1) 5} ; \sum [c acc -> if done c [acc] [next c | {key v rest -> sum rest + acc v}]] ; \t sum iter m 0 ; \main [argv argc -> + t m.get kb 1]
\mk [a -> [b -> [c -> + a + b c]]] ; \f call mk 1 2 ; \main [argv argc -> call f 3]
\mk [n -> [+ n]] ; \fs #[mk 1 mk 2 mk 3] ; \main [argv argc -> call fs.at 1 10]
\tmp #[1 2 3] ; \n size tmp ; \main [argv argc -> n]
\helper [* 2] ; \x helper 21 ; \main [argv argc -> x]
\x 1 ; \y + x 1
\s "λx\ty" ; \main [argv argc -> print s ; length s]
\c iter #{1 "a" 2 "b" 3 "c"} ; \r \v \k next c ; \main [argv argc -> \r2 \v2 \k2 next r ; + k2 length v2]
\a #[#(1 "x") #(2 "y")] ; \b #[#(1 "x") #(2 "y")] ; \main [argv argc -> if = a b [0] [1]]
\s "%+d|% d|%#o|%#X|%.3d|%5.1s|%-6d|%06d|%#x|%.0d|%3c|%o" 5 6 8 255 7 "abc" 42 -42 0 0 65 -1 ; \main [argv argc -> print s ; 0]
#type t {a | b num | c} ; \f [#match {b [n -> n] | #else [v -> 0]}] ; \x + f b 4 f c ; \main [argv argc -> x]
\area [r -> * r r] ; \area [w : str -> length w] ; \x + area 3 area "ab" ; \main [argv argc -> x]
\keys [c -> if done c [#[]] [next c | {k v rest -> keys rest}]] ; \m #{#[1 2] "a" #[3] "b"} ; \n size keys iter m ; \main [argv argc -> + n length m.get #[3]]
\twice [f : (A -> A) -> f f] ; \x twice [+ 1] 0 ; \inc [+ x] ; \main [argv argc -> inc argc]
\cs #[iter #[1 2] iter #[1 2]] ; \same = cs.at 0 cs.at 1 ; \m #{(iter #[5]) 1} ; \main [argv argc -> if same [m.get iter #[5]] [0]]
#type (opt 'a) {none | some 'a} ; \find [k m -> if m.has k [some m.get k] [none]] ; \m #{1 "one"} ; \a find 1 m ; \b find 2 m ; \main [argv argc -> #match {none [0] | some [s -> length s]} a]
\outer [n -> \inner [m -> + n m] ; [inner 1]] ; \f outer 10 ; \g outer 20 ; \main [argv argc -> + call f call g]
\x {\i 4 ; * i 10} ; \y (+ x 2) ; drop y ; \main [argv argc -> + x y]
\main [argv argc -> if > argc 9 [0] [main argv + argc 1]]
\k 3 ; \main [argv argc -> k] ; \main [x -> x]
\y 5 | \z ; \x length "s" ; \main [argv argc -> + x z]
\a #[#(1 "x") #(2 "y")] ; \b #[#(1 "x") #(2 "y")] ; \same = a b ; \m #{a 1 #[#(3 "z")] 2} ; \hit m.get b ; \main [argv argc -> if same [hit] [9]]
#type k {ka | kb num (vec num)} ; \m (put #{ka 1} (kb 2 #[1 2]) 5) ; \x m.get kb 2 #[1 2] ; \h m.has kb 2 #[2 1] ; \main [argv argc -> if h [0] [+ x m.get ka]]
\m1 #{1 #[1] 2 #[2]} ; \m2 put (put #{} 2 #[2]) 1 #[1] ; \e = m1 m2 ; \mm #{m1 "a"} ; \s mm.get m2 ; \main [argv argc -> if e [length s] [7]]
\v #[1 2 3] ; \c iter v ; \r \x \k next c ; \r2 \x2 \k2 next iter #[1 2 3] ; \same = r r2 ; \mc #{r "one"} ; \s mc.get r2 ; \main [argv argc -> if same [length s] [9]]
#type (list 'a) {nil | cons 'a (list 'a)} ; \rep [n acc -> if < n 1 [acc] [rep - n 1 cons 0 acc]] ; \a rep 30 nil ; \b rep 30 nil ; \e = a b ; \d = a cons 0 b ; \main [argv argc -> if and e not d [0] [1]]
\t #(1 #[2 3] #{4 "five"}) ; \u #(1 #[2 3] #{4 "five"}) ; \e = t u ; \ne = t #(1 #[2 3] #{4 "six"}) ; \main [argv argc -> if e [if ne [2] [0]] [1]]
''',
}

# the groups whose seeds are programs and not fragments
PROGRAMS = ('structure', 'init')

def main(argv):
    if len(argv) < 2: sys.exit(__doc__)
    count, rnd, rest = int(argv[0]), random.Random(int(argv[1])), argv[2:]
    if rest[:1] == ['--seeds']:
        seeds = [line.strip() for line in open(rest[1]) if line.strip()]
    else:
        for group in rest:
            if group not in SEEDS: sys.exit('no group %s; the groups are %s' % (group, ', '.join(SEEDS)))
        groups = rest or [group for group in SEEDS if group not in PROGRAMS]
        seeds = [line for group in groups for line in SEEDS[group].strip().split('\n')]
    token = re.compile(r'"[^"]*"|#;|#[\[({]|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+')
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
