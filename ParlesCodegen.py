from ParlesAST import Func, Word, Pop, Literal
from ParlesTypes import FuncType
from ParlesStructs import Quotation, Instr
from ParlesBuiltins import optable

# Display levels
#
# At run time every frame has an environment chain (see ARecord): the global
# environment, which holds the quotations, sits at depth 0, and each
# quotation that owns captured variables adds one environment below the one
# it was closed over.  A quotation without captured variables adds none and
# runs directly in the environment it was closed over.
#
# In this module `depth` is always the depth of the environment of the frame
# whose code is being generated, and a captured variable's `level` is the
# depth of the environment that holds it.  A captured variable is therefore
# `depth - level` links up the chain, and the global environment `depth`
# links up.

class VarRecord():
  def __init__(self,level,type,captured,index=0):
    self.level = level
    self.index = index
    self.type = type
    self.captured = captured

  def __repr__(self):
    return str((self.level, self.index, self.type, self.captured))

class SymTable():
  def __init__(self,parent=None):
    self.parent = parent
    self.table = {}

  def __contains__(self,item):
    return (item in self.table) or (item in self.parent if self.parent else False)

  def __getitem__(self,index):
    if index in self.table:
      return self.table[index]
    if self.parent and (index in self.parent):
      return self.parent[index]
    return None

  def __setitem__(self,index,value):
    if index in self.table:
      raise Exception("Symbol Table Error")
    self.table[index] = value
    return value

  def extend(self,kv):
    ntable = SymTable(self)
    ntable.table.update(kv)
    return ntable

def varmode(record, depth):
  return depth - record.level if record.captured else -1

def genword(val, depth, symtable):
  if val in symtable:
    record = symtable[val]
    mode = varmode(record, depth)
    if isinstance(record.type, FuncType): #call function
      return [Instr(('n',0), 'call', (mode,record.index), (-3,0))]
    else: #push value
      return [Instr(('s',0), 'mov', (mode,record.index), (-3,0))]
  #built-in operator
  return optable[val]

def capanalysis(fn):
  bound, used, body = fn
  cused = set()
  for node in body:
    if isinstance(node, Func):
      cused |= node.used
  lused = used - cused
  locals = [a for a in bound if a.val in lused]
  captured = [a for a in bound if a.val in cused]
  return locals, captured

def lifeanalysis(nlist,locals): #currently broken
  lset = {a.val for a in locals}
  #calculate usage ranges
  max = len(nlist)
  ltable = {v:(max,0) for v in lset}
  for i,node in enumerate(nlist):
    if (isinstance(node, Word) or isinstance(node, Pop)) and node.val in lset:
      val = node.val
      min, max = ltable[val]
      if i < min:  min = i
      if i > max: max = i
      ltable[val] = (min,max)
  #calculate equivalence sets from non-overlapping ranges
  eqlist = []
  while len(lset) > 0:
    var = lset.pop()
    min, max = ltable[var]
    isdisjoint = lambda amin, amax: amax < min or amin > max
    eqset = {v for v in lset if isdisjoint(*ltable[v])}|set([var])
    lset -= eqset
    eqlist.append(eqset)
  return eqlist

def gensymtable(quot, level, symtable):
  """level: the depth of the environment that will hold this quotation's
  captured variables, if it turns out to have any."""
  bound, _, body = quot
  #variable capture analysis
  locals, captured = capanalysis(quot)

  #local variable lifetime analysis
  #finds sets of non-overlapping variables
  #eqlist = lifeanalysis(body,locals)
  eqlist = [set([a.val]) for a in locals]

  #Assign display variable indices
  vtable = {a.val: VarRecord(level, a.type, True, index=i) for i,a in enumerate(captured)}

  #Assign local variable indices
  types = {a.val: a.type for a in locals}
  for i,eqset in enumerate(eqlist):
    ni = i+2
    for v in eqset: vtable[v] = VarRecord(level, types[v], False, index=ni)

  return len(eqlist), len(captured), symtable.extend(vtable)

def optimize(instrs):
  """Replace a push that is immediately popped with a direct move."""
  out = []
  for instr in instrs:
    dest, op, a1, a2 = instr
    if op == 'pop' and out:
      pdest, pop_, pa1, pa2 = out[-1]
      if pop_ == 'mov' and pdest[0] == 's':
        out.pop()
        if dest[0] != 'n':
          out.append(Instr(dest, 'mov', pa1, pa2))
        continue
    out.append(instr)
  return out

qid = 0
def genqid():
  global qid
  qid += 1
  return "q%d"%(qid,)

def genquot(node, depth, symtable):
  _, used, body = node

  #find the deepest environment from which we are capturing variables;
  #the closure is made over that environment
  highvars = {v for v in used if v in symtable and symtable[v].captured}
  accesslevel = max(symtable[v].level for v in highvars) if len(highvars) > 0 else 0

  #generate new symtable and get local allocation sizes
  #our own captured variables, if any, live one level below the access link
  lsize, csize, nsymtable = gensymtable(node, accesslevel+1, symtable)
  ndepth = accesslevel if csize == 0 else accesslevel+1
  skip = depth-accesslevel

  id = genqid()
  instrs, lowerqs = _codegen(body, ndepth, nsymtable)
  instrs = optimize(instrs)
  lowerqs[id] = Quotation(id, lsize+2, csize, instrs, skip)
  #quotations live in the global environment, `depth` links up
  return [Instr(('s',0), 'clos', (depth,id),(-3,0))], lowerqs

def gennode(node, depth, symtable, unset=()):
  """unset: the variables of this frame that have not been stored yet"""
  if isinstance(node, Literal): #push value
    return [Instr(('s',0), 'mov', (-2, node.val), (-3,0))],{}
  if isinstance(node, Word):
    return genword(node.val, depth, symtable),{}
  if isinstance(node, Pop):
    #since mutation is not implemented, we don't need to check the level
    #this is guaranteed to always be local
    if node.val not in symtable: #unused variable == drop
      return [Instr(('n',0), 'pop', (-3,0), (-3,0))],{}
    record = symtable[node.val]
    mode = 'v' if record.captured else 'r' #move to the captured variable display or registers
    return [Instr((mode,record.index), 'pop', (-3,0), (-3,0))],{}
  if isinstance(node, Func):
    bound, _, body = node

    #check special cases- re-use known quotations
    if len(bound) == 0:
      if len(body) == 0:
        #TODO: push the no-op function
        pass
      elif len(body) == 1:
        #check if we need to unwrap and push a quoted function
        bnode = body[0]
        #(unless the function is this quote itself or a later word of
        #its group, whose variable is not set yet)
        if isinstance(bnode, Word) and bnode.val in symtable and bnode.val not in unset:
          record = symtable[bnode.val]
          if isinstance(record.type, FuncType):
            return [Instr(('s',0), 'mov', (varmode(record, depth),record.index), (-3,0))],{}

    #generate a new quotation
    return genquot(node, depth, symtable)
  else:
    print("node:", node)
    raise Exception("Unknown AST Node Type")

def _codegen(nlist, depth, symtable):
  code, qtable = [], {}
  if not isinstance(nlist, list):
    raise Exception("Can't codegen a non-list")
  unset = {n.val for n in nlist if isinstance(n, Pop)}
  for n in nlist:
    if isinstance(n, Pop):
      unset.discard(n.val)
    c, q = gennode(n, depth, symtable, unset)
    code += c
    qtable.update(q)
  return code, qtable

def codegen(main):
  global qid
  qid = 0
  #main is closed over the global environment (depth 0)
  lsize, csize, symtable = gensymtable(main, 1, SymTable())
  depth = 0 if csize == 0 else 1
  code, qtable = _codegen(main.body, depth, symtable)
  main = Quotation('main', lsize+2, csize, code, 0)
  qtable['main'] = main
  return qtable
