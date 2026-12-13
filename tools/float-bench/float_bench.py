#!/usr/bin/env python3
"""Floating point: cpic against XC8 and Basil on the PIC18F27Q10, in the simulator.

  tools/float-bench/float_bench.py            all the compilers that are found
  tools/float-bench/float_bench.py sin cos    only these operations, without the program that uses them all

One program per operation per compiler, each the same loop over 32 inputs (x from 0.05 to 50, y from -3 to 3, fixed
seed), and one that only copies x. Printed: the flash bytes and the instruction cycles a call that the operation adds to
the copy-only program, the largest error over the inputs in units of the last place of the double precision result, and
the size of a program with all twelve operations.

Needs: cargo build --release; the simulator (../picsim/target/release/basil-sim, or $CPIC_SIM). The XC8 columns need
xc8-cc (newest /opt/microchip/xc8/v*/bin/xc8-cc, or $CPIC_XC8) and the part's device pack in ~/.mchp_packs; the Basil
column needs `basil` on PATH (or $BASIL). A compiler that is not found is left out.
"""

import glob, math, os, random, re, shutil, struct, subprocess, sys
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
W = os.path.join(ROOT, "target", "float-bench")
CPIC = os.path.join(ROOT, "target", "release", "cpic")
SIM = os.environ.get("CPIC_SIM") or os.path.join(ROOT, "..", "picsim", "target", "release", "basil-sim")


def newest(pattern):
    """The match with the highest version numbers in it, or None."""
    found = glob.glob(pattern)
    return max(found, key=lambda p: [int(x) for x in re.findall(r"\d+", p)]) if found else None


XC8 = os.environ.get("CPIC_XC8") or newest("/opt/microchip/xc8/v*/bin/xc8-cc")
DFP = newest(os.path.expanduser("~/.mchp_packs/Microchip/PIC18F-Q_DFP/*/xc8"))
BASIL = os.environ.get("BASIL") or shutil.which("basil")
N = 32
bits = lambda f: struct.unpack("<I", struct.pack("<f", f))[0]
flt = lambda u: struct.unpack("<f", struct.pack("<I", u))[0]
r32 = lambda f: flt(bits(f))
random.seed(1)
A = [r32(math.exp(random.uniform(math.log(0.05), math.log(50)))) for _ in range(N)]
B = [r32(random.choice([-1, 1]) * random.uniform(0.2, 3)) for _ in range(N)]
# name: (C expression, Basil statement, reference)
OPS = {
    "base": ("x", "r = x", lambda x, y: x),
    "add": ("x + y", "r = x + y", lambda x, y: x + y),
    "sub": ("x - y", "r = x - y", lambda x, y: x - y),
    "mul": ("x * y", "r = x * y", lambda x, y: x * y),
    "div": ("x / y", "r = x / y", lambda x, y: x / y),
    "sqrt": ("sqrtf(x)", "r = FSqr(x)", lambda x, y: math.sqrt(x)),
    "exp": ("expf(x)", "r = FExp(x)", lambda x, y: math.exp(x)),
    "log": ("logf(x)", "r = FLog(x)", lambda x, y: math.log(x)),
    "log10": ("log10f(x)", "r = FLog10(x)", lambda x, y: math.log10(x)),
    "pow": ("powf(x, y)", "r = FPow(x, y)", lambda x, y: x ** y),
    "sin": ("sinf(x)", "r = FSin(x)", lambda x, y: math.sin(x)),
    "cos": ("cosf(x)", "r = FCos(x)", lambda x, y: math.cos(x)),
    "tan": ("tanf(x)", "r = FTan(x)", lambda x, y: math.tan(x)),
}
ONLY = sys.argv[1:]
if ONLY:
    OPS = {n: OPS[n] for n in ["base", *ONLY]}
arr = lambda v, suf: ", ".join("0x%08X%s" % (bits(f), suf) for f in v)

def c_source(names, xc8):
    s = "#include <math.h>\n"
    if xc8:
        s += "#include <xc.h>\n"
    s += "#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF, LVP = ON\n"
    s += "volatile unsigned long a[%d] = {%s};\nvolatile unsigned long b[%d] = {%s};\n" % (N, arr(A, "UL"), N, arr(B, "UL"))
    s += "volatile unsigned long res[%d];\n" % N
    s += "typedef union { float f; unsigned long u; } bits_t;\nint main(void)\n{\n    unsigned char i;\n    bits_t x, y, r;\n"
    for n in names:
        s += "    for (i = 0; i < %d; i++) { x.u = a[i]; y.u = b[i]; r.f = %s; res[i] = r.u; }\n" % (N, re.sub(r"\b([xy])\b", r"\1.f", OPS[n][0]))
    if xc8:
        s += '    asm("sleep");\n    for (;;) ;\n'
    return s + "    return 0;\n}\n"

def bas_source(names):
    inc = 'Include "fmath"\n' if any(n in ("sqrt", "exp", "log", "log10", "pow", "sin", "cos", "tan") for n in names) else ""
    s = "Program FP\nDevice = 18F27Q10\nClock = 64\nConfig FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF, LVP = ON\n" + inc
    s += "Dim A(%d) As LongWord = (%s)\nDim B(%d) As LongWord = (%s)\n" % (
        N, ", ".join("$%08X" % bits(f) for f in A), N, ", ".join("$%08X" % bits(f) for f in B))
    s += "Dim Res(%d) As LongWord\nDim i As Byte\nDim x As Float\nDim y As Float\nDim r As Float\n" % N
    s += "Dim xw As x.AsLongWord\nDim yw As y.AsLongWord\nDim rw As r.AsLongWord\n\n"
    for n in names:
        s += "For i = 0 To %d\n    xw = A(i)\n    yw = B(i)\n    %s\n    Res(i) = rw\nNext\n" % (N - 1, OPS[n][1])
    return s + "End\n"

def run(cmd, cwd):
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    return p.returncode, p.stdout + p.stderr

def sim(image, dump, extra=()):
    rc, out = run([SIM, image, "--device", "18F27Q10", "--max-cycles", "400000000", "--dump", dump, *extra], W)
    stop = re.search(r"stop: (.*?)\s+cycles: (\d+)", out)
    m = re.search(r"=.*\(([0-9A-Fa-f ]+)\)", out)
    if not stop or not m or "limit" in stop.group(1).lower():
        raise RuntimeError(out[-1500:])
    by = bytes(int(h, 16) for h in m.group(1).split())
    return list(struct.unpack("<%dI" % N, by)), int(stop.group(2))

def build(comp, tag, names):
    d = os.path.join(W, comp, tag)
    os.makedirs(d, exist_ok=True)
    if comp == "cpic":
        open(d + "/p.c", "w").write(c_source(names, False))
        rc, log = run([CPIC, "p.c", "--device", "18F27Q10", "--save-temps", "-o", "p.hex"], d)
        m = re.search(r"Flash\b.*?(\d+) / \d+ bytes", log); ram = re.search(r"RAM\b.*?(\d+) / \d+ bytes", log)
        if rc or not m:
            raise RuntimeError(log)
        res, cyc = sim(d + "/p.hex", "C_res:%d" % (4 * N))
    elif comp.startswith("xc8"):
        open(d + "/p.c", "w").write(c_source(names, True))
        rc, log = run([XC8, "-mcpu=18F27Q10", "-std=c99", comp[3:], "-mdfp=" + DFP, "p.c", "-o", "p.hex"], d)
        m = re.search(r"Program space\s+used\s+\w+h\s*\(\s*(\d+)\)", log); ram = re.search(r"Data space\s+used\s+\w+h\s*\(\s*(\d+)\)", log)
        if rc or not m:
            raise RuntimeError(log)
        sym = dict(l.split()[:2] for l in open(d + "/p.sym") if len(l.split()) > 1)
        res, cyc = sim(d + "/p.elf", "0x%s:%d" % (sym["_res"], 4 * N))
    else:
        open(d + "/p.bas", "w").write(bas_source(names))
        rc, log = run([BASIL, "p.bas", "-o", "p.hex", "--keep-vars", "--report"], d)
        m = re.search(r"Flash\b.*?(\d+) / \d+ bytes", log); ram = re.search(r"RAM\b.*?(\d+) / \d+ bytes", log)
        if rc or not m:
            raise RuntimeError(log[-2000:])
        mp = re.search(r"^\s*(?:0x)?([0-9A-Fa-f]+)\s.*\bRes\b", open(d + "/p.map").read(), re.M)
        try:
            res, cyc = sim(d + "/p.hex", "FP_RES:%d" % (4 * N))
        except RuntimeError:
            if not mp:
                raise
            res, cyc = sim(d + "/p.hex", "0x%s:%d" % (mp.group(1), 4 * N))
    return int(m.group(1)), int(ram.group(1)) if ram else 0, cyc, res

def ulp_err(got, ref):
    g = flt(got); f = r32(ref)
    if math.isnan(g) or math.isinf(g):
        return float("inf")
    e = math.frexp(ref)[1] if ref else -125
    return abs(g - ref) / math.ldexp(1.0, e - 24)

for tool in (CPIC, SIM):
    if not os.path.exists(tool):
        sys.exit("float-bench: %s is not there" % tool)
os.makedirs(W, exist_ok=True)
COMPS = ["cpic"] + (["xc8-O2", "xc8-Os"] if XC8 and DFP else []) + (["basil"] if BASIL else [])
data = {}
for c in COMPS:
    for n in OPS:
        try:
            data[c, n] = build(c, n, [n])
        except Exception as ex:
            print("FAILED", c, n, str(ex)[:900])
    if ONLY:
        continue
    try:
        data[c, "all"] = build(c, "all", [n for n in OPS if n != "base"])
    except Exception as ex:
        print("FAILED", c, "all", str(ex)[:900])

def table(title, f):
    print("\n" + title)
    print("%-7s" % "op" + "".join("%12s" % c for c in COMPS))
    for n in OPS:
        if n != "base":
            print("%-7s" % n + "".join("%12s" % (f(c, n) if (c, n) in data and (c, "base") in data else "-") for c in COMPS))

table("flash bytes added over the copy-only program", lambda c, n: data[c, n][0] - data[c, "base"][0])
table("cycles per call (average of %d)" % N, lambda c, n: round((data[c, n][2] - data[c, "base"][2]) / N))
table("largest error in ulp over the inputs", lambda c, n: "%.1f" % max(ulp_err(g, OPS[n][2](x, y)) for g, x, y in zip(data[c, n][3], A, B)))
print("\ncopy-only program (bytes):", {c: data[c, "base"][0] for c in COMPS if (c, "base") in data})
if not ONLY:
    print("program using all 12:", {c: "flash %d, RAM %d" % data[c, "all"][:2] for c in COMPS if (c, "all") in data})
