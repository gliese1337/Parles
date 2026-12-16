"""Runs two builds of the compiler on every program of the files given (one program per line)
and reports the programs on which they differ in exit status, output or error text.

    python3 diff.py OLD_PARLESC NEW_PARLESC FILE...

Exits with status 1 if any program differs."""
import collections, subprocess, sys

def run(exe, src):
    try:
        p = subprocess.run(exe.split(), input=src.encode(), capture_output=True, timeout=60)
    except subprocess.TimeoutExpired:
        return ('timeout', b'', b'')
    return (p.returncode, p.stdout, p.stderr)

def outcome(result):
    status, _, err = result
    if status == 0: return 'compiles'
    if status == 'timeout': return 'timeout'
    return err.decode(errors='replace').split(':')[0] if status == 1 else 'exit %s' % status

old, new, paths = sys.argv[1], sys.argv[2], sys.argv[3:]
if not paths: sys.exit(__doc__)
differ = 0
for path in paths:
    count = same = 0; kinds = collections.Counter(); shown = []
    for line in open(path):
        src = line.rstrip('\n')
        a, b = run(old, src), run(new, src)
        count += 1; kinds[outcome(b)] += 1
        if a == b: same += 1
        elif len(shown) < 10: shown.append((src, a, b))
    differ += count - same
    print('%s: %d programs, %d identical, %d different; outcomes with the new build: %s'
          % (path, count, same, count - same, dict(kinds)))
    for src, a, b in shown:
        print('  ', src)
        for name, (status, out, err) in (('old', a), ('new', b)):
            print('     %s: %s %s' % (name, status, (err or out[:80]).decode(errors='replace').strip()[:300]))
sys.exit(1 if differ else 0)
