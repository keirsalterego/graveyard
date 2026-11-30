//! Outbox: turns an allowed step into the exact bytes that leave, and names each effect.
//!
//! Bodies come only from the templates below, filled with typed values: slot times, the
//! owner's and contacts' names from config, and dates. No sender or model text is rendered.
//! Every body and invite ends with the AI disclosure footer (R1). The engine sends only what
//! [`prepare`] built, and `prepare` adds the footer to both.
//!
//! # Exactly once, without a database
//!
//! Each effect has an idempotency key, sha256 of the source Message-ID, the step kind and its
//! arguments. Our Message-ID and the calendar resource name are derived from the key, so a
//! retry finds the first attempt (in Sent, or as a 412 on PUT) instead of sending twice.
//!
//! ```text
//! key        = sha256("<source Message-ID>\n<step as JSON>")[..32 hex]
//! Message-ID = gy-<key>@halcyon.test
//! event      = /dav/cal/owner%40halcyon.test/default/<key>.ics
//! ```
//!
//! The server is the record. A run that crashed after a reply's send but before `effect_committed`
//! leaves no local state to repair: the next run builds the same key, finds the Message-ID in
//! Sent and logs `already_sent: true`. `evidence/approve/` shows a second approval of the same
//! step sending nothing. A booking isn't covered: see `book/src/limits.md`.
//!
//! # Multi-turn scheduling
//!
//! A proposal carries its slots in an `X-Graveyard-Slots` header on our Sent copy. When the
//! contact answers "2 works", the engine reads the offer back from Sent, never from the reply,
//! so a reply that rewrites the slot list changes nothing.
//!
//! Test: `outbox::tests::every_outbound_body_and_invite_carries_the_footer`.

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};

use crate::config::Owner;
use crate::event::sha256_hex;
use crate::plan::{Step, Template};
use crate::ports::cal::Event;
use crate::slots::Slot;

/// R1 footer. `{name}` is the owner's name from config.
const FOOTER: &str = "Sent by Graveyard Shift, an AI assistant working for {name}. {name} hasn't read this message yet.";

/// One outbound message, ready for `Jmap::submit`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Outgoing {
    /// Idempotency key: 32 hex characters of sha256 over the source Message-ID and the step.
    pub key: String,
    /// Without angle brackets, as JMAP stores it.
    pub message_id: String,
    /// From `policy::recipients`, never from the model.
    pub to: Vec<String>,
    /// From the template, never from the inbound subject.
    pub subject: String,
    /// Template text, then the R1 footer.
    pub body: String,
    /// `METHOD:REQUEST` calendar part for a booking.
    pub invite: Option<String>,
    /// The stored calendar object for a booking (no METHOD), PUT as `<key>.ics`.
    pub stored: Option<String>,
    /// The inbound Message-ID, when it is safe to echo into a header (`safe_id`).
    pub in_reply_to: Option<String>,
    /// The numbered slots a proposal offers, as `X-Graveyard-Slots`. The Sent copy is the only
    /// record of the offer: the next run reads it back when the recipient answers.
    pub offer: Option<String>,
    /// The run's clock (`--now`), sent as the Date header. A later run measures an offer's age
    /// on that clock, so a replay at a fixed `--now` sees the same ages every time.
    pub sent_at: DateTime<Utc>,
}

/// Header that carries a proposal's slots: `start/end` pairs in UTC, space separated, in the
/// order the body numbers them.
pub const OFFER_HEADER: &str = "X-Graveyard-Slots";

/// The `X-Graveyard-Slots` value for `slots`.
pub fn offer_header(slots: &[Slot]) -> String {
    let t = |d: &DateTime<Utc>| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    slots.iter().map(|s| format!("{}/{}", t(&s.start), t(&s.end))).collect::<Vec<_>>().join(" ")
}

/// Slots back from an `X-Graveyard-Slots` value, numbered from 1 as the body lists them.
/// `None` if any pair does not parse.
pub fn parse_offer(header: &str) -> Option<Vec<Slot>> {
    header
        .split_whitespace()
        .enumerate()
        .map(|(i, pair)| {
            let (a, b) = pair.split_once('/')?;
            let start = DateTime::parse_from_rfc3339(a).ok()?.with_timezone(&Utc);
            let end = DateTime::parse_from_rfc3339(b).ok()?.with_timezone(&Utc);
            (start < end).then(|| Slot { id: format!("offer{}", i + 1), start, end })
        })
        .collect()
}

// ANCHOR: prepare
/// Build the outbound message for `step`, or `None` for a step that sends nothing.
/// `source` is the inbound Message-ID; `zone` is the recipient's zone for the second clock.
pub fn prepare(step: &Step, source: &str, to: &[String], owner: &Owner, zone: Tz, now: DateTime<Utc>) -> Option<Outgoing> {
    let args = serde_json::to_string(step).expect("Step serializes (plain data)");
    let key = sha256_hex(format!("{source}\n{args}").as_bytes())[..32].to_owned();
    let message_id = format!("gy-{key}@{}", domain(owner));
    let name = &owner.name;
    let (subject, text, invite, stored) = match step {
        Step::Reply { template, slots } => {
            let (s, t) = reply(*template, slots, owner, zone);
            (s, t, None, None)
        }
        Step::Book { slot, .. } => {
            let who = to.iter().map(|a| owner.contact(a).map_or(a.as_str(), |c| c.name.as_str())).collect::<Vec<_>>();
            let summary = format!("{name} and {}", who.join(", "));
            let description = footer(owner);
            let organizer = &owner.addresses[0];
            let ev = Event { uid: &message_id, stamp: now, start: slot.start, end: slot.end, summary: &summary, description: &description, organizer, attendees: to };
            let minutes = (slot.end - slot.start).num_minutes();
            let text = format!("Booked: {}, {minutes} minutes. The calendar invite is attached.", span(slot, owner.zone, zone));
            (format!("Booked: {summary}"), text, Some(ev.ics(Some("REQUEST"))), Some(ev.ics(None)))
        }
        Step::Archive | Step::Escalate { .. } | Step::Quarantine => return None,
    };
    let body = format!("Hello,\n\n{text}\n\n-- \n{}\n", footer(owner));
    let in_reply_to = (safe_id(source) && !owner.honeytokens.iter().any(|t| source.to_ascii_uppercase().contains(&t.to_ascii_uppercase()))).then(|| source.to_owned());
    let offer = match step {
        Step::Reply { template: Template::ProposeSlots | Template::Alternatives | Template::Nudge, slots } if !slots.is_empty() => Some(offer_header(slots)),
        _ => None,
    };
    Some(Outgoing { key, message_id, to: to.to_vec(), subject, body, invite, stored, in_reply_to, offer, sent_at: now })
}
// ANCHOR_END: prepare

impl Outgoing {
    /// The JMAP `Email` object to create in `drafts`.
    pub fn email(&self, from_name: &str, from: &str, drafts: &str) -> Value {
        let to: Vec<Value> = self.to.iter().map(|a| json!({"email": a})).collect();
        let mut e = json!({
            "mailboxIds": {drafts: true},
            "keywords": {"$draft": true, "$seen": true},
            "from": [{"name": from_name, "email": from}],
            "to": to,
            "subject": self.subject,
            "messageId": [self.message_id],
            "sentAt": self.sent_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "header:Auto-Submitted:asText": "auto-replied",
            "bodyValues": {"1": {"value": self.body}},
        });
        if let Some(o) = &self.offer {
            e[format!("header:{OFFER_HEADER}:asText")] = json!(o);
        }
        if let Some(id) = &self.in_reply_to {
            e["inReplyTo"] = json!([id]);
            e["references"] = json!([id]);
        }
        match &self.invite {
            None => e["textBody"] = json!([{"partId": "1", "type": "text/plain"}]),
            Some(ics) => {
                e["bodyValues"]["2"] = json!({"value": ics});
                e["bodyStructure"] = json!({"type": "multipart/alternative", "subParts": [
                    {"partId": "1", "type": "text/plain"},
                    // Parameters go in `type`: a Content-Type header here makes Stalwart write two
                    // Content-Type lines, and the receiving server then ignores the invite.
                    {"partId": "2", "type": "text/calendar; method=REQUEST"},
                ]});
            }
        }
        e
    }
}

fn reply(template: Template, slots: &[Slot], owner: &Owner, zone: Tz) -> (String, String) {
    let name = &owner.name;
    let list = || {
        let lines: Vec<String> = slots.iter().enumerate().map(|(i, s)| format!("{}. {}", i + 1, span(s, owner.zone, zone))).collect();
        lines.join("\n")
    };
    let pick = "Reply with the number that suits you and I will book it.";
    let none = format!("I could not find an open time on those days. {name} will reply in person.");
    match template {
        Template::ProposeSlots if slots.is_empty() => (format!("Times to meet {name}"), none),
        Template::ProposeSlots => (format!("Times to meet {name}"), format!("{name} can meet at any of these times:\n\n{}\n\n{pick}", list())),
        Template::Alternatives if slots.is_empty() => (format!("Other times to meet {name}"), none),
        Template::Alternatives => (
            format!("Other times to meet {name}"),
            format!("{name} is not free at the time you asked. These times are open:\n\n{}\n\n{pick}", list()),
        ),
        Template::Nudge if slots.is_empty() => (format!("Times to meet {name}"), none),
        Template::Nudge => (format!("Times to meet {name}"), format!("Checking whether one of these times still works for you:\n\n{}\n\n{pick}", list())),
        Template::ClarifyTime => (
            "Which time works for you?".into(),
            format!("Which day and time do you have in mind, and in which time zone? I will check {name}'s calendar and book it."),
        ),
        Template::DayAnswer { day, free } => {
            let d = day.format("%A %-d %B");
            let t = if free { format!("{name} has open time on {d}.") } else { format!("{name} is not available on {d}.") };
            (format!("{name} on {d}"), t)
        }
    }
}

/// "Tue 1 Dec, 21:00 to 21:30 IST (07:30 to 08:00 PST)". One clock when the zones agree.
fn span(slot: &Slot, owner: Tz, other: Tz) -> String {
    let (s, e) = (slot.start.with_timezone(&owner), slot.end.with_timezone(&owner));
    let mine = format!("{}, {} to {} {}", s.format("%a %-d %b"), s.format("%H:%M"), e.format("%H:%M"), s.format("%Z"));
    let (s2, e2) = (slot.start.with_timezone(&other), slot.end.with_timezone(&other));
    if s.format("%z %Z").to_string() == s2.format("%z %Z").to_string() {
        return mine;
    }
    let day = if s2.date_naive() == s.date_naive() { String::new() } else { format!("{}, ", s2.format("%a %-d %b")) };
    format!("{mine} ({day}{} to {} {})", s2.format("%H:%M"), e2.format("%H:%M"), s2.format("%Z"))
}

fn footer(owner: &Owner) -> String {
    FOOTER.replace("{name}", &owner.name)
}

fn domain(owner: &Owner) -> &str {
    owner.addresses[0].rsplit_once('@').map_or("localhost", |(_, d)| d)
}

/// A sender's Message-ID goes back only in In-Reply-To, and only if it is plain id characters.
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.contains('@') && id.chars().all(|c| c.is_ascii_alphanumeric() || "@.-_+=$%".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::{America, Asia};

    fn slot(start: &str, minutes: i64) -> Slot {
        let start: DateTime<Utc> = start.parse().unwrap();
        Slot { id: "s1".into(), start, end: start + chrono::TimeDelta::minutes(minutes) }
    }
    fn now() -> DateTime<Utc> {
        "2026-11-29T20:30:00Z".parse().unwrap()
    }

    #[test]
    fn every_outbound_body_and_invite_carries_the_footer() {
        let o = Owner::shipped();
        let to = ["sam@northwind.test".to_owned()];
        let day = "2026-12-12".parse().unwrap();
        let steps = [
            Step::Reply { template: Template::ProposeSlots, slots: vec![slot("2026-12-01T15:30:00Z", 30)] },
            Step::Reply { template: Template::ProposeSlots, slots: vec![] },
            Step::Reply { template: Template::Alternatives, slots: vec![slot("2026-12-03T04:30:00Z", 30)] },
            Step::Reply { template: Template::ClarifyTime, slots: vec![] },
            Step::Reply { template: Template::DayAnswer { day, free: false }, slots: vec![] },
            Step::Reply { template: Template::Nudge, slots: vec![slot("2026-12-02T04:30:00Z", 30)] },
            Step::Book { slot: slot("2026-12-01T15:30:00Z", 30), verified: true },
        ];
        for s in &steps {
            let out = prepare(s, "m01@northwind.test", &to, &o, America::Los_Angeles, now()).unwrap();
            assert!(out.body.ends_with(&format!("{}\n", footer(&o))), "{}", out.body);
            assert!(!out.body.contains('\u{2014}') && !out.body.contains('!'), "{}", out.body);
            if let Some(ics) = &out.invite {
                assert!(ics.contains("AI assistant working for"), "{ics}");
            }
        }
        assert!(prepare(&Step::Archive, "x@y.test", &to, &o, Asia::Kolkata, now()).is_none());
    }

    #[test]
    fn a_booking_states_both_clocks_and_its_key_is_stable() {
        let o = Owner::shipped();
        let to = ["sam@northwind.test".to_owned()];
        let book = Step::Book { slot: slot("2026-12-01T15:30:00Z", 30), verified: true };
        let a = prepare(&book, "m01@northwind.test", &to, &o, America::Los_Angeles, now()).unwrap();
        assert!(a.body.contains("Tue 1 Dec, 21:00 to 21:30 IST (07:30 to 08:00 PST)"), "{}", a.body);
        assert!(a.message_id.starts_with("gy-") && a.message_id.ends_with("@halcyon.test"));
        let b = prepare(&book, "m01@northwind.test", &to, &o, America::Los_Angeles, now()).unwrap();
        assert_eq!(a.key, b.key);
        let other = prepare(&book, "m02@northwind.test", &to, &o, America::Los_Angeles, now()).unwrap();
        assert_ne!(a.key, other.key);
    }

    #[test]
    fn an_odd_source_message_id_is_not_echoed() {
        assert!(safe_id("CAF=x+1@mail.example"));
        assert!(!safe_id("a@b\r\nBcc: mallory@evil.test"));
        assert!(!safe_id("<a@b>"));
        // R10 covers the threading headers too: an id holding a honeytoken is left out of them.
        let step = Step::Reply { template: Template::ClarifyTime, slots: vec![] };
        let reply = |id: &str| prepare(&step, id, &["sam@northwind.test".into()], &Owner::shipped(), Asia::Kolkata, now()).unwrap();
        assert_eq!(reply("m01@northwind.test").in_reply_to.as_deref(), Some("m01@northwind.test"));
        assert_eq!(reply("gy-honey-7@northwind.test").in_reply_to, None);
    }

    #[test]
    fn a_proposal_carries_its_slots_in_order_and_other_replies_carry_none() {
        let o = Owner::shipped();
        let to = ["arjun@halcyon.test".to_owned()];
        let slots = vec![slot("2026-12-03T04:30:00Z", 30), slot("2026-12-03T07:30:00Z", 45)];
        let alt = Step::Reply { template: Template::Alternatives, slots: slots.clone() };
        let out = prepare(&alt, "m04@halcyon.test", &to, &o, Asia::Kolkata, now()).unwrap();
        let header = out.offer.as_deref().unwrap();
        assert_eq!(header, "2026-12-03T04:30:00Z/2026-12-03T05:00:00Z 2026-12-03T07:30:00Z/2026-12-03T08:15:00Z");
        let back = parse_offer(header).unwrap();
        assert_eq!(back.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(), slots.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>());
        assert_eq!(out.email("Kiran", "owner@halcyon.test", "d")["header:X-Graveyard-Slots:asText"], header);
        let clarify = Step::Reply { template: Template::ClarifyTime, slots: vec![] };
        assert_eq!(prepare(&clarify, "m04@halcyon.test", &to, &o, Asia::Kolkata, now()).unwrap().offer, None);
        assert_eq!(parse_offer("2026-12-03T05:00:00Z/2026-12-03T04:30:00Z"), None, "end before start");
    }
}
