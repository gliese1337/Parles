"""Checks `#;` comments against a model of them written here, independently of the compiler.

    python3 comment_model.py REFERENCE_PARLESC PARLESC FILE

For each program of FILE (one per line, tokens separated by spaces, as gen_comments.py writes
them) the model takes the comments out, and PARLESC on the program must do exactly what
REFERENCE_PARLESC does on what is left.  Where the model says a comment is an error, PARLESC must
report that error, unless it reports an earlier syntax error.  REFERENCE_PARLESC may be the same
build: the comparison is then between the compiler's own handling of comments and the model's."""
import re, subprocess, sys, collections
old, new, path = sys.argv[1:4]
tok = re.compile(r'"[^"]*"|#;|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+')
OPS = {';', '|', '.', '\\', '!', ':', '->'}
OPEN = {'[': ']', '(': ')', '{': '}'}
CLOSE = set(OPEN.values())
class Bad(Exception): pass
def group(t, i):
    want = []
    while True:
        if i >= len(t): raise Bad("Expected '%s', saw 'EOF' in a comment" % want[-1])
        if t[i] in OPEN: want.append(OPEN[t[i]])
        elif t[i] in CLOSE:
            w = want.pop()
            if t[i] != w: raise Bad("Expected '%s', saw '%s' in a comment" % (w, t[i]))
            if not want: return i + 1
        i += 1
def thing(t, i):
    if i >= len(t): raise Bad("Nothing to comment out: '#;' before 'EOF'")
    if t[i] in OPS: return i + 1
    if t[i] in CLOSE: raise Bad("Nothing to comment out: '#;' before '%s'" % t[i])
    n = group(t, i) if t[i] in OPEN else i + 1
    if n < len(t) and t[n] == ':':
        if n + 1 < len(t) and t[n + 1] == '(': n = group(t, n + 1)
        elif n + 1 < len(t) and t[n + 1] not in OPS | CLOSE | set(OPEN) | {'#;'} and t[n + 1][0] != '"' \
                and not re.fullmatch(r'[-+]?\d+(_\d+)*', t[n + 1]): n += 2
        else: raise Bad("Invalid type declaration in a comment")
    return n
def strip(t):
    out, i = [], 0
    while i < len(t):
        if t[i] != '#;': out.append(t[i]); i += 1; continue
        k, i = 1, i + 1
        while k:
            if i < len(t) and t[i] == '#;': k += 1; i += 1
            else: i = thing(t, i); k -= 1
    return out
def run(exe, src):
    try:
        p = subprocess.run(exe.split(), input=src.encode(), capture_output=True, timeout=10)
    except subprocess.TimeoutExpired:
        print('   timeout:', src, flush=True); return ('timeout', b'', b'')
    return (p.returncode, p.stdout, p.stderr)
OPERATORS_COMMENTED = 'an operator commented out'
c = collections.Counter(); show = []
for line in open(path):
    src = line.rstrip('\n'); t = tok.findall(src)
    b = run(new, src)
    try:
        ref = strip(t)
    except Bad as e:
        if b == (1, b'', ('Syntax error: %s\n' % e).encode()): c['comment is an error: reported'] += 1
        elif b[0] == 1 and b[2].startswith(b'Syntax error'): c['comment is an error: an earlier syntax error reported'] += 1
        else: c['WRONG: comment is an error, not reported'] += 1; show.append((src, str(e), b))
        continue
    a = run(old, ' '.join(ref))
    if a != b: c['WRONG: differs from the reference on the program without its comments'] += 1; show.append((src, a, b))
    elif '#;' not in t: c['no comments: same'] += 1
    elif any(x == '#;' and y in OPS for x, y in zip(t, t[1:])): c['comments, one straight before an operator: same'] += 1
    else: c['comments: same'] += 1
print(path, sum(c.values()), 'programs')
for k, v in sorted(c.items()): print('  %5d  %s' % (v, k))
for src, want, got in show[:10]: print('   ', src, '\n       ', want, '\n       ', got)
sys.exit(1 if show else 0)
