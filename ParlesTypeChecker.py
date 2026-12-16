"""Type inference for Parles.

Every piece of code has a stack effect, a FuncType from an input stack to an
output stack.  Inference threads one global substitution through the program,
so a constraint discovered anywhere reaches every type that mentions the same
variable.

Polymorphism comes from exactly three places:

  * built-in words and words bound to a quote (`\\name [...]`, which the
    parser turns into a quote followed by a block that binds it).  Their types
    are generalised and instantiated afresh at every reference.  Such a word
    is in scope inside its own quote and those of the other words defined
    alongside it, so words can be recursive and mutually recursive;
  * quote literals, whose inferred type is generalised on the spot so that a
    quote can be handed to a parameter that demands a polymorphic function;
  * `forall` annotations on arguments (higher-rank types).  Inside the body
    such an argument is a polymorphic word; at the call site the supplied
    function is checked to be at least that polymorphic.

Every other variable has a single type.  Whether a variable is a *word*
(runs when referenced) or a *value* (pushed when referenced) is decided
by syntax, never by inference: it is a word iff it is bound to a quote
literal or annotated with a function type.

Composition is directional: what the code on the right leaves on the stack is
the *actual* type and what the code on its left consumes is the *expected*
type, which is what lets a polymorphic function be supplied where a less
polymorphic one is wanted but not the reverse.
"""
from ParlesAST import Literal, Word, Sequence, Seq, Pipe, Method, Scope, Paren, Quote, flat, islet, letchain
from ParlesTypes import FuncType, StackType, TypeVar, AtomType, Forall, Skolem


class ParlesTypeError(Exception):
  pass


# ---------------------------------------------------------------- state
_count = 0
vsub = {}             # value type variable -> type
rsub = {}             # row variable        -> StackType
row_skolems = set()   # rigid row names
solved = {}           # id(binder) -> Binding for words whose group is done


def _name(prefix):
  global _count
  _count += 1
  return "%s%d" % (prefix, _count)


def fresh():
  return TypeVar(_name('#'))


def reset():
  global _count
  _count = 0
  vsub.clear()
  rsub.clear()
  row_skolems.clear()
  solved.clear()


# ---------------------------------------------------------------- substitution
def vprune(t):
  while isinstance(t, TypeVar) and t in vsub:
    t = vsub[t]
  return t


def sprune(s):
  row, top = s.row, list(s.top)
  while row in rsub:
    r = rsub[row]
    row, top = r.row, list(r.top) + top
  return StackType(row, top)


def resolve(t):
  if isinstance(t, StackType):
    s = sprune(t)
    return StackType(s.row, [resolve(x) for x in s.top])
  t = vprune(t)
  if isinstance(t, FuncType):
    return FuncType(resolve(t.input), resolve(t.output))
  if isinstance(t, Forall):
    return Forall(t.vars, resolve(t.body))
  return t


def ftv(t, acc=None):
  """Free variables of a type as (kind, name) pairs: 'r' for rows (rigid ones
  included), 'v' for value variables and 's' for rigid value types."""
  acc = set() if acc is None else acc
  if isinstance(t, StackType):
    s = sprune(t)
    acc.add(('r', s.row))
    for x in s.top:
      ftv(x, acc)
    return acc
  t = vprune(t)
  if isinstance(t, TypeVar):
    acc.add(('v', t))
  elif isinstance(t, Skolem):
    acc.add(('s', t))
  elif isinstance(t, FuncType):
    ftv(t.input, acc)
    ftv(t.output, acc)
  elif isinstance(t, Forall):
    acc |= ftv(t.body) - t.vars
  return acc


def copy(t, m):
  """A copy of t with the variables in m (keyed like ftv) replaced."""
  if isinstance(t, StackType):
    s = sprune(t)
    return StackType(m.get(('r', s.row), s.row), [copy(x, m) for x in s.top])
  t = vprune(t)
  if isinstance(t, TypeVar):
    return m.get(('v', t), t)
  if isinstance(t, FuncType):
    return FuncType(copy(t.input, m), copy(t.output, m))
  if isinstance(t, Forall):
    return Forall(t.vars, copy(t.body, m))
  return t


def instantiate(qvars, body):
  """Replace quantified variables with fresh unknowns."""
  if not qvars:
    return body
  return copy(body, {k: fresh() for k in qvars})


def rigid(kind):
  if kind == 'r':
    name = TypeVar(_name('!'))
    row_skolems.add(name)
    return name
  return Skolem(_name('!'))


def skolemize(qvars, body):
  """Replace quantified variables with rigid types.  Returns the new body and
  the rigid types' ftv keys."""
  m = {k: rigid(k[0]) for k in qvars}
  return copy(body, m), {('r' if k[0] == 'r' else 's', v) for k, v in m.items()}


def qorder(f, written=False):
  """The quantified variables of a Forall in order of first use, so that two
  Foralls can be compared whatever their variables are called.  The items of
  a stack are gone through from the top down, or, if `written`, from the
  bottom up, which is the order they are shown in."""
  order = []

  def walk(t):
    if isinstance(t, StackType):
      s = sprune(t)
      k = ('r', s.row)
      if k in f.vars and k not in order:
        order.append(k)
      for x in (s.top if written else reversed(s.top)):
        walk(x)
      return
    t = vprune(t)
    if isinstance(t, TypeVar):
      k = ('v', t)
      if k in f.vars and k not in order:
        order.append(k)
    elif isinstance(t, FuncType):
      walk(t.input)
      walk(t.output)
    elif isinstance(t, Forall):
      walk(t.body)
  walk(f.body)
  return order


# ---------------------------------------------------------------- unification
def unify(a, b):
  """Make two value types equal."""
  a, b = vprune(a), vprune(b)
  if isinstance(a, TypeVar):
    if isinstance(b, TypeVar) and a == b:
      return
    if ('v', a) in ftv(b):
      raise ParlesTypeError("Recursive type: %s occurs in %s" % (show(a), show(b)))
    vsub[a] = b
  elif isinstance(b, TypeVar):
    unify(b, a)
  elif isinstance(a, Skolem) or isinstance(b, Skolem):
    if not (isinstance(a, Skolem) and isinstance(b, Skolem) and a == b):
      raise ParlesTypeError("Cannot unify %s with %s: a quantified type variable "
                            "cannot be given a particular type" % showall(a, b))
  elif isinstance(a, Forall) and isinstance(b, Forall):
    oa, ob = qorder(a), qorder(b)
    if [k[0] for k in oa] != [k[0] for k in ob]:
      raise ParlesTypeError("Cannot unify %s with %s" % showall(a, b))
    shared = [rigid(k[0]) for k in oa]
    unify(copy(a.body, dict(zip(oa, shared))), copy(b.body, dict(zip(ob, shared))))
  elif isinstance(a, FuncType) and isinstance(b, FuncType):
    match_stack(a.input, b.input, unify)
    match_stack(a.output, b.output, unify)
  elif isinstance(a, AtomType) and isinstance(b, AtomType) and a == b:
    return
  elif isinstance(a, (Forall, FuncType)) and isinstance(b, (Forall, FuncType)):
    raise ParlesTypeError("Cannot unify polymorphic %s with monomorphic %s"
                          % (showall(a, b) if isinstance(a, Forall) else showall(b, a)))
  else:
    raise ParlesTypeError("Cannot unify %s with %s" % showall(a, b))


def subsume(actual, expected):
  """Check that a value of type `actual` may be used where `expected` is
  wanted, instantiating polymorphic actual types and checking that actual
  types are polymorphic enough for polymorphic expected ones."""
  a, e = vprune(actual), vprune(expected)
  if isinstance(e, Forall):
    if isinstance(a, TypeVar):
      unify(a, e)
    else:
      check_poly(a, e)
  elif isinstance(a, Forall):
    if not isinstance(e, (TypeVar, FuncType)):
      raise ParlesTypeError("Cannot unify %s with %s" % showall(a, e))
    subsume(instantiate(a.vars, a.body), e)
  elif isinstance(a, FuncType) and isinstance(e, FuncType):
    match_stack(e.input, a.input, subsume)     # arguments are contravariant
    match_stack(a.output, e.output, subsume)
  else:
    unify(a, e)


def check_poly(a, e):
  """`a` is supplied where the polymorphic function type `e` is expected: a
  must work for every choice of e's quantified variables."""
  if not isinstance(a, (Forall, FuncType)):
    raise ParlesTypeError("Cannot unify %s with %s" % showall(a, e))
  body, rigids = skolemize(e.vars, e.body)
  inst = instantiate(a.vars, a.body) if isinstance(a, Forall) else a
  try:
    subsume(inst, body)
  except ParlesTypeError as err:
    raise ParlesTypeError("%s is not as polymorphic as %s\n  (%s)" % (showall(a, e) + (err,)))
  if rigids & (ftv(a) | ftv(e)):
    raise ParlesTypeError(
      "%s is not as polymorphic as %s: its type is fixed by its surroundings.\n"
      "  (A polymorphic argument must be a quote literal, or a quote around a "
      "polymorphic word, passed directly.)" % showall(a, e))


def match_stack(p, q, elem):
  """Match two stack types, relating aligned items with elem(p_item, q_item)."""
  p, q = sprune(p), sprune(q)
  n = min(len(p.top), len(q.top))
  for i in range(1, n + 1):       # stacks are aligned at the top
    elem(p.top[-i], q.top[-i])
  # matching the items may have bound p.row or q.row, so prune the rests again
  prest = sprune(StackType(p.row, p.top[:len(p.top) - n]))
  qrest = sprune(StackType(q.row, q.top[:len(q.top) - n]))
  if prest.top and qrest.top:
    return match_stack(prest, qrest, elem)
  if prest.top:                   # make prest the one that is a bare row
    prest, qrest = qrest, prest
  if not qrest.top and prest.row == qrest.row:
    return
  if prest.row not in row_skolems:
    if ('r', prest.row) in ftv(qrest):
      raise ParlesTypeError("Stack depth mismatch: %s would have to contain itself"
                            % show(qrest))
    rsub[prest.row] = qrest
  elif not qrest.top and qrest.row not in row_skolems:
    rsub[qrest.row] = prest
  else:
    raise ParlesTypeError("Stack depth mismatch: %s against %s; a quantified row "
                          "variable cannot be given a particular shape" % showall(prest, qrest))


# ---------------------------------------------------------------- environments
class Binding(object):
  def __init__(self, type, word, quantified=frozenset()):
    self.type = type              # the type (for a word, its stack effect)
    self.word = word              # True: runs on reference; False: is pushed
    self.quantified = quantified  # generalised variables
    self.used = False             # has it been referenced?


class Env(object):
  def __init__(self, parent=None, table=None):
    self.parent = parent
    self.table = table or {}

  def lookup(self, name):
    e = self
    while e is not None:
      if name in e.table:
        return e.table[name]
      e = e.parent
    return None

  def extend(self, table):
    return Env(self, table)

  def free(self):
    acc, e = set(), self
    while e.parent is not None:   # the outermost table holds only closed built-ins
      for b in e.table.values():
        acc |= ftv(b.type) - b.quantified
      e = e.parent
    return acc


def builtin_env(typetable):
  return Env(None, {k: Binding(t, True, frozenset(ftv(t))) for k, t in typetable.items()})


def generalizable(t, env):
  return frozenset(ftv(t) - env.free())


# ---------------------------------------------------------------- annotations
def annot(t, names, bound=None):
  """Convert a parsed annotation into a type.

  `names` holds the variables named so far in the annotation's scope and is
  extended as new names are met; `bound` holds those of enclosing foralls.
  Row variables are named by an ordinary word, value type variables by a word
  beginning with ', and each `any` is a separate anonymous variable."""
  bound = bound or {}

  def var(key):
    if key in bound:
      return bound[key]
    if key not in names:
      names[key] = fresh()
    return names[key]

  if t is None:
    return fresh()
  if isinstance(t, StackType):
    return StackType(var(('r', t.row)), [annot(x, names, bound) for x in t.top])
  if isinstance(t, FuncType):
    return FuncType(annot(t.input, names, bound), annot(t.output, names, bound))
  if isinstance(t, Forall):
    inner = dict(bound)
    for key in t.vars:
      inner[key] = fresh()
    return Forall(frozenset((k, inner[(k, n)]) for k, n in t.vars),
                  annot(t.body, names, inner))
  if isinstance(t, AtomType):
    if t.val == 'any':
      return fresh()
    if t.val.startswith("'"):
      return var(('v', t.val))
  return t


# ---------------------------------------------------------------- inference
def produce(t):
  row = fresh()
  return FuncType(StackType(row, []), StackType(row, [t]))


def identity():
  row = fresh()
  return FuncType(StackType(row, []), StackType(row, []))


def then(f, g):
  """The effect of running f and then g."""
  match_stack(f.output, g.input, subsume)
  return FuncType(f.input, g.output)


def scope_effect(node, env, records, let=None):
  """Stack effect of a scope: popping its arguments, then running its body.
  `let`, if given, is the binding for the first argument, which is not
  popped (see infer_let)."""
  names, table, argtypes = {}, {}, []
  for i, a in enumerate(node.args):
    if i == 0 and let is not None:
      b = let
    else:
      t = annot(a.type, names)
      argtypes.append(t)
      if isinstance(t, Forall):
        b = Binding(t.body, True, t.vars)
      else:
        b = Binding(t, isinstance(t, FuncType))
    table[a.val] = b
    records.append((a, b))
  body = infer(node.body, env.extend(table), records)
  inp = sprune(body.input)
  if isinstance(node, Paren) and len(inp.top) > 0:
    raise ParlesTypeError("Paren bodies cannot require arguments")
  return FuncType(StackType(inp.row, inp.top + argtypes[::-1]), body.output)


RECURSION_PASSES = 8


def infer_let(quote, binder, env, records):
  """A quote followed immediately by the scope that binds it: the definition
  of a word.  The word's type is worked out along with the rest of its group
  when the first definition of the group is reached."""
  if id(binder) not in solved:
    solve_group(letchain(quote, binder), env, records)
  return scope_effect(binder, env, records, let=solved.pop(id(binder)))


def references(node, acc=None):
  """The names of the words used in a piece of code."""
  acc = set() if acc is None else acc
  if isinstance(node, Word):
    acc.add(node.val)
  elif isinstance(node, Sequence):
    references(node.left, acc)
    references(node.right, acc)
  elif isinstance(node, Scope):
    references(node.body, acc)
  return acc


def components(deps):
  """Strongly connected components of a graph given as a list of successor
  sets, each component a list of nodes, with every component after the ones
  it leads to (Tarjan's algorithm)."""
  index, low, stack, out = {}, {}, [], []

  def visit(v):
    index[v] = low[v] = len(index)
    stack.append(v)
    for w in sorted(deps[v]):
      if w not in index:
        visit(w)
        low[v] = min(low[v], low[w])
      elif w in stack:
        low[v] = min(low[v], index[w])
    if low[v] == index[v]:
      comp = []
      while not comp or comp[-1] != v:
        comp.append(stack.pop())
      out.append(sorted(comp))
  for v in range(len(deps)):
    if v not in index:
      visit(v)
  return out


def solve_group(chain, env, records):
  """Find the types of a group of word definitions (see ParlesAST.letchain).

  The words are in scope in each other's quotes.  The group is split into
  sets of words that really do depend on each other, and the sets are solved
  one at a time, each after the ones it uses, so that a word is as
  polymorphic as it can be wherever it is merely used and not recursed
  into."""
  names = [b.args[0].val for _, b in chain]
  position = {n: i for i, n in enumerate(names)}
  deps = [{position[n] for n in references(q) if n in position} for q, _ in chain]
  for comp in components(deps):
    lets = solve_component([chain[i] for i in comp], env, records)
    for i, let in zip(comp, lets):
      solved[id(chain[i][1])] = let
    env = env.extend({names[i]: let for i, let in zip(comp, lets)})


def solve_component(members, env, records):
  """Types for words that are defined in terms of each other (or one word,
  recursive or not).  Returns their Bindings.

  Each word is polymorphic inside the quotes as well as after them: a
  recursive call usually happens with more on the stack than the outer call
  had, so it needs its own row at least.

  A declared type is a signature.  The word has exactly that type, in the
  quotes and after them, and its quote must be at least as general as it
  says.

  The types of the other words are found by iteration.  The quotes are first
  checked with nothing assumed about those words, which gives a candidate
  type for each; they are then checked again assuming the candidates, and
  the candidates are accepted once every quote is seen to have its
  candidate type under those assumptions.  (The earlier passes only supply
  guesses.  The accepting pass is an ordinary check of the quotes against
  assumed signatures.)"""
  sigs, guesses = {}, {}
  for i, (quote, binder) in enumerate(members):
    arg = binder.args[0]
    if arg.type is not None:
      names = {}
      sig = annot(arg.type, names)
      declared = {(k, v) for (k, _), v in names.items()}
      if isinstance(sig, Forall):
        declared |= sig.vars
        sig = sig.body
      sigs[i] = Forall(frozenset(declared), sig)
    else:
      anyin, anyout = fresh(), fresh()
      guesses[i] = Forall(frozenset([('r', anyin), ('r', anyout)]),
                          FuncType(StackType(anyin, []), StackType(anyout, [])))

  saved = dict(vsub), dict(rsub)
  for _ in range(RECURSION_PASSES):
    # each pass starts again from the substitution as it was on entry
    vsub.clear(); vsub.update(saved[0])
    rsub.clear(); rsub.update(saved[1])
    inner, settled = [], True
    assumed = dict(sigs)
    assumed.update(guesses)
    recs = [Binding(assumed[i].body, True, assumed[i].vars) for i in range(len(members))]
    inside = env.extend({b.args[0].val: rec for (_, b), rec in zip(members, recs)})
    types = [scope_effect(quote, inside, inner) for quote, _ in members]
    # (only now is it known which of the words were referred to)
    for i, qt in enumerate(types):
      qt = resolve(qt)
      found = Forall(generalizable(qt, env), qt)
      if i in sigs:
        check_poly(found, sigs[i])
      elif not recs[i].used:
        guesses[i] = found          # not recursive after all: nothing was assumed
      else:
        try:
          check_poly(found, guesses[i])
        except ParlesTypeError:
          guesses[i] = found
          settled = False
    if settled:
      records.extend(inner)
      lets = []
      for i in range(len(members)):
        if i in sigs:
          sig = sigs[i]
          lets.append(Binding(sig.body, True, sig.vars | generalizable(sig.body, env)))
        else:
          lets.append(Binding(guesses[i].body, True, guesses[i].vars))
      return lets
  stuck = ', '.join(b.args[0].val.split(':')[0] for i, (_, b) in enumerate(members) if i in guesses)
  raise ParlesTypeError("Cannot infer a type for the recursive word(s) %s; declare one" % stuck)


def infer(node, env, records):
  if node is None:
    return identity()
  if isinstance(node, Literal):
    return produce(node.type)
  if isinstance(node, Word):
    b = env.lookup(node.val)
    if b is None:
      raise ParlesTypeError("Unbound word: " + node.val)
    b.used = True
    t = instantiate(b.quantified, b.type)
    return t if b.word else produce(t)
  if type(node) is Seq:
    items, acc, i = flat(node), identity(), 0
    while i < len(items):
      if i + 1 < len(items) and islet(items[i], items[i + 1]):
        acc = then(acc, infer_let(items[i], items[i + 1], env, records))
        i += 2
      else:
        acc = then(acc, infer(items[i], env, records))
        i += 1
    return acc
  if isinstance(node, Pipe):
    l, r = infer(node.left, env, records), infer(node.right, env, records)
    if len(sprune(l.output).top) != len(sprune(r.input).top):
      raise ParlesTypeError("Pipe mismatch")
    return then(l, r)
  if isinstance(node, Method):
    l = infer(node.left, env, records)
    if len(sprune(l.input).top) > 0:
      raise ParlesTypeError("Receiver expression cannot require arguments")
    if len(sprune(l.output).top) != 1:
      raise ParlesTypeError("Receiver expression must produce a single output")
    r = infer(node.right, env, records)
    if len(sprune(r.input).top) == 0:
      raise ParlesTypeError("Method calls must take at least one argument (the receiver)")
    return then(l, r)
  if isinstance(node, Quote):
    qt = scope_effect(node, env, records)
    qvars = generalizable(qt, env)
    return produce(Forall(qvars, qt) if qvars else qt)
  if isinstance(node, Scope):
    return scope_effect(node, env, records)
  raise ParlesTypeError("Unknown AST Node: " + str(node))


# ---------------------------------------------------------------- display
class Namer(object):
  def __init__(self):
    self.names = {}

  def name(self, key, alphabet):
    if key not in self.names:
      n = sum(1 for k in self.names if k[0] == key[0])
      self.names[key] = alphabet[n] if n < len(alphabet) else alphabet[0] + str(n)
    return self.names[key]

  def show(self, t):
    if isinstance(t, StackType):
      return ' '.join([self.name(('r', t.row), "RSTUVW")] + [self.show(x) for x in t.top])
    if isinstance(t, FuncType):
      return '(' + self.show(t.input) + ' -> ' + self.show(t.output) + ')'
    if isinstance(t, Forall):
      body = self.show(t.body)
      qs = [("'" if k[0] == 'v' else '') + self.names[k] for k in qorder(t, True) if k in self.names]
      return '(forall ' + ' '.join(qs) + ' . ' + body[1:] if qs else body
    if isinstance(t, (TypeVar, Skolem)):
      return "'" + self.name(('v', t), "abcdefgh")
    return str(t)


def show(t):
  """A type in source syntax: stacks top last, variables renamed."""
  return Namer().show(resolve(t))


def showall(*ts):
  """Several types shown with consistent variable names."""
  namer = Namer()
  return tuple(namer.show(resolve(t)) for t in ts)


# ---------------------------------------------------------------- entry point
def typecheck(node, env):
  """Check a program against an Env from builtin_env().  Returns the
  program's stack effect.

  As a side effect each binder's .type is set for the code generator, which
  calls a variable iff its .type is a FuncType and pushes it otherwise."""
  reset()
  records = []
  t = resolve(infer(node, env, records))
  for arg, b in records:
    rt = resolve(b.type)
    if b.word:
      arg.type = rt
    else:
      arg.type = None if isinstance(rt, (FuncType, Forall, TypeVar)) else rt
  return t
