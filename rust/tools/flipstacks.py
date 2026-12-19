"""Rewrites Parles text between stacks written top first, as types were from the move to
Python 3 until signatures were put back the way the language was designed, and stacks written
top last, as they are now: (A bool (A -> B) (A -> B) -> B) becomes (A (A -> B) (A -> B) bool -> B).
The change is its own inverse.

    python3 flipstacks.py src < old.par > new.par     the types of a program
    python3 flipstacks.py msg < text                  every bracketed function type in a
                                                      message or a printed type

In a program a type is what follows a `:` (other than the `:` after a field name in a
#struct) and what is in the body of a #type declaration; argument lists, which are written in
the order of a call, are left alone.  A `#;` stays with what it comments out."""
import re, sys

TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"?|#;|#[\[({]|[-+]?\d[\d_]*\.\d[^\s\[\]{}()\\!|:;."]*|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+', re.S)
ARROWS = ('->', '→')
FORALL = ('forall', '∀')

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

def flip_group(src, toks, i):
    """the text of the bracket that opens at token i with its stacks turned round, and the
    index of its closing bracket; None if it does not close"""
    j = close_of(toks, i)
    if j is None: return None
    elems = []                      # (token text or None for a group, text, start, end)
    k = i + 1
    while k < j:
        if toks[k][0] == '(':
            text, e = flip_group(src, toks, k)
            elems.append((None, text, toks[k][1], toks[e][2])); k = e + 1
        else:
            elems.append((toks[k][0], toks[k][0], toks[k][1], toks[k][2])); k += 1
    # a `#;` comments out what follows it and stays with it
    merged = []
    for e in elems:
        if merged and merged[-1][0] == '#;' and merged[-1][4]:
            c = merged.pop()
            merged.append(('#; ' + (e[0] or '()'), c[1] + src[c[3]:e[2]] + e[1], c[2], e[3], False))
        else:
            merged.append(e + (e[0] == '#;',))
    elems = merged
    texts = [e[1] for e in elems]
    arrows = [n for n, e in enumerate(elems) if e[0] in ARROWS]
    if len(arrows) == 1:
        a = arrows[0]; start = 0
        if elems and elems[0][0] in FORALL:
            dots = [n for n in range(a) if elems[n][0] == '.']
            start = dots[0] + 1 if dots else a
        for lo, hi in ((start + 1, a), (a + 2, len(elems))):     # the items after each row
            texts[lo:hi] = texts[lo:hi][::-1]
    out = ['(']; pos = toks[i][2]
    for e, text in zip(elems, texts):
        out.append(src[pos:e[2]]); out.append(text); pos = e[3]
    out.append(src[pos:toks[j][1]]); out.append(')')
    return ''.join(out), j

def apply(src, toks, edits):
    out = []; pos = 0
    for i, j, text in edits:
        out.append(src[pos:toks[i][1]]); out.append(text); pos = toks[j][2]
    out.append(src[pos:])
    return ''.join(out)

def flip_src(src):
    toks = tokens(src); edits = []; brackets = []; i = 0; n = len(toks)
    def group(i):
        r = flip_group(src, toks, i)
        if r is None: return i
        edits.append((i, r[1], r[0])); return r[1]
    while i < n:
        t = toks[i][0]
        if t == '#type':
            # the head, then the body in braces: every bracket of the body is a type
            k = i + 1
            if k < n and toks[k][0] == '(':
                c = close_of(toks, k); k = c + 1 if c is not None else k + 1
            else: k += 1
            if k < n and toks[k][0] == '{':
                k += 1
                while k < n and toks[k][0] != '}':
                    if toks[k][0] == '(': k = group(k)
                    elif toks[k][0] in ('{', '[', ';'): break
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
            if not field and i + 1 < n and toks[i + 1][0] == '(':
                i = group(i + 1)
        i += 1
    return apply(src, toks, edits)

def flip_msg(msg):
    m = re.match(r'(.*?Stack depth mismatch: )(.*?)( would have to contain itself)(.*)', msg, re.S)
    if m:
        inner = flip_msg('(' + m.group(2) + ' -> X)')
        return flip_msg(m.group(1)) + inner[1:-len(' -> X)')] + m.group(3) + flip_msg(m.group(4))
    m = re.match(r'(.*?Stack depth mismatch: )(.*?)( against )(.*?)(; a quantified)(.*)', msg, re.S)
    if m:
        bare = lambda t: flip_msg('(' + t + ' -> X)')[1:-len(' -> X)')]
        return flip_msg(m.group(1)) + bare(m.group(2)) + m.group(3) + bare(m.group(4)) + m.group(5) + flip_msg(m.group(6))
    toks = tokens(msg); edits = []; i = 0
    while i < len(toks):
        if toks[i][0] == '(':
            r = flip_group(msg, toks, i)
            if r is not None:
                edits.append((i, r[1], r[0])); i = r[1]
        i += 1
    return apply(msg, toks, edits)

def canon(msg):
    """type variables renamed in order of appearance"""
    names = {}
    def rename(m):
        kind = 'v' if m.group().startswith("'") else 'r'
        key = (kind, m.group())
        if key not in names: names[key] = '%s%d' % ("'v" if kind == 'v' else 'R', sum(1 for k in names if k[0] == kind))
        return names[key]
    return re.sub(r"'[a-h]\d*(?![\w'])|(?<![\w'])[R-W]\d*(?![\w'])", rename, msg)

def unlisted(msg):
    """without the lists of quantified variables"""
    return re.sub(r"(forall|∀)[^.()<]*\.", "forall .", msg)

def lists_in_order(msg):
    """is every list of quantified variables in the order the variables are first written after it?"""
    for m in re.finditer(r"(?:forall|∀)([^.()<]*)\.", msg):
        listed = m.group(1).split()
        seen = []
        for t in re.findall(r"[^\s()]+", msg[m.end():]):
            if t in listed and t not in seen: seen.append(t)
        if seen != listed: return False
    return True

if __name__ == '__main__':
    text = sys.stdin.read()
    sys.stdout.write(flip_src(text) if sys.argv[1] == 'src' else flip_msg(text))
