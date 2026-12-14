from ParlesParser import parse
from ParlesSimplify import flatten, simplify
from ParlesCodegen import codegen
from ParlesBuiltins import typetable
from ParlesTypeChecker import typecheck, builtin_env

topenv = builtin_env(typetable)

def compile(source):
  ast = simplify(parse(source))
  type = typecheck(ast,topenv)
  quots = codegen(flatten(ast))
  prog, entry = link(quots)
  return type, prog, entry

def link(quots):
  from ParlesStructs import Quotation, Instr
  qlist = [q for k, q in quots.items()]
  imap = {q.id: i for i, q in enumerate(qlist)}
  def rewritei(instr):
    d, op, (m,i), a = instr
    if op == 'clos':
      return Instr(d, op, (m,imap[i]), a)
    return instr
  def rewriteq(q):
    id, rsize, vsize, instrs, ds = q
    return Quotation(id, rsize, vsize, [rewritei(i) for i in instrs], ds)
  return [rewriteq(q) for q in qlist], imap['main']

def serialize(prog, entry):
  return str(entry)+'\n'+'\n'.join(q.serialize() for q in prog)

if __name__ == "__main__":
  import sys
  from ParlesTypeChecker import ParlesTypeError
  try:
    _, prog, entry = compile(sys.stdin)
  except ParlesTypeError as e:
    sys.exit("Type error: " + str(e))
  print(serialize(prog, entry))
