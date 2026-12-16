"""Differential check of the Rust port against the Python implementation.

    python3 compare.py PYTHON_DIR RUST_BIN_DIR [extra.par ...]

For every program in the type test cases, in PYTHON_DIR/tests and in the
extra files (one program per line), compiles with both compilers and runs
with both VMs, and reports every difference in

  * whether the program is accepted,
  * the serialized program (byte for byte),
  * the error message,
  * what each VM prints for the program (Python-compiled code on the Rust VM
    and on the Python VM).
"""
import contextlib, io, os, resource, signal, subprocess, sys

pydir, bindir = sys.argv[1], sys.argv[2]
sys.path.insert(0, pydir)
sys.dont_write_bytecode = True
sys.setrecursionlimit(100000)

import ParlesCompiler, ParlesVM
from ParlesTypeChecker import ParlesTypeError
from ParlesTypeTest import cases

def py_compile(src):
    """('ok', text) | ('type', message) | ('crash', description)"""
    try:
        _, prog, entry = ParlesCompiler.compile(src)
        return 'ok', ParlesCompiler.serialize(prog, entry) + '\n'
    except ParlesTypeError as e:
        if str(e).startswith('Unknown AST Node'):
            return 'crash', 'Unknown AST Node (type checker)'
        return 'type', "Type error: " + str(e) + '\n'
    except RecursionError:
        return 'crash', 'RecursionError'
    except Exception as e:
        if type(e) is Exception and str(e) not in ('Unknown AST Node Type', "Can't codegen a non-list", 'Symbol Table Error'):
            return 'syntax', "Syntax error: " + str(e) + '\n'
        return 'crash', "%s: %s" % (type(e).__name__, str(e)[:40])

def rs_compile(src):
    p = subprocess.run([os.path.join(bindir, 'parlesc'), '--fragment'], input=src.encode('utf-8'),
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    out, err = p.stdout.decode('utf-8'), p.stderr.decode('utf-8')
    if p.returncode == 0:
        return 'ok', out
    for kind in ('type', 'syntax'):
        if err.lower().startswith(kind + ' error: '):
            return kind, err
    return 'other', err

class Timeout(Exception):
    pass

def alarm(signum, frame):
    raise Timeout()
signal.signal(signal.SIGALRM, alarm)

class Shown(object):
    """A value that prints the way the Rust VM prints it."""
    def __init__(self, text): self.text = text
    def __repr__(self): return self.text

def shown(v):
    from ParlesStructs import Closure
    return Shown('<closure>') if isinstance(v, Closure) else v

def py_run(text):
    buf = io.StringIO()
    signal.setitimer(signal.ITIMER_REAL, 2.0)
    try:
        with contextlib.redirect_stdout(buf):
            final = ParlesVM.run(*ParlesVM.load(text.split('\n')))
            print("Final Stack:", [shown(v) for v in final])
        return 'ok', buf.getvalue()
    except Timeout:
        return 'timeout', ''
    except Exception as e:
        return 'crash', "%s: %s" % (type(e).__name__, e)
    finally:
        try:
            signal.setitimer(signal.ITIMER_REAL, 0)
        except Timeout:
            # the timer went off just as the program finished
            signal.setitimer(signal.ITIMER_REAL, 0)

def limits():
    resource.setrlimit(resource.RLIMIT_AS, (2 << 30, 2 << 30))

def rs_run(text):
    try:
        p = subprocess.run([os.path.join(bindir, 'parlesvm'), '--fragment'], input=text.encode('utf-8'),
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=20,
                           preexec_fn=limits)
    except subprocess.TimeoutExpired:
        return 'timeout', ''
    if p.returncode == 0:
        return 'ok', p.stdout.decode('utf-8')
    return 'error', p.stderr.decode('utf-8')

sources = [c[0] for c in cases]
tdir = os.path.join(pydir, 'tests')
for name in sorted(os.listdir(tdir)):
    if name.endswith('.par'):
        sources.append(open(os.path.join(tdir, name)).read())
for path in sys.argv[3:]:
    sources += [l.rstrip('\n') for l in open(path) if l.strip()]

import collections
crashes = collections.Counter()
counts = dict(programs=0, same_code=0, same_error=0, same_run=0, py_crash=0, py_vm_crash=0, py_timeout=0, rust_stricter=0, differ=0)
STRICTER = ("Syntax error: Unexpected '->'", "Syntax error: Invalid argument list")
for src in sources:
    counts['programs'] += 1
    pk, pv = py_compile(src)
    rk, rv = rs_compile(src)
    if pk == 'crash':
        counts['py_crash'] += 1
        crashes[(pv.split(':')[0], rk + (' ' + rv.strip()[:34] if rk != 'ok' else ''))] += 1
        if os.environ.get('SHOW_CRASHES'):
            print("PYCRASH %r\n   python: %s\n   rust:   %s %s" % (src, pv, rk, rv.strip()[:200]))
        continue
    if (pk, pv) != (rk, rv) and rv.startswith(STRICTER):
        # Python builds a tree out of a stray '->' or a literal in an
        # argument list and fails (or not) somewhere later; Rust refuses
        counts['rust_stricter'] += 1
        continue
    if (pk, pv) != (rk, rv):
        counts['differ'] += 1
        print("DIFFER (compile) %r\n   python: %s %r\n   rust:   %s %r" % (src, pk, pv[:300], rk, rv[:300]))
        continue
    if pk in ('type', 'syntax'):
        counts['same_error'] += 1
        continue
    counts['same_code'] += 1
    if os.environ.get('NO_RUN'):
        continue
    pr, rr = py_run(pv), rs_run(pv)
    if pr[0] == 'timeout':
        counts['py_timeout'] += 1
        continue
    if pr[0] == 'crash':
        counts['py_vm_crash'] += 1
        if os.environ.get('SHOW_CRASHES'):
            print("PYVMCRASH %r\n   python: %s\n   rust:   %s" % (src, pr[1], rr))
        continue
    if pr != rr:
        counts['differ'] += 1
        print("DIFFER (run) %r\n   python: %r\n   rust:   %r" % (src, pr, rr))
    else:
        counts['same_run'] += 1
print(counts)
for k, v in sorted(crashes.items(), key=lambda kv: -kv[1]): print('  python crashed (%s), rust: %s  x%d' % (k[0], k[1], v))
sys.exit(1 if counts['differ'] else 0)
