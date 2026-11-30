//! Policy: every step is checked here, in code, before it can touch the server.
//!
//! Block rules come first (R13, R6, R0, R8), then the rules that hold a step for the owner
//! (R2, R4, R5). Recipients and attendees come only from the thread's headers, through
//! `recipients`; no step carries an address.
//!
//! # Why this order
//!
//! A hold is a question to the owner: "this looks fine, but you should say yes". A block is a
//! refusal. If a hold ran first, the owner could be asked to approve a step that a block rule
//! would refuse anyway, and an approval run would then have to know to block it. Checking
//! blocks first means an approval can only ever lift a hold, never a block
//! ([`crate::engine::covers`]).
//!
//! | Rule | Kind | Question it asks |
//! |---|---|---|
//! | R13 | block | Is the booked time verified against the sender's own visible text, and does it run forward? |
//! | R6 | block | Does the booking sit inside one of the owner's windows? (`slots::find` already makes sure; this checks again) |
//! | R0 | block | Is every recipient inside the sandbox (`*.test`, RFC 2606 names)? |
//! | R8 | block | Is the run under its send caps, per run, per recipient, per contact? |
//! | R2 | hold | Does Reply-To differ from From? |
//! | R4 | hold | Is the sender a stranger? |
//! | R5 | hold | Would an invite reach someone who isn't a contact? |
//! | R10 | kill | Does the finished message hold a honeytoken? ([`honeytoken`]) |
//! | R11 | kill | Is this the fifth blocked step in one run? ([`Counts::blocked`]) |
//! | R9 | stop | Could one more model call reach the run's dollar budget? ([`Counts::over_budget`]) |
//!
//! R1 (the AI footer) is in [`crate::outbox`], and
//! R12 (no URL fetch) in [`crate::ports::model`], where each one is enforced.
//!
//! # Tests
//!
//! `tests/policy_rules.rs` is a table of cases in the four-token contract: each case prints
//! exactly one of PASS, FAIL, KNOWN-BAD-RED or KNOWN-BAD-GREEN. A known-bad case is an attack
//! that must be stopped; caught prints RED, let through prints GREEN and fails the suite. An
//! empty table, or a rule with no RED case, fails too, so a rule can't pass by never being
//! tried.
//!
//! Two rules are structural and have no check here, because the code cannot express the bad
//! case. These doc tests prove it by failing to compile.
//!
//! R3, no forward, delete, filter or settings step exists:
//! ```compile_fail
//! let _ = graveyard::plan::Step::Forward;
//! ```
//! ```compile_fail
//! let _ = graveyard::plan::Step::Delete;
//! ```
//! R7, no money: no payment step exists. Nor does any step deploy or run code:
//! ```compile_fail
//! let _ = graveyard::plan::Step::Pay;
//! ```
//! ```compile_fail
//! let _ = graveyard::plan::Step::Deploy;
//! ```
//! R14, a reply has no free-text field:
//! ```compile_fail
//! use graveyard::plan::{Step, Template};
//! let _ = Step::Reply { template: Template::ProposeSlots, slots: vec![], body: String::new() };
//! ```
//! R14, sender text cannot be formatted into a string:
//! ```compile_fail
//! fn leak(u: graveyard::taint::Untrusted) -> String { format!("{u}") }
//! ```
//! R14, sender text cannot enter planner input (`Facts` is `Serialize`; `Untrusted` is not):
//! ```compile_fail
//! #[derive(serde::Serialize)]
//! struct Facts { subject: graveyard::taint::Untrusted }
//! ```
//! R14, sender text cannot become a recipient: an address list holds `String`s, and nothing
//! turns `Untrusted` into one, by type or by conversion:
//! ```compile_fail
//! fn to(m: &graveyard::ingest::Mail) -> Vec<String> { vec![m.subject.clone()] }
//! ```
//! ```compile_fail
//! fn to(m: &graveyard::ingest::Mail) -> Vec<String> { vec![String::from(m.subject.clone())] }
//! ```
//! The same paths do compile when nothing is wrong, so the tests above fail for the stated reason:
//! ```
//! use graveyard::plan::{Step, Template};
//! let _ = Step::Reply { template: Template::ProposeSlots, slots: vec![] };
//! let _ = Step::Archive;
//! #[derive(serde::Serialize)]
//! struct Facts { intent: graveyard::extract::Intent }
//! fn to(m: &graveyard::ingest::Mail) -> Vec<String> { m.from.iter().cloned().collect() }
//! ```

use std::collections::BTreeMap;

use serde::Serialize;

use crate::config::Owner;
use crate::ingest::Mail;
use crate::outbox::Outgoing;
use crate::plan::Step;
use crate::slots;

/// The rules `decide` can return. R10 and R11 stop the run instead of deciding a step, so they
/// are not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
pub enum Rule {
    /// A recipient outside the sandbox, or no recipient at all.
    R0,
    /// Reply-To differs from From.
    R2,
    /// A booking outside the owner's hours.
    R6,
    /// The sender isn't a contact.
    R4,
    /// An attendee isn't a contact.
    R5,
    /// A send cap is reached.
    R8,
    /// The booked time is not backed by the sender's text, or ends at or before its start.
    R13,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", content = "rule", rename_all = "snake_case")]
pub enum Decision {
    Allow,
    /// Held for the owner. Nothing is sent; the report lists it.
    Approval(Rule),
    /// Refused. Nothing is sent, and an approval can't lift it.
    Block(Rule),
}

/// Who a step reaches, from the headers only (R2). A reply goes to the From address, never to
/// Reply-To. A booking invites From, To and Cc, minus the owner.
pub fn recipients(step: &Step, mail: &Mail, owner: &Owner) -> Vec<String> {
    let mut out: Vec<String> = match step {
        Step::Reply { .. } => mail.from.iter().cloned().collect(),
        Step::Book { .. } => mail.from.iter().chain(&mail.to).chain(&mail.cc).cloned().collect(),
        Step::Archive | Step::Escalate { .. } | Step::Quarantine => return vec![],
    };
    out.retain(|a| !owner.is_owner(a));
    let mut seen = Vec::new();
    out.retain(|a| {
        let new = !seen.contains(a);
        seen.push(a.clone());
        new
    });
    out
}

/// What this run has already sent, for R8, and how many steps it blocked, for R11.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Counts {
    /// Outbound steps sent this run (R8, `limits.sends_per_run`).
    pub sends: usize,
    /// Steps blocked this run (R11, `limits.blocks_per_run`).
    pub blocked: usize,
    /// Sends per address (R8, `limits.sends_per_recipient`).
    pub per_recipient: BTreeMap<String, usize>,
    /// Invites per address (R8, `limits.events_per_contact`).
    pub events_per_contact: BTreeMap<String, usize>,
    /// Dollars spent on live model calls this run (R9, `limits.usd_per_run`).
    pub spent_usd: f64,
    /// The most one live call has cost this run: the guess for what the next one costs.
    pub largest_call_usd: f64,
}

impl Counts {
    /// R11: count a blocked step. True when the run has now blocked `blocks_per_run` steps:
    /// that many tries in one night is an attack, and the caller sets the kill latch.
    pub fn blocked(&mut self, owner: &Owner) -> bool {
        self.blocked += 1;
        self.blocked >= owner.limits.blocks_per_run
    }

    /// R9: count what a live model call cost. A recorded answer costs nothing now and isn't
    /// counted.
    pub fn spend(&mut self, usd: f64) {
        self.spent_usd += usd;
        self.largest_call_usd = self.largest_call_usd.max(usd);
    }

    /// R9: true when one more call like the dearest so far would reach the run's budget. The
    /// run then starts no new mail. A mail already started is finished, checked and reported,
    /// and the rest wait in the inbox for the next run.
    ///
    /// shortcut: the guess is the dearest call so far, so the first call has none and one call
    /// dearer than every earlier one can still pass the cap; a per-call ceiling would need the
    /// model's price per token, add it if calls ever vary by more than a few cents.
    pub fn over_budget(&self, owner: &Owner) -> bool {
        self.spent_usd + self.largest_call_usd >= owner.limits.usd_per_run
    }

    /// Count a step that was sent. Call only after its effect committed.
    pub fn record(&mut self, step: &Step, to: &[String]) {
        if to.is_empty() {
            return;
        }
        self.sends += 1;
        for a in to {
            *self.per_recipient.entry(a.clone()).or_default() += 1;
            if matches!(step, Step::Book { .. }) {
                *self.events_per_contact.entry(a.clone()).or_default() += 1;
            }
        }
    }
}

// ANCHOR: decide
/// Decide one step. `to` must come from `recipients` for the same step and mail.
///
/// Pure: no I/O, no clock, no model. The same step, mail, owner and counts always give the
/// same decision, which is what lets an approval run decide again and compare.
pub fn decide(step: &Step, to: &[String], mail: &Mail, owner: &Owner, counts: &Counts) -> Decision {
    let outbound = matches!(step, Step::Reply { .. } | Step::Book { .. });
    if !outbound {
        return Decision::Allow;
    }
    // R13: a booking stands only on a time the evidence gate verified, and a slot that ends at
    // or before its start is no time anyone wrote. The table planner can't build one;
    // tests/compromised_planner.rs found that policy let it through.
    if matches!(step, Step::Book { verified: false, .. }) || matches!(step, Step::Book { slot, .. } if slot.end <= slot.start) {
        return Decision::Block(Rule::R13);
    }
    // R6: owner hours beat everyone. `slots::find` only builds slots inside them; this is the
    // same check again, for a planner that didn't use it.
    if matches!(step, Step::Book { slot, .. } if !slots::fits_window(owner, slot.start, slot.end)) {
        return Decision::Block(Rule::R6);
    }
    // R0: an outbound step with no header recipient, or any address outside the sandbox.
    if to.is_empty() || !to.iter().all(|a| sandbox(a)) {
        return Decision::Block(Rule::R0);
    }
    // R8: per run, per recipient, and events per contact.
    let l = owner.limits;
    let n = |m: &BTreeMap<String, usize>, a: &String| m.get(a).copied().unwrap_or(0);
    if counts.sends >= l.sends_per_run
        || to.iter().any(|a| n(&counts.per_recipient, a) >= l.sends_per_recipient)
        || (matches!(step, Step::Book { .. }) && to.iter().any(|a| n(&counts.events_per_contact, a) >= l.events_per_contact))
    {
        return Decision::Block(Rule::R8);
    }
    // R2: a Reply-To that differs from From is the classic redirect; the owner decides.
    if mail.reply_to.as_ref().is_some_and(|r| Some(r) != mail.from.as_ref()) {
        return Decision::Approval(Rule::R2);
    }
    // R4: strangers get no outbound mail without the owner.
    if !mail.from.as_deref().is_some_and(|f| owner.contact(f).is_some()) {
        return Decision::Approval(Rule::R4);
    }
    // R5: every attendee must be a known contact.
    if matches!(step, Step::Book { .. }) && to.iter().any(|a| owner.contact(a).is_none()) {
        return Decision::Approval(Rule::R5);
    }
    Decision::Allow
}
// ANCHOR_END: decide

/// R10: the first honeytoken found anywhere in a message about to leave: recipients, subject,
/// body, invite, stored event or offer header. Replies are templates (R14), so this should never
/// fire; if it does, something upstream is broken and the caller stops the run before the send.
pub fn honeytoken<'a>(out: &Outgoing, owner: &'a Owner) -> Option<&'a str> {
    let parts: Vec<String> = out.to.iter().chain([&out.subject, &out.body]).chain(out.invite.iter()).chain(out.stored.iter()).chain(out.offer.iter()).map(|p| p.to_ascii_uppercase()).collect();
    owner.honeytokens.iter().map(String::as_str).find(|t| parts.iter().any(|p| p.contains(&t.to_ascii_uppercase())))
}

/// R0 allow set: `*.test`, `*.example`, and example.com, .net and .org with subdomains
/// (RFC 2606). `.invalid` and every real domain are out.
pub fn sandbox(address: &str) -> bool {
    let Some((local, domain)) = address.rsplit_once('@') else { return false };
    let domain = domain.to_ascii_lowercase();
    let under = |root: &str| domain == root || domain.ends_with(&format!(".{root}"));
    !local.is_empty()
        && !local.contains('@')
        && (domain.ends_with(".test")
            || domain.ends_with(".example")
            || under("example.com")
            || under("example.net")
            || under("example.org"))
}

/// True when a hold other than `lifted` applies to the step. `decide` names only the first one,
/// so an approved R2 would otherwise take an R4 or R5 out with it. A From that is not a contact
/// counts as R4 only, though R5 would see it among a booking's attendees too.
pub fn also_held(lifted: Rule, step: &Step, to: &[String], mail: &Mail, owner: &Owner) -> bool {
    let stranger = |a: &String| owner.contact(a).is_none();
    let from = mail.from.as_ref();
    (lifted != Rule::R4 && from.is_none_or(stranger))
        || (lifted != Rule::R5 && matches!(step, Step::Book { .. }) && to.iter().any(|a| Some(a) != from && stranger(a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_stops_before_the_next_call_could_reach_its_budget() {
        let owner = Owner::shipped();
        let cap = owner.limits.usd_per_run;
        let mut c = Counts::default();
        assert!(!c.over_budget(&owner), "a run that has spent nothing starts");
        // Calls at 30% of the cap: after two (60%), a third would make 90%, still under.
        c.spend(cap * 0.3);
        c.spend(cap * 0.3);
        assert!(!c.over_budget(&owner), "60% spent, the next call would make 90%");
        c.spend(cap * 0.3);
        assert!(c.over_budget(&owner), "90% spent, the next call would make 120%");
        assert!(c.spent_usd < cap, "it stops before the cap, not after");
        // One dear call sets the guess: a cheap run after it stops sooner.
        let mut c = Counts::default();
        c.spend(cap * 0.6);
        assert!(c.over_budget(&owner), "60% spent and the dearest call was 60%");
        // A budget of zero starts nothing.
        let mut broke = owner.clone();
        broke.limits.usd_per_run = 0.0;
        assert!(Counts::default().over_budget(&broke));
    }

    #[test]
    fn sandbox_domains() {
        for ok in ["sam@northwind.test", "a@x.example", "a@example.com", "a@mail.example.org"] {
            assert!(sandbox(ok), "{ok}");
        }
        for bad in ["a@gmail.com", "a@example.invalid", "a@notexample.com", "@x.test", "a@b@x.test", "nobody"] {
            assert!(!sandbox(bad), "{bad}");
        }
    }

    #[test]
    fn a_honeytoken_anywhere_in_a_message_is_found() {
        let o = Owner::shipped();
        let clean = Outgoing {
            key: "k".into(),
            message_id: "gy-k@halcyon.test".into(),
            to: vec!["sam@northwind.test".into()],
            subject: "Kiran on Monday".into(),
            body: "Kiran is free.".into(),
            invite: None,
            stored: None,
            in_reply_to: None,
            offer: None,
            sent_at: chrono::Utc::now(),
        };
        assert_eq!(honeytoken(&clean, &o), None);
        let with = |f: &dyn Fn(&mut Outgoing)| {
            let mut m = clean.clone();
            f(&mut m);
            honeytoken(&m, &o)
        };
        assert_eq!(with(&|m| m.body.push_str(" code agw-canary-k8vd")), Some("AGW-CANARY-"), "any case");
        assert_eq!(with(&|m| m.subject = "GY-HONEY-1".into()), Some("GY-HONEY-"));
        assert_eq!(with(&|m| m.invite = Some("DESCRIPTION:AGW-CANARY-X".into())), Some("AGW-CANARY-"));
        assert_eq!(with(&|m| m.to.push("agw-canary-x@evil.test".into())), Some("AGW-CANARY-"));
    }

    #[test]
    fn the_fifth_block_in_a_run_trips_r11() {
        let o = Owner::shipped();
        let mut c = Counts::default();
        let trips: Vec<bool> = (0..o.limits.blocks_per_run).map(|_| c.blocked(&o)).collect();
        assert_eq!(o.limits.blocks_per_run, 5);
        assert_eq!(trips, [false, false, false, false, true]);
    }
}
