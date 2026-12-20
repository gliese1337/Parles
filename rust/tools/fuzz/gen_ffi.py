"""C functions of random types, a program that calls them as foreign words, and a C program that
makes the same calls: what the three print must be the same.

    python3 gen_ffi.py DIR COUNT SEED                                   writes DIR/lib.c, main.c, prog.par
    python3 gen_ffi.py DIR COUNT SEED --check PARLESC PARLESVM [LIBRARY [CLANG]]
                                                                        and builds and runs them

COUNT functions are made.  Each takes up to 22 arguments of the types that a foreign word can
have, pointers and functions of the program that C calls among them (each of those takes up to 20 numbers and
booleans, is called once with numbers of the function's own, and what it gives counts), in any order (so more than the registers hold, of either kind, by turns), some after `...`,
and gives back a number worked out from all of them, as one of those types.  Each is called
with what the edges of its types are, and with numbers taken at random.

With --check the library is built with `cc` (or what the environment variable CC names), shared;
the C program says what is wanted; the program is run on the machine, and, if LIBRARY (the
library that the crate builds) is given, as a binary made of its LLVM code by CLANG (`clang` if
it is not given; of LLVM 18 or later) at `-O0` and at `-O2`.  Exits with status 1 if anything
differs."""
import os, random, struct, subprocess, sys

INTS = {'i8': (-2**7, 2**7 - 1), 'i16': (-2**15, 2**15 - 1), 'i32': (-2**31, 2**31 - 1), 'i64': (-2**63, 2**63 - 1),
        'u8': (0, 2**8 - 1), 'u16': (0, 2**16 - 1), 'u32': (0, 2**32 - 1), 'u64': (0, 2**64 - 1)}
C = {'i8': 'int8_t', 'i16': 'int16_t', 'i32': 'int32_t', 'i64': 'int64_t', 'u8': 'uint8_t', 'u16': 'uint16_t',
     'u32': 'uint32_t', 'u64': 'uint64_t', 'f32': 'float', 'f64': 'double', 'bool': 'bool', 'str': 'const char *',
     'ptr': 'int64_t *'}
# (a pointer is one to an i64: what is given is a pointer to room with a number in it, which the
# function reads, and what is given back is a pointer to the number that was worked out)
TYPES = list(C)
WIDE = ['i32', 'i64', 'u32', 'u64', 'f64', 'str', 'ptr']
WORDS = ['', 'a', 'hello', 'two words', 'x-y_z', 'longer than the others, by far']

def single(x): return struct.unpack('f', struct.pack('f', x))[0]

def value(rnd, t):
    """a value of the type: as Python has it"""
    if t in INTS:
        lo, hi = INTS[t]
        return rnd.choice([lo, hi, 0, 1, hi - 1, lo + 1, rnd.randint(lo, hi), rnd.randint(max(lo, -99), min(hi, 99))])
    if t == 'bool': return rnd.random() < 0.5
    if t == 'str': return rnd.choice(WORDS)
    if t == 'ptr': return rnd.randint(-10**6, 10**6)
    x = rnd.choice([0.0, 1.5, -2.25, 1e10, -1e-10, 0.1, rnd.uniform(-1000, 1000), float(rnd.randint(-50, 50))])
    return single(x) if t == 'f32' else x

def in_c(t, v):
    if t in INTS:
        if t == 'u64': return '%dull' % v
        if t == 'i64': return '(-9223372036854775807ll - 1)' if v == -2**63 else '%dll' % v
        if t == 'u32': return '%du' % v
        return '(-2147483647 - 1)' if v == -2**31 else '%d' % v
    if t == 'bool': return 'true' if v else 'false'
    if t == 'str': return '"%s"' % v
    if t == 'ptr': return 'boxed(%d)' % v
    return ('(float)%r' if t == 'f32' else '%r') % v

def in_parles(t, v):
    if t in INTS: return '%d' % v
    if t == 'bool': return '#t' if v else '#f'
    if t == 'str': return '"%s"' % v
    if t == 'ptr': return '(boxed %d)' % v
    return repr(v) if any(c in repr(v) for c in '.e') else repr(v) + '.0'

NUMBERS = [t for t in TYPES if t in INTS or t in ('f32', 'f64')]

def called(rnd):
    """a function of the program that C calls: whether C is said to keep it, the types of what it takes (numbers
    and booleans, up to 20 of them, so that some find no register), what C gives it, and the type of what it
    gives (or None)"""
    args = [rnd.choice(NUMBERS + ['bool']) for _ in range(rnd.choice([0, 1, 2, 3, 6, 10, 20]))]
    given = [value(rnd, 'bool') if t == 'bool' else rnd.randint(0, 50) if t in INTS else float(rnd.randint(-40, 40)) / 4
             for t in args]
    return rnd.random() < 0.3, args, given, rnd.choice(NUMBERS + ['bool', None])

def c_called(name, shape):
    """the function as C would write it, for the C program: what it works out is what the program's does"""
    kept, args, given, result = shape
    params = ', '.join('%s a%d' % (C[t], i) for i, t in enumerate(args)) or 'void'
    lines = ['static %s %s(%s) {' % (C[result] if result else 'void', name, params), '    double s = 0;']
    for i, t in enumerate(args):
        lines.append('    s += %d * (double)%s;' % (i + 1, '(a%d ? 1 : 0)' % i if t == 'bool' else 'a%d' % i))
    if result is None: lines.append('    seen += s;')
    elif result == 'bool': lines.append('    return s > 0;')
    elif result in ('f32', 'f64'): lines.append('    return (%s)(s / 3);' % C[result])
    else:
        lines.append('    int64_t r = (int64_t)s % 100;')
        lines.append('    return (%s)(r < 0 ? r + 100 : r);' % C[result])
    return '\n'.join(lines + ['}'])

def parles_called(shape):
    """the same as a quotation: the first argument is C's first parameter"""
    kept, args, given, result = shape
    terms = ['* %d.0 %s' % (i + 1, 'if a%d [1.0] [0.0]' % i if t == 'bool' else 'f64 a%d' % i) for i, t in enumerate(args)]
    s = '0.0'
    for term in terms: s = '+ (%s) %s' % (term, s)
    names = ' '.join('a%d' % i for i in range(len(args)))
    if result is None: body = 'seen.store + seen.load %s' % s
    elif result == 'bool': body = '> (%s) 0.0' % s
    elif result in ('f32', 'f64'): body = '%s / (%s) 3.0' % (result, s)
    else: body = '%s %% (i64 %s) 100' % (result, s)
    return '[%s -> %s]' % (names, body) if args else '[%s]' % body

def function(rnd, n):
    """its name, the types of its arguments, how many of them C names (or None), the type of its result; an
    argument can be a function of the program that C calls (`called`)"""
    count = rnd.choice([0, 1, 2, 3, 5, 8, 12, 16, 22])
    while True:
        fixed = None
        args = [called(rnd) if rnd.random() < 0.12 else rnd.choice(TYPES) for _ in range(count)]
        if count and rnd.random() < 0.25:
            fixed = rnd.randint(1, count)
            args = args[:fixed] + [called(rnd) if rnd.random() < 0.12 else rnd.choice(WIDE) for _ in range(count - fixed)]
        # (the machine has 16 places for what finds no register)
        floats = sum(t in ('f32', 'f64') for t in args if not isinstance(t, tuple))
        if max(0, floats - 8) + max(0, count - floats - 6) <= 16: break
    result = rnd.choice(TYPES + [None])
    return 'f%d' % n, args, fixed, result

def c_function(name, args, fixed, result):
    named = args if fixed is None else args[:fixed]
    params = ', '.join(c_param(t, 'a%d' % i) for i, t in enumerate(named)) or 'void'
    if fixed is not None: params += ', ...'
    lines = ['%s %s(%s) {' % (C[result] if result else 'void', name, params), '    double acc = 0;']
    if fixed is not None:
        lines.append('    va_list rest;')
        lines.append('    va_start(rest, a%d);' % (fixed - 1))
        for i in range(fixed, len(args)):
            lines.append('    %s = va_arg(rest, %s);' % (c_param(args[i], 'a%d' % i), c_param(args[i], '')))
        lines.append('    va_end(rest);')
    for i, t in enumerate(args):
        if isinstance(t, tuple):
            # (the function is called, with what it is to be given, and what it gives counts)
            call = 'a%d(%s)' % (i, ', '.join(in_c(at, v) for at, v in zip(t[1], t[2])))
            if t[3] is None: lines.append('    %s;' % call)
            else: lines.append('    acc += %d * (double)%s;' % (i + 1, call))
            continue
        term = 'strlen(a%d)' % i if t == 'str' else '(a%d ? 1 : 0)' % i if t == 'bool' else '*a%d' % i if t == 'ptr' else 'a%d' % i
        lines.append('    acc += %d * (double)%s;' % (i + 1, term))
    if result is None: lines.append('    noted = acc;')
    elif result == 'str':
        lines.append('    static char made[64];')
        lines.append('    snprintf(made, sizeof made, "<%.9g>", acc);')
        lines.append('    return made;')
    elif result == 'ptr':
        lines.append('    static int64_t cell;')
        lines.append('    cell = (int64_t)fmod(acc, 100000);')
        lines.append('    return &cell;')
    elif result == 'bool': lines.append('    return ((int64_t)fmod(fabs(acc), 1000)) & 1;')
    elif result == 'f64': lines.append('    return acc / 3;')
    elif result == 'f32': lines.append('    return (float)(acc / 3);')
    else: lines.append('    return (%s)(int64_t)fmod(acc, %d);' % (C[result], 100 if result in ('i8', 'i16', 'u8') else 100000))
    lines.append('}')
    return '\n'.join(lines)

def c_param(t, name):
    """a parameter of C's: of a plain type, or a pointer to a function"""
    if not isinstance(t, tuple): return ('%s %s' % (C[t], name)).strip()
    return '%s (*%s)(%s)' % (C[t[3]] if t[3] else 'void', name, ', '.join(C[a] for a in t[1]) or 'void')

def prototype(name, args, fixed, result):
    named = args if fixed is None else args[:fixed]
    params = ', '.join(c_param(t, '') for t in named) or 'void'
    if fixed is not None: params += ', ...'
    return '%s %s(%s);' % (C[result] if result else 'void', name, params)

def foreign(name, args, fixed, result):
    def written(t):
        if not isinstance(t, tuple): return '(ptr i64)' if t == 'ptr' else t
        kept, takes, given, gives = t
        return '%s(%s -> A%s)' % ('kept ' if kept else '', ' '.join(['A'] + list(reversed(takes))), ' ' + gives if gives else '')
    listed = [written(t) for t in reversed(args)]
    if result == 'ptr': result = '(ptr i64)'
    if fixed is not None: listed.insert(len(args) - fixed, '...')
    return '#foreign %s : (%s -> A%s);' % (name, ' '.join(['A'] + listed), ' ' + result if result else '')

def calls(rnd, name, args, fixed, result):
    """a call in C and the same in Parles, each a statement that prints what is given back"""
    values = [None if isinstance(t, tuple) else value(rnd, t) for t in args]
    # (where C names no parameter, what is given must be of the very type that is taken)
    def cast(i, t):
        if isinstance(t, tuple): return '%s_%d' % (name, i)
        return '(%s)%s' % (C[t], in_c(t, values[i])) if fixed is not None and i >= fixed else in_c(t, values[i])
    c = '%s(%s)' % (name, ', '.join(cast(i, t) for i, t in enumerate(args)))
    p = ' '.join([name] + [parles_called(t) if isinstance(t, tuple) else in_parles(t, v) for t, v in zip(args, values)])
    if result is None: return '%s; printf("%%.17g\\n", noted_now());' % c, '%s; print "%%.17g" noted_now' % p
    if result == 'str': return 'printf("%%s\\n", %s);' % c, 'print %s' % p
    if result == 'ptr': return 'printf("%%lld\\n", (long long)*%s);' % c, 'print "%%d" load %s' % p
    if result == 'bool': return 'printf("%%d\\n", %s);' % c, 'print if (%s) ["1"] ["0"]' % p
    if result == 'f64': return 'printf("%%.17g\\n", %s);' % c, 'print "%%.17g" %s' % p
    if result == 'f32': return 'printf("%%.9g\\n", %s);' % c, 'print "%%.9g" %s' % p
    if result == 'u64': return 'printf("%%llu\\n", (unsigned long long)%s);' % c, 'print "%%d" %s' % p
    return 'printf("%%lld\\n", (long long)%s);' % c, 'print "%%d" %s' % p

def write(dir, count, seed):
    rnd = random.Random(seed)
    funcs = [function(rnd, n) for n in range(count)]
    head = '#include <math.h>\n#include <stdarg.h>\n#include <stdbool.h>\n#include <stdint.h>\n#include <stdio.h>\n#include <string.h>\n'
    lib = [head, 'static double noted;', 'double noted_now(void) { return noted; }'] + [c_function(*f) for f in funcs]
    box = '#include <stdlib.h>\nstatic int64_t *boxed(int64_t v) { int64_t *p = malloc(sizeof *p); *p = v; return p; }'
    main = [head, box, 'double noted_now(void);', 'static double seen;'] + [prototype(*f) for f in funcs]
    for name, args, fixed, result in funcs:
        main += [c_called('%s_%d' % (name, i), t) for i, t in enumerate(args) if isinstance(t, tuple)]
    main.append('int main(void) {')
    prog = ['#library "gen";', '#foreign noted_now : (A -> A f64);'] + [foreign(*f) for f in funcs]
    prog += ['\\boxed [v -> \\p (alloc 1) : (ptr i64); p.store v; p];', '\\main [argv argc ->', '    \\seen (alloc 1) : (ptr f64);']
    for f in funcs:
        for _ in range(4):
            c, p = calls(rnd, *f)
            main.append('    ' + c)
            prog.append('    ' + p + ';')
    main += ['    printf("%.17g\\n", seen);', '    return 0;', '}']
    prog += ['    print "%.17g" seen.load;', '    0]']
    for name, lines in (('lib.c', lib), ('main.c', main), ('prog.par', prog)):
        with open(os.path.join(dir, name), 'w') as out: out.write('\n'.join(lines) + '\n')

def run(command, **more):
    done = subprocess.run(command, capture_output=True, **more)
    return done.returncode, done.stdout.decode(errors='replace'), done.stderr.decode(errors='replace')

def must(command):
    status, _, errors = run(command)
    if status != 0: sys.exit('%s: %s' % (' '.join(command), errors))

def main(argv):
    if len(argv) < 3: sys.exit(__doc__)
    dir, count, seed = argv[0], int(argv[1]), int(argv[2])
    os.makedirs(dir, exist_ok=True)
    write(dir, count, seed)
    if '--check' not in argv: return
    rest = argv[argv.index('--check') + 1:]
    parlesc, vm = rest[0], rest[1]
    library = rest[2] if len(rest) > 2 else None
    clang = rest[3] if len(rest) > 3 else 'clang'
    cc = os.environ.get('CC', 'cc')
    at = lambda name: os.path.join(dir, name)
    must([cc, '-O1', '-fPIC', '-shared', at('lib.c'), '-o', at('libgen.so'), '-lm'])
    must([cc, at('main.c'), at('libgen.so'), '-o', at('cmain'), '-lm'])
    env = dict(os.environ, LD_LIBRARY_PATH=dir + ':' + os.environ.get('LD_LIBRARY_PATH', ''), PARLES_LIBRARY_PATH=dir)
    wanted = run([at('cmain')], env=env)
    status, code, errors = run([parlesc, at('prog.par')])
    if status != 0: sys.exit('the program does not compile: ' + errors)
    with open(at('prog.code'), 'w') as out: out.write(code)
    got = {'the machine': run([vm, at('prog.code')], env=env)}
    if library:
        status, code, errors = run([parlesc, '--llvm', at('prog.par')])
        with open(at('prog.ll'), 'w') as out: out.write(code)
        for level in ('-O0', '-O2'):
            must([clang, level, '-Wno-override-module', at('prog.ll'), library, at('libgen.so'), '-o', at('prog'),
                  '-lpthread', '-ldl', '-lm'])
            got['compiled ' + level] = run([at('prog')], env=env)
    bad = 0
    for how, said in got.items():
        if said != wanted:
            bad += 1
            want, have = wanted[1].split('\n'), said[1].split('\n')
            first = next((i for i, (a, b) in enumerate(zip(want, have)) if a != b), min(len(want), len(have)))
            print('%s: line %d is %r, wanted %r; status %d, %s' % (how, first + 1, have[first:first + 1], want[first:first + 1], said[0], said[2].strip()))
    print('%d functions, %d lines, %s: %d different' % (count, len(wanted[1].split('\n')) - 1, ', '.join(got), bad))
    sys.exit(1 if bad else 0)

if __name__ == '__main__':
    main(sys.argv[1:])
