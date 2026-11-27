//! Owner config: working windows, buffers, contacts and rate limits. Data, not code.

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
}

impl Owner {
    /// The compiled-in config.
    pub fn shipped() -> Self {
        serde_json::from_str(OWNER_JSON).expect("config/owner.json is valid (owner_config_parses)")
    }

    pub fn contact(&self, address: &str) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.address.eq_ignore_ascii_case(address))
    }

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
