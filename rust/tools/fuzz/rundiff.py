"""Runs every program of the files given (one program per line) through two builds, each a
compiler and a machine, and reports the programs that do not do the same in both: what they
print, the status they end with, and what stops them.

    python3 rundiff.py OLD_PARLESC OLD_PARLESVM NEW_PARLESC NEW_PARLESVM FILE...

Each program is given two arguments and an empty input.  This is the check for a change in how
programs are compiled that should not change what they do.  It was written when the compiler
began to run the statements outside all brackets itself: a build from before runs them when the
program starts, so what stops a program there is reported by the machine (`VM: division by
zero`) and after the change by the compiler (`Initialisation error: division by zero`).  The two
are counted as the same, as are the two ways of saying that a program printed or read too soon,
and a `fail` there (`Initialisation failed: ...`).  A build that takes more than ten seconds
over a program (or as many as PARLES_LIMIT says), or more memory than 2 GB, has run out of time
on it; the program counts as the same if both did.  Exits with status 1 if any program
differs."""
import collections, os, resource, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

if len(sys.argv) < 6: sys.exit(__doc__)
builds, paths = (sys.argv[1:3], sys.argv[3:5]), sys.argv[5:]
# seconds a compiler or a machine is given
LIMIT = float(os.environ.get('PARLES_LIMIT', '10'))

def limit():
    resource.setrlimit(resource.RLIMIT_AS, (2 << 30, 2 << 30))

def stopped(message):
    """What stopped a program, whoever says so."""
    for prefix in ('Initialisation error: ', 'Initialisation failed: ', 'VM: '):
        if message.startswith(prefix): message = message[len(prefix):]
    for what in ('print', 'read'):
        message = message.replace('%s during initialisation: ' % what, '')
    return message

def run(build, src):
    parlesc, vm = build
    try:
        c = subprocess.run(parlesc.split(), input=src.encode(), capture_output=True, timeout=LIMIT, preexec_fn=limit)
    except subprocess.TimeoutExpired:
        return ('timeout',)
    err = c.stderr.decode(errors='replace').strip()
    if c.returncode != 0:
        if err.startswith('Initialisation'): return ('stopped', '', stopped(err))
        if err.startswith(('Type error', 'Syntax error')): return ('rejected', err)
        if 'memory allocation' in err: return ('timeout',)
        return ('COMPILER', c.returncode, err[-200:])
    try:
        q = subprocess.run(vm.split() + ['-', '/dev/null', 'one', 'two'], input=c.stdout, capture_output=True,
                           timeout=LIMIT, preexec_fn=limit)
    except subprocess.TimeoutExpired:
        return ('timeout',)
    out, err = q.stdout.decode(errors='replace'), q.stderr.decode(errors='replace').strip()
    if 'memory allocation' in err or q.returncode < 0: return ('timeout',)
    if err: return ('stopped', out, stopped(err))
    return ('ran', out, q.returncode)

def both(src):
    return src, run(builds[0], src), run(builds[1], src)

differ = 0
for path in paths:
    srcs = [line.rstrip('\n') for line in open(path, encoding='utf-8', errors='replace')]
    kinds = collections.Counter(); shown = []; count = same = 0
    with ThreadPoolExecutor(4) as pool:
        for src, old, new in pool.map(both, srcs):
            count += 1; kinds[new[0]] += 1
            if old == new: same += 1
            elif len(shown) < 10: shown.append((src, old, new))
    differ += count - same
    print('%s: %d programs, %d the same, %d different; with the new build: %s' % (path, count, same, count - same, dict(kinds)))
    for src, old, new in shown:
        print('  ', src[:400])
        print('     old:', old)
        print('     new:', new)
sys.exit(1 if differ else 0)
