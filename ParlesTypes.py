from collections import namedtuple

# Stack types hold their items bottom-to-top: StackType.top[-1] is the top of
# the stack.  Source syntax and printed types are written the same way: the
# row variable, which stands for whatever lies under the rest, then the items
# with the top one last.  A signature therefore reads in the opposite order to
# a call, whose first argument is the last to be pushed:
#   if : (A (A -> B) (A -> B) bool -> B)      if cond [then] [else]


class TypeVar(str):
  """A type variable.  Used both for value types and as the row of a stack."""
  pass


class Skolem(str):
  """A rigid value type: equal only to itself (see ParlesTypeChecker)."""
  pass


class AtomType():
  def __init__(self, val):
    self.val = val

  def __repr__(self):
    return self.val

  def __eq__(self, other):
    return isinstance(other, AtomType) and self.val == other.val

  def __ne__(self, other):
    return not self == other

  def __hash__(self):
    return hash(('atom', self.val))


class StackType(namedtuple('StackType', ['row', 'top'])):
  def __repr__(self):
    return ' '.join([str(self.row)] + [str(t) for t in self.top])


class FuncType(namedtuple('FuncType', ['input', 'output'])):
  def __repr__(self):
    return '(' + str(self.input) + ' -> ' + str(self.output) + ')'


class Forall(namedtuple('Forall', ['vars', 'body'])):
  """A polymorphic function type.  `vars` is a frozenset of (kind, name)
  pairs, kind 'r' for a row variable and 'v' for a value type variable;
  `body` is a FuncType."""
  def __repr__(self):
    names = sorted(str(n) for _, n in self.vars)
    return '(forall ' + ' '.join(names) + ' . ' + str(self.body)[1:]
