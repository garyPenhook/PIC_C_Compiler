#!/usr/bin/env python3
"""Builds docs/cpic-users-guide.pdf from docs/MANUAL.md and the chapters in docs/manual. Needs pandoc and WeasyPrint.

    python3 tools/manual/build.py [OUTPUT.pdf]
"""
import datetime
import html
import re
import subprocess
import sys
from pathlib import Path

import weasyprint

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs"
# key, file, how far its headings move up: the front page, the notice, the thirteen chapters, then the appendices
PARTS = [
    ("about", DOCS / "MANUAL.md", 0),
    ("notice", DOCS / "manual/notice.md", 0),
    ("preface", DOCS / "manual/preface.md", 0),
    ("overview", DOCS / "manual/overview.md", 0),
    ("howto", DOCS / "manual/howto.md", 0),
    ("driver", DOCS / "manual/driver.md", 0),
    ("language", DOCS / "manual/language.md", 0),
    ("assembly", DOCS / "manual/assembly.md", 0),
    ("linking", DOCS / "manual/linking.md", 0),
    ("report", DOCS / "manual/report.md", 0),
    ("library", DOCS / "manual/library.md", 0),
    ("diag", DOCS / "manual/diagnostics.md", 0),
    ("impl", DOCS / "manual/implementation.md", 0),
    ("diff", DOCS / "manual/differences.md", 0),
    ("history", DOCS / "manual/history.md", 0),
    ("tutorial", DOCS / "manual/tutorial.md", 0),
    ("adr", DOCS / "manual/adr-index.md", 0),
    ("glossary", DOCS / "manual/glossary.md", 0),
    ("agent", DOCS / "manual/agent-tools.md", 0),
    ("assembler", DOCS / "manual/assembler.md", 0),
    ("standards", DOCS / "manual/standards.md", 0),
]


def pandoc(text):
    return subprocess.run(["pandoc", "-f", "gfm", "-t", "html5", "--wrap=preserve"], input=text, text=True,
                          capture_output=True, check=True).stdout


def source(key, path):
    text = path.read_text()
    if key == "about":
        # the cover and the table of contents stand in for the title and the list of contents
        a = text.index("\n## Contents")
        b = text.index("\n## ", a + 1)
        text = text[:a] + text[b:]
        text = text.replace("# cpic C Compiler User's Guide\n", "# About this guide\n", 1)
    else:
        # "Part of the ... User's Guide" is said by the binding
        text = re.sub(r"\nPart of the \[cpic C Compiler User's Guide\]\([^)]*\)[^\n]*\n", "\n", text, count=1)
    return re.sub(r"\n---\n(?=\n## )", "\n", text)


def convert(key, path, up):
    body = pandoc(source(key, path))
    if up:
        # the guide's chapters (##) become first-level headings, beside the titles of the other parts
        def shift(m):
            level = int(m[2])
            return f"<{m[1]}h{level - up if level > 1 else 1}"
        body = re.sub(r"<(/?)h([1-6])", shift, body)
    # pandoc numbers the code blocks of each file from 1 and links every line to itself: neither is of use on paper
    body = re.sub(r'<a href="#cb[0-9-]+"[^>]*></a>', "", body)
    body = re.sub(r' id="cb[0-9-]+"', "", body)
    body = re.sub(r'(<h[1-6][^>]*\bid=")', rf"\g<1>{key}-", body)
    # "*Table 4-1. ...*" and "*Figure 4-1. ...*" paragraphs are captions
    body = re.sub(r"<p><em>((?:Table|Figure) [0-9A-C]+-[0-9]+\..*?)</em></p>", r'<p class="caption">\1</p>', body)
    body = re.sub(r"<colgroup>.*?</colgroup>", "", body, flags=re.S)
    body = re.sub(r'<col [^>]*>|<tr class="[^"]*">', lambda m: "<tr>" if m[0].startswith("<tr") else "", body)

    def link(m):
        href, inner = html.unescape(m[1]), m[2]
        if re.match(r"[a-z]+:", href):
            return m[0]
        target, _, frag = href.partition("#")
        if not target:
            return f'<a href="#{key}-{frag}">{inner}</a>'
        there = (path.parent / target).resolve()
        for k, p, _ in PARTS:
            if there == p.resolve():
                return f'<a href="#{k}-{frag}">{inner}</a>' if frag else f'<a href="#part-{k}">{inner}</a>'
        # a file that is not bound in: keep the words
        return f'<span class="file">{inner}</span>'

    body = re.sub(r'<a\s+href="([^"]*)"[^>]*>(.*?)</a>', link, body, flags=re.S)
    return f'<section class="part {key}" id="part-{key}">{body}</section>'


def contents(body):
    rows = []
    for level, ident, title in re.findall(r'<h([12])[^>]*\bid="([^"]+)"[^>]*>(.*?)</h\1>', body, flags=re.S):
        title = re.sub(r"<[^>]+>", "", title)
        rows.append(f'<li class="l{level}"><a href="#{ident}">{title}</a></li>')
    return '<nav><div class="toctitle">Contents</div><ul>' + "".join(rows) + "</ul></nav>"


CSS = """
@page { size: A4; margin: 22mm 18mm 20mm 18mm;
        @top-left { content: "cpic C Compiler User's Guide"; font: 8pt 'DejaVu Sans'; color: #666; }
        @top-right { content: string(chapter); font: 8pt 'DejaVu Sans'; color: #666; }
        @bottom-left { content: "CPIC-UG Rev. K"; font: 7.5pt 'DejaVu Sans'; color: #888; }
        @bottom-center { content: counter(page); font: 9pt 'DejaVu Sans'; color: #333; }
        @bottom-right { content: "GPL-3.0"; font: 7.5pt 'DejaVu Sans'; color: #888; } }
@page cover { margin: 0; @top-left { content: none } @top-right { content: none } @bottom-center { content: none }
              @bottom-left { content: none } @bottom-right { content: none } }
@page toc { @top-right { content: "Contents" } }
html { font: 9.6pt/1.42 'DejaVu Serif', serif; color: #111; }
.cover { page: cover; height: 297mm; position: relative; background: #12324a; color: white; font-family: 'DejaVu Sans'; }
.cover div { position: absolute; left: 24mm; right: 24mm; }
.cover .name { top: 70mm; font-size: 46pt; font-weight: bold; }
.cover .title { top: 96mm; font-size: 22pt; }
.cover .sub { top: 112mm; font-size: 12pt; color: #b9d3e6; }
.cover .docid { top: 124mm; font-size: 10pt; color: #b9d3e6; letter-spacing: 1pt; }
.cover .edition { bottom: 26mm; font-size: 10pt; color: #b9d3e6; border-top: 1px solid #5c86a5; padding-top: 4mm; }
nav { page: toc; break-before: page; font-family: 'DejaVu Sans'; }
.toctitle { font-size: 19pt; font-weight: bold; color: #12324a; margin-bottom: 5mm; }
nav ul { list-style: none; margin: 0; padding: 0; }
nav a { color: inherit; text-decoration: none; }
nav a::after { content: leader('.') target-counter(attr(href), page); color: #444; }
nav .l1 { font-weight: bold; font-size: 10pt; margin-top: 2.6mm; break-after: avoid; }
nav .l2 { font-size: 8.5pt; margin-left: 6mm; line-height: 1.5; }
h1, h2, h3, h4 { font-family: 'DejaVu Sans'; color: #12324a; line-height: 1.25; break-after: avoid; }
h1 { font-size: 19pt; break-before: page; string-set: chapter content(); border-bottom: 2pt solid #12324a; padding-bottom: 2mm;
     margin: 0 0 6mm 0; bookmark-level: 1; }
h2 { font-size: 13pt; margin: 6mm 0 2.5mm; bookmark-level: 2; }
h3 { font-size: 11pt; margin: 5mm 0 2mm; bookmark-level: 3; }
h4 { font-size: 9.8pt; margin: 4mm 0 1.5mm; bookmark-level: 4; }
p { margin: 0 0 2.4mm; orphans: 2; widows: 2; }
ul, ol { margin: 0 0 2.4mm; padding-left: 6mm; }
li { margin-bottom: 0.8mm; }
a { color: #17598a; text-decoration: none; }
h1 code, h2 code { white-space: nowrap; }
.file { font-style: italic; }
code { font-family: 'DejaVu Sans Mono', monospace; font-size: 0.86em; overflow-wrap: anywhere; }
pre { background: #f4f6f8; border: 0.5pt solid #d5dde3; border-left: 2.2pt solid #5c86a5; padding: 2.2mm 3mm; margin: 0 0 3mm;
      font-size: 7pt; line-height: 1.35; white-space: pre-wrap; }
pre code { font-size: inherit; }
pre a { color: inherit; }
table { border-collapse: collapse; width: 100%; margin: 0 0 3.5mm; font-size: 8.4pt; line-height: 1.35; }
thead { display: table-header-group; }
th { background: #12324a; color: white; font-family: 'DejaVu Sans'; text-align: left; }
th, td { border: 0.5pt solid #c3cdd5; padding: 1.2mm 2mm; vertical-align: top; }
th code { color: white; }
tr { break-inside: avoid; }
tbody tr:nth-child(even) { background: #f4f6f8; }
hr { border: 0; border-top: 0.5pt solid #c3cdd5; margin: 4mm 0; }
div.note, div.important, div.warning, div.tip, div.caution { margin: 0 0 3mm; padding: 2mm 3mm 1mm;
      border: 0.5pt solid #c3cdd5; border-left: 3pt solid #17598a; background: #f1f6fb; break-inside: avoid; }
div.important { border-left-color: #b5651d; background: #fbf5ee; }
div.warning, div.caution { border-left-color: #a12a2a; background: #fbf0f0; }
div.note > .title p, div.important > .title p, div.warning > .title p, div.tip > .title p, div.caution > .title p {
      font: bold 8.4pt 'DejaVu Sans'; text-transform: uppercase; letter-spacing: 0.4pt; margin: 0 0 1mm; color: #17598a; }
div.important > .title p { color: #b5651d; }
div.warning > .title p, div.caution > .title p { color: #a12a2a; }
p.caption { font: italic 8pt 'DejaVu Sans'; color: #12324a; margin: 1mm 0 1.5mm; break-after: avoid; }
.co { color: #5a6b75; font-style: italic; } .kw, .cf { color: #1d4f91; font-weight: bold; } .dt { color: #6b2f8a; }
.st, .ch { color: #2e6b2e; } .pp { color: #8a4b08; } .dv, .bn, .fl { color: #8a1c1c; }
"""


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else DOCS / "cpic-users-guide.pdf"
    body = "".join(convert(*p) for p in PARTS)
    version = re.search(r'^version\s*=\s*"([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
    day = datetime.date.today()
    cover = (f'<div class="cover"><div class="name">cpic</div><div class="title">C Compiler User\'s Guide</div>'
             f'<div class="sub">C99 and C11 for PIC18, PIC16 and dsPIC33 microcontrollers</div>'
             f'<div class="docid">CPIC-UG &middot; Revision K</div>'
             f'<div class="edition">Version {version} &middot; {day.day} {day:%B %Y}'
             f' &middot; Licensed under the GNU GPL, version 3</div></div>')
    page = (f'<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>cpic C Compiler User\'s Guide</title>'
            f"<style>{CSS}</style></head><body>{cover}{contents(body)}{body}</body></html>")
    ids = set(re.findall(r'\bid="([^"]+)"', page))
    broken = sorted({h for h in re.findall(r'href="#([^"]+)"', page) if h not in ids})
    if broken:
        sys.exit("links with no target: " + ", ".join(broken))
    weasyprint.HTML(string=page, base_url=str(DOCS)).write_pdf(out)
    print(out)


if __name__ == "__main__":
    main()
