#!/usr/bin/env python3
"""Checks that programs the compiler accepts do not go wrong when they run.

    python3 sound.py TYPEOF PARLESVM FILE [-v]

TYPEOF is the example program typeof.rs, built from the compiler under test (instructions
inside it); a debug build of it has the type checker's assertions on.  Each line of FILE is a
program.  TYPEOF compiles them all and gives the type of each; the ones that take nothing
from the stack are run with PARLESVM.  Reported: a panic in the compiler, and a program that
the VM stops for a reason the type checker should have ruled out, which is any reason but
division by zero, overflow, a bad character code, a position that a vector does not have, a
key that a map does not have and a cursor that is at the end.  (A program killed without a message
ran out of memory: unbounded recursion, which types do not rule out.)  With -v, the most
frequent compile errors too.  Exits with status 1 if anything is reported."""
import subprocess, sys, collections, tempfile, os
ty, vm, path = sys.argv[1:4]
p = subprocess.run(ty.split(), stdin=open(path, 'rb'), capture_output=True)
lines = p.stdout.decode(errors='replace').split('\n')
srcs = open(path, encoding='utf-8', errors='replace').read().split('\n')
kinds = collections.Counter(); msgs = collections.Counter()
if p.returncode != 0: print('TY EXIT', p.returncode, p.stderr[-2000:].decode(errors='replace'))
ALLOWED = ('division by zero', 'integer overflow', 'is not a character', 'at: no item', 'get: the map has no key',
           'next: the cursor is at the end')
for i, line in enumerate(lines):
    if not line: continue
    f = line.split('\t')
    if f[0] == 'P': kinds['PANIC'] += 1; print('PANIC', srcs[i]); continue
    if f[0] == 'E':
        kinds['rejected'] += 1; msgs[f[1][:40]] += 1; continue
    kinds['accepted'] += 1
    if not f[1].startswith('(R -> '): kinds['takes-input'] += 1; continue
    try:
        q = subprocess.run(vm.split(), input=f[2].replace('\\n', '\n').encode(), capture_output=True, timeout=10)
    except subprocess.TimeoutExpired:
        kinds['timeout'] += 1; continue
    err = q.stderr.decode(errors='replace').strip()
    if q.returncode == 0: kinds['ran'] += 1
    elif any(a in err for a in ALLOWED): kinds['ran-arith-error'] += 1
    elif q.returncode < 0 and not err: kinds['killed'] += 1  # out of memory, most likely: unbounded recursion
    else:
        kinds['WENT-WRONG'] += 1; print('WENT WRONG', q.returncode, err, '\n   ', srcs[i], '\n   ', f[1])
print(dict(kinds))
status = 1 if kinds['PANIC'] or kinds['WENT-WRONG'] or p.returncode != 0 else 0
if '-v' in sys.argv:
    for m, n in msgs.most_common(25): print('%6d %s' % (n, m))
sys.exit(status)
