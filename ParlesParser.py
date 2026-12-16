from ParlesAST import Quote, Paren, Block, Word, Literal, Seq, Method, Pipe
from ParlesTypes import TypeVar, StackType, AtomType, FuncType, Forall

def checkword(wrd):
  if wrd == '->': return ('ARG_ARROW',wrd)
  try:
    return ('NUMBER',int(wrd))
  except ValueError:
    return ('WORD',wrd)

def tokenize(chars):
  stopchars = "[]{}()\\!|:;."
  whitespace = " \t\r\n"
  wrd = ""
  strmode = False
  for c in chars:
    if strmode:
      if c == '"':
        yield ('STRING',wrd)
        strmode = False
        wrd = ""
      else:
        wrd += c
    elif c in stopchars:
      if len(wrd):
        yield checkword(wrd)
        wrd = ""
      if c == '[': yield ('OPEN_QUOTE',c)
      elif c == ']': yield ('CLOSE_QUOTE',c)
      elif c == '(': yield ('OPEN_PAREN',c)
      elif c == ')': yield ('CLOSE_PAREN',c)
      elif c == '{': yield ('OPEN_BLOCK',c)
      elif c == '}': yield ('CLOSE_BLOCK',c)
      elif c == ';': yield ('SEQ',c)
      elif c == '|': yield ('PIPE',c)
      elif c == '.': yield ('METHOD',c)
      elif c == '\\': yield ('LAMBDA',c)
      elif c == '!': yield ('BIND',c)
      elif c == ':': yield ('TYPE',c)
    elif c in whitespace:
      if len(wrd):
        yield checkword(wrd)
        wrd = ""
    elif c == '"':
      strmode = True
    else:
      wrd += c
  if strmode:
    raise Exception("Unclosed String")
  if len(wrd):
    yield checkword(wrd)

  while True:
    yield ("EOF","EOF")

def args_body(tokenizer):
  body, (type, val) = parseLine(tokenizer)
  if type == 'ARG_ARROW':
    args = body
    body, (type, val) = parseLine(tokenizer)
  else:
    args = []
  return args, body, type, val

def parseQuote(tokenizer):
  args, body, type, val = args_body(tokenizer)
  if type != 'CLOSE_QUOTE':
    raise Exception("Expected ']', saw '"+str(val)+"'")
  return Quote(args,body)

def parseParen(tokenizer):
  args, body, type, val = args_body(tokenizer)
  if type != 'CLOSE_PAREN':
    raise Exception("Expected ')', saw '"+str(val)+"'")
  return Paren(args,body)

def parseBlock(tokenizer):
  args, body, type, val = args_body(tokenizer)
  if type != 'CLOSE_BLOCK':
    raise Exception("Expected '}', saw '"+str(val)+"'")
  return Block(args,body)

# Type declarations
#
#   type  := name | func
#   func  := '(' ['forall' var+ '.'] stack '->' stack ')'
#   stack := rowvar (name | func)*
#
# A stack is written as it is stored (see ParlesTypes): its row variable,
# which is what lies under the rest, then its items from the bottom one to
# the top one.  A name beginning with ' is a value type
# variable; `any` is an anonymous one.  Both are left as AtomTypes here and
# given their meaning by the type checker, which knows their scope.

def isvaluevar(name):
  return name.startswith("'")

def parseStack(tokenizer, first=None):
  type, val = first if first is not None else next(tokenizer)
  if type != 'WORD' or isvaluevar(val):
    raise Exception("Missing Row Variable")
  rowvar = TypeVar(val)
  typelist = []
  type, val = next(tokenizer)
  while True:
    if type == 'WORD':
      typelist.append(AtomType(val))
    elif type == 'OPEN_PAREN':
      typelist.append(parseFunc(tokenizer))
    else:
      return StackType(rowvar, typelist), (type, val)
    type, val = next(tokenizer)

def parseFunc(tokenizer):
  first = next(tokenizer)
  quantified = None
  if first == ('WORD', 'forall'):
    quantified = []
    type, val = next(tokenizer)
    while type == 'WORD':
      quantified.append(('v' if isvaluevar(val) else 'r', val))
      type, val = next(tokenizer)
    if type != 'METHOD' or len(quantified) == 0:
      raise Exception("Invalid type declaration: expected 'forall <vars> .'")
    first = None
  t1, (type, _) = parseStack(tokenizer, first)
  if type != 'ARG_ARROW':
    raise Exception("Invalid type declaration: expected '->'")
  t2, (type, _) = parseStack(tokenizer)
  if type != 'CLOSE_PAREN':
    raise Exception("Invalid type declaration: expected ')'")
  ftype = FuncType(t1, t2)
  if quantified is not None:
    return Forall(frozenset(quantified), ftype)
  return ftype

def parseType(tokenizer):
  type, val = next(tokenizer)
  if type == 'WORD':
    return AtomType(val)
  if type == 'OPEN_PAREN':
    return parseFunc(tokenizer)
  raise Exception("Invalid type declaration: "+str(val))

def parseLambda(prefline, tokenizer):
  type, val = next(tokenizer)
  if type != 'WORD':
    raise Exception("Missing lambda argument: "+str(val))
  arg = Word(val)

  tok = next(tokenizer)
  if tok[0] == 'TYPE':
    arg.type = parseType(tokenizer)
    tok = None

  # the bound value is the rest of this line; the variable's scope is
  # everything that executes after it: whatever was written to its left on
  # this line, then the lines that follow the semicolon.
  value, tok = parseLine(tokenizer, tok, stops=['SEQ'])
  body = prefline
  if tok[0] == 'SEQ':
    rest, tok = parseLine(tokenizer)
    if body is None: body = rest
    elif rest is not None: body = Seq(body, rest)
  return Seq(value, Block([arg],body)), tok

def nodeify(line):
  if len(line) == 0:
    return None
  if len(line) == 1:
    return line[0]
  return Seq(line[-1],nodeify(line[:-1]))

def parseLine(tokenizer, tok=None, stops=()):
  close_types=['CLOSE_QUOTE', 'CLOSE_BLOCK', 'CLOSE_PAREN', 'EOF']
  line = []
  if tok is None: tok = next(tokenizer)
  while True:
    type, val = tok
    if (type in close_types) or (type in stops):
      return nodeify(line), tok
    if type == 'ARG_ARROW':
      return line, tok

    if type == 'WORD':
      line.append(Word(val))
    elif type == 'NUMBER':
      line.append(Literal(val,AtomType('num')))
    elif type == 'STRING':
      line.append(Literal(val,AtomType('str')))
    elif type == 'OPEN_QUOTE':
      line.append(parseQuote(tokenizer))
    elif type == 'OPEN_PAREN':
      line.append(parseParen(tokenizer))
    elif type == 'OPEN_BLOCK':
      line.append(parseBlock(tokenizer))
    elif type == 'TYPE':
      if len(line) == 0:
        raise Exception("Nothing to type")
      line[-1].type = parseType(tokenizer)
    elif type == 'LAMBDA' or type == 'BIND':
      node, tok = parseLambda(nodeify(line), tokenizer)
      line = [node]
      continue
    elif type == 'SEQ':
      right, tok = parseLine(tokenizer)
      if len(line) == 0:
        line = [right] if right is not None else []
      elif right is not None:
        line = [Seq(nodeify(line),right)]
      continue
    elif type == 'PIPE':
      right, tok = parseLine(tokenizer, stops = ['SEQ', 'PIPE'])
      if len(line) == 0:
        line = [right] if right is not None else []
      elif right is not None:
        line = [Pipe(nodeify(line),right)]
      continue
    elif type == 'METHOD':
      if len(line) == 0:
        raise Exception("Missing method receiver")
      type, val = next(tokenizer)
      if type != "WORD":
        raise Exception("Missing method name")
      line = [Method(nodeify(line),Word(val))]
    tok = next(tokenizer)


def charIterable(input):
  if isinstance(input, str):
    for c in input: yield c
  else:
    for line in input:
      for c in line: yield c

def parse(input):
  tokenizer = tokenize(charIterable(input))
  seq, (type, val) = parseLine(tokenizer)
  #the line ends at the end of input, at a closing bracket or at an arrow;
  #here no bracket is open and no argument list has begun
  if type == 'ARG_ARROW':
    raise Exception("Unexpected '->'")
  if type != 'EOF':
    raise Exception("Unmatched '"+str(val)+"'")
  return seq
