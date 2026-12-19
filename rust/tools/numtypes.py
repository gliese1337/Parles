"""Rewrites Parles text from the time when the one type of numbers was `num` to now, when the
types of numbers are i8 ... u64, f32 and f64 and what was `num` is `i64`.

    python3 numtypes.py src < old.par > new.par     the types of a program
    python3 numtypes.py msg < text                  every `num` in a message or a printed type
    python3 numtypes.py lines < programs.txt        `src` for each line by itself (programs
                                                    for the fuzzing tools, one to a line)

In a program a type is what follows a `:` (other than the `:` after a field name in a
#struct) and what is in the body of a #type declaration; there `num` becomes `i64`.  A word,
a variable or a constructor that happens to be called `num` is left as it is, and so is the
name of a field.  Nothing else of the text changes, so a program with no written types is
its own conversion."""
import re, sys

TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"?|#;|#[\[({]|[-+]?\d[\d_]*\.\d[^\s\[\]{}()\\!|:;."]*|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+', re.S)
OLD, NEW = 'num', 'i64'

def tokens(src):
    return [(m.group(), m.start(), m.end()) for m in TOKEN.finditer(src)]

def close_of(toks, i):
    """index of the bracket that closes the `(` at i, if the brackets between are only ( )"""
    depth = 0
    for j in range(i, len(toks)):
        t = toks[j][0]
        if t == '(': depth += 1
        elif t == ')':
            depth -= 1
            if depth == 0: return j
        elif t in ('[', ']', '{', '}', '#(', '#[', '#{', ';') or t.startswith('"'):
            return None
    return None

def convert_src(src):
    toks = tokens(src); n = len(toks); hits = []; brackets = []; i = 0
    def group(i):
        """every `num` of the bracket that opens at i; the index of its end"""
        j = close_of(toks, i)
        if j is None: return i
        hits.extend(k for k in range(i + 1, j) if toks[k][0] == OLD)
        return j
    while i < n:
        t = toks[i][0]
        if t == '#type':
            # the head, then either `: type` (a word's type, which the `:` below sees) or the
            # body in braces: constructors with the types of their fields, or fields `name :
            # type`.  The first word of each alternative is the constructor's name
            k = i + 1
            if k < n and toks[k][0] == '(':
                c = close_of(toks, k); k = c + 1 if c is not None else k + 1
            else: k += 1
            if k < n and toks[k][0] == '{':
                k += 1; first = True
                while k < n and toks[k][0] != '}':
                    w = toks[k][0]
                    if w == '(': k = group(k)
                    elif w in ('{', '[', ';'): break
                    elif w == '|': first = True; k += 1; continue
                    elif w == OLD and not first and not (k + 1 < n and toks[k + 1][0] == ':'): hits.append(k)
                    first = False
                    k += 1
            i = k; continue
        if t in ('(', '[', '{', '#(', '#[', '#{'):
            struct = t == '{' and i >= 2 and toks[i - 2][0] == '#struct'
            brackets.append('struct' if struct else t)
        elif t in (')', ']', '}'):
            if brackets: brackets.pop()
        elif t == ':':
            prev = toks[i - 1][0] if i else ''
            before = toks[i - 2][0] if i > 1 else ''
            word = bool(prev) and TOKEN.fullmatch(prev) is not None and prev[0] not in '"()[]{}\\!|:;.#λ' or prev.startswith('#') and len(prev) > 1 and prev not in ('#;', '#(', '#[', '#{')
            field = brackets and brackets[-1] == 'struct' and word and before not in ('\\', '!')
            if not field and i + 1 < n:
                if toks[i + 1][0] == '(': i = group(i + 1)
                elif toks[i + 1][0] == OLD: hits.append(i + 1); i += 1
        i += 1
    out = []; pos = 0
    for k in sorted(set(hits)):
        out.append(src[pos:toks[k][1]]); out.append(NEW); pos = toks[k][2]
    out.append(src[pos:])
    return ''.join(out)

def convert_msg(msg):
    return re.sub(r"(?<![\w'#-])num(?![\w'-])", NEW, msg)

if __name__ == '__main__':
    text = sys.stdin.read()
    mode = sys.argv[1] if len(sys.argv) > 1 else ''
    if mode == 'src': sys.stdout.write(convert_src(text))
    elif mode == 'msg': sys.stdout.write(convert_msg(text))
    elif mode == 'lines': sys.stdout.write(''.join(convert_src(line) for line in text.splitlines(True)))
    else: sys.exit(__doc__)
