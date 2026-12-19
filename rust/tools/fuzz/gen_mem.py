"""Programs that write and read memory through pointers, with what each should print worked out
here, apart from both compilers and the machine: a `bytearray` and Python's `struct`.

    python3 gen_mem.py COUNT SEED > programs.txt              the programs, one to a line
    python3 gen_mem.py COUNT SEED --check PARLESC PARLESVM    compile and run each, and report
                                                              those that do something else

A program has 64 bytes from `alloc` and looks at them as numbers of every type, at any place
(aligned or not): it writes numbers, reads what is there as another type, moves on by items of
each size, keeps pointers in the memory itself and reads them back, and asks how large an item
is.  (The bytes of a number are in the order of x86-64 and AArch64, least first.)  Exits with
status 1 if any program differs (with --check)."""
import random, struct, subprocess, sys

FORM = {'i8': 'b', 'i16': 'h', 'i32': 'i', 'i64': 'q', 'u8': 'B', 'u16': 'H', 'u32': 'I', 'u64': 'Q', 'f32': 'f', 'f64': 'd'}
SIZE = {t: struct.calcsize('<' + f) for t, f in FORM.items()}
TYPES = list(FORM)
ROOM = 64

def number(rnd, t):
    """a number of the type: as it is written, and as it is"""
    if t in ('f32', 'f64'):
        x = rnd.choice([0.0, 1.5, -2.25, 0.1, 1e30, -1e-30, rnd.uniform(-1000, 1000)])
        if t == 'f32': x = struct.unpack('<f', struct.pack('<f', x))[0]
        text = repr(x)
        return (text if any(c in text for c in '.e') else text + '.0'), x
    bits = SIZE[t] * 8
    lo, hi = (0, 2**bits - 1) if t[0] == 'u' else (-2**(bits - 1), 2**(bits - 1) - 1)
    n = rnd.choice([lo, hi, 0, 1, rnd.randint(lo, hi), rnd.randint(max(lo, -99), min(hi, 99))])
    return '%d' % n, n

def shown(t, v):
    if t == 'f64': return '%.17g' % v
    if t == 'f32': return '%.9g' % v
    return '%d' % v

def at(t, place):
    """a pointer to a T at a byte of the room: by a cast of a pointer to bytes, or, where the
    place is a whole number of items on, by moving a pointer to T"""
    return '((cast b.offset %d) : (ptr %s))' % (place, t)

def program(rnd):
    mem = bytearray(ROOM)
    stmts = ['\\b (alloc %d) : (ptr u8)' % ROOM]
    out = []
    typed = {}
    for i in range(rnd.randint(4, 14)):
        t = rnd.choice(TYPES)
        place = rnd.randint(0, ROOM - SIZE[t])
        if rnd.random() < 0.4 and place % SIZE[t] == 0:
            # by items from the start
            if t not in typed:
                typed[t] = 'p%d' % len(typed)
                stmts.append('\\%s (cast b) : (ptr %s)' % (typed[t], t))
            where = '(%s.offset %d)' % (typed[t], place // SIZE[t])
        else:
            where = at(t, place)
        r = rnd.random()
        if r < 0.45:
            text, v = number(rnd, t)
            stmts.append('%s.store %s' % (where, text))
            mem[place:place + SIZE[t]] = struct.pack('<' + FORM[t], v)
        elif r < 0.85:
            v = struct.unpack_from('<' + FORM[t], mem, place)[0]
            f = '%.17g' if t == 'f64' else '%.9g' if t == 'f32' else '%d'
            stmts.append('print "%s" %s.load' % (f.replace('%', '%'), where))
            out.append((f % v).replace('-nan', 'nan'))
        elif r < 0.93:
            # a pointer kept in the room, and read back
            slot = rnd.randrange(0, ROOM - 8)
            to = rnd.randrange(ROOM)
            stmts.append('((cast b.offset %d) : (ptr (ptr u8))).store b.offset %d' % (slot, to))
            stmts.append('print "%%d" - (address ((cast b.offset %d) : (ptr (ptr u8))).load) address b' % slot)
            out.append('%d' % to)
            # (what the address is, the model does not know: the bytes are made nothing again)
            stmts.append('((cast b.offset %d) : (ptr u64)).store 0' % slot)
            mem[slot:slot + 8] = bytes(8)
        else:
            stmts.append('print "%%d %%d" (item-size %s) - (address %s.offset 3) address %s' % (where, where, where))
            out.append('%d %d' % (SIZE[t], 3 * SIZE[t]))
    stmts.append('free b')
    return '\\main [argv argc -> ' + ' ; '.join(stmts + ['0']) + ']', ''.join(line + '\n' for line in out)

def main(argv):
    if len(argv) < 2: sys.exit(__doc__)
    count, rnd = int(argv[0]), random.Random(int(argv[1]))
    progs = [program(rnd) for _ in range(count)]
    if '--check' not in argv:
        for text, _ in progs: print(text)
        return
    i = argv.index('--check'); parlesc, vm = argv[i + 1], argv[i + 2]
    bad = 0
    for text, wanted in progs:
        c = subprocess.run([parlesc], input=text.encode(), capture_output=True, timeout=60)
        if c.returncode != 0:
            got = ('', c.stderr.decode(errors='replace').strip(), c.returncode)
        else:
            r = subprocess.run([vm, '-'], input=c.stdout, capture_output=True, timeout=20)
            got = (r.stdout.decode(errors='replace'), r.stderr.decode(errors='replace').strip(), r.returncode)
        if got != (wanted, '', 0):
            bad += 1
            if bad <= 5: print(text); print('      %r\n      wanted %r' % (got, wanted))
    print('%d programs, %d different' % (count, bad))
    sys.exit(1 if bad else 0)

if __name__ == '__main__':
    main(sys.argv[1:])
