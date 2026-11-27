//! Trace events and the bytes their hashes cover.
//!
//! An event's hash is SHA-256 over its canonical JSON with the `hash` field left out:
//! keys sorted (serde_json's default map is a `BTreeMap`) and no whitespace. Each event
//! carries the hash of the one before it, so changing any line changes every hash after it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// `prev_hash` of the first event in a trace.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The five phases of a run (System Design 5.3).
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
    RunFinished,
}

/// One line of `traces/<run_id>.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub seq: u64,
    pub ts: String,
    pub run_id: String,
    pub phase: Phase,
    pub kind: Kind,
    pub data: Value,
    pub prev_hash: String,
    pub hash: String,
}

impl Event {
    /// Hash of this event as stored, ignoring whatever is in `hash` now.
    pub fn compute_hash(&self) -> String {
        let mut v = serde_json::to_value(self).expect("an Event always serializes");
        v.as_object_mut().expect("an Event is a JSON object").remove("hash");
        sha256_hex(v.to_string().as_bytes())
    }
}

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
