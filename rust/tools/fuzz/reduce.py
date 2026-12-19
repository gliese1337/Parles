"""Cuts a failing program down to a small one that still fails, by taking tokens out.

    python3 reduce.py crash PARLESC FILE           the first program of FILE that PARLESC neither
                                                   compiles nor rejects
    python3 reduce.py differ OLD NEW FILE          the first program of FILE on which the two
                                                   builds differ

FILE holds one program per line (what diff.py and crashes.py read).  Prints the small program."""
import re, subprocess, sys

def run(exe, src):
    try:
        p = subprocess.run(exe.split(), input=src.encode(), capture_output=True, timeout=60)
    except subprocess.TimeoutExpired:
        return ('timeout', b'', b'')
    return (p.returncode, p.stdout, p.stderr)

if len(sys.argv) == 4 and sys.argv[1] == 'crash':
    fails = lambda src: run(sys.argv[2], src)[0] not in (0, 1)
elif len(sys.argv) == 5 and sys.argv[1] == 'differ':
    fails = lambda src: run(sys.argv[2], src) != run(sys.argv[3], src)
else:
    sys.exit(__doc__)

token = re.compile(r'"[^"]*"|#;|[-+]?\d[\d_]*\.\d[^\s\[\]{}()\\!|:;."]*|[\[\]{}()\\!|:;.]|[^\s\[\]{}()\\!|:;."]+')
found = next((line.strip() for line in open(sys.argv[-1]) if fails(line.strip())), None)
if found is None: sys.exit('no program in the file fails')
t = token.findall(found)
size = max(len(t) // 2, 1)
while size >= 1:                 # take out runs of tokens, shorter and shorter ones
    i = 0
    while i < len(t):
        shorter = t[:i] + t[i + size:]
        if shorter and fails(' '.join(shorter)): t = shorter
        else: i += size
    size //= 2
print(' '.join(t))
