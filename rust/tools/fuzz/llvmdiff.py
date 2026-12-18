"""Runs every program of the files given (one program per line) on the machine and as a binary
made of its LLVM code, and reports the programs that do not do the same: in what they print, in
what they say when they are stopped (the machine begins that with `VM:` and a compiled program
with `Run-time error:`) or in their status.

    python3 llvmdiff.py PARLESC PARLESVM LIBRARY [--fragment] [--clang CLANG] [--opt -ON] [--limit SECONDS] FILE...

LIBRARY is the library that the crate builds (target/release/libparles.a); CLANG is `clang` if
it is not given, and must be of LLVM 18 or later.  The environment variable PARLES_LINK is what
the linker is given after the library (`-lpthread -ldl -lm` if it is not set).  If LIBRARY is
`-`, no clang and no library is used: PARLESC makes the binary by itself (`parlesc -o`), and
must have been built with the feature `native`.  --opt is how fast the code is to be (`-O1` if
it is not given).  With --fragment the lines are fragments and not programs.  A program has no
input and the arguments `a b`.

Only the programs that compile are run.  A program that takes more than the limit (10 seconds)
either way is counted as a timeout and not as a difference; so is one that either way is stopped
for want of memory or of room for its calls, which the two have different amounts of.  Exits
with status 1 if any program differs."""
import collections, os, resource, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

args = sys.argv[1:]
fragment = '--fragment' in args
if fragment: args.remove('--fragment')
clang, seconds, opt = 'clang', 10.0, '-O1'
for option in ('--clang', '--limit', '--opt'):
    if option in args:
        at = args.index(option)
        if option == '--clang': clang = args[at + 1]
        elif option == '--opt': opt = args[at + 1]
        else: seconds = float(args[at + 1])
        del args[at:at + 2]
if len(args) < 4: sys.exit(__doc__)
parlesc, vm, library, paths = args[0], args[1], args[2], args[3:]
flag = ['--fragment'] if fragment else []
link = os.environ.get('PARLES_LINK', '-lpthread -ldl -lm').split()
work = tempfile.mkdtemp(prefix='llvmdiff')

def limit():
    resource.setrlimit(resource.RLIMIT_AS, (6 << 30, 6 << 30))

def run(cmd, data=b'', timeout=None, binary=None):
    try:
        p = subprocess.run(cmd, input=data, capture_output=True, timeout=timeout, preexec_fn=limit,
                           executable=binary)
        return p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        return None

FULL = (b'memory allocation of', b'the stack of calls is full', b'no stack of')

def both(numbered):
    n, src = numbered
    a = run([parlesc] + flag, src.encode(), 10)
    if a is None: return src, 'timeout', None, None
    if a[0] != 0: return src, 'rejected', None, None
    name = os.path.join(work, 'p%d' % n)
    if library == '-':
        made = run([parlesc] + flag + [opt, '-o', name], src.encode())
    else:
        b = run([parlesc] + flag + ['--llvm'], src.encode(), 10)
        if b is None or b[0] != 0:
            return src, 'no code', a, b
        with open(name + '.ll', 'wb') as f: f.write(b[1])
        made = run([clang, opt, '-Wno-override-module', name + '.ll', library, '-o', name] + link)
        os.unlink(name + '.ll')
    if made is None or made[0] != 0:
        return src, 'no binary', a, made
    given = [] if fragment else ['-', 'a', 'b']
    on_vm = run([vm] + flag + ['-'] + given, a[1], seconds)
    # (the binary is told that its name is `-`, which is what the machine calls the program)
    alone = run(['-'] + given, b'', seconds, name)
    os.unlink(name)
    if on_vm is None or alone is None: return src, 'timeout', None, None
    if any(word in on_vm[2] or word in alone[2] for word in FULL) or on_vm[0] < 0 or alone[0] < 0:
        return src, 'full', None, None
    said = on_vm[2]
    if said.startswith(b'VM: '): said = b'Run-time error: ' + said[4:]
    kind = 'runs' if on_vm[0] == 0 and not said else 'stopped'
    return src, kind, (on_vm[0], on_vm[1], said), alone

differ = 0
for path in paths:
    srcs = [line.rstrip('\n') for line in open(path, encoding='utf-8', errors='replace')]
    kinds = collections.Counter(); shown = []; count = same = 0
    with ThreadPoolExecutor(os.cpu_count() or 4) as pool:
        for src, kind, machine, binary in pool.map(both, enumerate(srcs)):
            count += 1; kinds[kind] += 1
            if machine == binary: same += 1
            elif len(shown) < 10: shown.append((src, machine, binary))
    differ += count - same
    print('%s: %d programs, %d identical, %d different; outcomes: %s' % (path, count, same, count - same, dict(kinds)))
    for src, machine, binary in shown:
        print('  ', src)
        for name, result in (('machine', machine), ('compiled', binary)):
            if result is None: print('     %s: nothing' % name); continue
            status, out, err = result
            print('     %s: %s %s | %s' % (name, status, out[-200:].decode(errors='replace').strip(),
                                           err[-300:].decode(errors='replace').strip()))
shutil.rmtree(work, ignore_errors=True)
sys.exit(1 if differ else 0)
