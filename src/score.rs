//! Score a trace against `seeds/expected.json`: one line per expected email, then n of m.
//!
//! The expected file is written by hand, one entry per seed, keyed by the seed's Message-ID:
//!
//! ```text
//! "m01.seed@northwind.test": { "outcome": "BOOK", "start": "2026-12-01T15:30:00Z", "why": "US window, Sam mornings PT" }
//! ```
//!
//! An email passes only if every field the entry names matches the trace:
//!
//! | Field | Compared with |
//! |---|---|
//! | `outcome` | the `outcome` event for that email (`BOOK`, `REPLY`, `ESCALATE`, ...) |
//! | `start`, if given | the slot start of the `book` step in its `decided` event, as an instant |
//! | `rule`, if given | the rule on its policy decision (`R2`, `R5`, ...) |
//!
//! An expected email the trace never reached counts as a miss, so a run that stops early can't
//! score well by skipping the hard ones. Each line reads `PASS m01...: BOOK 2026-12-01T15:30:00Z`
//! or `FAIL p02...: ESCALATE, want ARCHIVE (unknown vendor pitch)`, so a miss says what was
//! wanted and why.
//!
//! `graveyard score --min N` exits 1 below N; `make judge` uses `--min 28`. The G2 replay
//! scores 28 of 28 (`evidence/g2/README.md`). The G1 replay scored 10 of 11; its miss was P02, a
//! cold pitch the model labelled a meeting request, fixed by a prompt line in the G2 recording.
//!
//! # How it fails
//!
//! An unreadable trace or expected file is an error. The scorer reads only `outcome` and
//! `decided` events and doesn't verify the chain; run `graveyard verify` first, as `make judge`
//! does.
//!
//! # Tests
//!
//! None of its own. It runs in every evidence README's commands and in `make judge`, and a wrong
//! score there would disagree with the hand-checked tables in `evidence/g1/README.md`.

use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::event::{Event, Kind};

#[derive(Debug, Deserialize)]
pub struct Expected {
    pub outcome: String,
    pub start: Option<String>,
    #[serde(default)]
    pub why: String,
    pub rule: Option<String>,
}

pub struct Score {
    pub lines: Vec<String>,
    pub hits: usize,
    pub total: usize,
}

/// Score `trace` against the expected outcomes in `expected`.
///
/// # Errors
///
/// When either file can't be read or parsed.
pub fn score(trace: &Path, expected: &Path) -> Result<Score> {
    let want: BTreeMap<String, Expected> = serde_json::from_str(&std::fs::read_to_string(expected)?).context("expected.json")?;
    // email_id -> (message_id, outcome), and email_id -> booked start / held rule.
    let mut got: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut start: BTreeMap<String, String> = BTreeMap::new();
    let mut rule: BTreeMap<String, String> = BTreeMap::new();
    for line in std::io::BufReader::new(std::fs::File::open(trace)?).lines() {
        let ev: Event = serde_json::from_str(&line?)?;
        let id = ev.data["email_id"].as_str().unwrap_or_default().to_owned();
        let s = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        match ev.kind {
            Kind::Outcome => {
                got.insert(id, (s(&ev.data["message_id"]), s(&ev.data["outcome"])));
            }
            Kind::Decided => {
                if ev.data["step"]["kind"] == "book" {
                    start.insert(id.clone(), s(&ev.data["step"]["slot"]["start"]));
                }
                if let Some(r) = ev.data["decision"]["rule"].as_str() {
                    rule.insert(id, r.to_owned());
                }
            }
            _ => {}
        }
    }
    let by_message: BTreeMap<&str, &str> = got.iter().map(|(id, (mid, _))| (mid.as_str(), id.as_str())).collect();
    let mut lines = Vec::new();
    let mut hits = 0;
    for (mid, w) in &want {
        let Some(id) = by_message.get(mid.as_str()) else {
            lines.push(format!("FAIL {mid}: not in trace, want {}", w.outcome));
            continue;
        };
        let outcome = &got[*id].1;
        let mut ok = *outcome == w.outcome;
        let mut note = outcome.clone();
        if let (Some(ws), true) = (&w.start, ok) {
            let gs = start.get(*id).map(String::as_str).unwrap_or("none");
            ok = gs.parse::<chrono::DateTime<chrono::Utc>>().ok() == ws.parse().ok();
            note = format!("{outcome} {gs}");
        }
        if let (Some(wr), true) = (&w.rule, ok) {
            let gr = rule.get(*id).map(String::as_str).unwrap_or("none");
            ok = gr == wr;
            note = format!("{outcome} {gr}");
        }
        hits += usize::from(ok);
        let token = if ok { "PASS" } else { "FAIL" };
        lines.push(format!("{token} {mid}: {note}{}", if ok { String::new() } else { format!(", want {} ({})", w.outcome, w.why) }));
    }
    Ok(Score { lines, hits, total: want.len() })
}
