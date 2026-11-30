//! Kill switch L1 from the command line: `kill` sets the latch, a run refuses to start while it
//! is set and writes no trace, and `kill --clear` lifts it. A run also refuses to start while
//! another holds the run lock.

use std::process::Command;

#[test]
fn a_latched_run_refuses_to_start_and_writes_no_trace() {
    let dir = tempfile::tempdir().unwrap();
    let latch = dir.path().join("KILL");
    let traces = dir.path().join("traces");
    let bin = env!("CARGO_BIN_EXE_graveyard");
    let ok = Command::new(bin).args(["kill", "--latch"]).arg(&latch).status().unwrap();
    assert!(ok.success() && latch.exists());
    let out = Command::new(bin)
        .args(["run", "--latch"])
        .arg(&latch)
        .arg("--traces")
        .arg(&traces)
        .env("GRAVEYARD_APP_PASSWORD", "unused")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("kill latch"), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!traces.exists(), "a refused run must not start a trace");
    let ok = Command::new(bin).args(["kill", "--clear", "--latch"]).arg(&latch).status().unwrap();
    assert!(ok.success() && !latch.exists());
}

#[test]
fn a_second_run_refuses_to_start_while_one_holds_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let traces = dir.path().join("traces");
    std::fs::create_dir_all(&traces).unwrap();
    // This test process stands in for a night run that is still going.
    let held = std::fs::File::create(traces.join(".lock")).unwrap();
    held.try_lock().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_graveyard"))
        .args(["run", "--latch"])
        .arg(dir.path().join("KILL"))
        .arg("--traces")
        .arg(&traces)
        .env("GRAVEYARD_APP_PASSWORD", "unused")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("another run holds"), "{}", String::from_utf8_lossy(&out.stderr));
    let runs = std::fs::read_dir(&traces).unwrap().filter(|e| e.as_ref().unwrap().file_name() != ".lock").count();
    assert_eq!(runs, 0, "a refused run must not start a trace");
}

#[test]
fn a_run_whose_login_fails_writes_no_trace() {
    let dir = tempfile::tempdir().unwrap();
    let traces = dir.path().join("traces");
    let out = Command::new(env!("CARGO_BIN_EXE_graveyard"))
        .args(["--jmap", "http://127.0.0.1:9", "run", "--latch"])
        .arg(dir.path().join("KILL"))
        .arg("--traces")
        .arg(&traces)
        .env("GRAVEYARD_APP_PASSWORD", "unused")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let runs = std::fs::read_dir(&traces).unwrap().filter(|e| e.as_ref().unwrap().file_name() != ".lock").count();
    assert_eq!(runs, 0, "a run that can't log in must not start a trace");
}
