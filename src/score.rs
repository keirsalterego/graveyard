//! Score a trace against `seeds/expected.json`: one line per expected email, then n of m.
//! An expected email the trace never reached counts as a miss.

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
