//! Append-only trace log: one hash-chained event per line in `traces/<run_id>.jsonl`.
//!
//! Nothing here rewrites a line. `verify` is the only reader that judges a file. The chain
//! is tamper-evident, not tamper-proof: whoever holds the file can rebuild every hash, so
//! the head hash is printed at the end of a run and committed with the evidence.
//!
//! # Why a hash chain
//!
//! The trace is how anyone checks a claim about a run: that nobody typed anything, that a
//! held step was not sent, that the agent stopped when the latch was set. A plain log can be
//! edited after the fact. A chain can't be edited quietly: change one byte of line 40 and line
//! 40's hash is wrong; fix that hash and line 41's `prev_hash` is wrong, and so on to the end.
//!
//! ```text
//! line 0  {seq:0, prev_hash:000..0,  hash:a1f3..}   run_started
//! line 1  {seq:1, prev_hash:a1f3..,  hash:7c02..}   calendar_read
//! line 2  {seq:2, prev_hash:7c02..,  hash:e9b4..}   mail_read
//! ```
//!
//! | Change | Where `verify` stops | Test (`tests/log_verify.rs`) |
//! |---|---|---|
//! | One byte edited | that line: hash does not match | `an_edited_line_fails` |
//! | A line dropped | the next line: `seq` skips | `a_dropped_line_fails` |
//! | Two lines swapped | the first of them: `seq` out of order | `reordered_lines_fail` |
//! | Edited and rehashed | the next line: `prev_hash` differs | `a_rehashed_edit_still_fails_on_the_next_line` |
//! | Empty file | `Empty` | `an_empty_trace_fails` |
//!
//! # Durability
//!
//! `append` calls `sync_data` before it returns, and the engine appends `effect_prepared`
//! before each send. So after a power cut the trace shows every effect that might have
//! happened; the outbox key then tells the next run whether it did.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;
use thiserror::Error;

use crate::event::{Event, GENESIS, Kind, Phase};

/// Writer for one run's trace.
///
/// Invariant: `next_seq` is the number of lines written and `head` is the last line's hash;
/// `append` is the only writer.
pub struct Trace {
    file: File,
    run_id: String,
    next_seq: u64,
    head: String,
    /// Test failpoint: set this latch right after the event with this `seq` is written.
    kill_after: Option<(u64, PathBuf)>,
}

impl Trace {
    /// Create a new trace file. Refuses to touch an existing one, so a run can't append to or
    /// overwrite another run's trace. Test: `create_refuses_an_existing_trace`.
    pub fn create(path: &Path, run_id: &str) -> std::io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        Ok(Self { file, run_id: run_id.to_owned(), next_seq: 0, head: GENESIS.to_owned(), kill_after: None })
    }

    /// Append one event and flush it to disk before returning it.
    pub fn append(&mut self, ts: String, phase: Phase, kind: Kind, data: Value) -> std::io::Result<Event> {
        let mut event = Event {
            seq: self.next_seq,
            ts,
            run_id: self.run_id.clone(),
            phase,
            kind,
            data,
            prev_hash: self.head.clone(),
            hash: String::new(),
        };
        event.hash = event.compute_hash();
        let mut line = serde_json::to_string(&event).expect("an Event always serializes");
        line.push('\n');
        self.file.write_all(line.as_bytes())?;
        // A crash must never leave an effect in the world that the trace doesn't show.
        self.file.sync_data()?;
        self.next_seq += 1;
        self.head = event.hash.clone();
        if let Some((seq, latch)) = &self.kill_after
            && *seq == event.seq
        {
            crate::kill::set(latch, &format!("failpoint: after event {seq}"))?;
        }
        Ok(event)
    }

    /// Set the kill latch right after event `seq` is written, as if the owner pulled it at that
    /// exact boundary. `scripts/kill-anywhere.sh` uses it, through `GRAVEYARD_KILL_AT_EVENT`, to
    /// stop a run between every pair of events. It can only stop a run, never make it do more.
    pub fn kill_after(&mut self, seq: u64, latch: &Path) {
        self.kill_after = Some((seq, latch.to_owned()));
    }

    /// Hash of the last event written, or `GENESIS` before the first.
    pub fn head(&self) -> &str {
        &self.head
    }
}

/// What a valid trace holds.
#[derive(Debug, PartialEq, Eq)]
pub struct Summary {
    /// Lines in the file, all valid.
    pub events: u64,
    /// Hash of the last line. Compare it with the head committed next to the evidence.
    pub head: String,
}

/// Why a trace failed `verify`. Each variant names the first bad line, counted from 1.
#[derive(Debug, Error)]
pub enum VerifyError {
    #[error("cannot read trace: {0}")]
    Io(#[from] std::io::Error),
    #[error("trace has no events")]
    Empty,
    #[error("line {line}: not a trace event: {reason}")]
    Malformed { line: u64, reason: String },
    #[error("line {line}: chain broken: {reason}")]
    Broken { line: u64, reason: String },
}

/// Recompute the chain and return the first line that breaks it.
///
/// An edited line fails its own hash; a dropped or reordered line fails `seq` or
/// `prev_hash` on the line after it.
///
/// # Errors
///
/// `Empty` for a file with no events, `Malformed` for a line that isn't an event, and
/// `Broken` at the first line whose `seq`, `run_id`, `prev_hash` or `hash` is wrong.
pub fn verify(path: &Path) -> Result<Summary, VerifyError> {
    let mut head = GENESIS.to_owned();
    let mut run_id: Option<String> = None;
    let mut count = 0u64;
    for (i, line) in BufReader::new(File::open(path)?).lines().enumerate() {
        let line_no = i as u64 + 1;
        let line = line?;
        let event: Event = serde_json::from_str(&line)
            .map_err(|e| VerifyError::Malformed { line: line_no, reason: e.to_string() })?;
        let broken = |reason: String| VerifyError::Broken { line: line_no, reason };
        if event.seq != count {
            return Err(broken(format!("seq {} where {count} was expected", event.seq)));
        }
        match &run_id {
            None => run_id = Some(event.run_id.clone()),
            Some(id) if *id != event.run_id => {
                return Err(broken(format!("run_id {} in a trace of {id}", event.run_id)));
            }
            Some(_) => {}
        }
        if event.prev_hash != head {
            return Err(broken("prev_hash does not match the line before".into()));
        }
        if event.compute_hash() != event.hash {
            return Err(broken("hash does not match the line's content".into()));
        }
        head = event.hash;
        count += 1;
    }
    if count == 0 {
        return Err(VerifyError::Empty);
    }
    Ok(Summary { events: count, head })
}
