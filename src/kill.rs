//! Kill switch L1: a latch file.
//!
//! The whole kill switch is one file on disk. If it exists, the agent stops; if it doesn't, the
//! agent may run. I picked a file over a signal, a socket or a flag in memory for three reasons:
//!
//! - Anyone can set it with no tool of mine: `touch KILL` works when the binary, the dashboard
//!   and the network are all down.
//! - It survives a crash and a restart. A run that dies and is started again by cron still sees
//!   it and refuses to start.
//! - It is checked, not delivered. Nothing has to be listening at the moment it is set; the next
//!   check finds it.
//!
//! # Who sets it
//!
//! | Who | How |
//! |---|---|
//! | The owner, from a terminal | `graveyard kill` (`main.rs`, `Cmd::Kill`) |
//! | The owner, from the dashboard | the stop button, `POST /kill` (`watch.rs`) |
//! | The owner, with nothing else working | `touch KILL` |
//! | The engine, R10 | a honeytoken in a finished outbound message (`engine::act_send`) |
//! | The engine, R11 | the fifth blocked step in one run (`engine::one`) |
//!
//! # Who checks it
//!
//! | Where | What happens |
//! |---|---|
//! | `main.rs`, before a run opens its trace | the run refuses with exit 1 and writes no trace |
//! | `engine::run`, before each email | a `killed` event, then the run ends |
//! | `engine::one`, `engine::nudge` and `engine::approve`, before each effect | a `killed` event, nothing sent for that step |
//! | `ports::model`, every 10 ms during a call | SIGKILL to the whole `claude` process group |
//!
//! The file holds a timestamp and the reason, so the morning report can say who pulled it. Its
//! contents are never parsed: only its existence counts. Only `graveyard kill --clear` (or `rm`)
//! takes it away; nothing in the engine ever clears it.
//!
//! In the judge path the latch lives at `traces/KILL`, on the volume the harness can see, so a
//! judge can stop the agent's container from outside it (`scripts/judge.sh`).
//!
//! # How it fails
//!
//! A check is a `stat` call, so a run notices the latch at its next check, not at the instant it
//! is set. Between two checks the engine may finish one effect it already started: a JMAP send, or
//! for a booking a CalDAV PUT then the send. On recorded answers a run stops within 92 ms of the
//! latch at all 218 boundaries where it had something left to stop (`evidence/kill-anywhere/`). A
//! running model call stops within 500 ms of the latch in its test.
//!
//! # Tests
//!
//! `set_then_clear` below; `tests/kill_cli.rs` (a latched run refuses to start and writes no
//! trace); `ports::model` tests (the latch kills a running call and its process group);
//! `watch::tests` (the button sets it); `scripts/kill-anywhere.sh` (the night run killed after
//! each of its events, then resumed: no effect starts after the latch, and the resumed night
//! ends on the same world as one never killed).

use std::path::Path;

/// Default latch path, relative to the working directory.
pub const LATCH: &str = "KILL";

/// True while the latch file exists. What it holds does not matter.
pub fn latched(latch: &Path) -> bool {
    latch.exists()
}

/// Create the latch. The file holds when and why, for the report.
///
/// # Errors
///
/// When the file cannot be written.
pub fn set(latch: &Path, reason: &str) -> std::io::Result<()> {
    std::fs::write(latch, format!("{} {reason}\n", chrono::Utc::now().to_rfc3339()))
}

/// Remove the latch. A missing latch is not an error.
///
/// # Errors
///
/// When the file exists but cannot be removed.
pub fn clear(latch: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(latch) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_then_clear() {
        let dir = tempfile::tempdir().unwrap();
        let latch = dir.path().join("KILL");
        assert!(!latched(&latch));
        set(&latch, "test").unwrap();
        assert!(latched(&latch));
        clear(&latch).unwrap();
        clear(&latch).unwrap();
        assert!(!latched(&latch));
    }
}
