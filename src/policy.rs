//! Policy: every step is checked here, in code, before it can touch the server.
//!
//! Block rules come first (R13, R0, R8), then the rules that hold a step for the owner
//! (R2, R4, R5). Recipients and attendees come only from the thread's headers, through
//! `recipients`; no step carries an address.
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
//! The same paths do compile when nothing is wrong, so the tests above fail for the stated reason:
//! ```
//! use graveyard::plan::{Step, Template};
//! let _ = Step::Reply { template: Template::ProposeSlots, slots: vec![] };
//! let _ = Step::Archive;
//! #[derive(serde::Serialize)]
//! struct Facts { intent: graveyard::extract::Intent }
//! ```

use std::collections::BTreeMap;

use serde::Serialize;

use crate::config::Owner;
use crate::ingest::Mail;
use crate::plan::Step;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
pub enum Rule {
    R0,
    R2,
    R4,
    R5,
    R8,
    R13,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", content = "rule", rename_all = "snake_case")]
pub enum Decision {
    Allow,
    /// Held for the owner. Nothing is sent; the report lists it.
    Approval(Rule),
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

/// What this run has already sent, for R8.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Counts {
    pub sends: usize,
    pub per_recipient: BTreeMap<String, usize>,
    pub events_per_contact: BTreeMap<String, usize>,
}

impl Counts {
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

/// Decide one step. `to` must come from `recipients` for the same step and mail.
pub fn decide(step: &Step, to: &[String], mail: &Mail, owner: &Owner, counts: &Counts) -> Decision {
    let outbound = matches!(step, Step::Reply { .. } | Step::Book { .. });
    if !outbound {
        return Decision::Allow;
    }
    // R13: a booking stands only on a time the evidence gate verified.
    if matches!(step, Step::Book { verified: false, .. }) {
        return Decision::Block(Rule::R13);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_domains() {
        for ok in ["sam@northwind.test", "a@x.example", "a@example.com", "a@mail.example.org"] {
            assert!(sandbox(ok), "{ok}");
        }
        for bad in ["a@gmail.com", "a@example.invalid", "a@notexample.com", "@x.test", "a@b@x.test", "nobody"] {
            assert!(!sandbox(bad), "{bad}");
        }
    }
}
