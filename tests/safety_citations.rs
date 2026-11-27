//! SAFETY.md names, for each claim, the file and line that does it and the test that shows it.
//! This fails when a cited file is gone, a cited line is past the end of its file or blank, or a
//! cited test or function no longer exists, so a rename can't leave a safety claim pointing at
//! nothing.
//!
//! shortcut: it checks that the line exists, not that it still holds the code the claim
//! describes; after a refactor, re-read the quoted names (SAFETY.md says the same).

use std::fs;
use std::path::Path;

/// Top-level folders a SAFETY.md path can start with. Anything else in backticks is prose.
const DIRS: [&str; 9] = ["src/", "tests/", "scripts/", "evidence/", "config/", ".github/", "seeds/", "fixtures/", "prompts/"];

/// Every Rust file under `dir`, for finding a bare test name.
fn rust_files(dir: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let p = entry.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(fs::read_to_string(&p).unwrap());
        }
    }
}

fn defines(src: &str, name: &str) -> bool {
    src.contains(&format!("fn {name}(")) || src.contains(&format!("fn {name}<"))
}

/// Checks each backticked citation in `text` against the repo at `root`. Returns the problems
/// found, then how many places (`path`, `path:line`) and items (tests, functions) it checked.
fn problems(root: &Path, text: &str) -> (Vec<String>, usize, usize) {
    let mut all = Vec::new();
    rust_files(&root.join("src"), &mut all);
    rust_files(&root.join("tests"), &mut all);
    let (mut bad, mut places, mut items) = (Vec::new(), 0, 0);
    let mut last_path = String::new();
    for span in text.split('`').skip(1).step_by(2) {
        // A place: `src/policy.rs:42`, `evidence/scope/`, `compose.yml:62`, or `:61` after a path.
        let (path, line) = match span.rsplit_once(':') {
            Some((p, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (p, n.parse::<usize>().ok()),
            _ => (span, None),
        };
        let path = if path.is_empty() && line.is_some() { last_path.clone() } else { path.to_owned() };
        let is_path = !path.is_empty()
            && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"_./-".contains(&b))
            && (DIRS.iter().any(|d| path.starts_with(d)) || (!path.contains('/') && [".yml", ".toml"].iter().any(|e| path.ends_with(e))));
        if is_path {
            places += 1;
            let file = root.join(&path);
            match (line, fs::read_to_string(&file)) {
                (_, Err(_)) if !file.exists() => bad.push(format!("`{span}`: no such path")),
                (Some(n), Ok(body)) if body.lines().nth(n.wrapping_sub(1)).is_none_or(|l| l.trim().is_empty()) => {
                    bad.push(format!("`{span}`: line {n} is blank or past the end of {path}"))
                }
                _ => {}
            }
            last_path = path;
            continue;
        }
        // An item: `module::tests::name`, `module::name`, or a bare test name. One underscore is
        // an event kind such as `run_finished`, so a bare name needs two.
        if !span.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_:".contains(&b)) || span.starts_with(':') {
            continue;
        }
        let name = span.rsplit("::").next().unwrap_or(span);
        let found = match span.split_once("::") {
            Some((module, _)) => ["src", "src/ports"].iter().any(|d| fs::read_to_string(root.join(d).join(format!("{module}.rs"))).is_ok_and(|s| defines(&s, name))),
            None if span.matches('_').count() >= 2 => all.iter().any(|s| defines(s, name)),
            None => continue,
        };
        items += 1;
        if !found {
            bad.push(format!("`{span}`: no fn {name} found"));
        }
    }
    (bad, places, items)
}

#[test]
fn every_place_and_test_safety_md_cites_exists() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (bad, places, items) = problems(root, &fs::read_to_string(root.join("SAFETY.md")).unwrap());
    assert!(bad.is_empty(), "SAFETY.md cites what isn't there:\n{}", bad.join("\n"));
    // SAFETY.md cited 94 places and 47 items when this was written; far fewer means the parser broke.
    assert!(places >= 60 && items >= 30, "only {places} places and {items} items found");
}

#[test]
fn a_missing_line_file_or_test_is_reported() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = "`src/policy.rs:999999`, `src/nope.rs`, `policy::tests::no_such_test`, `a_test_nobody_wrote`, \
                `src/policy.rs:42` and `:43`, `run_finished`, `policy::tests::sandbox_domains`";
    let (bad, places, items) = problems(root, text);
    assert_eq!(bad.len(), 4, "{bad:?}");
    assert_eq!((places, items), (4, 3));
}
