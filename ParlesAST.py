from collections import namedtuple

class Scope():
  def __init__(self, args, body):
    self.type = None
    self.id = ""
    self.args = args
    self.body = body
    
  def __iter__(self):
    yield self.args
    yield self.body

def rep_scope(args, body):
  return (' '.join(map(str,args)) + " -> " if len(args) else "") \
      + (str(body) if body else "")

class Quote(Scope):
  def __repr__(self):
    return "["+rep_scope(self.args, self.body)+"]"

class Paren(Scope):
  def __repr__(self):
    return "("+rep_scope(self.args, self.body)+")"
    
class Block(Scope):
  def __repr__(self):
    return "{"+rep_scope(self.args, self.body)+"}"

class Word():
  def __init__(self,val,type=None):
    self.val = val
    self.type = type

  def __repr__(self):
    return self.val + (': ' + str(self.type) if self.type else "")

class Literal():
  def __init__(self,val,type=None):
    self.val = val
    self.type = type
    
  def __repr__(self):
    if self.type.val == 'str':
      return '"'+str(self.val)+'"'
    return str(self.val)

class Sequence():
  def __init__(self, left, right, id = ""):
    self.left = left
    self.right = right
    self.id = id
    self.type = None
    
  def __iter__(self):
    yield self.left
    yield self.right
  
class Pipe(Sequence):
  def __repr__(self):
    return "{"+str(self.left)+" | "+str(self.right)+"}"
    
class Seq(Sequence):
  def __repr__(self):
    return str(self.right)+" "+str(self.left)

class Method(Sequence):
  def __repr__(self):
    return "{"+str(self.left)+" ."+str(self.right)+"}"

def flat(node):
  """The members of a chain of plain Seq nodes, in execution order."""
  if type(node) is Seq:
    return flat(node.left) + flat(node.right)
  return [node]

def islet(node, nxt):
  """Is `node` a quote that the scope `nxt`, which runs straight after it,
  binds to its first argument?  This is what `\\name [...]` parses to.  Such a
  name is a word: it runs when referenced, its type is generalised, and it is
  in scope inside the quote as well as in the scope that binds it."""
  from ParlesTypes import FuncType, Forall
  return isinstance(node, Quote) and isinstance(nxt, (Block, Paren)) \
     and len(nxt.args) > 0 \
     and (nxt.args[0].type is None or isinstance(nxt.args[0].type, (FuncType, Forall)))

def letchain(quote, binder):
  """The group of word definitions that starts with this one: the
  (quote, binder) pairs of `\\f [...]; \\g [...]; ...` for as long as each
  definition is followed directly by the next, with nothing run in between.
  The words of a group are in scope in each other's quotes, so they can be
  mutually recursive."""
  chain = [(quote, binder)]
  while len(binder.args) == 1 and binder.body is not None:
    items = flat(binder.body)
    if len(items) < 2 or not islet(items[0], items[1]):
      break
    quote, binder = items[0], items[1]
    chain.append((quote, binder))
  return chain

Pop = namedtuple('Pop',['val','type'])
Func = namedtuple('Func',['vars','used','body'])