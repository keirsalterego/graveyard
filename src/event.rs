//! Trace events and the bytes their hashes cover.
//!
//! An event's hash is SHA-256 over its canonical JSON with the `hash` field left out:
//! keys sorted (serde_json's default map is a `BTreeMap`) and no whitespace. Each event
//! carries the hash of the one before it, so changing any line changes every hash after it.
//!
//! # What each kind records
//!
//! | Kind | Phase | Main fields in `data` |
//! |---|---|---|
//! | `run_started` | trigger | `kind` (night or approval), `commit`, `dirty`, `binary_sha256`, `model`, `model_mode`, `now`, `config_sha256`, prompt hashes |
//! | `calendar_read` | trigger | `busy_periods` |
//! | `mail_read` | trigger | `email_id`, `message_id`, `blob_sha256`, `from`, `reply_to`, `to`, `cc`, `flags` |
//! | `model_called` | plan | `digest` of the request, `mode` (live or replay), `cost_usd`, `latency_ms` |
//! | `extracted` | plan | the model's `output`, as accepted |
//! | `verified` | plan | `verified` times, `refused` reasons, the `offer` a reply answers |
//! | `planned` | plan | `facts` and `steps` |
//! | `approved` | plan | the held step, its rule and recipients, the night trace and its head |
//! | `decided` | plan | `step`, `to`, `decision` |
//! | `effect_prepared` | act | `effect`, `effect_id` (the outbox key), `message_id`, `to`, `subject`, `body_sha256` |
//! | `effect_committed` | act | `effect_id`, `already_sent`, `event_created` |
//! | `checked` | check | `ok` and what was read back |
//! | `outcome` | report | `outcome`, and `error` for `ERROR` |
//! | `killed` | any | where the run stopped, or the rule (R10, R11) that stopped it |
//! | `budget_reached` | report | R9: `before_email`, `left` in the inbox, `spent_usd`, `largest_call_usd`, `usd_per_run` |
//! | `run_finished` | report | `tally`, `error`, `human_inputs` |
//!
//! Mail bodies are not stored, only their SHA-256 (`blob_sha256`, `body_sha256`). The model's
//! answer is stored as it came back, in `extracted.output`, and its `quote`, `asks` and
//! `summary` fields hold the sender's words. Anything that reads a trace treats those as data:
//! the dashboard writes every value with `textContent`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// `prev_hash` of the first event in a trace.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The five phases of a run. The dashboard lights one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Trigger,
    Plan,
    Act,
    Check,
    Report,
}

/// What happened. Kind-specific fields live in `Event::data`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    RunStarted,
    CalendarRead,
    MailRead,
    ModelCalled,
    Extracted,
    Verified,
    Planned,
    /// The owner approved one held step (`graveyard approve`). Starts an approval run.
    Approved,
    Decided,
    EffectPrepared,
    EffectCommitted,
    Checked,
    Outcome,
    Killed,
    /// R9: one more model call could pass the run's dollar budget, so no new mail starts.
    BudgetReached,
    RunFinished,
}

/// One line of `traces/<run_id>.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    /// Line number from 0. `verify` refuses a gap or a repeat.
    pub seq: u64,
    /// Wall-clock time of the append, RFC 3339 in UTC with milliseconds.
    pub ts: String,
    /// The same on every line of one trace, and the file's name.
    pub run_id: String,
    pub phase: Phase,
    pub kind: Kind,
    pub data: Value,
    /// `hash` of the line before, or `GENESIS` on line 0.
    pub prev_hash: String,
    /// SHA-256 over this event's canonical JSON without this field (`compute_hash`).
    pub hash: String,
}

// ANCHOR: hash
impl Event {
    /// Hash of this event as stored, ignoring whatever is in `hash` now.
    pub fn compute_hash(&self) -> String {
        let mut v = serde_json::to_value(self).expect("an Event always serializes");
        v.as_object_mut().expect("an Event is a JSON object").remove("hash");
        sha256_hex(v.to_string().as_bytes())
    }
}
// ANCHOR_END: hash

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event() -> Event {
        Event {
            seq: 0,
            ts: "2026-11-30T20:30:00.000Z".into(),
            run_id: "r".into(),
            phase: Phase::Trigger,
            kind: Kind::RunStarted,
            data: json!({"b": 1, "a": [1, 2]}),
            prev_hash: GENESIS.into(),
            hash: String::new(),
        }
    }

    #[test]
    fn hash_ignores_the_hash_field_and_covers_everything_else() {
        let a = event();
        let mut b = event();
        b.hash = "anything".into();
        assert_eq!(a.compute_hash(), b.compute_hash());
        b.data = json!({"b": 2, "a": [1, 2]});
        assert_ne!(a.compute_hash(), b.compute_hash());
    }

    #[test]
    fn hash_survives_a_round_trip_through_a_line() {
        let mut e = event();
        e.hash = e.compute_hash();
        let back: Event = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back.compute_hash(), e.hash);
    }
}
