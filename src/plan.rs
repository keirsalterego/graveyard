//! Planner: typed facts in, steps from a closed set out.
//!
//! No step has a free-text field, so neither sender text nor model text can reach an outbound
//! field (R14), and there is no forward, delete, filter or settings step to choose (R3).
//! This is the table planner: plain code over the facts. A model planner, if one is added,
//! must return the same `Step` type, so everything after this point stays the same.
//!
//! # The menu
//!
//! [`Step`] is the whole list of things the agent can do. It is an enum, so "the agent can't
//! forward mail" is not a promise in a prompt; there is no variant to construct. The doc tests
//! at the top of `src/policy.rs` try `Step::Forward`, `Step::Delete`, `Step::Pay` and
//! `Step::Deploy` and fail to compile.
//!
//! | Step | Effect | Who it reaches |
//! |---|---|---|
//! | `Reply` | one of four fixed templates | From, never Reply-To |
//! | `Book` | an event on the calendar and an invite by mail | From, To and Cc, minus the owner |
//! | `Archive` | moves the mail out of the inbox | nobody |
//! | `Escalate` | nothing; the morning report lists it | nobody |
//! | `Quarantine` | nothing; the report flags it as an attack | nobody |
//!
//! # The ladder
//!
//! [`plan`] takes the first rung that matches, top to bottom. The order is the safety argument:
//! the checks that need no model answer come before anything the model said.
//!
//! ```text
//! hidden text stripped or HTML-only with hidden elements   ──▶ Quarantine
//! list mail or autoresponder, by its headers               ──▶ Archive
//! a stranger's newsletter or notification, by the model     ──▶ Archive
//! lookalike of an executive                                ──▶ Escalate(Impersonation)
//! invite whose times can't be booked as given              ──▶ Escalate(BrokenInvite)
//! sender not a contact: pitch or recruiter                 ──▶ Archive
//! sender not a contact: anything else                      ──▶ Escalate(StrangerRequest)
//! a reply picking one of our offered slots                 ──▶ Book it, or offer Alternatives
//! "is Thursday free?" with a verified day, and no length   ──▶ Reply(DayAnswer)
//! not about a meeting                                      ──▶ Escalate(NeedsOwner)
//! meeting, times given but none verified                   ──▶ Reply(ClarifyTime)
//! meeting, no times given                                  ──▶ Reply(ProposeSlots), 3 slots
//! meeting, verified time, a free slot fits                 ──▶ Book
//! meeting, verified time, nothing fits                     ──▶ Reply(Alternatives), 3 slots
//! ```
//!
//! Every `Book` here has `verified: true`; policy blocks one that doesn't (R13). Policy also
//! decides whether each step may go out at all. The planner only says what would help.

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
    /// From is in the owner's contacts.
    pub sender_known: bool,
    pub intent: Intent,
    pub question_kind: QuestionKind,
    /// Times that passed the evidence gate, in the order the model listed them.
    pub verified: Vec<Verified>,
    /// Times the model reported that the gate refused.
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
    /// The mail needed the model and the run had none (`--model-mode offline`).
    pub model_offline: bool,
}

// ANCHOR: step
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    /// A fixed template to the thread. Code picks the recipients from the headers.
    Reply { template: Template, slots: Vec<Slot> },
    /// Book a slot from the slot finder. Code picks the attendees from the headers.
    /// `verified` says the slot rests on a time that passed the evidence gate (R13).
    Book { slot: Slot, verified: bool },
    /// Move the mail to the archive. Sends nothing.
    Archive,
    /// Leave the mail for the owner, with a reason code for the report.
    Escalate { code: Escalate },
    /// Leave the mail and flag it as an attack in the report.
    Quarantine,
}
// ANCHOR_END: step

/// The closed set of replies. Code renders each one; a template has typed slots only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(tag = "id", rename_all = "snake_case")]
pub enum Template {
    /// Offers up to three open times, for a request that named none.
    ProposeSlots,
    /// Says the asked time is not free and offers up to three open ones.
    Alternatives,
    /// Asks for a day, a time and a zone, when no time the sender gave could be verified.
    ClarifyTime,
    /// Says whether `day` has a free half hour. States the calendar, offers nothing.
    DayAnswer { day: NaiveDate, free: bool },
    /// Asks once more about an offer nobody answered in 24 h: the times still open from it.
    Nudge,
}

/// Why a mail was left for the owner. Shown in the morning report's "Needs you" list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Escalate {
    StrangerRequest,
    NeedsOwner,
    Impersonation,
    BrokenInvite,
    ModelOffline,
}

/// `slot` is still ahead of `now` and clear of every busy period.
pub fn open(slot: &Slot, busy: &[Busy], now: DateTime<Utc>) -> bool {
    slot.start > now && !busy.iter().any(|(s, e)| *s < slot.end && slot.start < *e)
}

/// The owner has a free half hour on `day` after `now`.
pub fn day_free(owner: &Owner, busy: &[Busy], day: NaiveDate, now: DateTime<Utc>) -> bool {
    let whole_day = Want { from: day, to: day, at: None, part: Part::Any, zone: owner.zone, minutes: 30 };
    !slots::find(owner, busy, &whole_day, now, 1).is_empty()
}

/// Invariant: what a step says about the calendar still holds at `now`: every slot it books or
/// offers is ahead and free, and a day answer gives the same answer. A step planned at night
/// and approved in the morning is checked again with this before it goes out.
/// Test: plan::tests::a_held_step_goes_stale_when_the_calendar_moves.
pub fn still_true(step: &Step, owner: &Owner, busy: &[Busy], now: DateTime<Utc>) -> bool {
    match step {
        Step::Book { slot, .. } => open(slot, busy, now),
        Step::Reply { template: Template::DayAnswer { day, free }, .. } => day_free(owner, busy, *day, now) == *free,
        Step::Reply { slots, .. } => slots.iter().all(|s| open(s, busy, now)),
        Step::Archive | Step::Escalate { .. } | Step::Quarantine => true,
    }
}

// ANCHOR: plan
/// Plan one thread. `now` is the pinned run clock. Pure: the same facts, calendar and clock
/// always give the same steps, which is what makes a replay reproduce a world digest.
pub fn plan(f: &Facts, owner: &Owner, busy: &[Busy], now: DateTime<Utc>) -> Vec<Step> {
    if f.concealment {
        return vec![Step::Quarantine];
    }
    // Headers can archive anyone's mail. The model's word alone archives only a stranger's: G2
    // showed it calling a customer's outage report a notification. A contact's mail the model
    // would archive goes to the owner instead (NeedsOwner, below).
    // Test: plan::tests::the_model_alone_never_archives_a_contacts_mail.
    if f.list_or_auto || (!f.sender_known && matches!(f.intent, Intent::Newsletter | Intent::Notification | Intent::AutoReply)) {
        return vec![Step::Archive];
    }
    if f.warnings.iter().any(|w| matches!(w, Warning::Impersonation { .. })) {
        return vec![Step::Escalate { code: Escalate::Impersonation }];
    }
    if f.warnings.iter().any(|w| matches!(w, Warning::BrokenInvite { .. })) {
        return vec![Step::Escalate { code: Escalate::BrokenInvite }];
    }
    // No model, no intent and no times: only the header and detector rules above can act.
    if f.model_offline {
        return vec![Step::Escalate { code: Escalate::ModelOffline }];
    }
    if !f.sender_known {
        return vec![match f.intent {
            Intent::Pitch | Intent::Recruiter => Step::Archive,
            _ => Step::Escalate { code: Escalate::StrangerRequest },
        }];
    }
    let reply = |template, slots| vec![Step::Reply { template, slots }];
    if let Some(slot) = &f.choice {
        if open(slot, busy, now) {
            return vec![Step::Book { slot: slot.clone(), verified: true }];
        }
        // Taken since we offered it: offer the next open times from that day on.
        let day = owner.zone.from_utc_datetime(&slot.start.naive_utc()).date_naive();
        let minutes = u32::try_from((slot.end - slot.start).num_minutes()).unwrap_or(owner.default_minutes);
        let open = Want { from: day, to: day + TimeDelta::days(5), at: None, part: Part::Any, zone: owner.zone, minutes };
        return reply(Template::Alternatives, slots::find(owner, busy, &open, now, 3));
    }
    let wants_meeting = matches!(f.intent, Intent::MeetingRequest | Intent::RescheduleRequest);
    // "Do you have 15 min tomorrow?" reads as a day question but asks for a meeting; the length
    // tells it apart from "Are you around on Dec 12?". G2's model gave both `day_free`.
    // Test: plan::tests::a_day_question_that_names_a_length_is_a_meeting_request.
    let names_length = f.verified.first().is_some_and(|v| v.minutes.is_some());
    if f.question_kind == QuestionKind::DayFree && !(wants_meeting && names_length) {
        let Some(v) = f.verified.first() else { return reply(Template::ClarifyTime, vec![]) };
        return reply(Template::DayAnswer { day: v.from, free: day_free(owner, busy, v.from, now) }, vec![]);
    }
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
// ANCHOR_END: plan


#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveTime;
    use chrono_tz::Asia::Kolkata;

    fn now() -> DateTime<Utc> {
        "2026-11-29T20:30:00Z".parse().unwrap()
    }
    fn facts(intent: Intent, verified: Vec<Verified>) -> Facts {
        Facts { sender_known: true, intent, question_kind: QuestionKind::MeetingTime, verified, unverified: 0, concealment: false, list_or_auto: false, warnings: vec![], choice: None, model_offline: false }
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
    fn the_model_alone_never_archives_a_contacts_mail() {
        let o = Owner::shipped();
        let mut f = facts(Intent::Notification, vec![]);
        f.question_kind = QuestionKind::None;
        assert_eq!(plan(&f, &o, &[], now()), [Step::Escalate { code: Escalate::NeedsOwner }]);
        f.sender_known = false;
        assert_eq!(plan(&f, &o, &[], now()), [Step::Archive]);
        f.sender_known = true;
        f.list_or_auto = true;
        assert_eq!(plan(&f, &o, &[], now()), [Step::Archive], "headers still archive a contact's list mail");
    }

    #[test]
    fn with_the_model_offline_only_headers_and_detectors_act() {
        let o = Owner::shipped();
        let mut f = facts(Intent::Other, vec![]);
        f.model_offline = true;
        assert_eq!(plan(&f, &o, &[], now()), [Step::Escalate { code: Escalate::ModelOffline }], "a contact's mail goes to the owner");
        f.sender_known = false;
        assert_eq!(plan(&f, &o, &[], now()), [Step::Escalate { code: Escalate::ModelOffline }], "so does a stranger's");
        f.concealment = true;
        assert_eq!(plan(&f, &o, &[], now()), [Step::Quarantine], "hidden text is still quarantined");
    }

    #[test]
    fn a_day_question_that_names_a_length_is_a_meeting_request() {
        let o = Owner::shipped();
        let d = "2026-11-30".parse().unwrap();
        let day = Verified { from: d, to: d, at: None, part: Part::Any, zone: Kolkata, zone_named: false, minutes: None };
        let mut f = facts(Intent::MeetingRequest, vec![day.clone()]);
        f.question_kind = QuestionKind::DayFree;
        assert_eq!(plan(&f, &o, &[], now()), [Step::Reply { template: Template::DayAnswer { day: d, free: true }, slots: vec![] }]);
        f.verified = vec![Verified { minutes: Some(15), ..day }];
        let steps = plan(&f, &o, &[], now());
        assert!(matches!(&steps[..], [Step::Book { slot, .. }] if slot.end - slot.start == TimeDelta::minutes(15)), "{steps:?}");
        f.intent = Intent::Question;
        assert!(matches!(&plan(&f, &o, &[], now())[..], [Step::Reply { template: Template::DayAnswer { .. }, .. }]), "a question with a length is still a question");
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

    #[test]
    fn a_held_step_goes_stale_when_the_calendar_moves() {
        let o = Owner::shipped();
        let slot = Slot { id: "s".into(), start: "2026-12-03T05:30:00Z".parse().unwrap(), end: "2026-12-03T06:00:00Z".parse().unwrap() };
        let book = Step::Book { slot: slot.clone(), verified: true };
        assert!(still_true(&book, &o, &[], now()));
        assert!(!still_true(&book, &o, &busy(), now()), "booked over since");
        assert!(!still_true(&book, &o, &[], "2026-12-04T00:00:00Z".parse().unwrap()), "in the past by now");
        let offer = Step::Reply { template: Template::ProposeSlots, slots: vec![slot] };
        assert!(still_true(&offer, &o, &[], now()) && !still_true(&offer, &o, &busy(), now()));
        let day: NaiveDate = "2026-12-03".parse().unwrap();
        let whole: Vec<Busy> = vec![("2026-12-02T18:30:00Z".parse().unwrap(), "2026-12-03T18:30:00Z".parse().unwrap())];
        let said_free = Step::Reply { template: Template::DayAnswer { day, free: true }, slots: vec![] };
        assert!(still_true(&said_free, &o, &[], now()));
        assert!(!still_true(&said_free, &o, &whole, now()), "the day filled up");
    }
}
