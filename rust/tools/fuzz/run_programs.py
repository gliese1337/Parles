"""Checks that the programs the compiler accepts do not go wrong when they run.  This is
`sound.py` for programs: each line of FILE is one, with or without a `main`.

    python3 run_programs.py PARLESC PARLESVM FILE... [-v]

A debug build of PARLESC has the type checker's assertions on.  Every program that compiles is
run, with two arguments and an empty input.  Reported: a compiler that neither compiles nor
rejects a program, and a program that is stopped for a reason the type checker should have ruled
out, whether by the VM or, in the statements outside all brackets, which the compiler runs, by
the compiler (`Initialisation error: ...`).  The reasons it need not rule out are those of
`sound.py` and two that belong to programs: printing or reading before `main` has been called,
and calling a word with a declared type before its definition has been reached.  A compiler
that takes more than a minute counts as a timeout: the statements it runs may never end.  With
-v, the most frequent compile errors too.  Exits with status 1 if anything is reported."""
import collections, resource, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

args = [a for a in sys.argv[1:] if a != '-v']
if len(args) < 3: sys.exit(__doc__)
parlesc, vm, paths = args[0], args[1], args[2:]
ALLOWED = ('division by zero', 'integer overflow', 'is not a character', 'at: no item', 'get: the map has no key',
           'next: the cursor is at the end', 'during initialisation', 'before its definition was reached',
           'char-at: no position', 'slice: no part', 'only main, and what it calls, can')

def limit():
    resource.setrlimit(resource.RLIMIT_AS, (4 << 30, 4 << 30))

def one(src):
    try:
        c = subprocess.run(parlesc.split(), input=src.encode(), capture_output=True, timeout=60, preexec_fn=limit)
    except subprocess.TimeoutExpired:
        return src, 'compiler-timeout', ''
    err = c.stderr.decode(errors='replace').strip()
    # (statements that never end may use up the memory first)
    if 'memory allocation' in err: return src, 'compiler-timeout', ''
    if c.returncode == 1 and err.startswith('Initialisation failed: '): return src, 'failed-before-main', ''
    if c.returncode == 1 and err.startswith('Initialisation error: '):
        # stopped before main: by something that types do not rule out, or the program went wrong
        if any(a in err for a in ALLOWED): return src, 'stopped-before-main', err
        return src, 'WENT-WRONG', err
    if c.returncode == 1: return src, 'rejected', err
    if c.returncode != 0: return src, 'COMPILER-CRASH', err[-300:]
    try:
        q = subprocess.run([vm, '-', '/dev/null', 'one', 'two'], input=c.stdout, capture_output=True, timeout=10)
    except subprocess.TimeoutExpired:
        return src, 'timeout', ''
    err = q.stderr.decode(errors='replace').strip()
    if not err: return src, 'ran', ''
    if not err.startswith('VM: '): return src, 'ran-failed', ''      # the program's own `fail`
    if any(a in err for a in ALLOWED): return src, 'ran-stopped', err
    if q.returncode < 0: return src, 'killed', ''
    return src, 'WENT-WRONG', err

bad = 0
for path in paths:
    srcs = [line.rstrip('\n') for line in open(path, encoding='utf-8', errors='replace')]
    kinds = collections.Counter(); msgs = collections.Counter(); stops = collections.Counter()
    with ThreadPoolExecutor(4) as pool:
        for src, kind, err in pool.map(one, srcs):
            kinds[kind] += 1
            if kind == 'rejected': msgs[err[:60]] += 1
            if kind in ('ran-stopped', 'stopped-before-main'): stops[err[:50]] += 1
            if kind.isupper() or kind == 'WENT-WRONG':
                bad += 1; print(kind, err, '\n   ', src)
    print('%s: %s' % (path, dict(kinds)))
    if stops: print('   stopped:', dict(stops))
    if '-v' in sys.argv:
        for m, n in msgs.most_common(25): print('%6d %s' % (n, m))
sys.exit(1 if bad else 0)
