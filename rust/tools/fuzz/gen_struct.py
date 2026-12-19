"""Structs of C's of random shapes, a program that measures them, reaches into them and reads
what C wrote there, and a C program that says what all of that should be.

    python3 gen_struct.py DIR COUNT SEED                                  writes DIR/lib.c, main.c, prog.par
    python3 gen_struct.py DIR COUNT SEED --check PARLESC PARLESVM [LIBRARY [CLANG]]
                                                                          and builds and runs them

COUNT structs are declared, each with up to 8 fields: numbers of every type, pointers, arrays,
and structs declared before it, inside it or in arrays.  The names of the fields are few, so that
most are fields of several structs.  For each struct the program prints its size and how far in
each field is, has C fill one (every number in it, however deep, with a number of its own) and
prints every number that it finds there through the words of the fields; the C program prints
`sizeof`, `offsetof` and the same numbers.

With --check the library is built with `cc` (or what the environment variable CC names); the
program is run on the machine, and, if LIBRARY (the library that the crate builds) is given, as a
binary made of its LLVM code by CLANG (`clang` if it is not given).  Exits with status 1 if
anything differs."""
import os, random, subprocess, sys

C = {'i8': 'int8_t', 'i16': 'int16_t', 'i32': 'int32_t', 'i64': 'int64_t', 'u8': 'uint8_t', 'u16': 'uint16_t',
     'u32': 'uint32_t', 'u64': 'uint64_t', 'f32': 'float', 'f64': 'double'}
NUMBERS = list(C)

def struct(rnd, n, before):
    """the fields of struct n: (name, kind, type, count), kind one of number, pointer, struct"""
    fields = []
    names = rnd.sample(['a', 'b', 'c', 'd', 'e', 'x', 'y', 'next', 'tag', 'len'], rnd.randint(0 if n else 1, 8))
    for name in names:
        r = rnd.random()
        if r < 0.55: kind, ty = 'number', rnd.choice(NUMBERS)
        elif r < 0.7 or not before: kind, ty = 'pointer', rnd.choice(NUMBERS + ['s%d' % k for k in range(n + 1)])
        else: kind, ty = 'struct', 's%d' % rnd.choice(before)
        count = rnd.choice([1, 1, 1, 2, 3, 7, 16]) if rnd.random() < 0.3 else 0
        fields.append((name, kind, ty, count))
    return fields

def c_type(kind, ty):
    base = C.get(ty, 'struct ' + ty)
    return base + ' *' if kind == 'pointer' else base

def parles_type(kind, ty, count):
    t = '(ptr %s)' % ty if kind == 'pointer' else ty
    return '(array %s %d)' % (t, count) if count else t

def leaves(structs, n, c_path, p_path):
    """every number and pointer in struct n: how C names it and how the program reaches it, and its kind"""
    for name, kind, ty, count in structs[n]:
        for i in range(count or 1):
            c = '%s.%s' % (c_path, name) + ('[%d]' % i if count else '')
            p = '%s.%s' % (p_path, name)
            if count and i: p = '(%s.offset %d)' % (p, i)
            if kind == 'struct': yield from leaves(structs, int(ty[1:]), c, p)
            else: yield c, p, kind, ty

def write(dir, count, seed):
    rnd = random.Random(seed)
    structs = []
    for n in range(count):
        # (a struct that has many large ones inside it is left out of the ones after it)
        structs.append(struct(rnd, n, [k for k in range(n) if len(list(leaves(structs, k, '', ''))) < 40]))
    head = '#include <stddef.h>\n#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n'
    decl = [head]
    for n, fields in enumerate(structs):
        decl.append('struct s%d;' % n)
    for n, fields in enumerate(structs):
        body = ' '.join('%s %s%s;' % (c_type(kind, ty), name, '[%d]' % cnt if cnt else '') for name, kind, ty, cnt in fields)
        decl.append('struct s%d { %s };' % (n, body))
    lib = list(decl); main = list(decl); prog = ['#library "gen";']
    for n, fields in enumerate(structs):
        body = '  '.join('%s : %s' % (name, parles_type(kind, ty, cnt)) for name, kind, ty, cnt in fields)
        prog.append('#foreign #struct s%d {%s};' % (n, body))
    for n in range(count):
        lines = ['void fill%d(struct s%d *p) {' % (n, n)]
        for k, (c, p, kind, ty) in enumerate(leaves(structs, n, '(*p)', 'p')):
            value = '(void *)(uintptr_t)%d' % (1000 + k) if kind == 'pointer' else '%d.5' % (k + 1) if ty[0] == 'f' else '%d' % (k % 100 + 1)
            lines.append('    %s = %s;' % (c, value))
        lib.append('\n'.join(lines + ['}']))
        main.append('void fill%d(struct s%d *);' % (n, n))
        prog.append('#foreign fill%d : (A (ptr s%d) -> A);' % (n, n))
    main.append('int main(void) {')
    prog.append('\\main [argv argc ->')
    for n, fields in enumerate(structs):
        main.append('    { struct s%d *p = calloc(1, sizeof *p + 1);' % n)
        main.append('    printf("s%d %%zu\\n", sizeof *p);' % n)
        prog.append('    (\\p (alloc 1) : (ptr s%d);' % n)
        prog.append('    print "s%d %%d" item-size p;' % n)
        for name, kind, ty, cnt in fields:
            main.append('    printf("%s %%zu\\n", offsetof(struct s%d, %s));' % (name, n, name))
            prog.append('    print "%s %%d" - (address p.%s) address p;' % (name, name))
        main.append('    fill%d(p);' % n)
        prog.append('    fill%d p;' % n)
        for c, p, kind, ty in leaves(structs, n, '(*p)', 'p'):
            if kind == 'pointer':
                main.append('    printf("%%llu\\n", (unsigned long long)(uintptr_t)%s);' % c)
                prog.append('    print "%%d" address %s.load;' % p)
            elif ty[0] == 'f':
                main.append('    printf("%%g\\n", (double)%s);' % c)
                prog.append('    print "%%g" %s.load;' % p)
            else:
                main.append('    printf("%%lld\\n", (long long)%s);' % c)
                prog.append('    print "%%d" %s.load;' % p)
        main.append('    free(p); }')
        prog.append('    free p);')
    main += ['    return 0;', '}']
    prog.append('    0]')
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
    must([cc, '-O1', '-fPIC', '-shared', at('lib.c'), '-o', at('libgen.so')])
    must([cc, at('main.c'), at('libgen.so'), '-o', at('cmain')])
    env = dict(os.environ, LD_LIBRARY_PATH=dir + ':' + os.environ.get('LD_LIBRARY_PATH', ''), PARLES_LIBRARY_PATH=dir)
    wanted = run([at('cmain')], env=env)
    status, code, errors = run([parlesc, at('prog.par')])
    if status != 0: sys.exit('the program does not compile: ' + errors)
    with open(at('prog.code'), 'w') as out: out.write(code)
    got = {'the machine': run([vm, at('prog.code')], env=env)}
    if library:
        status, code, errors = run([parlesc, '--llvm', at('prog.par')])
        with open(at('prog.ll'), 'w') as out: out.write(code)
        # (one large function: without optimisation, which takes long on it)
        must([clang, '-O0', '-Wno-override-module', at('prog.ll'), library, at('libgen.so'), '-o', at('prog'),
              '-lpthread', '-ldl', '-lm'])
        got['compiled'] = run([at('prog')], env=env)
    bad = 0
    for how, said in got.items():
        if said != wanted:
            bad += 1
            want, have = wanted[1].split('\n'), said[1].split('\n')
            first = next((i for i, (a, b) in enumerate(zip(want, have)) if a != b), min(len(want), len(have)))
            print('%s: line %d is %r, wanted %r; status %d, %s' % (how, first + 1, have[first:first + 1], want[first:first + 1], said[0], said[2].strip()[:300]))
    print('%d structs, %d lines, %s: %d different' % (count, len(wanted[1].split('\n')) - 1, ', '.join(got), bad))
    sys.exit(1 if bad else 0)

if __name__ == '__main__':
    main(sys.argv[1:])
