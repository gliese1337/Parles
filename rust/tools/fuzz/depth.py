"""Programs nested to a chosen depth (or, the shapes called high-, with a stack of a chosen
height), and a harness that compiles them at growing depths.

    python3 depth.py --list                      the shapes
    python3 depth.py SHAPE N                     writes the program, N levels deep
    python3 depth.py --run PARLESC [--stack KB] [--timeout SECONDS] [--sizes N,N,...] SHAPE...

--run compiles each shape at each size until one fails, and reports the time, the peak memory
(not on Windows), and the last pass that finished if the compiler did not.  --stack limits the
stack of the compiler (not on Windows, where the main thread has 1 MiB anyway); the default is
1024 KiB.  Without shapes, every shape is run."""
import os, subprocess, sys, tempfile, time

def recursive(n, own, sig='', extra_arg=False):
    """Recursive words, each defined inside the one before.  `own(i)` is what word i leaves when
    its argument is 0, given `inner`, the call of the word inside it (or 0 for the innermost)."""
    args = (lambda i: 'x%d y%d' % (i, i)) if extra_arg else (lambda i: 'x%d' % i)
    again = (lambda i: 'f%d - x%d 1 y%d' % (i, i, i)) if extra_arg else (lambda i: 'f%d - x%d 1' % (i, i))
    head = ''.join('\\f%d%s [%s -> ' % (i, sig, args(i)) for i in range(n))
    def inner(i):
        if i == n - 1: return '0'
        return 'f%d 1 x%d' % (i + 1, i) if extra_arg else 'f%d 1' % (i + 1)
    tail = ''.join('if = x%d 0 [%s] [%s]]; ' % (i, own(i, inner(i)), again(i)) for i in reversed(range(n)))
    return head + tail + ('f0 3 0' if extra_arg else 'f0 3')

def outer_arg(i, inner):
    return inner if i == 0 else '+ x%d %s' % (i - 1, inner)

SHAPES = {
    # ---- brackets
    'quotes':        ('[[[1]]]', lambda n: '[' * n + '1' + ']' * n),
    'quotes-args':   ('[x -> x [x -> x 1]]', lambda n: '[x -> x ' * n + '1' + ']' * n),
    'blocks':        ('{{{1}}}', lambda n: '{' * n + '1' + '}' * n),
    'parens':        ('(((1)))', lambda n: '(' * n + '1' + ')' * n),
    'mixed':         ('[{([{(1)}])}]', lambda n: '[{(' * n + '1' + ')}]' * n),
    'tuples':        ('#(#(#(1)))', lambda n: '#(' * n + '1' + ')' * n),
    'vectors':       ('#[#[#[1]]]', lambda n: '#[' * n + '1' + ']' * n),
    'maps':          ('#{1 #{1 #{1 1}}}', lambda n: '#{1 ' * n + '1' + '}' * n),
    'block-first':   ('a block that runs first in its line: + 1 {+ 1 {0}}', lambda n: '+ 1 {' * n + '0' + '}' * n),
    'block-last':    ('a block that runs last in its line: {{1} 1} 1', lambda n: '{' * n + '1' + '} 1' * n),
    # ---- quotes that run
    'called':        ('call [call [7]]', lambda n: 'call [' * n + '7' + ']' * n),
    'ifs':           ('if #t [if #t [7] [7]] [7]', lambda n: 'if #t [' * n + '7' + '] [7]' * n),
    # ---- variables and closures
    'curried':       ('[a0 -> [a1 -> 7]]', lambda n: ''.join('[a%d -> ' % i for i in range(n)) + '7' + ']' * n),
    'captured':      ('one variable used through every level', lambda n: '[x -> ' + '[' * n + 'x' + ']' * n + ']'),
    'captured-all':  ('every variable used at the bottom',
                      lambda n: ''.join('[a%d -> ' % i for i in range(n)) + ' '.join('+ a%d' % i for i in range(n)) + ' 0' + ']' * n),
    'closures':      ('closures that run, each using the variable of the one around it',
                      lambda n: 'call [a0 -> ' + ''.join('call [a%d -> + a%d ' % (i, i - 1) for i in range(1, n))
                                + 'a%d' % (n - 1) + '] 1' * n),
    # ---- chains, which nest to the left
    'pipes':         ('1 | + 1 | + 1', lambda n: '1' + ' | + 1' * n),
    'methods':       ('#t .not .not', lambda n: '#t' + ' .not' * n),
    'bindings':      ('a binding in the value of a binding: \\a \\b 1', lambda n: ''.join('\\v%d ' % i for i in range(n)) + '1'),
    # ---- words defined inside words
    'words':         ('\\f0 [\\f1 [7]; f1]; f0',
                      lambda n: ''.join('\\f%d [' % i for i in range(n)) + '7' + ''.join(']; f%d' % i for i in reversed(range(n)))),
    'groups':        ('as words, with a second word beside each, so that every level is a group',
                      lambda n: '\\f0 [' + ''.join('\\g%d [1]; \\f%d [' % (i, i + 1) for i in range(n - 1))
                                + '\\g%d [1]; + 7 g%d' % (n - 1, n - 1)
                                + ''.join(']; + f%d g%d' % (i + 1, i) for i in reversed(range(n - 1))) + ']; f0'),
    'rec-own':       ('recursive words that use only their own arguments and the word inside',
                      lambda n: recursive(n, lambda i, inner: inner)),
    'rec-outer-word': ('recursive words that also use a word defined outside the nest',
                      lambda n: '\\inc [+ 1]; ' + recursive(n, lambda i, inner: 'inc ' + inner)),
    'rec-outer-arg': ('recursive words that use the argument of the word around them (time used to double per level)',
                      lambda n: recursive(n, outer_arg)),
    'rec-declared':  ('rec-outer-arg with the type of every word declared',
                      lambda n: recursive(n, outer_arg, sig=' : (A num -> A num)')),
    'rec-passed':    ('rec-outer-arg with the outer argument handed to the inner word instead',
                      lambda n: recursive(n, lambda i, inner: '+ y%d %s' % (i, inner), extra_arg=True)),
    # ---- type declarations and comments
    'type':          ('a function type nested in a declaration that is read and dropped',
                      lambda n: '[] : ' + '(A ' * n + 'num' + ' -> A num)' * n),
    'type-on-word':  ('a word declared to take a function that takes a function ...',
                      lambda n: '\\f : ' + '(A ' * n + '(A -> A)' + ' -> A)' * n + ' [drop]; 7'),
    'comment':       ('a commented-out nest', lambda n: '1 #; ' + '[' * n + '1' + ']' * n),
    # not nests: a stack n values high, whose type has n items
    'high-values':   ('a vector of n numbers: #[0 1 2]', lambda n: '#[' + ' '.join(map(str, range(n))) + ']'),
    'high-computed': ('a vector of n tuples with a sum in each: #[#(+ 0 1 "a") #(+ 1 1 "a")]',
                      lambda n: '#[' + ' '.join('#(+ %d 1 "a")' % i for i in range(n)) + ']'),
    'high-taken':    ('n values put on the stack by one word, then dropped one by one',
                      lambda n: '\\f [' + '1 ' * n + ']; ' + 'drop ' * n + 'f'),
    'high-unknown':  ('a vector of n uses of a variable whose type is not known yet: \\x 5; #[x x x]',
                      lambda n: '\\x 5; #[' + 'x ' * n + ']'),
}

def limit_stack(kib):
    try:
        import resource
    except ImportError:
        return None
    def apply():
        resource.setrlimit(resource.RLIMIT_STACK, (kib * 1024, kib * 1024))
    return apply

def compile_once(exe, path, stack, timeout):
    """Returns (status, seconds, peak MiB or None, last pass finished, first line of the error)."""
    start = time.time()
    with tempfile.TemporaryFile() as err:
        child = subprocess.Popen(exe.split() + [path], stdout=subprocess.DEVNULL, stderr=err,
                                 env=dict(os.environ, PARLES_TIME='1'), preexec_fn=limit_stack(stack))
        peak = None
        try:
            if hasattr(os, 'wait4'):
                deadline = start + timeout
                while True:
                    pid, code, usage = os.wait4(child.pid, os.WNOHANG)
                    if pid: break
                    if time.time() > deadline:
                        child.kill(); os.wait4(child.pid, 0); code = None; break
                    time.sleep(0.01)
                if code is None: status = 'timeout'
                else:
                    status = os.WEXITSTATUS(code) if os.WIFEXITED(code) else 'signal %d' % os.WTERMSIG(code)
                    kb = usage.ru_maxrss if sys.platform != 'darwin' else usage.ru_maxrss // 1024
                    peak = kb // 1024
                child.returncode = 0          # (already waited for)
            else:
                status = child.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            child.kill(); child.wait(); status = 'timeout'
        err.seek(0)
        lines = err.read().decode(errors='replace').splitlines()
    passes = [l.split()[0] for l in lines if l.endswith(' ms')]
    other = [l for l in lines if not l.endswith(' ms') and l.strip()]
    return status, time.time() - start, peak, passes[-1] if passes else 'none', other[0][:90] if other else ''

def main(argv):
    if argv == ['--list']:
        for name, (what, _) in SHAPES.items(): print('%-15s %s' % (name, what))
        return
    if len(argv) == 2 and argv[0] in SHAPES:
        sys.stdout.write(SHAPES[argv[0]][1](int(argv[1]))); return
    if len(argv) < 2 or argv[0] != '--run': sys.exit(__doc__)
    exe, rest = argv[1], argv[2:]
    stack, timeout, sizes = 1024, 60, [1000, 10000, 100000]
    while rest and rest[0].startswith('--'):
        option, value, rest = rest[0], rest[1], rest[2:]
        if option == '--stack': stack = int(value)
        elif option == '--timeout': timeout = float(value)
        elif option == '--sizes': sizes = [int(n) for n in value.split(',')]
        else: sys.exit(__doc__)
    for shape in rest or list(SHAPES):
        if shape not in SHAPES: sys.exit('no shape %s (see --list)' % shape)
        for n in sizes:
            with tempfile.NamedTemporaryFile('w', suffix='.par', delete=False) as f:
                f.write(SHAPES[shape][1](n))
            try:
                status, seconds, peak, last, message = compile_once(exe, f.name, stack, timeout)
            finally:
                os.unlink(f.name)
            memory = '' if peak is None else '%5d MiB' % peak
            if status == 0:
                print('%-15s %9d  ok       %7.2f s %s' % (shape, n, seconds, memory), flush=True)
            else:
                print('%-15s %9d  %-8s %7.2f s %s  last pass finished: %s  %s'
                      % (shape, n, 'exit %s' % status if isinstance(status, int) else status, seconds, memory, last, message), flush=True)
                break

main(sys.argv[1:])
