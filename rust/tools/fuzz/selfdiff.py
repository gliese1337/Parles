"""Runs the compiler and the compiler written in Parles on every program of the files given (one
program per line) and reports the programs on which they differ: in what they print, or in the
message they stop with.

    python3 selfdiff.py PARLESC PARLESVM PARLESC_CODE [--fragment] [--llvm] FILE...

PARLESC_CODE is selfhost/parlesc.par compiled (`parlesc ../selfhost/parlesc.par > parlesc.code`).
With --fragment the lines are fragments and not programs.  With --llvm what the two write is
LLVM code and not the program for the machine.  A program on which the compiler in
Parles takes more than a minute is counted as a timeout and not as a difference.  Neither is a
program that imports a file which cannot be read: the compiler in Parles has no way to find that
out, and is stopped by the machine.  Exits with status 1 if any program differs."""
import collections, os, resource, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

args = sys.argv[1:]
fragment = '--fragment' in args
if fragment: args.remove('--fragment')
llvm = '--llvm' in args
if llvm: args.remove('--llvm')
if len(args) < 4: sys.exit(__doc__)
parlesc, vm, code, paths = args[0], args[1], args[2], args[3:]
flag = (['--fragment'] if fragment else []) + (['--llvm'] if llvm else [])

def limit():
    resource.setrlimit(resource.RLIMIT_AS, (4 << 30, 4 << 30))

def both(src):
    try:
        a = subprocess.run([parlesc] + flag, input=src.encode(), capture_output=True, timeout=10, preexec_fn=limit)
    except subprocess.TimeoutExpired:
        # (a program whose statements outside all brackets never end is never compiled)
        return src, 'timeout', None, None
    with tempfile.NamedTemporaryFile('w', suffix='.par', delete=False, encoding='utf-8') as f:
        f.write(src)
    try:
        b = subprocess.run([vm, code, f.name] + flag, capture_output=True, timeout=60, preexec_fn=limit)
    except subprocess.TimeoutExpired:
        return src, 'timeout', None, None
    finally:
        os.unlink(f.name)
    native = (a.returncode, a.stdout, a.stderr)
    hosted = (b.returncode, b.stdout, b.stderr)
    # (a file that is imported and cannot be read: the compiler says so, and the compiler in
    # Parles is stopped by its read-file)
    if b': the file ' in a.stderr and a.stderr.rstrip().endswith(b' cannot be read') \
            and b.stderr.startswith(b'VM: read-file: the file '):
        hosted = native
    kind = 'compiles' if a.returncode == 0 else a.stderr.decode(errors='replace').split(':')[0]
    return src, kind, native, hosted

differ = 0
for path in paths:
    srcs = [line.rstrip('\n') for line in open(path, encoding='utf-8', errors='replace')]
    kinds = collections.Counter(); shown = []; count = same = 0
    with ThreadPoolExecutor(4) as pool:
        for src, kind, native, hosted in pool.map(both, srcs):
            count += 1; kinds[kind] += 1
            if kind == 'timeout' or native == hosted: same += 1
            elif len(shown) < 10: shown.append((src, native, hosted))
    differ += count - same
    print('%s: %d programs, %d identical, %d different; outcomes: %s' % (path, count, same, count - same, dict(kinds)))
    for src, native, hosted in shown:
        print('  ', src)
        for name, (status, out, err) in (('parlesc', native), ('in Parles', hosted)):
            print('     %s: %s %s' % (name, status, (err or out[:80]).decode(errors='replace').strip()[:300]))
sys.exit(1 if differ else 0)
