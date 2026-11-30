//! Test list item 7: editing, dropping or reordering a line fails `verify`. Zero events fails.

use std::path::Path;

use graveyard::event::{Kind, Phase};
use graveyard::log::{Trace, VerifyError, verify};
use serde_json::json;

fn write_trace(path: &Path, n: u64) {
    let mut t = Trace::create(path, "run-test").unwrap();
    for i in 0..n {
        t.append(format!("2026-11-29T20:30:0{i}.000Z"), Phase::Trigger, Kind::MailRead, json!({"i": i}))
            .unwrap();
    }
}

fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).unwrap().lines().map(str::to_owned).collect()
}

fn rewrite(path: &Path, lines: &[String]) {
    std::fs::write(path, lines.join("\n") + "\n").unwrap();
}

#[test]
fn a_clean_trace_passes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    write_trace(&path, 4);
    let s = verify(&path).unwrap();
    assert_eq!(s.events, 4);
    assert_eq!(s.head.len(), 64);
}

#[test]
fn an_edited_line_fails() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    write_trace(&path, 4);
    let mut l = lines(&path);
    l[2] = l[2].replace(r#""i":2"#, r#""i":9"#);
    rewrite(&path, &l);
    assert!(matches!(verify(&path), Err(VerifyError::Broken { line: 3, .. })));
}

#[test]
fn a_dropped_line_fails() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    write_trace(&path, 4);
    let mut l = lines(&path);
    l.remove(1);
    rewrite(&path, &l);
    assert!(matches!(verify(&path), Err(VerifyError::Broken { line: 2, .. })));
}

#[test]
fn reordered_lines_fail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    write_trace(&path, 4);
    let mut l = lines(&path);
    l.swap(1, 2);
    rewrite(&path, &l);
    assert!(matches!(verify(&path), Err(VerifyError::Broken { line: 2, .. })));
}

#[test]
fn an_empty_trace_fails() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "").unwrap();
    assert!(matches!(verify(&path), Err(VerifyError::Empty)));
}

#[test]
fn a_rehashed_edit_still_fails_on_the_next_line() {
    // An attacker who fixes the edited line's own hash still breaks the link after it.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    write_trace(&path, 3);
    let mut l = lines(&path);
    let mut e: graveyard::event::Event = serde_json::from_str(&l[1]).unwrap();
    e.data = json!({"i": 7});
    e.hash = e.compute_hash();
    l[1] = serde_json::to_string(&e).unwrap();
    rewrite(&path, &l);
    assert!(matches!(verify(&path), Err(VerifyError::Broken { line: 3, .. })));
}

#[test]
fn create_refuses_an_existing_trace() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    write_trace(&path, 1);
    assert!(Trace::create(&path, "run-test").is_err());
}

#[test]
fn a_float_reads_back_to_the_same_hash() {
    // A cost like this one parses back one bit off without serde_json's `float_roundtrip`, and the
    // night's own trace would then fail `verify`.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    let mut t = Trace::create(&path, "run-test").unwrap();
    t.append("2026-11-29T20:30:00.000Z".into(), Phase::Trigger, Kind::MailRead, json!({"usd": 0.048903499999999996}))
        .unwrap();
    assert_eq!(verify(&path).unwrap().events, 1);
}
