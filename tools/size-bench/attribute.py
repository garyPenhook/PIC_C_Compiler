#!/usr/bin/env python3
"""Where the flash of the size benchmark goes, cpic against XC8 -Os, by source function.

  tools/size-bench/size_bench.py                     first: builds what this reads, in target/size-bench
  tools/size-bench/attribute.py [PROGRAM...]         default: every program in benchmarks/size

Every byte (PIC18) or word (PIC16) of each hex file is charged to the function whose source line it came from, through
cpic's .lst and XC8's .cmf, so that inlined code counts for the function it was written in. Library routines, constant
data and start-up code are listed on their own. cpic puts a routine used once inline, so compare a function together
with the routines XC8 calls for it. The line at the end of each table is cpic/XC8 by group.

It reads whatever the last size_bench.py run left: run that again after changing the compiler or a program. The
function ranges are found by a simple scan of the C source, good for the benchmark programs, not for any C file.
"""

import argparse
import bisect
import collections
import os
import re
import sys

sys.dont_write_bytecode = True  # no __pycache__ in tools/ for the one local import
from size_bench import BENCH, OUT, PARTS, programs  # noqa: E402


def functions(path):
    """{source line: name of the function it is in}."""
    out, name, depth = {}, None, 0
    with open(path) as f:
        for n, line in enumerate(f, 1):
            if depth == 0:
                m = re.match(r"(?!typedef|enum|#)[A-Za-z].*?\b(\w+)\s*\([^;]*\)\s*(\{.*)?$", line)
                if m and not line.rstrip().endswith(";"):
                    name = m.group(1)
            if name:
                out[n] = name
            depth += line.count("{") - line.count("}")
            if depth == 0 and "}" in line:
                name = None
    return out


def hex_addresses(path, unit):
    """The program-memory addresses the hex file fills, in the part's unit (below 0x10000: no configuration words)."""
    base, used = 0, set()
    with open(path) as f:
        for line in f:
            count, addr, kind = int(line[1:3], 16), int(line[3:7], 16), int(line[7:9], 16)
            if kind == 4:
                base = int(line[9:13], 16) << 16
            elif kind == 0:
                for b in range(base + addr, base + addr + count):
                    if b < 0x10000:  # on PIC16 too: the file counts bytes, two to a word
                        used.add(b // 2 if unit == "words" else b)
    return sorted(used)


def charge(hexfile, unit, marks):
    """Counts each filled address for the last mark (address, key) at or below it."""
    marks = sorted(marks, key=lambda m: m[0])
    starts = [m[0] for m in marks]
    total = collections.Counter()
    for a in hex_addresses(hexfile, unit):
        i = bisect.bisect_right(starts, a) - 1
        total[marks[i][1] if i >= 0 else "start-up"] += 1
    return total


def cpic_flash(prog, part, unit, funcs):
    stem = os.path.join(OUT, "cpic", part, prog)
    with open(stem + ".lst") as f:
        lines = f.read().split("\n")

    # The routine table of the listing's header; a program that is all one body has none.
    first = next((i for i, l in enumerate(lines) if re.match(r";\s+routines", l)), len(lines))
    routines = {}
    for l in lines[first:]:
        m = re.match(r";\s+0x([0-9A-F]+)\s+\d+\s+(?:(helper|Sub/Function)\s+)?(\S.*)$", l)
        if m:
            routines[int(m.group(1), 16)] = (m.group(2), m.group(3))
    starts = sorted(routines)

    def key_of(kind, name):
        if kind == "helper":
            return "helper " + name
        return name if kind else "table " + name

    outlined = [int(m.group(1), 16) for l in lines if (m := re.match(r"([0-9A-F]{4,6})\s+__PL\d+:", l))]
    marks, func = [], None
    for l in lines:
        if m := re.match(r"\s*; \w+\.c:(\d+)\s", l):
            func = funcs.get(int(m.group(1)), "?")
        elif m := re.match(r"([0-9A-F]{4,6})\s+\S", l):
            a = int(m.group(1), 16)
            i = bisect.bisect_right(starts, a) - 1
            kind, name = routines[starts[i]] if i >= 0 else (None, "")
            body = not name or name.startswith("(start-up")
            if kind:
                key = key_of(kind, name)
            elif not body and outlined and a >= min(outlined):
                key = "outlined sequences (__PL)"
            else:
                key = (func or "start-up") if body else "table " + name
            marks.append((a, key))
    # A routine or table may have no instruction line of its own: mark where each begins, and each outlined sequence.
    marks += [(a, key_of(*routines[a])) for a in starts if a > 0]
    marks += [(a, "outlined sequences (__PL)") for a in outlined]
    return charge(stem + ".hex", unit, marks)


def xc8_flash(prog, part, unit, funcs):
    stem = os.path.join(OUT, "xc8-Os", part, prog, prog)
    marks = []
    with open(stem + ".cmf") as f:
        for l in f:
            m = re.match(r"([0-9A-F]+) (\S+) (?:CODE|STRCODE) >(\d+):(.*)$", l.rstrip())
            if not m:
                continue
            addr, psect, line, src = int(m.group(1), 16), m.group(2), int(m.group(3)), m.group(4)
            if src.endswith(prog + ".c"):
                key = funcs.get(line, f"line {line}")
            elif src.endswith(".c"):
                key = "helper " + os.path.basename(src)
            elif src.endswith("startup.s") or psect == "cinit":
                key = "start-up"
            else:
                key = "start-up " + psect
            marks.append((addr, key))
    # Constant data has no source lines: its sections are in the symbol file.
    with open(stem + ".sym") as f:
        for l in f:
            p = l.split()
            if len(p) > 3 and int(p[1], 16) and (
                    (p[3] == "STRCODE" and p[0].startswith("__pstringtext"))
                    or p[0] in ("__Lsmallconst", "__Lmediumconst")):
                marks.append((int(p[1], 16), "constant tables"))
    return charge(stem + ".hex", unit, marks)


def group(key):
    if key.startswith("helper"):
        return "helpers"
    if key.startswith("table") or key == "constant tables":
        return "const data"
    if key.startswith("start-up"):
        return "start-up"
    return "program code"


def report(prog, part, unit):
    funcs = functions(os.path.join(BENCH, prog + ".c"))
    cpic = cpic_flash(prog, part, unit, funcs)
    xc8 = xc8_flash(prog, part, unit, funcs)
    print(f"== {prog} {part} ({unit if unit == 'words' else 'bytes'}): cpic {sum(cpic.values())}, "
          f"XC8 -Os {sum(xc8.values())}")
    print(f"   {'':36} {'cpic':>5} {'XC8':>5} {'diff':>6}")
    groups = collections.defaultdict(lambda: [0, 0])
    for key in sorted(set(cpic) | set(xc8), key=lambda k: (xc8[k] - cpic[k], k)):
        print(f"   {key:36} {cpic[key]:5} {xc8[key]:5} {cpic[key] - xc8[key]:+6}")
        groups[group(key)][0] += cpic[key]
        groups[group(key)][1] += xc8[key]
    print("   " + "  ".join(f"{g}: {c}/{x} ({c - x:+})" for g, (c, x) in sorted(groups.items())))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("program", nargs="*", help="name of a program in benchmarks/size, without .c")
    args = ap.parse_args()
    unknown = sorted(set(args.program) - set(programs()))
    if unknown:
        ap.error(f"no such program: {', '.join(unknown)}")
    for prog in args.program or programs():
        for part, unit in PARTS:
            try:
                report(prog, part, unit)
            except FileNotFoundError as e:
                sys.stderr.write(f"attribute: {e.filename} is missing: run tools/size-bench/size_bench.py first "
                                 "(with XC8 installed)\n")
                return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
