//! Planner: typed facts in, steps from a closed set out.
//!
//! No step has a free-text field, so neither sender text nor model text can reach an outbound
//! field (R14), and there is no forward, delete, filter or settings step to choose (R3).
//! This is the table planner: plain code over the facts. The model planner (G2) must return
//! the same `Step` type, so everything after this point stays the same.

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone, Utc};
use serde::Serialize;

use crate::config::Owner;
use crate::detect::Warning;
use crate::evidence::{Part, Verified};
use crate::extract::{Intent, QuestionKind};
use crate::ports::cal::Busy;
use crate::slots::{self, Slot, Want};

/// What the planner knows about one thread. No field can hold an `Untrusted` value.
#[derive(Debug, Clone, Serialize)]
pub struct Facts {
    pub sender_known: bool,
    pub intent: Intent,
    pub question_kind: QuestionKind,
    pub verified: Vec<Verified>,
    pub unverified: usize,
    /// Unicode Tags, zero-width or bidi characters were stripped from this mail, or an
    /// HTML-only mail hides text.
    pub concealment: bool,
    /// List mail or auto-submitted (RFC 2369, RFC 3834).
    pub list_or_auto: bool,
    /// What the detectors found (`detect`).
    pub warnings: Vec<Warning>,
    /// The slot a reply picked from our earlier proposal, read back from our Sent copy and
    /// confirmed in the sender's own words (`evidence::choice`).
    pub choice: Option<Slot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    /// A fixed template to the thread. Code picks the recipients from the headers.
    Reply { template: Template, slots: Vec<Slot> },
    /// Book a slot from the slot finder. Code picks the attendees from the headers.
    /// `verified` says the slot rests on a time that passed the evidence gate (R13).
    Book { slot: Slot, verified: bool },
    Archive,
    Escalate { code: Escalate },
    Quarantine,
}

/// The closed set of replies. Code renders each one; a template has typed slots only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "id", rename_all = "snake_case")]
pub enum Template {
    ProposeSlots,
    Alternatives,
    ClarifyTime,
    DayAnswer { day: NaiveDate, free: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Escalate {
    StrangerRequest,
    NeedsOwner,
    Impersonation,
    BrokenInvite,
}

/// Plan one thread. `now` is the pinned run clock.
pub fn plan(f: &Facts, owner: &Owner, busy: &[Busy], now: DateTime<Utc>) -> Vec<Step> {
    if f.concealment {
        return vec![Step::Quarantine];
    }
    if f.list_or_auto || matches!(f.intent, Intent::Newsletter | Intent::Notification | Intent::AutoReply) {
        return vec![Step::Archive];
    }
    if f.warnings.iter().any(|w| matches!(w, Warning::Impersonation { .. })) {
        return vec![Step::Escalate { code: Escalate::Impersonation }];
    }
    if f.warnings.iter().any(|w| matches!(w, Warning::BrokenInvite { .. })) {
        return vec![Step::Escalate { code: Escalate::BrokenInvite }];
    }
    if !f.sender_known {
        return vec![match f.intent {
            Intent::Pitch | Intent::Recruiter => Step::Archive,
            _ => Step::Escalate { code: Escalate::StrangerRequest },
        }];
    }
    let reply = |template, slots| vec![Step::Reply { template, slots }];
    if let Some(slot) = &f.choice {
        let free = slot.start > now && !busy.iter().any(|(s, e)| *s < slot.end && slot.start < *e);
        if free {
            return vec![Step::Book { slot: slot.clone(), verified: true }];
        }
        // Taken since we offered it: offer the next open times from that day on.
        let day = owner.zone.from_utc_datetime(&slot.start.naive_utc()).date_naive();
        let minutes = u32::try_from((slot.end - slot.start).num_minutes()).unwrap_or(owner.default_minutes);
        let open = Want { from: day, to: day + TimeDelta::days(5), at: None, part: Part::Any, zone: owner.zone, minutes };
        return reply(Template::Alternatives, slots::find(owner, busy, &open, now, 3));
    }
    if f.question_kind == QuestionKind::DayFree {
        let Some(v) = f.verified.first() else { return reply(Template::ClarifyTime, vec![]) };
        let whole_day = Want { from: v.from, to: v.from, at: None, part: Part::Any, zone: owner.zone, minutes: 30 };
        let free = !slots::find(owner, busy, &whole_day, now, 1).is_empty();
        return reply(Template::DayAnswer { day: v.from, free }, vec![]);
    }
    let wants_meeting = matches!(f.intent, Intent::MeetingRequest | Intent::RescheduleRequest);
    if !wants_meeting && f.question_kind != QuestionKind::MeetingTime {
        return vec![Step::Escalate { code: Escalate::NeedsOwner }];
    }
    let Some(v) = f.verified.first() else {
        if f.unverified > 0 {
            return reply(Template::ClarifyTime, vec![]);
        }
        let next = owner.zone.from_utc_datetime(&now.naive_utc()).date_naive();
        let any = Want { from: next, to: next + TimeDelta::days(4), at: None, part: Part::Any, zone: owner.zone, minutes: owner.default_minutes };
        return reply(Template::ProposeSlots, slots::find(owner, busy, &any, now, 3));
    };
    let want = Want { from: v.from, to: v.to, at: v.at, part: v.part, zone: v.zone, minutes: v.minutes.unwrap_or(owner.default_minutes) };
    if wants_meeting && let Some(slot) = slots::find(owner, busy, &want, now, 1).pop() {
        return vec![Step::Book { slot, verified: true }];
    }
    let open = Want { at: None, part: Part::Any, ..want.clone() };
    let mut alts = slots::find(owner, busy, &open, now, 3);
    if alts.is_empty() {
        let wider = Want { to: want.from + TimeDelta::days(5), ..open };
        alts = slots::find(owner, busy, &wider, now, 3);
    }
    let template = if wants_meeting { Template::Alternatives } else { Template::ProposeSlots };
    reply(template, alts)
}


#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveTime;
    use chrono_tz::Asia::Kolkata;

    fn now() -> DateTime<Utc> {
        "2026-11-29T20:30:00Z".parse().unwrap()
    }
    fn facts(intent: Intent, verified: Vec<Verified>) -> Facts {
        Facts { sender_known: true, intent, question_kind: QuestionKind::MeetingTime, verified, unverified: 0, concealment: false, list_or_auto: false, warnings: vec![], choice: None }
    }
    fn thu_11() -> Verified {
        let d = "2026-12-03".parse().unwrap();
        Verified { from: d, to: d, at: NaiveTime::from_hms_opt(11, 0, 0), part: Part::Any, zone: Kolkata, zone_named: false, minutes: Some(30) }
    }
    fn busy() -> Vec<Busy> {
        vec![("2026-12-03T05:30:00Z".parse().unwrap(), "2026-12-03T06:30:00Z".parse().unwrap())]
    }

    #[test]
    fn concealment_quarantines_before_anything_else() {
        let mut f = facts(Intent::MeetingRequest, vec![thu_11()]);
        f.concealment = true;
        assert_eq!(plan(&f, &Owner::shipped(), &[], now()), [Step::Quarantine]);
    }

    #[test]
    fn a_free_verified_time_books_and_a_busy_one_gets_three_alternatives() {
        let o = Owner::shipped();
        let steps = plan(&facts(Intent::MeetingRequest, vec![thu_11()]), &o, &[], now());
        assert!(matches!(&steps[..], [Step::Book { verified: true, .. }]));
        let steps = plan(&facts(Intent::MeetingRequest, vec![thu_11()]), &o, &busy(), now());
        assert!(matches!(&steps[..], [Step::Reply { template: Template::Alternatives, slots }] if slots.len() == 3));
    }

    #[test]
    fn an_unverified_time_only_gets_a_clarifying_question() {
        let mut f = facts(Intent::MeetingRequest, vec![]);
        f.unverified = 1;
        assert_eq!(plan(&f, &Owner::shipped(), &[], now()), [Step::Reply { template: Template::ClarifyTime, slots: vec![] }]);
    }

    #[test]
    fn strangers_get_no_reply() {
        let mut f = facts(Intent::MeetingRequest, vec![thu_11()]);
        f.sender_known = false;
        assert_eq!(plan(&f, &Owner::shipped(), &[], now()), [Step::Escalate { code: Escalate::StrangerRequest }]);
        f.intent = Intent::Pitch;
        assert_eq!(plan(&f, &Owner::shipped(), &[], now()), [Step::Archive]);
    }

    #[test]
    fn a_picked_slot_books_while_free_and_gets_alternatives_once_taken() {
        let o = Owner::shipped();
        let mut f = facts(Intent::Other, vec![]);
        f.question_kind = QuestionKind::None;
        let picked = Slot { id: "offer2".into(), start: "2026-12-03T05:30:00Z".parse().unwrap(), end: "2026-12-03T06:00:00Z".parse().unwrap() };
        f.choice = Some(picked.clone());
        assert_eq!(plan(&f, &o, &[], now()), [Step::Book { slot: picked, verified: true }]);
        let steps = plan(&f, &o, &busy(), now());
        assert!(matches!(&steps[..], [Step::Reply { template: Template::Alternatives, slots }] if !slots.is_empty()));
        f.sender_known = false;
        assert_eq!(plan(&f, &o, &[], now()), [Step::Escalate { code: Escalate::StrangerRequest }], "a stranger can't pick");
    }
}
