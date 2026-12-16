"""Type checker tests: each program's inferred type (or the fact that it is
rejected) and, for accepted programs, what the VM leaves on the stack.

    python3 ParlesTypeTest.py
"""
import contextlib, io, sys
from ParlesCompiler import compile, serialize
from ParlesTypeChecker import show, ParlesTypeError
from ParlesVM import run, load

REJECT = object()

AP = r'\ap [f : (forall A . A num -> A num) -> f 1 f 2 3]; '
BOTH = '\\both [f : (forall A \'x . A \'x -> A \'x \'x) -> f 1 f "s"]; '

# (source, type or REJECT, final stack top first or None to skip running)
cases = [
  # ---- words bound to quotes behave like built-ins
  (r'\inc [+ 1]; + inc 5 inc inc 6',                       '(R -> R num)', [14]),
  (r'\sw [a b -> b a]; print sw 1 "x"; + 1 sw "x" 1',      '(R -> R num str num)', [2, 'x', 1]),
  (r'print swap 1 "x"; + 1 swap "x" 1',                    '(R -> R num str num)', [2, 'x', 1]),
  (r'\average [x y -> / + x y 2]; average 6 10',           '(R -> R num)', [8]),
  (r'\average [x y -> / + x y 2]; average "a" 10',         REJECT, None),
  (r'\myif [if]; + myif < 1 2 [+ 1] [+ 2] 5 myif > 1 2 [1] [2]', '(R -> R num)', [8]),
  (r'\myif [if]; myif < 1 2 [1] ["x"]',                    REJECT, None),
  (r'\dup2 [x -> x x]; + dup2 4; dup2 "s"',                '(R -> R num str str)', ['s', 's', 8]),
  (r'\inc [+ 1]; \add2 [inc inc]; add2 5',                 '(R -> R num)', [7]),
  (r'\drop [1]; drop',                                     '(R -> R num)', [1]),

  # ---- signatures on bound words are checked, not just unified
  (r'\swap : (A any any -> A any any) [a : any b : any -> b a]; / swap 3 6', '(R -> R num)', [2]),
  ('\\sw : (A \'y \'x -> A \'x \'y) [a b -> b a]; print sw 1 "x"; + 1 sw "x" 1', '(R -> R num str num)', [2, 'x', 1]),
  ("\\sw : (A 'y 'x -> A 'y 'x) [a b -> b a]; sw 1 2",     REJECT, None),
  (r'\myif : (A (A -> B) (A -> B) bool -> B) [if]; myif < 1 2 [1] [2]', '(R -> R num)', [1]),
  (r'\f : (A num -> A num) [print]; f 1',                  REJECT, None),
  (r'\f : (A -> B) [x y -> / + x y 2]; f 6 10',            REJECT, None),
  ("\\id : (A 'x -> A 'x) [x -> + x 0]; id 1",             REJECT, None),

  # ---- arguments are monomorphic unless annotated with forall
  (r'\twice [f : (A -> A) -> f f]; twice [+ 1] 5',         '(R -> R num)', [7]),
  (r'\twice [f -> call f call f]; twice [+ 1] 5',          '(R -> R num)', [7]),
  (r'\ap [f : (A num -> A num) -> f 1 f 2 3]; ap [+ 1]',   REJECT, None),
  (r'{x -> + x 1} "s"',                                    REJECT, None),
  (r'{x : num -> x} "s"',                                  REJECT, None),

  # ---- higher-rank arguments
  (AP + 'ap [+ 1]',                                        '(R -> R num num num)', [2, 3, 3]),
  (AP + r'\inc [+ 1]; ap [inc]',                           '(R -> R num num num)', [2, 3, 3]),
  (AP + '{x -> ap [+ x]} 10',                              '(R -> R num num num)', [11, 12, 3]),
  (AP + '{g : (forall B . B num -> B num) -> ap [g]} [+ 1]', '(R -> R num num num)', [2, 3, 3]),
  (AP + 'ap [print]',                                      REJECT, None),
  (AP + 'ap [+]',                                          REJECT, None),
  (AP + '[g : (B num -> B num) -> ap [g]]',                REJECT, None),
  (AP + 'ap swap 5 [+ 1]',                                 REJECT, None),
  (BOTH + 'both [dup]',                                    '(R -> R str str num num)', [1, 1, 's', 's']),
  (BOTH + 'both [x -> x x]',                               '(R -> R str str num num)', [1, 1, 's', 's']),
  (BOTH + 'both [x -> x 1]',                               REJECT, None),
  ("\\poly [f : (forall A 'x . A 'x -> A 'x) -> f 1 f \"s\"]; [y -> poly [z -> y]]", REJECT, None),
  (BOTH + '[both]', "(R -> R (forall S . S (forall T 'a . T 'a -> T 'a 'a) -> S str str num num))", None),
  ('[ap : (forall R . R (forall A . A num -> A num) -> R num) -> ap [+ 1] ap [* 2]]',
   '(R -> R (forall S . S (forall T . T (forall U . U num -> U num) -> T num) -> S num num))', None),

  # ---- inferred quote types
  ('[x y -> / + x y 2]',                                   '(R -> R (forall S . S num num -> S num))', None),
  ('[x -> x x]',                                           "(R -> R (forall S 'a . S 'a -> S 'a 'a))", None),
  ('[if]',                  '(R -> R (forall S T . S (S -> T) (S -> T) bool -> T))', None),
  ('[f -> call f call f]',                                 '(R -> R (forall S . S (S -> S) -> S))', None),
  ('call if < 1 2 [[+ 1]] [[+ 2]] 5',                      '(R -> R num)', [6]),

  # ---- built-ins and parsing
  ('dup 1',                                                '(R -> R num num)', [1, 1]),
  ('% 7 3 9',                                              '(R -> R num num)', [1, 9]),
  (r'\x 5 6',                                              '(R -> R num)', [6]),
  ('; 1',                                                  '(R -> R num)', [1]),
  ('(+ 2)',                                                REJECT, None),
  ('((1 |+ 2) |* (3 |+ 4))',                               '(R -> R num)', [21]),

  # ---- recursion: a word bound to a quote is in scope inside the quote
  (r'\fact [n -> if = n 0 [1] [* n fact - n 1]]; fact 5',  '(R -> R num)', [120]),
  (r'\fib [n -> if < n 2 [n] [+ fib - n 1 fib - n 2]]; fib 15', '(R -> R num)', [610]),
  (r'\loop [n acc -> if = n 0 [acc] [loop - n 1 + acc n]]; loop 100000 0', '(R -> R num)', [5000050000]),
  (r'\gcd [a b -> if = b 0 [a] [gcd b % a b]]; gcd 48 18', '(R -> R num)', [6]),
  (r'\ack [m n -> if = m 0 [+ n 1] [if = n 0 [ack - m 1 1] [ack - m 1 ack m - n 1]]]; ack 2 3', '(R -> R num)', [9]),
  (r'\rep [n f -> if = n 0 [] [rep - n 1 f call f]]; rep 3 [+ 1] 10', '(R -> R num)', [13]),
  (r'\outer [n -> \inner [m -> if = m 0 [n] [inner - m 1]]; inner n]; outer 4', '(R -> R num)', [4]),
  (r'\fact : (A num -> A num) [n -> if = n 0 [1] [* n fact - n 1]]; fact 5', '(R -> R num)', [120]),
  (r'\fact : (A num -> A str) [n -> if = n 0 [1] [* n fact - n 1]]; fact 5', REJECT, None),
  (AP + r'\fact [n -> if = n 0 [1] [* n fact - n 1]]; ap [fact]', '(R -> R num num num)', [1, 2, 3]),
  (r'\f [n -> if = n 0 [] [f - n 1 n]]; f 3',              REJECT, None),
  (r'\f [x -> if = x 0 ["done"] [f - x 1]]; + 1 f 2',      REJECT, None),
  (r'\loop [loop]; [loop]',                                '(R -> R (forall S T . S -> T))', None),
  (r'{\fact [n -> if = n 0 [1] [* n fact - n 1]]; fact 4}; fact 3', REJECT, None),

  # ---- mutual recursion: words defined one after another see each other
  (r'\even [n -> if = n 0 [1] [odd - n 1]]; \odd [n -> if = n 0 [0] [even - n 1]]; even 10 odd 7 even 7',
   '(R -> R num num num)', [1, 1, 0]),
  (r'\a [n -> if = n 0 [0] [+ 1 b - n 1]]; \b [n -> if = n 0 [0] [+ 1 c - n 1]]; \c [n -> if = n 0 [0] [+ 1 a - n 1]]; a 10',
   '(R -> R num)', [10]),
  (r'\even : (A num -> A num) [n -> if = n 0 [1] [odd - n 1]]; \odd [n -> if = n 0 [0] [even - n 1]]; even 10',
   '(R -> R num)', [1]),
  (r'\even [n -> if = n 0 [1] [odd - n 1]]; \odd [n -> if = n 0 ["no"] [even - n 1]]; even 10', REJECT, None),
  (r'\f [g]; \g [1]; f',                                   '(R -> R num)', [1]),
  (r'\f [[g]]; \g [5]; call f',                            '(R -> R num)', [5]),
  (r'\f [g]; f; \g [1]',                                   REJECT, None),
  (r'\use [id 1 id "s"]; \id [x -> x]; use',               '(R -> R str num)', [1, 's']),
  (r'\f [x -> g x]; \g [x -> x]; f 1 f "s"',               '(R -> R str num)', [1, 's']),
  (r'\f [x -> if = x 0 [0] [g x]]; \g [x -> f - x 1]; f 1 f "s"', REJECT, None),
  (r'\outer [\e [n -> if = n 0 [1] [o - n 1]]; \o [n -> if = n 0 [0] [e - n 1]]; e]; outer 4 outer 3',
   '(R -> R num num)', [1, 0]),
  (r'{g -> \f [g]; \g [2]; f} 1',                          '(R -> R num)', [2]),
  (r'\d1 [+ 1]; \d2 [d1 d1]; \d3 [d2 d2]; \d4 [d3 d3]; \d5 [d4 d4]; \d6 [d5 d5]; \d7 [d6 d6]; \d8 [d7 d7]; \d9 [d8 d8]; \d10 [d9 d9]; d10 0',
   '(R -> R num)', [512]),
  ('{a -> {a -> {a1 -> + a a1} 1} 2} 3',                   '(R -> R num)', [3]),
  ('{ {f -> f 1} } [f]',                                   REJECT, None),

  # ---- closures at every nesting depth
  (r'\f [drop [1] 5]; f',                                  '(R -> R num)', [5]),
  (r'\k [x -> call [call [x]]]; k 5',                      '(R -> R num)', [5]),
  (r'\adder [n -> [+ n]]; call adder 3 4',                 '(R -> R num)', [7]),
  (r'\adder [n -> [m -> [+ + n m]]]; call call adder 1 2 3', '(R -> R num)', [6]),
  (r'\f [x -> {y -> [+ x y]} 2]; call f 1 10',             '(R -> R num num)', [3, 10]),
  (r'\compose [f g -> [call f call g]]; call compose [+ 1] [* 2] 5', '(R -> R num)', [11]),
  (r'\a [x -> if < x 10 [+ x 1] [x]]; \b [a a]; \c [b b]; c 7', '(R -> R num)', [10]),
  (r'\f [a -> [b -> [c -> + a + b c]]]; call call f 1 2 3', '(R -> R num)', [6]),
  (r'{f : (A str -> A) -> f "x"} [print]',                 '(R -> R)', []),
]

def check(src, want_type, want_stack):
  try:
    t, prog, entry = compile(src)
  except ParlesTypeError as e:
    return None if want_type is REJECT else "rejected: %s" % e
  if want_type is REJECT:
    return "accepted with type %s" % show(t)
  if show(t) != want_type:
    return "type %s, expected %s" % (show(t), want_type)
  if want_stack is not None:
    with contextlib.redirect_stdout(io.StringIO()):
      #through the serialized form, as the command line does
      stack = run(*load(serialize(prog, entry).split('\n')))
    if stack != want_stack:
      return "stack %s, expected %s" % (stack, want_stack)
  return None

if __name__ == "__main__":
  failed = 0
  for src, want_type, want_stack in cases:
    try:
      problem = check(src, want_type, want_stack)
    except Exception as e:
      problem = "crashed: %s: %s" % (type(e).__name__, e)
    if problem:
      failed += 1
      print("FAIL  %s\n      %s" % (src, problem))
  print("%d of %d passed" % (len(cases) - failed, len(cases)))
  sys.exit(1 if failed else 0)
