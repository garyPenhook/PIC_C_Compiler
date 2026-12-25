//! The examples of `README.md` and of the user's guide (`docs/MANUAL.md` and `docs/manual/*.md`): every C example is
//! compiled, so that they cannot show code the compiler does not accept, and what the text says of an example is checked.
//!
//! A C example is a fenced block marked `c`. An HTML comment just above it, `<!-- check: ... -->`, says what to check;
//! items are separated by `;`:
//!
//! * nothing: the example builds (with the assembler) for the PIC18F27Q10. An example with no `main` gets an empty one.
//! * `nomain`: no `main` is added.
//! * `skip`: not compiled (a piece of a larger example, or code that is shown to be wrong in a way no message reports).
//! * `error E-CODE`: the build fails with that code; `warn W-CODE`: it builds and reports that code.
//! * `device NAME`, `args A B ...`: the part and further options (of these a run in the simulator takes only `-std=`).
//! * `as NAME`: the example is the file NAME (default `example.c`); `file NAME`: only stored, for a later example that names
//!   it with `with NAME ...` (the stored files are compiled with it; a stored header is found by `#include "NAME"`).
//! * `results name:bytes ...` and `expect name=value ...`: the program is run in the simulator and the globals named must
//!   hold those values at the end (`tests/common`; the program has to set a global `done` when it has finished).
//!
//! A block that is not C may be checked against the example before it:
//!
//! * `<!-- check: output -->` above a plain block: its lines appear, one after the other, in what the compiler printed.
//! * `<!-- check: listing -->` above an `asm` block: its instructions and labels appear, in order, in the assembly file the
//!   example made (other lines may come between them; comments are not compared).

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default, Clone)]
struct Example {
    doc: String,
    line: usize,
    code: String,
    skip: bool,
    /// The example must not be given a `main`.
    nomain: bool,
    error: Option<String>,
    warn: Vec<String>,
    device: Option<String>,
    args: Vec<String>,
    name: Option<String>,
    store: Option<String>,
    with: Vec<String>,
    results: Option<String>,
    expect: Option<String>,
    /// Text that must appear in the output, and assembly lines that must appear in the listing.
    output: Vec<(usize, String)>,
    listing: Vec<(usize, String)>,
}

fn docs() -> Vec<PathBuf> {
    let root = common::root();
    let mut v = vec![root.join("README.md"), root.join("docs/MANUAL.md")];
    let mut more: Vec<PathBuf> = std::fs::read_dir(root.join("docs/manual"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    more.sort();
    v.extend(more);
    v
}

/// The examples of one document, with the stored files each one is compiled with.
fn examples(path: &Path) -> Vec<(Example, Vec<(String, String)>)> {
    let text = std::fs::read_to_string(path).unwrap();
    let doc = path.file_name().unwrap().to_string_lossy().into_owned();
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<(Example, Vec<(String, String)>)> = Vec::new();
    let mut stored: Vec<(String, String)> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        if let Some(c) = t.strip_prefix("<!-- check:").and_then(|c| c.strip_suffix("-->")) {
            pending.extend(c.split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
            i += 1;
            continue;
        }
        if let Some(lang) = t.strip_prefix("```") {
            let indent = lines[i].len() - lines[i].trim_start().len();
            let start = i + 1;
            let mut j = start;
            while j < lines.len() && lines[j].trim() != "```" {
                j += 1;
            }
            let body: String = lines[start..j]
                .iter()
                .map(|l| if l.len() >= indent && l[..indent].trim().is_empty() { &l[indent..] } else { l.trim_start() })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            let directives = std::mem::take(&mut pending);
            if lang == "c" {
                let mut e = Example { doc: doc.clone(), line: start, code: body, ..Default::default() };
                for d in &directives {
                    let (k, v) = d.split_once(' ').map_or((d.as_str(), ""), |(k, v)| (k, v.trim()));
                    match k {
                        "skip" => e.skip = true,
                        "nomain" => e.nomain = true,
                        "error" => e.error = Some(v.to_string()),
                        "warn" => e.warn.push(v.to_string()),
                        "device" => e.device = Some(v.to_string()),
                        "args" => e.args.extend(v.split_whitespace().map(String::from)),
                        "as" => e.name = Some(v.to_string()),
                        "file" => e.store = Some(v.to_string()),
                        "with" => e.with.extend(v.split_whitespace().map(String::from)),
                        "results" => e.results = Some(v.to_string()),
                        "expect" => e.expect = Some(v.to_string()),
                        _ => panic!("{doc}:{start}: unknown check `{d}`"),
                    }
                }
                if let Some(name) = &e.store {
                    stored.retain(|(n, _)| n != name);
                    stored.push((name.clone(), e.code.clone()));
                } else {
                    let with = e
                        .with
                        .iter()
                        .map(|n| {
                            stored
                                .iter()
                                .find(|(s, _)| s == n)
                                .unwrap_or_else(|| panic!("{doc}:{start}: no stored file {n}"))
                                .clone()
                        })
                        .collect();
                    out.push((e, with));
                }
            } else if !directives.is_empty() {
                let last = &mut out
                    .last_mut()
                    .unwrap_or_else(|| panic!("{doc}:{start}: a check of output with no example before it"))
                    .0;
                for d in &directives {
                    match d.as_str() {
                        "output" => last.output.extend(lines[start..j].iter().map(|l| (start, l.trim_end().to_string()))),
                        "listing" => last.listing.extend(
                            lines[start..j]
                                .iter()
                                .map(|l| l.split(';').next().unwrap().trim())
                                .filter(|l| !l.is_empty())
                                .map(|l| (start, l.split_whitespace().collect::<Vec<_>>().join(" "))),
                        ),
                        _ => panic!("{doc}:{start}: `{d}` is not a check of a block that is not C"),
                    }
                }
            }
            i = j + 1;
            continue;
        }
        if !t.is_empty() && !t.starts_with("<!--") {
            // a comment applies to the block right after it
            pending.clear();
        }
        i += 1;
    }
    out
}

/// Whether the code defines `main`: the word `main` followed by `(`.
fn has_main(code: &str) -> bool {
    code.match_indices("main").any(|(i, _)| {
        let before = code[..i].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        before && code[i + 4..].trim_start().starts_with('(')
    })
}

/// What is wrong with one example, if anything.
fn check(e: &Example, with: &[(String, String)], n: usize) -> Option<String> {
    let dir = common::scratch(&format!("manual-{}-{n}", e.doc.trim_end_matches(".md")));
    let name = e.name.clone().unwrap_or_else(|| "example.c".into());
    let mut code = e.code.clone();
    let mains = std::iter::once(&code).chain(with.iter().map(|(_, c)| c)).any(|c| has_main(c));
    if !mains && !e.nomain {
        code.push_str("\nint main(void) { return 0; }\n");
    }
    if let Some(r) = &e.results {
        let mut head = format!("// results: {r}\n");
        if let Some(x) = &e.expect {
            head.push_str(&format!("// expect: {x}\n"));
        }
        head.push_str("// no-oracle\n");
        // the simulator tests read the standard from a header line, not from the options
        for a in e.args.iter().filter_map(|a| a.strip_prefix("-std=")) {
            head.push_str(&format!("// std: {a}\n"));
        }
        let also: Vec<&str> = with.iter().map(|(n, _)| n.as_str()).filter(|n| n.ends_with(".c")).collect();
        if !also.is_empty() {
            head.push_str(&format!("// also: {}\n", also.join(" ")));
        }
        code = head + &code;
    }
    std::fs::write(dir.join(&name), &code).unwrap();
    for (n, c) in with {
        std::fs::write(dir.join(n), c).unwrap();
    }
    if e.results.is_some() {
        // the simulator run panics with what differs
        let path = dir.join(&name);
        let label = format!("{}:{}", e.doc, e.line);
        return std::panic::catch_unwind(|| match &e.device {
            Some(d) => common::check_path_on(&label, &path, d),
            None => common::check_path(&label, &path),
        })
            .err()
            .map(|p| p.downcast_ref::<String>().cloned().unwrap_or_else(|| "the run failed".into()));
    }
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cpic"));
    cmd.current_dir(&dir).env("CPIC_JOBS", "1").arg(&name);
    for (n, _) in with.iter().filter(|(n, _)| n.ends_with(".c")) {
        cmd.arg(n);
    }
    cmd.args(["--device", e.device.as_deref().unwrap_or("18F27Q10"), "--save-temps", "-o", "example.hex"]).args(&e.args);
    let r = cmd.output().expect("run cpic");
    let said = String::from_utf8_lossy(&r.stderr).into_owned() + &String::from_utf8_lossy(&r.stdout);
    let mut problems = Vec::new();
    match &e.error {
        Some(code) => {
            if r.status.success() {
                problems.push(format!("it builds, but the text says it is {code}"));
            } else if !said.contains(&format!("[{code}]")) {
                problems.push(format!("it fails, but not with {code}"));
            }
        }
        None if !r.status.success() => problems.push("it does not build".into()),
        None => {}
    }
    for w in &e.warn {
        if !said.contains(&format!("[{w}]")) {
            problems.push(format!("no {w}"));
        }
    }
    if !e.output.is_empty() {
        let got: Vec<&str> = said.lines().map(str::trim_end).collect();
        let want: Vec<&str> = e.output.iter().map(|(_, l)| l.as_str()).collect();
        if !got.windows(want.len()).any(|w| w == want.as_slice()) {
            problems.push(format!("the output shown at line {} is not what the compiler prints", e.output[0].0));
        }
    }
    if !e.listing.is_empty() {
        let asm = std::fs::read_to_string(dir.join("example.S")).unwrap_or_default();
        let mut have = asm
            .lines()
            .map(|l| l.split(';').next().unwrap().split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|l| !l.is_empty());
        for (at, want) in &e.listing {
            if !have.any(|l| &l == want) {
                problems.push(format!("the listing at line {at} has `{want}`, which the assembly file does not have there"));
                break;
            }
        }
    }
    if problems.is_empty() {
        None
    } else {
        Some(format!("{}\n--- the compiler said:\n{said}", problems.join("; ")))
    }
}

/// An example and the other files it is built with, as (name, text).
type Case = (Example, Vec<(String, String)>);

#[test]
fn every_example_of_the_manual_does_what_the_text_says() {
    let mut all: Vec<Case> = Vec::new();
    for d in docs() {
        all.extend(examples(&d));
    }
    assert!(all.len() > 140, "only {} examples found", all.len());
    let jobs: Vec<(usize, &Case)> = all.iter().filter(|(e, _)| !e.skip).enumerate().collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let failures: Vec<String> = std::thread::scope(|s| {
        let chunks: Vec<_> = jobs
            .chunks(jobs.len().div_ceil(threads))
            .map(|chunk| {
                s.spawn(move || {
                    chunk
                        .iter()
                        .filter_map(|(n, (e, with))| check(e, with, *n).map(|p| format!("{}:{}: {p}", e.doc, e.line)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        chunks.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(failures.is_empty(), "{} of {} examples are wrong:\n\n{}", failures.len(), jobs.len(), failures.join("\n\n"));
}
