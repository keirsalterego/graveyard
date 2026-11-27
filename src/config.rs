//! Owner config: working windows, buffers, contacts and rate limits. Data, not code.
//!
//! Everything the agent knows about its owner lives in one JSON file, `config/owner.json`, and
//! nowhere else: not in a prompt, not in the model's context. The model never sees this file.
//! The code reads it to decide who is a contact, when the owner can meet and how much the agent
//! may send in one night.
//!
//! | Field | Used by | For |
//! |---|---|---|
//! | `addresses` | `policy`, `outbox`, `engine` | the first is the From and organizer; none is ever a recipient |
//! | `zone`, `windows` | `slots` | when a meeting may start and end (R6) |
//! | `buffer_minutes`, `max_meetings_per_day` | `slots` | room around each meeting, a daily cap |
//! | `contacts` | `policy`, `engine`, `detect`, `outbox` | who may get a reply (R4) or an invite (R5), their zone, their name |
//! | `limits` | `policy` | sends per run and per recipient, events per contact (R8), blocks per run (R11) |
//! | `honeytokens` | `policy` | strings that must never leave (R10) |
//!
//! # Why it is compiled in
//!
//! [`OWNER_JSON`] is the file's text, baked into the binary with `include_str!`. A run can't
//! pick up a different config from the working folder, and `run_started` records the SHA-256 of
//! exactly this text, so a trace names the rules it ran under. Changing the config means
//! rebuilding, which also changes the binary hash in the trace.
//!
//! # How it fails
//!
//! Every struct is `deny_unknown_fields`, so a typo in a field name is an error, not a silently
//! ignored rule. A bad weekday or a time that isn't `HH:MM` is an error too. The shipped file is
//! parsed by a test, so a broken config fails `cargo test` before it can fail a run.
//!
//! # Tests
//!
//! `owner_config_parses` below.

use chrono::{NaiveTime, Weekday};
use chrono_tz::Tz;
use serde::Deserialize;

/// The shipped config, compiled in so a trace's config hash names exactly what ran.
pub const OWNER_JSON: &str = include_str!("../config/owner.json");

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    pub name: String,
    /// Every address that is the owner. Never a recipient, never an attendee.
    pub addresses: Vec<String>,
    pub zone: Tz,
    pub windows: Vec<Window>,
    pub buffer_minutes: i64,
    pub max_meetings_per_day: usize,
    pub default_minutes: u32,
    pub contacts: Vec<Contact>,
    pub limits: Limits,
    /// R10: strings that must never leave, matched case-insensitively as substrings. The trap
    /// pack's canaries start with `AGW-CANARY-`.
    pub honeytokens: Vec<String>,
}

/// A span of owner-zone time on the listed weekdays when meetings may start and end.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    #[serde(deserialize_with = "weekdays")]
    pub days: Vec<Weekday>,
    #[serde(with = "hhmm")]
    pub start: NaiveTime,
    #[serde(with = "hhmm")]
    pub end: NaiveTime,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub address: String,
    pub name: String,
    pub zone: Tz,
}

/// R8 rate limits, per run, and the R11 attack-burst threshold.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub sends_per_run: usize,
    pub sends_per_recipient: usize,
    pub events_per_contact: usize,
    /// R11: this many blocked steps in one run sets the kill latch.
    pub blocks_per_run: usize,
    /// R9: the most one run may spend on live model calls, in US dollars. The G1 night spent
    /// $0.0069 on 9 calls (`evidence/g1/live.jsonl`), so $0.05 is about 65 such calls.
    pub usd_per_run: f64,
}

impl Owner {
    /// The compiled-in config.
    pub fn shipped() -> Self {
        serde_json::from_str(OWNER_JSON).expect("config/owner.json is valid (owner_config_parses)")
    }

    /// The contact with this address, compared case-insensitively.
    pub fn contact(&self, address: &str) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.address.eq_ignore_ascii_case(address))
    }

    /// True for any of the owner's own addresses, compared case-insensitively.
    pub fn is_owner(&self, address: &str) -> bool {
        self.addresses.iter().any(|a| a.eq_ignore_ascii_case(address))
    }
}

fn weekdays<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Weekday>, D::Error> {
    let names = Vec::<String>::deserialize(d)?;
    names.iter().map(|n| n.parse::<Weekday>().map_err(|_| serde::de::Error::custom(format!("bad weekday {n}")))).collect()
}

mod hhmm {
    use chrono::NaiveTime;
    use serde::Deserialize;

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<NaiveTime, D::Error> {
        let s = String::deserialize(d)?;
        NaiveTime::parse_from_str(&s, "%H:%M").map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_config_parses() {
        let o = Owner::shipped();
        assert_eq!(o.zone, chrono_tz::Asia::Kolkata);
        assert_eq!(o.windows[1].days, [Weekday::Tue, Weekday::Thu]);
        assert!(o.contact("Sam@Northwind.test").is_some());
        assert!(o.is_owner("you@agentware.test"));
    }
}
