"""Compile and run every program in tests/, through the same two-process
pipeline as the command line (compiler | VM), and compare what it prints
with the .expected file beside it.

    python3 ParlesTest.py            run and compare
    python3 ParlesTest.py --update   rewrite the .expected files
"""
import sys
from os import listdir, path
from subprocess import run, PIPE, STDOUT

here = path.dirname(path.abspath(__file__))
testdir = path.join(here, "tests")

def execute(fname):
  with open(path.join(testdir, fname), "r") as f:
    cproc = run([sys.executable, path.join(here, "ParlesCompiler.py")],
                stdin=f, stdout=PIPE, stderr=PIPE, text=True)
  if cproc.returncode != 0:
    return cproc.stderr.strip() + "\n"
  vmproc = run([sys.executable, path.join(here, "ParlesVM.py")],
               input=cproc.stdout, stdout=PIPE, stderr=STDOUT, text=True)
  return vmproc.stdout

def main(update):
  failed = 0
  names = [n for n in listdir(testdir) if n.endswith(".par")]
  names.sort(key=lambda n: (len(n), n))
  for fname in names:
    output = execute(fname)
    efile = path.join(testdir, fname[:-4] + ".expected")
    if update:
      with open(efile, "w") as f: f.write(output)
      print("wrote", path.basename(efile))
    elif not path.exists(efile):
      print("?    ", fname, "(no .expected file)")
      print(output)
    elif open(efile).read() == output:
      print("ok   ", fname)
    else:
      failed += 1
      print("FAIL ", fname)
      print("--- expected\n" + open(efile).read() + "--- got\n" + output)
  return failed

if __name__ == "__main__":
  sys.exit(1 if main("--update" in sys.argv) else 0)
