from collections import defaultdict
from ParlesAST import Word, Sequence, Seq, Scope, flat, islet, letchain

# Gives every bound variable a name of its own, name:N, and renames the
# references to it.  A colon cannot occur in a source word, so a renamed
# variable can never collide with another variable or with an unbound word.
#
# This is also where the scope of a variable is decided.  An argument is in
# scope in the body of the scope that binds it.  A word bound directly to a
# quote (see ParlesAST.islet) is additionally in scope inside that quote, so
# that the quote can call itself, and inside the quotes of the other words of
# its group of definitions (see ParlesAST.letchain), so that they can call
# each other.  Where two words of a group have the same name, a quote sees
# its own word under that name, and otherwise the later one.

class VarTable():
  def __init__(self,parent):
    self.parent = parent
    self.table = {}
    self.counts = defaultdict(int) if parent is None else parent.counts
    #names chosen in advance for words that are referenced before their binder
    self.prenamed = {} if parent is None else parent.prenamed

  def __contains__(self,item):
    return (item in self.table) or (item in self.parent if self.parent else False)

  def __getitem__(self,index):
    if index in self.table:
      return self.table[index]
    if self.parent and (index in self.parent):
      return self.parent[index]
    return index

  def __setitem__(self,index,value):
    if index in self.table:
      raise Exception("Variable bound twice in one scope: "+index)
    self.table[index] = value
    return value

  def genvar(self, index):
    count = self.counts[index]
    self.counts[index] += 1
    return index + ':' + str(count)

  def add(self,index):
    self[index] = self.genvar(index)

def scopetable(node, vtable):
  if len(node.args) == 0:
    return vtable
  nvtable = VarTable(vtable)
  for i, a in enumerate(node.args):
    if i == 0 and id(node) in vtable.prenamed:
      nvtable[a.val] = vtable.prenamed[id(node)]
    else:
      nvtable.add(a.val)
  return nvtable

def varyscope(node, nvtable):
  args = [Word(nvtable[a.val],a.type) for a in node.args]
  body = _alphavary(node.body, nvtable)
  return node.__class__(args, body)

def chain(items):
  """Rebuild a Seq chain from its members in execution order."""
  if len(items) == 1:
    return items[0]
  return Seq(items[0], chain(items[1:]))

def _alphavary(node, vtable):
  if isinstance(node, Word):
    val = node.val
    if val in vtable:
      return Word(vtable[val],node.type)
    return node
  if type(node) is Seq:
    items, out, i = flat(node), [], 0
    while i < len(items):
      if i+1 < len(items) and islet(items[i], items[i+1]):
        quote, binder = items[i], items[i+1]
        #name this word and the rest of its group now: the quote may refer
        #to any of them, and the later ones are bound further in
        group = letchain(quote, binder)
        for _, b in group:
          if id(b) not in vtable.prenamed:
            vtable.prenamed[id(b)] = vtable.genvar(b.args[0].val)
        nvtable = scopetable(binder, vtable)
        #inside the quote only the words of the group are added to the scope
        qvtable = VarTable(vtable)
        for _, b in group[1:] + group[:1]:
          qvtable.table[b.args[0].val] = vtable.prenamed[id(b)]
        out.append(_alphavary(quote, qvtable))
        out.append(varyscope(binder, nvtable))
        i += 2
      else:
        out.append(_alphavary(items[i], vtable))
        i += 1
    return chain(out)
  if isinstance(node, Sequence):
    left = _alphavary(node.left, vtable)
    right = _alphavary(node.right, vtable)
    return node.__class__(left, right)
  if isinstance(node, Scope):
    return varyscope(node, scopetable(node, vtable))
  return node

def alphavary(node):
  return _alphavary(node, VarTable(None))
