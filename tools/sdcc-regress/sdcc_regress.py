#!/usr/bin/env python3
"""Run SDCC's regression suite (tests/sdcc) with cpic in the simulator.

  tools/sdcc-regress/sdcc_regress.py run [--device 18F27Q10] [-j N] [--only REGEX] [--write FILE]
  tools/sdcc-regress/sdcc_regress.py compare OLD.tsv NEW.tsv

run: generates the test programs as SDCC's framework does (tests/sdcc/README.md), builds each with cpic together
with tests/sdcc/fwk/lib/testfwk.c and tests/sdcc/support.c, runs it in basil-sim until main returns, reads the
output the framework wrote to RAM and records one row per program ("sub-case") in
target/sdcc-regress/<DEVICE>/results.tsv, and with --write also in FILE:

  group  subcase  status  failures  tests  cases  note

status: pass (summary, no failures), fail (summary with failures), compile (cpic refused it or could not build it;
note: cpic's first error), timeout (the cycle or time limit ended the run), abnormal (stopped without a summary).

compare: the rows whose status or counts differ, and sub-cases in only one file. Exit status 1 when any got worse
(more failures, or pass -> anything else), so it can gate a change.
"""

import argparse
import concurrent.futures
import csv
import os
import re
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SUITE = os.path.join(ROOT, "tests", "sdcc")

# SDCC's own storage-class keywords, which its framework and tests use outside `#ifdef __SDCC` (testfwk.h removes
# them only for some SDCC ports and the host): to cpic they are nothing.
KEYWORDS = ["__code", "__data", "__idata", "__pdata", "__xdata", "__near", "__far", "__reentrant"]

FIELDS = ["group", "subcase", "status", "failures", "tests", "cases", "note"]
RANK = {"pass": 0, "fail": 1, "abnormal": 2, "timeout": 2, "compile": 3}

FUNC = re.compile(r"^(?:\W*void\W+)?\W*(test\w*)\W*\(\W*void\W*\)")   # generate-cases.py / mkdrv.py


# ------------------------------------------------------------------ generating the test programs

def read(path):
    with open(path, encoding="latin-1") as f:
        return f.read()


def write(path, text, encoding="latin-1"):
    """Generated programs are written as the sources were read (byte for byte); outputs, which hold cpic's messages, as
    UTF-8."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding=encoding, errors="replace") as f:
        f.write(text)


def suite_table(functions, name):
    """__runSuite, __numCases and __getSuiteName, as generate-cases.py and mkdrv.py write them."""
    t = "\nvoid\n__runSuite(void)\n{\n"
    for f in functions:
        t += f'  __prints("Running {f}\\n");\n  {f}();\n'
    t += "}\n"
    t += f"\nconst int __numCases = {len(functions)};\n"
    t += f'\n__code const char *\n__getSuiteName(void)\n{{\n  return "{name}";\n}}\n'
    return t


def parse_template(lines):
    """The `name: value, value` lines of the leading comment, and the test functions after it."""
    repl, functions, header = [], [], True
    for line in lines:
        line = line.strip()
        if header:
            if ":" in line:
                name, raw = line.split(":", 1)
                repl.append((name.strip(), [v.strip() for v in raw.split(",")]))
            elif "*/" in line:
                header = False
        else:
            m = FUNC.match(line)
            if m:
                functions.append(m.group(1))
    return repl, functions


def gen_template(src, outdir):
    """tests/X.c.in: one program per combination of the values (generate-cases.py), in outdir/X/."""
    stem = os.path.basename(src)[:-len(".c.in")]
    lines = read(src).splitlines(keepends=True)
    repl, functions = parse_template(lines)
    template = "".join(lines) + suite_table(functions, "{testcase}")
    made = []

    def permute(name, rest, trans):
        if not rest:
            trans = dict(trans, testcase=name.replace("\\", "\\\\"))
            text = re.sub(r"\{([\w_]+)\}", lambda m: trans.get(m.group(1), m.group(0)), template)
            path = os.path.join(outdir, stem, name + ".c")
            write(path, text)
            made.append((stem, name, path))
            return
        key, values = rest[0]
        for v in values:
            part = re.sub(r"\s+", "_", v) if v else "none"
            permute(f"{name}_{key}_{part}", rest[1:], dict(trans, **{key: v}))

    permute(stem, repl, {})
    return made


def gen_driver(src, out, suite_name):
    """tests/X.c (and the m4 output): include it, then the suite table (mkdrv.py)."""
    _, functions = parse_template(read(src).splitlines())
    write(out, f'#include "{src}"\n' + suite_table(functions, suite_name))


def main_args(text):
    if re.search(r"main.*argv", text):
        return " 0, 0"
    if re.search(r"main.*argc", text):
        return " 0"
    return ""


# The programs with a main of their own (gte, qct, tcc) are wrapped as SDCC's cases/Makefile.in wraps them: main
# becomes main_, called once from __runSuite. What SDCC writes for itself under `#ifdef __SDCC` is written here for
# cpic instead (no `#pragma std_sdcc99`), and two things differ, both because cpic has no <setjmp.h>:
#   exit(i)  SDCC longjmps back to __runSuite after ASSERT(!i); here exit(i) is ASSERT(!i), then the summary and
#            the end of the program (__finishSuite, fwk/lib/testfwk.c).
#   abort()  ASSERT(0), as SDCC's, but by a macro: cpic's <stdlib.h> defines exit and abort itself, so it is
#            included first and the test's own calls and declarations are renamed.
PROLOGUE = """#include <testfwk.h>
#include <stdlib.h>
void __finishSuite(void);
void __sdcc_exit(int i) { ASSERT(!i); __finishSuite(); }
void __sdcc_abort(void) { ASSERT(0); }
#define exit __sdcc_exit
#define abort __sdcc_abort
"""


def gen_qct_tcc(src, out, kind):
    """qct/X.c and tcc/X.c."""
    stem = os.path.basename(src)[:-2]
    text = read(src)
    w = PROLOGUE
    w += "const int __numCases = 1;\n"
    w += f'__code const char * __getSuiteName(void) {{ return "{kind}/{stem}"; }}\n'
    w += "#define main main_\n"
    w += "#define MAINARGS" + main_args(text) + "\n"
    if kind == "tcc":
        if "__FUNCTION__" in text:
            w += "#define __FUNCTION__ __func__\n"
        if "tcc_backtrace" in text:
            w += "#define tcc_backtrace printf\n"
    w += f'#include "{src}"\n'
    if kind == "tcc":
        w += "#undef abort\n"   # as SDCC (77_push_pop_macro.c)
    w += 'void __runSuite(void) { __prints("Running main\\n"); ASSERT(!main_(MAINARGS)); }\n'
    write(out, w)


def gen_gte(src, out):
    """gte/X.c: a gcc torture test, with SDCC's stand-ins for what gcc predefines."""
    stem = os.path.basename(src)[:-2]
    text = read(src)
    w = PROLOGUE
    if "__CHAR_BIT__" in text:
        w += "#include <limits.h>\n#define __CHAR_BIT__ CHAR_BIT\n"
    if "__INT_MAX__" in text:
        w += "#include <limits.h>\n#define __INT_MAX__ INT_MAX\n"
    if "__SIZE_TYPE__" in text:
        w += "#include <stddef.h>\n#define __SIZE_TYPE__ size_t\n"
    if "__LONG_LONG_MAX__" in text:
        w += "#include <limits.h>\n#define __LONG_LONG_MAX__ LLONG_MAX\n"
    if "__INTPTR_TYPE__" in text:
        w += "#define __INTPTR_TYPE__ intptr_t\n"
    if "__builtin_abort" in text:
        w += "void __builtin_abort(void){ASSERT(0);}\n"
    if "__builtin_unreachable" in text:
        w += "void __builtin_unreachable(void){}\n"
    if "__builtin_memset" in text:
        w += "#include <string.h>\n#define __builtin_memset memset\n"
    w += "#define main main_\n#define assert ASSERT\n"
    w += "#define MAINARGS" + main_args(text) + "\n"
    w += f'#include "{src}"\n'
    w += 'void __runSuite(void) { __prints("Running main\\n"); main_(MAINARGS); }\n'
    w += "const int __numCases = 1;\n"
    w += f'__code const char * __getSuiteName(void) {{ return "gte/{stem}"; }}\n'
    write(out, w)


def gte_skips():
    skips = set()
    for line in read(os.path.join(SUITE, "gte-skip.txt")).splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            skips.add(line)
    return skips


def generate(casedir):
    """Every test program: (group, subcase, path)."""
    cases = []
    tdir = os.path.join(SUITE, "tests")
    for f in sorted(os.listdir(tdir)):
        src = os.path.join(tdir, f)
        if f.endswith(".c.in"):
            cases += gen_template(src, casedir)
        elif f.endswith(".c"):
            name = "tst_" + f[:-2]
            out = os.path.join(casedir, name + ".c")
            gen_driver(src, out, f)
            cases.append((name, name, out))
        elif f.endswith(".m4"):
            name = "m4_" + f[:-3]
            m4c = os.path.join(casedir, f[:-3] + ".m4c")
            r = subprocess.run(["m4", "-I", os.path.join(SUITE, "m4include"), "rtmacros.m4", src],
                               capture_output=True, text=True, encoding="latin-1")
            if r.returncode:
                sys.exit(f"sdcc-regress: m4 failed on {src}: {r.stderr.strip()}")
            write(m4c, r.stdout)
            out = os.path.join(casedir, name + ".c")
            gen_driver(m4c, out, f[:-3] + ".m4c")
            cases.append((name, name, out))
    skips = gte_skips()
    for f in sorted(os.listdir(os.path.join(SUITE, "gte"))):
        if f.endswith(".c") and f not in skips:
            name = "gte_" + f[:-2]
            out = os.path.join(casedir, name + ".c")
            gen_gte(os.path.join(SUITE, "gte", f), out)
            cases.append((name, name, out))
    for kind in ("qct", "tcc"):
        for f in sorted(os.listdir(os.path.join(SUITE, kind))):
            if f.endswith(".c"):
                name = f"{kind}_{f[:-2]}"
                out = os.path.join(casedir, name + ".c")
                gen_qct_tcc(os.path.join(SUITE, kind, f), out, kind)
                cases.append((name, name, out))
    return cases


# ------------------------------------------------------------------ building and running one program

def is_pic16(device):
    path = os.path.join(ROOT, "devices", device + ".toml")
    try:
        return re.search(r'^family\s*=\s*"pic16e"', read(path), re.M) is not None
    except OSError:
        return False


def ranges(addr, size, pic16):
    """Data ranges of an object of `size` bytes at `addr`. On the enhanced mid-range PIC16 one that starts in a
    bank's 80-byte GPR block continues in the next bank's (as tests/common/mod.rs reads them)."""
    if not pic16 or not 0x20 <= (addr & 0x7F) < 0x70:
        return [(addr, size)]
    out = []
    while size > 0:
        n = min(0x70 - (addr & 0x7F), size)
        out.append((addr, n))
        size -= n
        addr = (addr & ~0x7F) + 0x80 + 0x20
    return out


def tail_text(ring, pos):
    """The overflow ring in write order; if it wrapped (no NUL left) its oldest, partial line is dropped."""
    pos %= len(ring)
    data = ring[pos:] + ring[:pos]
    if b"\0" in data:
        data = data.replace(b"\0", b"")
    else:
        data = data.split(b"\n", 1)[1] if b"\n" in data else b""
    return data.decode("latin-1")


def first_error(text):
    for line in text.splitlines():
        if "error" in line:
            return line.strip()[:200]
    return text.strip().splitlines()[0][:200] if text.strip() else ""


def classify(text):
    m = re.search(r"--- Summary: (\d+)/(\d+)/(\d+):", text)
    if not m:
        return "abnormal", "", "", ""
    f, t, c = (int(x) for x in m.groups())
    return ("fail" if f else "pass"), f, t, c


def run_one(args, group, subcase, path, outdir):
    """One program's row; a failure of this tool on one program is that program's result, not the end of the run."""
    try:
        return run_one_inner(args, group, subcase, path, outdir)
    except Exception as e:   # noqa: BLE001 - reported in the row
        return [group, subcase, "abnormal", "", "", "", f"sdcc-regress: {type(e).__name__}: {e}"[:200]]


def run_one_inner(args, group, subcase, path, outdir):
    build = os.path.join(outdir, "build", group)
    os.makedirs(build, exist_ok=True)
    hexfile = os.path.join(build, subcase + ".hex")
    pic16 = is_pic16(args.device)
    cmd = [args.cpic, *[f"-D{k}=" for k in KEYWORDS], "-I", os.path.join(SUITE, "fwk", "include")]
    if pic16:
        cmd += [f"-DMAILBOX_SIZE={args.mailbox_size}", "-DSDCC_REGRESS_PIC16"]
    cmd += [os.path.join(SUITE, "fwk", "lib", "testfwk.c"), os.path.join(SUITE, "support.c"), path,
            "--device", args.device, "-o", hexfile]
    out_path = os.path.join(outdir, "out", group, subcase + ".out")

    def done(status, f="", t="", c="", note="", text=""):
        note = note.replace(ROOT + os.sep, "")  # results files are committed: no local paths
        write(out_path, text + (f"\n--- {status}: {note}\n" if note else ""), "utf-8")
        return [group, subcase, status, f, t, c, note]

    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=args.compile_timeout)
    except subprocess.TimeoutExpired:
        return done("compile", note=f"cpic took longer than {args.compile_timeout} s")
    if r.returncode:
        return done("compile", note=first_error(r.stderr + r.stdout))

    listing = read(os.path.splitext(hexfile)[0] + ".S")

    def sym(name):
        m = re.search(rf"^C_{name} equ 0x([0-9A-Fa-f]+)", listing, re.M)
        return int(m.group(1), 16) if m else None

    size = args.mailbox_size if pic16 else 512
    parts = [("mailbox", ranges(sym("mailbox"), size, pic16)), ("ovf", [(sym("mailbox_ovf"), 1)]),
             ("tail", ranges(sym("mailbox_tail"), 64, pic16)), ("tail_pos", [(sym("mailbox_tail_pos"), 1)])]
    if any(a is None for _, rs in parts for a, _ in rs):
        return done("compile", note="the listing has no mailbox symbols")
    reads = [rg for _, rs in parts for rg in rs]
    sim = [args.sim, hexfile, "--device", args.device]
    if pic16:
        sim += ["--devices", os.path.join(ROOT, "devices")]
    # A test ends at __halt, where the simulator stops: by returning from main, or through its exit()
    # (__finishSuite, fwk/lib/testfwk.c). The simulator takes the label from the listing beside the hex file.
    sim += ["--max-cycles", str(args.max_cycles), "--dump", ",".join(f"0x{a:X}:{n}" for a, n in reads)]
    try:
        s = subprocess.run(sim, capture_output=True, text=True, timeout=args.timeout)
    except subprocess.TimeoutExpired:
        return done("timeout", note=f"the simulator ran longer than {args.timeout} s")
    stop = re.search(r"^stop: (\S+).*$", s.stdout, re.M)
    dumps = [bytes(int(b, 16) for b in m.group(1).split())
             for m in re.finditer(r"^\S+ = .*?\(([0-9A-Fa-f ]+)\)\s*$", s.stdout, re.M)]
    if not stop or len(dumps) != len(reads):
        return done("abnormal", note=first_error(s.stderr) or "the simulator printed no result")
    if stop.group(1) == "Cycles":
        return done("timeout", note=stop.group(0))
    it = iter(dumps)
    mem = {name: b"".join(next(it) for _ in rs) for name, rs in parts}
    text = mem["mailbox"].split(b"\0", 1)[0].decode("latin-1")
    if mem["ovf"][0]:
        text += ("" if text.endswith("\n") else "\n") + '--- FAIL: "mailbox overflow: output was truncated"\n'
        text += tail_text(mem["tail"], mem["tail_pos"][0])
    if stop.group(1) != "Halt":
        return done("abnormal", note=stop.group(0), text=text)
    status, f, t, c = classify(text)
    return done(status, f, t, c, "" if status in ("pass", "fail") else "no summary line", text)


# ------------------------------------------------------------------ commands

def cmd_run(args):
    for tool, what in ((args.cpic, "cpic (cargo build --release)"), (args.sim, "basil-sim (CPIC_SIM)")):
        if not (os.path.isfile(tool) and os.access(tool, os.X_OK)):
            sys.exit(f"sdcc-regress: {what} not found at {tool}")
    outdir = os.path.join(ROOT, "target", "sdcc-regress", args.device)
    shutil.rmtree(outdir, ignore_errors=True)
    cases = generate(os.path.join(outdir, "cases"))
    if args.only:
        cases = [c for c in cases if re.search(args.only, c[1])]
    print(f"sdcc-regress: {len(cases)} programs for {args.device}", file=sys.stderr)
    rows = []
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        futures = [pool.submit(run_one, args, g, s, p, outdir) for g, s, p in cases]
        for i, fut in enumerate(concurrent.futures.as_completed(futures), 1):
            rows.append(fut.result())
            if i % 250 == 0:
                print(f"sdcc-regress: {i}/{len(cases)}", file=sys.stderr)
    rows.sort(key=lambda r: (r[0], r[1]))
    for path in [os.path.join(outdir, "results.tsv")] + ([args.write] if args.write else []):
        with open(path, "w", newline="", encoding="utf-8") as f:
            w = csv.writer(f, delimiter="\t", lineterminator="\n")
            w.writerow(FIELDS)
            w.writerows(rows)
    counts = {}
    for r in rows:
        counts[r[2]] = counts.get(r[2], 0) + 1
    tests = sum(int(r[4]) for r in rows if r[4] != "")
    failures = sum(int(r[3]) for r in rows if r[3] != "")
    print(f"{args.device}: {len(rows)} programs: " + ", ".join(f"{k} {counts.get(k, 0)}" for k in RANK)
          + f"; {failures} failed of {tests} tests run")
    return 0


def load(path):
    with open(path, newline="", encoding="utf-8") as f:
        return {(r["group"], r["subcase"]): r for r in csv.DictReader(f, delimiter="\t")}


def cmd_compare(args):
    old, new = load(args.old), load(args.new)
    worse = better = changed = 0
    for key in sorted(set(old) | set(new)):
        o, n = old.get(key), new.get(key)
        name = "/".join(key) if key[0] != key[1] else key[0]
        if o is None or n is None:
            print(f"only in {'new' if o is None else 'old':4}  {name}: {(n or o)['status']}")
            continue
        if (o["status"], o["failures"], o["tests"]) == (n["status"], n["failures"], n["tests"]):
            continue
        changed += 1
        of, nf = int(o["failures"] or 0), int(n["failures"] or 0)
        if RANK[n["status"]] > RANK[o["status"]] or (n["status"] == o["status"] and nf > of):
            worse, tag = worse + 1, "WORSE"
        elif RANK[n["status"]] < RANK[o["status"]] or nf < of:
            better, tag = better + 1, "better"
        else:
            tag = "changed"
        print(f"{tag:13} {name}: {o['status']} {o['failures']}/{o['tests']} -> {n['status']} {n['failures']}/{n['tests']}")
    print(f"{len(new)} programs; {changed} changed: {worse} worse, {better} better")
    return 1 if worse else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run", help="build and run every program")
    r.add_argument("--device", default="18F27Q10")
    r.add_argument("-j", "--jobs", type=int, default=os.cpu_count())
    r.add_argument("--only", help="only the sub-cases whose name matches this regular expression")
    r.add_argument("--write", help="also write the results to this file (for example tests/sdcc/results/<DEVICE>.tsv)")
    r.add_argument("--cpic", default=os.path.join(ROOT, "target", "release", "cpic"))
    r.add_argument("--sim", default=os.environ.get("CPIC_SIM") or os.path.join(ROOT, "..", "picsim", "target", "release", "basil-sim"))
    r.add_argument("--max-cycles", type=int, default=200_000_000)
    r.add_argument("--timeout", type=int, default=900, help="seconds one simulation may take")
    r.add_argument("--compile-timeout", type=int, default=300)
    r.add_argument("--mailbox-size", type=int, default=320, help="bytes of output kept on a PIC16 (PIC18: 512)")
    c = sub.add_parser("compare", help="what changed between two results files")
    c.add_argument("old")
    c.add_argument("new")
    args = ap.parse_args()
    args.device = args.device.upper().removeprefix("PIC") if args.cmd == "run" else None
    return cmd_run(args) if args.cmd == "run" else cmd_compare(args)


if __name__ == "__main__":
    sys.exit(main())
