//! Mechanical checks of AGENTS.md (greenfield/AGENTS.md in VIctory-learnings until the branch
//! root has it): rule 4 (file size), rule 2 (every env toggle is registered), rule 25 (the tape) and
//! rule 3 for the unix call codes (`unix_call_codes_come_from_codes_rs`).
//!
//! The toggle walk runs over the Rust sources of `ROOTS`; the size check covers every crate in the
//! game build (`SIZE_ROOTS`). Their data lives in `greenfield/tools/policy/`:
//! - `oversize.txt`: files over the 1,500-line limit, each with the count it had when listed.
//!   A listed file fails when it grows past that count, an unlisted one when it passes 1,500.
//!   An entry with ` -- reason` is an exception (one responsibility too large to split, rule 4).
//!   Files over 800 lines are printed as a warning (`cargo test --test policy -- --nocapture`).
//! - `toggles.txt`: every environment variable the code reads. An unlisted one fails, and so
//!   does an entry no code reads any more. An entry marked `runtime` (third word) must be a
//!   runtime switch (`vkback::switches::all()`, settable through `<shot>.toggle`) and the reverse.
//!
//! Both leave out tests (rule 4): files under a `tests/` directory, `tests.rs` and `*_tests.rs` files, and inline
//! `#[cfg(test)] mod … { … }` blocks. A variable only tests read is not a toggle.
//!
//! A toggle is seen as a string literal `"VICTORY_…"`, `"VKB_…"` or `"UMEM_…"` anywhere, or the
//! literal name in `env::var("…")`, `env::var_os("…")`, `envc!("…")` or `getenv("…")`. A
//! variable with another prefix read through a helper (`env("BIG_CARD")`) is not seen: new
//! toggles take one of the three prefixes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Source trees the checks cover, relative to the repository root.
const ROOTS: &[&str] = &["greenfield", "crates/victory-gpu", "crates/victory-hle"];
/// The size check covers every crate, not just the three the toggle walk reads (TASKS "Oversized files").
const SIZE_ROOTS: &[&str] = &["greenfield", "crates"];
const WARN_LINES: usize = 800;
const FAIL_LINES: usize = 1500;
const PREFIXES: &[&str] = &["VICTORY_", "VKB_", "UMEM_"];
const READERS: &[&str] = &["env::var(\"", "env::var_os(\"", "envc!(\"", "getenv(\""];
/// The kinds a registry entry may have (see the head of toggles.txt).
const KINDS: &[&str] = &["mode", "debug", "ab", "tune", "path", "test", "external", "gpu", "option"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn policy_file(name: &str) -> String {
    let p = repo_root().join("greenfield/tools/policy").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Non-empty lines of a policy file without `#` comments.
fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(|l| l.split('#').next().unwrap().trim()).filter(|l| !l.is_empty())
}

fn sources_roots(roots: &[&str]) -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    walk(&p, root, out);
                }
            } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.push((rel, std::fs::read_to_string(&p).unwrap_or_default()));
            }
        }
    }
    let root = repo_root();
    let mut out = vec![];
    for r in roots {
        walk(&root.join(r), &root, &mut out);
    }
    out.sort();
    out
}

fn sources() -> Vec<(String, String)> {
    sources_roots(ROOTS)
}

/// The lines of `text` that are not tests.
fn non_test<'a>(rel: &str, text: &'a str) -> Vec<&'a str> {
    if rel.contains("/tests/") || rel.ends_with("/tests.rs") {
        return vec![];
    }
    let lines: Vec<&str> = text.lines().collect();
    let (mut out, mut i) = (vec![], 0);
    while i < lines.len() {
        if lines[i].trim() == "#[cfg(test)]" {
            let mut j = i + 1;
            while j < lines.len() && lines[j].trim().is_empty() {
                j += 1;
            }
            let m = lines.get(j).map_or("", |l| l.trim_start());
            let m = m.strip_prefix("pub(crate) ").or_else(|| m.strip_prefix("pub ")).unwrap_or(m);
            if m.starts_with("mod ") && m.contains('{') {
                // The braces of the test module, counted naively (format strings balance).
                let mut depth = 0i64;
                let mut k = j;
                while k < lines.len() {
                    depth += lines[k].matches('{').count() as i64 - lines[k].matches('}').count() as i64;
                    if depth <= 0 {
                        break;
                    }
                    k += 1;
                }
                i = k + 1;
                continue;
            }
        }
        out.push(lines[i]);
        i += 1;
    }
    out
}

fn code_lines(rel: &str, text: &str) -> usize {
    non_test(rel, text).len()
}

#[test]
fn file_size() {
    let listed: BTreeMap<String, usize> = entries(&policy_file("oversize.txt"))
        .map(|l| {
            let (n, p) = l.split_once(char::is_whitespace).unwrap_or_else(|| panic!("oversize.txt: bad line {l:?}"));
            // `COUNT PATH -- reason`: an exception (one responsibility too large to split, rule 4) names its reason.
            let p = p.split_once(" -- ").map_or(p, |(p, why)| {
                assert!(!why.trim().is_empty(), "oversize.txt: an exception without a reason in {l:?}");
                p
            });
            (p.trim().to_owned(), n.parse().unwrap_or_else(|_| panic!("oversize.txt: bad count in {l:?}")))
        })
        .collect();
    let mut failures = vec![];
    let mut seen = BTreeSet::new();
    let mut sizes: Vec<(usize, String)> = sources_roots(SIZE_ROOTS).iter().map(|(rel, t)| (code_lines(rel, t), rel.clone())).collect();
    sizes.sort_by(|a, b| b.cmp(a));
    for (n, rel) in &sizes {
        if let Some(&max) = listed.get(rel) {
            seen.insert(rel.clone());
            if *n > max {
                failures.push(format!("{rel}: {n} lines, grew past its listed {max} (split it: AGENTS.md rule 4)"));
            } else if *n <= FAIL_LINES {
                eprintln!("policy: {rel} is down to {n} lines: remove it from oversize.txt");
            } else if *n < max {
                eprintln!("policy: {rel} is down to {n} lines: lower its count in oversize.txt");
            }
        } else if *n > FAIL_LINES {
            failures.push(format!("{rel}: {n} lines, over the {FAIL_LINES}-line limit (AGENTS.md rule 4)"));
        }
        if *n > WARN_LINES {
            eprintln!("policy: warning: {rel}: {n} lines (over {WARN_LINES})");
        }
    }
    for rel in listed.keys().filter(|p| !seen.contains(*p)) {
        failures.push(format!("oversize.txt lists {rel}, which is not a source file any more"));
    }
    assert!(failures.is_empty(), "file size policy:\n  {}", failures.join("\n  "));
}

/// Names of the environment variables `text` reads (see the module head).
fn toggles_in(text: &str, out: &mut BTreeMap<String, BTreeSet<String>>, rel: &str) {
    let name_char = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    let mut add = |name: &str| {
        out.entry(name.to_owned()).or_default().insert(rel.to_owned());
    };
    for (at, _) in text.match_indices('"') {
        let rest = &text[at + 1..];
        let len = rest.find(|c: char| !name_char(c)).unwrap_or(rest.len());
        let name = &rest[..len];
        if rest[len..].starts_with('"') && PREFIXES.iter().any(|p| name.starts_with(p) && name.len() > p.len()) {
            add(name);
        }
    }
    for r in READERS {
        for (at, _) in text.match_indices(r) {
            let rest = &text[at + r.len()..];
            let len = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
            if len > 0 && rest[len..].starts_with('"') {
                add(&rest[..len]);
            }
        }
    }
}

#[test]
fn toggles_registered() {
    let registry = policy_file("toggles.txt");
    let mut listed = BTreeSet::new();
    let mut runtime = BTreeSet::new();
    let mut failures = vec![];
    for l in entries(&registry) {
        let mut f = l.split_whitespace();
        let (Some(name), Some(kind)) = (f.next(), f.next()) else {
            failures.push(format!("toggles.txt: {l:?} needs a name and a kind"));
            continue;
        };
        if !KINDS.contains(&kind) {
            failures.push(format!("toggles.txt: {name}: unknown kind {kind:?} (one of {KINDS:?})"));
        }
        if !listed.insert(name.to_owned()) {
            failures.push(format!("toggles.txt: {name} listed twice"));
        }
        if f.next() == Some("runtime") {
            runtime.insert(name.to_owned());
        }
    }
    let switches: BTreeSet<String> = vkback::switches::all().iter().flat_map(|a| a.iter()).map(|s| s.name.to_owned()).collect();
    for n in switches.difference(&runtime) {
        failures.push(format!("{n} is a runtime switch (switches ALL): mark it `runtime` in toggles.txt"));
    }
    for n in runtime.difference(&switches) {
        failures.push(format!("toggles.txt marks {n} `runtime`, but it is in no switches ALL list (umem/src/switches.rs says how to add it)"));
    }
    let mut read = BTreeMap::new();
    for (rel, text) in sources() {
        toggles_in(&non_test(&rel, &text).join("\n"), &mut read, &rel);
    }
    for (name, files) in &read {
        if !listed.contains(name) {
            let files: Vec<_> = files.iter().cloned().collect();
            failures.push(format!("{name} (read in {}) is not in greenfield/tools/policy/toggles.txt (AGENTS.md rule 2)", files.join(", ")));
        }
    }
    for name in listed.iter().filter(|n| !read.contains_key(*n)) {
        failures.push(format!("toggles.txt lists {name}, which no code reads any more: remove the entry"));
    }
    assert!(failures.is_empty(), "toggle policy:\n  {}", failures.join("\n  "));
}

#[test]
fn line_count_leaves_out_tests() {
    let text = "fn a() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() { let _ = format!(\"{}\", 1); }\n}\nfn b() {}\n";
    assert_eq!(code_lines("greenfield/x/src/a.rs", text), 2);
    assert_eq!(code_lines("greenfield/x/tests/a.rs", text), 0);
    let text = "#[cfg(test)]\nmod tests;\nfn a() {}\n";
    assert_eq!(code_lines("greenfield/x/src/a.rs", text), 3);
}

#[test]
fn toggle_scan_finds_reads() {
    // Built with format! so that this file's own source holds none of the names.
    let text = format!(r#"let a = envc!("{k}A"); std::env::var_os("{h}"); x("{v}B"); y("{v}"); z("{k}lower")"#, k = "VKB_", v = "VICTORY_", h = "HO\x4dE");
    let mut m = BTreeMap::new();
    toggles_in(&text, &mut m, "f");
    assert_eq!(m.keys().cloned().collect::<Vec<_>>(), ["HOME", "VICTORY_B", "VKB_A"]);
}

/// Every vkCmd* on a command buffer that may be a list's goes through the tape (tape.rs): a direct
/// call on a virtual (taped) command buffer would reach the driver with a handle that is no Vulkan
/// object. `d.dev.cmd_*` inside a `record_setup`/`one_shot` closure (a `&Dev`, setup or one-shot
/// buffers, always real) and the presenter's own buffers stay direct.
#[test]
fn list_commands_go_through_the_tape() {
    let direct = ["self.d.dev.cmd_", "self.mesh.cmd_", "self.dbx.cmd_", "m5.cmd_", "be.d.dev.cmd_"];
    let mut failures = vec![];
    for (rel, text) in sources() {
        if !rel.starts_with("greenfield/vkback/src/") || rel.ends_with("/tape.rs") || rel.contains("/present") {
            continue;
        }
        for (i, l) in non_test(&rel, &text).iter().enumerate() {
            if let Some(d) = direct.iter().find(|d| l.contains(*d)) {
                // be.d.dev at backend start (query pool resets in one_shot, before any list) is real.
                if *d == "be.d.dev.cmd_" && l.contains("one_shot") {
                    continue;
                }
                failures.push(format!("{rel}:{}: {d}... records past the tape (use self.vk)", i + 1));
            }
            // An alias of the device (`let dev = &self.d.dev;`) followed by `dev.cmd_*` records past the tape
            // too (texback.rs did, found 2026-11-28).
            let t = l.trim_start();
            if let Some(rest) = t.strip_prefix("let ")
                && let Some((name, rhs)) = rest.split_once(" = ")
                && rhs.trim_end().trim_end_matches(';') == "&self.d.dev"
            {
                let call = format!("{}.cmd_", name.trim());
                let lines = non_test(&rel, &text);
                for (j, m) in lines.iter().enumerate().skip(i + 1).take(80) {
                    if m.contains(&call) {
                        failures.push(format!("{rel}:{}: {call}... via an alias of self.d.dev records past the tape (use self.vk)", j + 1));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "direct vkCmd calls:\n  {}", failures.join("\n  "));
}

#[allow(dead_code)]
mod wine_codes {
    include!("../../wine/codes.rs");
}

/// The unix calls' codes have one definition, greenfield/wine/codes.rs, which both sides include
/// (rule 3). victory-hle's umem.rs kept a hand copy of eleven of them until flatimpl renumbered
/// codes.rs (2026-11-29): the copy would have sent OP_STATS to OP_GPU_COPY. Also verifies that
/// every `pub const OP_*` (except `OP_COUNT`) forms `0..OP_COUNT` with no gaps or duplicates.
#[test]
fn unix_call_codes_come_from_codes_rs() {
    let root = repo_root();
    let codes = std::fs::read_to_string(root.join("greenfield/wine/codes.rs")).unwrap();
    let mut names = BTreeSet::new();
    let mut values = BTreeSet::new();
    let mut saw_op_count = false;
    for (idx, line) in codes.lines().enumerate() {
        let Some(rest) = line.trim().strip_prefix("pub const OP_") else {
            continue;
        };
        let (suffix, rhs) = rest
            .split_once(':')
            .unwrap_or_else(|| panic!("codes.rs:{}: malformed OP_* const: {line}", idx + 1));
        let name = format!("OP_{}", suffix.trim());
        if name == "OP_COUNT" {
            saw_op_count = true;
            continue;
        }
        assert!(
            names.insert(name.clone()),
            "codes.rs:{}: duplicate opcode name {name}",
            idx + 1
        );
        let raw_val = rhs
            .split_once('=')
            .map(|(_, v)| v.trim().trim_end_matches(';').trim())
            .unwrap_or_else(|| panic!("codes.rs:{}: missing value for {name}", idx + 1));
        let val: usize = raw_val.parse().unwrap_or_else(|e| {
            panic!(
                "codes.rs:{}: {name} must be an integer literal ({raw_val:?}): {e}",
                idx + 1
            )
        });
        assert!(
            values.insert(val),
            "codes.rs:{}: duplicate opcode number {val} on {name}",
            idx + 1
        );
    }
    assert!(saw_op_count, "codes.rs is missing pub const OP_COUNT");
    let expected: BTreeSet<usize> = (0..wine_codes::OP_COUNT).collect();
    assert_eq!(
        values,
        expected,
        "codes.rs OP_* values must form exact 0..OP_COUNT (OP_COUNT = {})",
        wine_codes::OP_COUNT
    );
    assert_eq!(
        names.len(),
        wine_codes::OP_COUNT,
        "codes.rs OP_* count must equal OP_COUNT"
    );
    let mut files = sources();
    let mut hle = vec![];
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push((p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap_or_default()));
            }
        }
    }
    walk(&root.join("crates/victory-hle/src"), &root, &mut hle);
    files.extend(hle);
    let mut failures = vec![];
    for (rel, text) in files {
        if rel.ends_with("wine/codes.rs") {
            continue;
        }
        for (i, l) in text.lines().enumerate() {
            let t = l.trim_start().trim_start_matches("pub ").trim_start_matches("pub(crate) ");
            let Some(rest) = t.strip_prefix("const ") else { continue };
            let Some((name, value)) = rest.split_once(": u32 = ") else { continue };
            if names.contains(name) && value.trim_end_matches(';').trim().parse::<u32>().is_ok() {
                failures.push(format!("{rel}:{}: {name} copied by hand (include greenfield/wine/codes.rs)", i + 1));
            }
        }
    }
    assert!(failures.is_empty(), "unix call codes outside codes.rs:\n  {}", failures.join("\n  "));
}

/// One Wine unix library (`vkback-unix`) and one PE loader (`victory_gpu::unixgate`): no second
/// call table and no second `GetProcAddress("__wine_unix_call_dispatcher")` lookup (rule 3).
#[test]
fn one_wine_unix_library_and_loader() {
    let mut loaders = vec![];
    let mut tables = vec![];
    for (rel, text) in sources() {
        let code = non_test(&rel, &text).join("\n");
        if code.contains("\"__wine_unix_call_dispatcher\"") {
            loaders.push(rel.clone());
        }
        if code.contains("static __wine_unix_call_funcs") {
            tables.push(rel);
        }
    }
    assert_eq!(
        loaders,
        ["crates/victory-gpu/src/unixgate.rs"],
        "expected one PE unixlib loader"
    );
    assert_eq!(
        tables,
        ["greenfield/wine/vkback-unix/src/lib.rs"],
        "expected one Wine unixlib call table"
    );
}
