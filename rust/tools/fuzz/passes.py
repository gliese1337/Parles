"""Times each pass of the compiler on a program, for one build or several: the least of seven
runs, in milliseconds (timings on a shared machine vary a good deal; the least is the steadiest).

    python3 passes.py PROGRAM.par PARLESC..."""
import os, subprocess, sys

if len(sys.argv) < 3: sys.exit(__doc__)
program, builds = sys.argv[1], sys.argv[2:]
for exe in builds:
    best = {}
    for _ in range(7):
        p = subprocess.run(exe.split() + [program], capture_output=True, env=dict(os.environ, PARLES_TIME='1'))
        if p.returncode:
            print(exe, 'failed:', p.stderr.decode(errors='replace')[-200:]); break
        for line in p.stderr.decode().splitlines():
            name, ms, _ = line.split()
            best[name] = min(best.get(name, 1e12), float(ms))
    print(exe)
    print('   ' + '  '.join('%s %.1f' % kv for kv in best.items()) + '  total %.1f' % sum(best.values()))
