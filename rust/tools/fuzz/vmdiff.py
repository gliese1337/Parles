"""Compiles every program of the files given (one per line) and runs each one that compiles on
two builds of the machine, reporting any whose output, errors or exit status differ.

    python3 vmdiff.py PARLESC OLD_PARLESVM NEW_PARLESVM FILE...

A program that runs for more than five seconds on either machine is skipped."""
import subprocess, sys

compiler, vm1, vm2, paths = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]
if not paths: sys.exit(__doc__)
count = same = slow = 0; shown = []
for path in paths:
    for line in open(path):
        c = subprocess.run(compiler.split(), input=line.encode(), capture_output=True)
        if c.returncode: continue
        try:
            a = subprocess.run(vm1.split(), input=c.stdout, capture_output=True, timeout=5)
            b = subprocess.run(vm2.split(), input=c.stdout, capture_output=True, timeout=5)
        except subprocess.TimeoutExpired:
            slow += 1; continue
        count += 1
        if (a.returncode, a.stdout, a.stderr) == (b.returncode, b.stdout, b.stderr): same += 1
        elif len(shown) < 10: shown.append(line.strip())
print('%d programs run on both machines, %d the same, %d different; %d skipped as too slow'
      % (count, same, count - same, slow))
for src in shown: print('  ', src[:300])
sys.exit(1 if count != same else 0)
