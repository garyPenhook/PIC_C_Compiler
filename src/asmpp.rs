//! Preprocesses an assembly module for the built-in assembler, as the preprocessor `pic-as` runs does.

use crate::lex::Tk;
use crate::pp::Pp;
use backend::diag::{Render, Severity};
use backend::hexasm::{Module, one_bit_names, strip_comments};
use devdesc::Device;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The text of the module `path`, with its `#` directives done and with `#line` marks that say where each line is from.
/// `<xc.inc>` is the built-in assembler's own: it knows the registers and the sections of `dev` itself.
pub fn preprocess(path: &Path, include_dirs: &[PathBuf], defines: &[(String, String)], dev: &Device) -> Result<String, String> {
    let name = path.display().to_string();
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {name}: {e}"))?;
    let part = dev.device.name.strip_prefix("PIC").unwrap_or(&dev.device.name);
    let family = if dev.device.family == "pic16e" { "_PIC14E" } else { "_PIC18" };
    let mut all: Vec<(String, String)> = [format!("_{part}"), format!("__{part}"), family.into(), "__ASSEMBLER__".into(), "__PICAS".into()]
        .into_iter()
        .map(|n| (n, "1".into()))
        .collect();
    all.extend(defines.iter().cloned());
    let mut pp = Pp::new(crate::pp::Std::C11, include_dirs.to_vec(), &all);
    pp.assembly();
    // as `<xc.inc>`, which makes each register's and each bit's name a macro too, so that `#ifdef` finds it
    let mut bits: Vec<String> = one_bit_names(dev).into_keys().collect();
    bits.sort_unstable();
    let registers: String = dev.sfr.iter().map(|s| &s.name).chain(&bits).map(|n| format!("#define {n} {n}\n")).collect();
    pp.given_headers = ["xc.inc", "pic.inc", "pic18.inc"].into_iter().map(|n| (n, registers.clone())).collect();
    let tokens = pp.run_text(&name, &strip_comments(&text), path.parent().unwrap_or(Path::new("")).to_path_buf());
    let (errors, others): (Vec<_>, Vec<_>) = pp.diags.items.iter().partition(|d| d.severity == Severity::Error);
    for d in others {
        eprintln!("{}", Render(d, &pp.sm));
    }
    let errors: Vec<String> = errors.into_iter().map(|d| Render(d, &pp.sm).to_string()).collect();
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    let mut out = String::new();
    // the file and line the text being written counts as
    let (mut file, mut line) = (None, 0);
    for t in tokens.iter().take_while(|t| t.k != Tk::Eof) {
        if file != Some(t.span.file) || t.span.line != line {
            if !out.is_empty() {
                out.push('\n');
            }
            if file != Some(t.span.file) || t.span.line != line + 1 {
                out.push_str(&format!("#line {} \"{}\"\n", t.span.line, pp.sm.name(t.span.file)));
            }
            (file, line) = (Some(t.span.file), t.span.line);
        } else if t.ws {
            out.push(' ');
        }
        out.push_str(&t.text);
    }
    out.push('\n');
    Ok(out)
}

/// The files the `INCLUDE "file"` lines of `text`, and of what they bring in, may name. The assembler reads them itself,
/// unpreprocessed, as `pic-as` does, but looks beside the including file and in the `-I` folders (`pic-as` only in the
/// folder it runs in).
fn included(text: &str, from: &Path, dirs: &[PathBuf], found: &mut HashMap<String, (String, String)>) {
    for line in text.lines() {
        let mut words = line.split_whitespace();
        // a label may stand in front
        let Some(_) = words.by_ref().take(2).find(|w| w.eq_ignore_ascii_case("include")) else { continue };
        let Some(name) = line.split('"').nth(1) else { continue };
        if found.contains_key(name) {
            continue;
        }
        let beside = from.parent().unwrap_or(Path::new("")).to_path_buf();
        let Some(path) = std::iter::once(&beside).chain(dirs).map(|d| d.join(name)).find(|p| p.is_file()) else { continue };
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let text = strip_comments(&text);
        found.insert(name.to_string(), (path.display().to_string(), text.clone()));
        included(&text, &path, dirs, found);
    }
}

/// A module for the built-in assembler.
pub fn module(path: &Path, include_dirs: &[PathBuf], defines: &[(String, String)], dev: &Device) -> Result<Module, String> {
    let text = preprocess(path, include_dirs, defines, dev)?;
    let mut includes = HashMap::new();
    included(&text, path, include_dirs, &mut includes);
    Ok(Module { name: path.display().to_string(), text, includes })
}
