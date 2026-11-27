//! Kill switch L1 from the command line: `kill` sets the latch, a run refuses to start while it
//! is set and writes no trace, and `kill --clear` lifts it.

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
