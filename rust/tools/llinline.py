"""Writes the operations that compiled code does by itself, which the compiler has as the text
INLINE (rust/src/llvm.rs), into the compiler written in Parles, where they are the lines that
ll-inline prints (selfhost/parlesc.par): after INLINE is changed, so that the two compilers go
on writing the same LLVM code.

    python3 llinline.py [--check]

Run it anywhere: the two files are found from where this one is.  With --check nothing is
written, and the status is 1 if the lines are not the same."""
import os, sys

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..')
rust = open(os.path.join(root, 'rust', 'src', 'llvm.rs'), encoding='utf-8').read()
start = 'const INLINE: &str = "\\\n'
at = rust.index(start) + len(start)
lines = rust[at:rust.index('";', at)].splitlines()
if any('"' in line or '\\' in line for line in lines):
    sys.exit('INLINE has a character that would have to be escaped')
path = os.path.join(root, 'selfhost', 'parlesc.par')
parles = open(path, encoding='utf-8').read()
start = '\\ll-inline [\n'
at = parles.index(start) + len(start)
end = parles.index('];\n', at)
body = ';\n'.join('    print "%s"' % line.replace('%', '%%') for line in lines)
if '--check' in sys.argv[1:]:
    sys.exit(0 if parles[at:end] == body else 1)
with open(path, 'w', encoding='utf-8', newline='\n') as out:
    out.write(parles[:at] + body + parles[end:])
