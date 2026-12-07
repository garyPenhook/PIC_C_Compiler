#!/usr/bin/env python3
"""Flash and RAM of cpic against XC8 and SDCC on the programs in benchmarks/size/.

  tools/size-bench/size_bench.py                     print the table
  tools/size-bench/size_bench.py --write FILE        also save the cpic and XC8 rows (benchmarks/size/baseline.tsv)
  tools/size-bench/size_bench.py --compare FILE      add the change against a saved file; exit 1 if a cpic row grew
  tools/size-bench/size_bench.py --no-xc8            cpic rows only

cpic and XC8 (-O2, -Os) are built here. SDCC is not: its rows are SDCC 4.6.5's, measured once with the same programs
and parts and kept in benchmarks/size/sdcc-4.6.5.tsv as a fixed reference.

Flash is in the part's program-memory unit (bytes on PIC18, words on PIC16); RAM is bytes. "x XC8" is the row's flash
divided by XC8's smallest (-Os) on the same program and part.

Needs: cargo build --release; for the XC8 rows, xc8-cc (newest /opt/microchip/xc8/v*/bin/xc8-cc, or $CPIC_XC8) and
the parts' device packs (~/.mchp_packs, or an MPLAB X installation).
"""

import argparse
import csv
import glob
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BENCH = os.path.join(ROOT, "benchmarks", "size")
OUT = os.path.join(ROOT, "target", "size-bench")

# The parts SDCC 4.6.5 was measured on, so that its reference rows compare: (part, flash unit).
PARTS = [("18F45K22", "B"), ("16F18345", "words")]
XC8_LEVELS = ["-O2", "-Os"]
FIELDS = ["program", "part", "compiler", "flags", "flash", "unit", "ram"]


def run(cmd, cwd):
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    return p.returncode, p.stdout + p.stderr


def find_xc8():
    if os.environ.get("CPIC_XC8"):
        return os.environ["CPIC_XC8"]
    found = glob.glob("/opt/microchip/xc8/v*/bin/xc8-cc")
    found.sort(key=lambda p: [int(x) for x in re.findall(r"\d+", p.split("/xc8/")[1].split("/")[0])])
    return found[-1] if found else None


def find_dfp(part):
    """The newest installed device pack that describes the part (its folder, holding xc8/)."""
    roots = [os.path.expanduser("~/.mchp_packs/Microchip")] + glob.glob("/opt/microchip/mplabx/*/packs/Microchip")
    hits = []
    for r in roots:
        for edc in glob.glob(os.path.join(r, "*", "*", "edc", f"PIC{part}.PIC")):
            pack = os.path.dirname(os.path.dirname(edc))
            hits.append(([int(x) for x in re.findall(r"\d+", os.path.basename(pack))], pack))
    return max(hits)[1] if hits else None


def build_cpic(prog, part):
    out = os.path.join(OUT, "cpic", part)
    os.makedirs(out, exist_ok=True)
    rc, log = run([os.path.join(ROOT, "target", "release", "cpic"), os.path.join(BENCH, prog + ".c"),
                   "--device", part, "-o", os.path.join(out, prog + ".hex")], out)
    flash = re.search(r"^\s*Flash\b.*?(\d+) / \d+ (bytes|words)", log, re.M)
    ram = re.search(r"^\s*RAM\b.*?(\d+) / \d+ bytes", log, re.M)
    if rc != 0 or not flash or not ram:
        sys.stderr.write(f"size-bench: cpic {part} {prog} failed:\n{log}\n")
        return None
    return int(flash.group(1)), int(ram.group(1))


def build_xc8(xc8, prog, part, level):
    out = os.path.join(OUT, "xc8" + level, part, prog)
    os.makedirs(out, exist_ok=True)
    dfp = find_dfp(part)
    cmd = [xc8, f"-mcpu={part}", level] + ([f"-mdfp={dfp}/xc8"] if dfp else []) + \
          [os.path.join(BENCH, prog + ".c"), "-o", prog + ".hex"]
    rc, log = run(cmd, out)
    flash = re.search(r"Program space\s+used\s+\w+h\s*\(\s*(\d+)\)", log)
    ram = re.search(r"Data space\s+used\s+\w+h\s*\(\s*(\d+)\)", log)
    if rc != 0 or not flash or not ram:
        sys.stderr.write(f"size-bench: XC8 {part} {level} {prog} failed:\n{log}\n")
        return None
    return int(flash.group(1)), int(ram.group(1))


def programs():
    return sorted(os.path.splitext(os.path.basename(p))[0] for p in glob.glob(os.path.join(BENCH, "*.c")))


def measure(with_xc8):
    xc8 = find_xc8() if with_xc8 else None
    if with_xc8 and not xc8:
        sys.stderr.write("size-bench: XC8 not found; its rows are left out\n")
    rows = []
    for prog in programs():
        for part, unit in PARTS:
            r = build_cpic(prog, part)
            if r:
                rows.append(dict(program=prog, part=part, compiler="cpic", flags="", flash=r[0], unit=unit, ram=r[1]))
            for level in (XC8_LEVELS if xc8 else []):
                r = build_xc8(xc8, prog, part, level)
                if r:
                    rows.append(dict(program=prog, part=part, compiler="xc8", flags=level, flash=r[0], unit=unit,
                                     ram=r[1]))
    return rows


def load(path):
    with open(path, newline="") as f:
        return list(csv.DictReader(f, delimiter="\t"))


def key(r):
    return (r["program"], r["part"], r["compiler"], r["flags"])


def print_table(rows, old=None):
    best = {}
    for r in rows:
        if r["compiler"] == "xc8":
            k = (r["program"], r["part"])
            best[k] = min(best.get(k, 10**9), int(r["flash"]))
    hdr = f"{'program':10} {'part':9} {'compiler':11} {'flags':8} {'flash':>7} {'unit':5} {'ram':>5} {'x XC8':>6}"
    if old is not None:
        hdr += f" {'d flash':>8} {'d ram':>6}"
    print(hdr)
    order = {"cpic": 0, "xc8": 1, "sdcc-4.6.5": 2}
    for r in sorted(rows, key=lambda r: (r["program"], r["part"], order.get(r["compiler"], 9), r["flags"])):
        k = (r["program"], r["part"])
        ratio = f"{int(r['flash']) / best[k]:.2f}" if k in best and r["compiler"] != "xc8" else ""
        line = (f"{r['program']:10} {r['part']:9} {r['compiler']:11} {r['flags']:8} {int(r['flash']):>7} "
                f"{r['unit']:5} {int(r['ram']):>5} {ratio:>6}")
        if old is not None and r["compiler"] != "sdcc-4.6.5":
            o = old.get(key(r))
            line += (f" {int(r['flash']) - int(o['flash']):>+8} {int(r['ram']) - int(o['ram']):>+6}" if o
                     else f" {'new':>8}")
        print(line)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--write", metavar="FILE")
    ap.add_argument("--compare", metavar="FILE")
    ap.add_argument("--no-xc8", action="store_true")
    args = ap.parse_args()

    rows = measure(not args.no_xc8)
    old = {key(r): r for r in load(args.compare)} if args.compare else None
    print_table(rows + load(os.path.join(BENCH, "sdcc-4.6.5.tsv")), old)

    if args.write:
        with open(args.write, "w", newline="") as f:
            w = csv.DictWriter(f, fieldnames=FIELDS, delimiter="\t", lineterminator="\n")
            w.writeheader()
            w.writerows(rows)

    if sum(r["compiler"] == "cpic" for r in rows) != len(programs()) * len(PARTS):
        print("size-bench: some cpic builds failed (see above)", file=sys.stderr)
        return 2
    if old is not None:
        grew = [r for r in rows if r["compiler"] == "cpic" and key(r) in old
                and (int(r["flash"]) > int(old[key(r)]["flash"]) or int(r["ram"]) > int(old[key(r)]["ram"]))]
        if grew:
            print(f"size-bench: {len(grew)} cpic row(s) grew against {args.compare}", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
