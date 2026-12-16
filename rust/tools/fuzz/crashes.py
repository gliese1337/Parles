"""Runs the compiler on every program of the files given (one per line) and reports the ones
it neither compiles nor rejects: a panic, a stack overflow, a timeout.

    python3 crashes.py PARLESC FILE...

Run it with a debug build (target/debug/parlesc): that build checks, at every generalisation,
that the levels of the type checker agree with the definition they stand in for, and panics if
they do not.  Exits with status 1 if anything is reported."""
import subprocess, sys

exe, paths = sys.argv[1], sys.argv[2:]
if not paths: sys.exit(__doc__)
count = bad = 0
for path in paths:
    for line in open(path):
        count += 1
        try:
            p = subprocess.run(exe.split(), input=line.encode(), capture_output=True, timeout=60)
            status, err = p.returncode, p.stderr.decode(errors='replace')
        except subprocess.TimeoutExpired:
            status, err = 'timeout', ''
        if status not in (0, 1):
            bad += 1
            if bad <= 10:
                print('exit %s: %s\n     %s' % (status, line.strip()[:300], err.strip().replace('\n', ' | ')[:400]))
print('%d programs, %d abnormal exits' % (count, bad))
sys.exit(1 if bad else 0)
