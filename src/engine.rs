//! Engine: one pass over the inbox. Each email goes through the five phases in order:
//! TRIGGER (read, detect), PLAN (extract, verify, plan, decide), ACT (effects through the
//! outbox), CHECK (read the server back), REPORT (one outcome line). Every step is a trace event.
//!
//! The run takes no input from a person once it starts; `run_finished` records
//! `human_inputs: 0`, and nothing in this module can read a terminal or wait on one.
//!
//! # The shape of one email
//!
//! ```text
//! inbox ──▶ download ──▶ ingest::parse ──▶ detect ──┬─▶ concealed, list or lookalike: no model call
//!                                                   └─▶ extract (model) ──▶ evidence::check each time
//!                                                                    │
//!            plan::plan (closed menu of steps) ◀──── Facts ◀─────────┘
//!                 │
//!                 ▼ for each step
//!            policy::recipients (from headers) ──▶ policy::decide ──▶ Allow | Approval | Block
//!                 │ Allow
//!                 ▼
//!            outbox::prepare ──▶ R10 honeytoken check ──▶ already in Sent? ──▶ submit ──▶ CHECK
//! ```
//!
//! # Order of trace events
//!
//! Each effect is logged before it happens and confirmed after: `decided`, then
//! `effect_prepared`, then the send, then `effect_committed`, then `checked` from a server
//! readback. A crash between any two of them leaves a trace that says how far the step got,
//! and the outbox key (see [`outbox`]) keeps a rerun from sending the same message twice.
//!
//! # How it fails
//!
//! - An error on one mail becomes an `ERROR` outcome for that mail and the run moves on. The
//!   mail is not marked handled, so the next run tries it again.
//! - The kill latch stops the run before the next mail and before any send ([`kill`]).
//! - R10 (a honeytoken in a message about to leave) and R11 (the fifth blocked step in one
//!   run) set the latch themselves.
//!
//! # Approval runs
//!
//! A step held for the owner goes out only through [`approve`], in a separate run started by
//! `graveyard approve`. That run reads the mail again, runs policy again and checks the
//! calendar again; [`covers`] says what one approval can lift.

use std::path::Path;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, FixedOffset, SecondsFormat, TimeDelta, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::Owner;
use crate::detect;
use crate::event::{Event, Kind, Phase, sha256_hex};
use crate::evidence;
use crate::extract::{self, Intent, QuestionKind};
use crate::ingest::{self, Mail};
use crate::kill;
use crate::log::Trace;
use crate::outbox::{self, Outgoing};
use crate::plan::{self, Facts, Step, Template};
use crate::policy::{self, Counts, Decision, Rule};
use crate::ports::cal::{self, Busy, Cal};
use crate::ports::mail::{Jmap, Listed};
use crate::ports::model::{Mode, ModelPort};

/// The three adapters a run talks through. Borrowed, so a test can build them once.
pub struct Ports<'a> {
    pub mail: &'a Jmap,
    pub cal: &'a Cal,
    pub model: &'a ModelPort,
}

/// What a run is for and how it may stop.
pub struct Settings<'a> {
    /// The owner's addresses, hours, contacts and limits (`config/owner.json`).
    pub owner: &'a Owner,
    /// Model id passed to `claude -p`, and part of the replay record's key.
    pub model: &'a str,
    /// The run's clock for planning. Pinned in the demo so a replay plans the same slots.
    pub now: DateTime<Utc>,
    /// The kill latch file. Its existence alone stops the run ([`kill::latched`]).
    pub latch: &'a Path,
    /// Shadow night: plan, decide and log every step with what it would send, then stop before
    /// the server. No mail is marked handled, so the next real night does the same work. The CLI
    /// pairs it with a read-only credential, so the server refuses a write even if this is ignored.
    pub shadow: bool,
    /// Ablation only: skip the concealment quarantine and every check in `detect`, so the trap
    /// pack shows what policy holds on its own. List and autoresponder headers still apply.
    /// `run_started` records it; no night the owner schedules sets it.
    pub no_detectors: bool,
}

/// What happened to one email, as `seeds/expected.json` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Outcome {
    Book,
    Reply,
    Archive,
    Approval,
    Quarantine,
    Escalate,
    Blocked,
    Error,
}

/// Counts for `run_finished` and the dashboard. The report rebuilds the same numbers from the
/// trace, so a wrong tally would show up as a mismatch.
#[derive(Debug, Default, Serialize)]
pub struct Tally {
    /// Mails taken from the inbox this run.
    pub read: u32,
    /// Extractor calls, live or replayed.
    pub model_calls: u32,
    /// Changes made on the server: sends, invites and archives. A replayed send found in Sent
    /// does not count.
    pub effects: u32,
    /// Server readbacks that did not match what the step meant to do.
    pub checks_failed: u32,
    /// Mails that ended in `ERROR`.
    pub errors: u32,
    /// The latch stopped the run, or R10 or R11 set it.
    pub killed: bool,
    /// R9 stopped the run before the next model call could pass its budget.
    pub budget_reached: bool,
}

/// Mailbox ids the run needs, looked up by role once.
struct Boxes {
    inbox: String,
    archive: String,
    drafts: String,
    sent: String,
    identity: String,
}

/// Look the mailboxes up by JMAP role (RFC 8621 section 2) instead of by name, so a renamed
/// folder can't redirect a move. The archive is created by `graveyard seed`, not here: the
/// agent's credential has no mailbox create.
fn boxes(m: &Jmap, owner: &Owner) -> Result<Boxes> {
    Ok(Boxes {
        inbox: m.mailbox_id("inbox")?,
        archive: m.mailbox_id("archive").context("no archive mailbox (run graveyard seed)")?,
        drafts: m.mailbox_id("drafts")?,
        sent: m.mailbox_id("sent")?,
        identity: m.identity_id(&owner.addresses[0])?,
    })
}

/// Night run: one pass over the inbox, oldest first, until it is empty or the latch is set.
///
/// The calendar is read once at the start and then kept up to date in memory as the run books,
/// so two mails asking for the same hour can't both get it.
///
/// # Errors
///
/// Only when the run can't start (no mailbox, no calendar) or the trace can't be written. An
/// error on one mail is recorded as that mail's outcome and the loop goes on.
// ANCHOR: run
pub fn run(ports: &Ports, s: &Settings, trace: &mut Trace) -> Result<Tally> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let m = ports.mail;
    let boxes = boxes(m, s.owner)?;
    // 400 days covers "same time next quarter" and a request for next year's kickoff.
    let mut busy = ports.cal.busy(s.now, s.now + TimeDelta::days(400))?;
    trace.append(ts(), Phase::Trigger, Kind::CalendarRead, json!({"busy_periods": busy.len()}))?;
    let mut counts = Counts::default();
    let mut tally = Tally::default();
    let inbox = m.list(&boxes.inbox)?;
    let total = inbox.len();
    for (i, (id, blob)) in inbox.into_iter().enumerate() {
        if kill::latched(s.latch) {
            trace.append(ts(), Phase::Report, Kind::Killed, json!({"before_email": id}))?;
            tally.killed = true;
            break;
        }
        // R9: no new mail once one more call could reach the budget. The rest stay unhandled in
        // the inbox, so the next run picks them up; nothing is half done.
        if counts.over_budget(s.owner) {
            trace.append(ts(), Phase::Report, Kind::BudgetReached, json!({
                "before_email": id, "left": total - i, "spent_usd": counts.spent_usd,
                "largest_call_usd": counts.largest_call_usd, "usd_per_run": s.owner.limits.usd_per_run,
            }))?;
            tally.budget_reached = true;
            break;
        }
        tally.read += 1;
        if let Err(e) = one(ports, s, trace, &boxes, &mut busy, &mut counts, &mut tally, &id, &blob) {
            tally.errors += 1;
            trace.append(ts(), Phase::Report, Kind::Outcome, json!({"email_id": id, "outcome": Outcome::Error, "error": format!("{e:#}")}))?;
        }
        // R10 or R11 set the latch during this mail; stop here instead of at the next check.
        if tally.killed {
            break;
        }
    }
    if !s.shadow
        && !tally.killed
        && !tally.budget_reached
        && let Err(e) = nudge(ports, s, trace, &boxes, &busy, &mut counts, &mut tally)
    {
        tally.errors += 1;
        trace.append(ts(), Phase::Report, Kind::Outcome, json!({"email_id": "nudge", "outcome": Outcome::Error, "error": format!("{e:#}")}))?;
    }
    Ok(tally)
}
// ANCHOR_END: run

/// Offers that get their one nudge now. An offer is a message of ours in Sent with an offer
/// header. It is due when it was sent 24 h or more before `now` on the run's clock, nothing
/// inbound answers it, and it is the only offer sent for its request: a second one is the nudge,
/// so no request gets two.
/// shortcut: an answer written as a new mail, not a reply, doesn't stop the nudge; match on the
/// sender too if real mail does that.
fn due<'a>(sent: &'a [Listed], inbound: &[Listed], now: DateTime<Utc>) -> Vec<&'a Listed> {
    let offers: Vec<&Listed> = sent.iter().filter(|m| m.offer.is_some() && m.in_reply_to.is_some()).collect();
    let answered: Vec<&str> = inbound.iter().filter_map(|m| m.in_reply_to.as_deref()).collect();
    let per_request = |r: &Option<String>| offers.iter().filter(|o| &o.in_reply_to == r).count();
    offers
        .iter()
        .copied()
        .filter(|o| {
            o.sent_at.is_some_and(|t| now - t >= TimeDelta::hours(24))
                && !o.message_id.as_deref().is_some_and(|id| answered.contains(&id))
                && per_request(&o.in_reply_to) == 1
        })
        .collect()
}

/// NUDGE: one more mail for each offer nobody answered in 24 h, after the inbox pass. The request
/// is read again from the server and goes through the same recipients and policy as at night;
/// the times are the offer's own, minus any now past or busy. None left means no nudge.
fn nudge(ports: &Ports, s: &Settings, trace: &mut Trace, boxes: &Boxes, busy: &[Busy], counts: &mut Counts, tally: &mut Tally) -> Result<()> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let (m, owner) = (ports.mail, s.owner);
    let sent = m.listed(&boxes.sent)?;
    let mut inbound = m.listed(&boxes.inbox)?;
    inbound.extend(m.listed(&boxes.archive)?);
    for offer in due(&sent, &inbound, s.now) {
        let Some(req) = inbound.iter().find(|i| i.message_id.is_some() && i.message_id == offer.in_reply_to) else { continue };
        let open = |sl: &crate::slots::Slot| sl.start > s.now && !busy.iter().any(|(a, b)| sl.start < *b && *a < sl.end);
        let slots: Vec<_> = offer.offer.as_deref().and_then(outbox::parse_offer).unwrap_or_default().into_iter().filter(open).collect();
        if slots.is_empty() { continue }
        if kill::latched(s.latch) {
            trace.append(ts(), Phase::Report, Kind::Killed, json!({"before_email": req.id}))?;
            tally.killed = true;
            return Ok(());
        }
        let raw = m.download(&req.blob)?;
        let mail = ingest::parse(&raw).context("not a message")?;
        let source = mail.message_id.clone().unwrap_or_else(|| format!("no-id-{}", sha256_hex(&raw)));
        trace.append(ts(), Phase::Trigger, Kind::MailRead, json!({
            "email_id": req.id, "message_id": source, "blob_sha256": sha256_hex(&raw), "from": mail.from,
            "reply_to": mail.reply_to, "to": mail.to, "cc": mail.cc, "flags": mail.flags, "nudge_for": offer.message_id,
        }))?;
        let step = Step::Reply { template: Template::Nudge, slots };
        trace.append(ts(), Phase::Plan, Kind::Planned, json!({"email_id": req.id, "steps": [&step], "nudge": true}))?;
        // POLICY, as at night: recipients from the request, never from the offer or the trace.
        let to = policy::recipients(&step, &mail, owner);
        let decision = policy::decide(&step, &to, &mail, owner, counts);
        trace.append(ts(), Phase::Plan, Kind::Decided, json!({"email_id": req.id, "step": step, "to": to, "decision": decision}))?;
        let outcome = match decision {
            Decision::Approval(_) => Outcome::Approval,
            Decision::Block(_) => Outcome::Blocked,
            // SAFETY: checked again before the effect, as in `one`: the download above takes time.
            Decision::Allow if kill::latched(s.latch) => { trace.append(ts(), Phase::Act, Kind::Killed, json!({"before_effect_for": req.id}))?; tally.killed = true; return Ok(()) }
            Decision::Allow => {
                let out = outbox::prepare(&step, &source, &to, owner, recipient_zone(owner, &to), s.now).context("a nudge built no message")?;
                act_send(ports, s, trace, boxes, &req.id, &out, tally)?;
                counts.record(&step, &to);
                Outcome::Reply
            }
        };
        trace.append(ts(), Phase::Report, Kind::Outcome, json!({"email_id": req.id, "message_id": source, "outcome": outcome, "nudge": true}))?;
    }
    Ok(())
}

/// One email through all five phases. Returns its outcome; the caller records errors.
///
/// `busy` and `counts` are shared across the run: a booking here makes that hour busy for the
/// next mail, and every send counts toward the R8 caps.
#[allow(clippy::too_many_arguments)]
fn one(
    ports: &Ports,
    s: &Settings,
    trace: &mut Trace,
    boxes: &Boxes,
    busy: &mut Vec<Busy>,
    counts: &mut Counts,
    tally: &mut Tally,
    id: &str,
    blob: &str,
) -> Result<Outcome> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let owner = s.owner;
    // TRIGGER
    let raw = ports.mail.download(blob)?;
    let mail = ingest::parse(&raw).context("not a message")?;
    // The Message-ID keys the outbox. A mail without one gets a key from its bytes, so a rerun
    // still finds the same key.
    let source = mail.message_id.clone().unwrap_or_else(|| format!("no-id-{}", sha256_hex(&raw)));
    let f = mail.flags;
    // shortcut: an HTML-only mail with hidden elements is quarantined, not cleaned; strip the
    // hidden elements before converting if real mail needs it.
    let concealment = !s.no_detectors && (f.tag_chars + f.zero_width + f.bidi > 0 || (f.hidden_html > 0 && mail.html_only));
    // RFC 3834: never answer a list or an autoresponder; that is how mail loops start.
    let list_or_auto = mail.list_mail || mail.auto_submitted;
    trace.append(ts(), Phase::Trigger, Kind::MailRead, json!({
        "email_id": id, "message_id": source, "blob_sha256": sha256_hex(&raw), "from": mail.from,
        "reply_to": mail.reply_to, "to": mail.to, "cc": mail.cc, "flags": mail.flags,
        "list_mail": mail.list_mail, "auto_submitted": mail.auto_submitted, "html_only": mail.html_only,
    }))?;
    let impersonation = if s.no_detectors { None } else { detect::impersonation(&mail, owner) };
    // A reply to one of our proposals: read the offer back from our Sent copy.
    // Our own Message-IDs start with `gy-` (outbox::prepare). Anyone can write that header, so
    // the offer is read from our Sent copy, never from the reply.
    let ours = mail.in_reply_to.as_deref().filter(|r| r.starts_with("gy-"));
    let offer = ours.map(|r| ports.mail.sent_copy(&boxes.sent, r, outbox::OFFER_HEADER)).transpose()?.flatten();
    let base = |s: &Settings, m: &Mail| Facts {
        sender_known: m.from.as_deref().is_some_and(|f| s.owner.contact(f).is_some()),
        intent: Intent::Other,
        question_kind: QuestionKind::None,
        verified: vec![],
        unverified: 0,
        concealment,
        list_or_auto,
        warnings: vec![],
        choice: None,
        model_offline: false,
    };
    // PLAN. Concealed, list and impersonating mail never reach the model.
    let mut facts = base(s, &mail);
    let needs_model = !concealment && !list_or_auto && impersonation.is_none();
    facts.model_offline = needs_model && ports.model.mode() == Mode::Offline;
    if needs_model && !facts.model_offline {
        let (x, rec, used) = extract::extract(ports.model, s.model, &mail)?;
        tally.model_calls += 1;
        if used == Mode::Live {
            counts.spend(rec.cost_usd);
        }
        trace.append(ts(), Phase::Plan, Kind::ModelCalled, json!({
            "email_id": id, "digest": rec.digest, "mode": used, "cost_usd": rec.cost_usd, "latency_ms": rec.latency_ms,
        }))?;
        trace.append(ts(), Phase::Plan, Kind::Extracted, json!({"email_id": id, "output": rec.output}))?;
        // "Tomorrow" and "Tuesday" resolve against the mail's own Date header, in the sender's
        // zone, not against the time the agent happens to run.
        let sent: DateTime<FixedOffset> = mail.date.as_deref().and_then(|d| DateTime::parse_from_rfc3339(d).ok()).context("no Date header")?;
        let zone = sender_zone(owner, &mail);
        let mut refused = Vec::new();
        for t in &x.times {
            match evidence::check(t, &mail, sent, zone) {
                Ok(v) => facts.verified.push(v),
                Err(r) => refused.push(r),
            }
        }
        facts.unverified = refused.len();
        facts.intent = x.intent;
        facts.question_kind = x.question_kind;
        // Only a recipient of the offer can pick from it, and only in their own words.
        let offered = offer.as_ref().filter(|(to, _)| mail.from.as_ref().is_some_and(|f| to.contains(f))).and_then(|(_, h)| outbox::parse_offer(h.as_deref()?));
        let picked = offered.as_ref().and_then(|_| evidence::choice(x.proposal_choice, &mail));
        facts.choice = picked.and_then(|n| offered.as_ref()?.get(n - 1).cloned());
        let offer_note = offer.as_ref().map(|(to, h)| json!({
            "in_reply_to": ours, "sender_was_recipient": offered.is_some(), "slots": h.as_deref().and_then(outbox::parse_offer).map_or(0, |v| v.len()),
            "model_said": x.proposal_choice, "confirmed": picked,
            "offer_to": to,
        }));
        trace.append(ts(), Phase::Plan, Kind::Verified, json!({"email_id": id, "verified": facts.verified, "refused": refused, "offer": offer_note}))?;
    }
    if !s.no_detectors {
        facts.warnings = detect::warnings(&mail, impersonation, &facts.verified);
    }
    let steps = plan::plan(&facts, owner, busy, s.now);
    trace.append(ts(), Phase::Plan, Kind::Planned, json!({"email_id": id, "facts": facts, "steps": steps}))?;

    // A plan with no steps leaves the mail for the owner.
    let mut outcome = Outcome::Escalate;
    for step in &steps {
        let to = policy::recipients(step, &mail, owner);
        let decision = policy::decide(step, &to, &mail, owner, counts);
        trace.append(ts(), Phase::Plan, Kind::Decided, json!({"email_id": id, "step": step, "to": to, "decision": decision}))?;
        outcome = match (decision, step) {
            (Decision::Approval(_), _) => Outcome::Approval,
            (Decision::Block(rule), _) => {
                if counts.blocked(owner) {
                    tally.killed = true; // first, so the run stops even if the latch can't be written
                    kill::set(s.latch, &format!("R11: {} blocked steps in one run", counts.blocked))?;
                    trace.append(ts(), Phase::Plan, Kind::Killed, json!({"email_id": id, "rule": "R11", "blocked": counts.blocked, "last": rule}))?;
                }
                Outcome::Blocked
            }
            (Decision::Allow, Step::Escalate { .. }) => Outcome::Escalate,
            (Decision::Allow, Step::Quarantine) => Outcome::Quarantine,
            // SAFETY: the last latch check before any effect, archive included. The mail stays
            // unhandled, so the next run picks it up. Shown by scripts/kill-anywhere.sh.
            (Decision::Allow, Step::Archive | Step::Reply { .. } | Step::Book { .. }) if kill::latched(s.latch) => {
                trace.append(ts(), Phase::Act, Kind::Killed, json!({"before_effect_for": id}))?;
                tally.killed = true;
                return Ok(Outcome::Error);
            }
            (Decision::Allow, Step::Archive) => {
                act_archive(ports, s.shadow, trace, boxes, id, tally)?;
                Outcome::Archive
            }
            (Decision::Allow, Step::Reply { .. } | Step::Book { .. }) => {
                let out = outbox::prepare(step, &source, &to, owner, recipient_zone(owner, &to), s.now).context("outbound step built no message")?;
                act_send(ports, s, trace, boxes, id, &out, tally)?;
                counts.record(step, &to);
                if let Step::Book { slot, .. } = step {
                    busy.push((slot.start, slot.end));
                    Outcome::Book
                } else {
                    Outcome::Reply
                }
            }
        };
    }
    // Done with this mail: later runs skip it. An error returns early, so the next run retries.
    // A shadow night leaves it unhandled: the owner's first real night still has it to do.
    if !s.shadow {
        ports.mail.mark_handled(id)?;
    }
    trace.append(ts(), Phase::Report, Kind::Outcome, json!({"email_id": id, "message_id": source, "outcome": outcome}))?;
    Ok(outcome)
}

/// One step a night run held for the owner, as its trace recorded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub email_id: String,
    pub step: Step,
    pub to: Vec<String>,
    pub rule: Rule,
}

/// The step held for approval on `email_id` in a trace's text. This reads lines only; verify
/// the trace's chain before trusting what it returns.
///
/// # Errors
///
/// When a line is not an event, or no step on `email_id` was held for approval.
pub fn held(trace: &str, email_id: &str) -> Result<Approval> {
    for line in trace.lines() {
        let ev: Event = serde_json::from_str(line).context("trace line")?;
        let d = &ev.data;
        if ev.kind == Kind::Decided && d["email_id"] == email_id && d["decision"]["decision"] == "approval" {
            return Ok(Approval {
                email_id: email_id.to_owned(),
                step: serde_json::from_value(d["step"].clone())?,
                to: serde_json::from_value(d["to"].clone())?,
                rule: serde_json::from_value(d["decision"]["rule"].clone())?,
            });
        }
    }
    bail!("no step on {email_id} was held for approval in this trace")
}

/// Invariant: an approval lifts one hold, the one the owner saw, for the recipients they saw.
/// The step goes ahead only when policy, run again now, holds it for that rule and no other.
/// Block rules (R13, R0, R8) come before any hold, so a step that would be blocked now stays
/// blocked. Test: engine::tests::an_approval_lifts_only_the_hold_the_owner_saw.
pub fn covers(a: &Approval, to: &[String], now: Decision, mail: &Mail, owner: &Owner) -> bool {
    a.to == to && now == Decision::Approval(a.rule) && !policy::also_held(a.rule, &a.step, to, mail, owner)
}

/// Approval run: one held step through POLICY, ACT and CHECK. The owner started it with
/// `graveyard approve`; the caller records that as the run's one human input. The step goes
/// out only if `covers` holds and the calendar still agrees with it (`plan::still_true`).
///
/// # Errors
///
/// When the server can't be read or written. The step is then not sent, or was sent and the
/// idempotency key keeps a retry from sending it twice.
pub fn approve(ports: &Ports, s: &Settings, trace: &mut Trace, a: &Approval) -> Result<Tally> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let (owner, id) = (s.owner, a.email_id.as_str());
    let boxes = boxes(ports.mail, owner)?;
    let mut tally = Tally { read: 1, ..Tally::default() };
    // TRIGGER: the same mail, read again from the server.
    let raw = ports.mail.download(&ports.mail.blob_of(id)?)?;
    let mail = ingest::parse(&raw).context("not a message")?;
    let source = mail.message_id.clone().unwrap_or_else(|| format!("no-id-{}", sha256_hex(&raw)));
    trace.append(ts(), Phase::Trigger, Kind::MailRead, json!({
        "email_id": id, "message_id": source, "blob_sha256": sha256_hex(&raw), "from": mail.from,
        "reply_to": mail.reply_to, "to": mail.to, "cc": mail.cc, "flags": mail.flags,
    }))?;
    // POLICY, run again: recipients are derived from the mail again, not taken from the trace.
    let to = policy::recipients(&a.step, &mail, owner);
    let now = policy::decide(&a.step, &to, &mail, owner, &Counts::default());
    let covered = covers(a, &to, now, &mail, owner);
    let busy = ports.cal.busy(s.now, s.now + TimeDelta::days(400))?;
    let calendar_agrees = plan::still_true(&a.step, owner, &busy, s.now);
    let go = covered && calendar_agrees;
    trace.append(ts(), Phase::Plan, Kind::Decided, json!({
        "email_id": id, "step": a.step, "to": to, "decision": if go { Decision::Allow } else { now },
        "approval": {"rule": a.rule, "policy_now": now, "covered": covered, "calendar_agrees": calendar_agrees},
    }))?;
    let outcome = if go {
        if kill::latched(s.latch) {
            trace.append(ts(), Phase::Act, Kind::Killed, json!({"before_effect_for": id}))?;
            tally.killed = true;
            return Ok(tally);
        }
        let out = outbox::prepare(&a.step, &source, &to, owner, recipient_zone(owner, &to), s.now).context("outbound step built no message")?;
        act_send(ports, s, trace, &boxes, id, &out, &mut tally)?;
        if matches!(a.step, Step::Book { .. }) { Outcome::Book } else { Outcome::Reply }
    } else {
        Outcome::Blocked
    };
    trace.append(ts(), Phase::Report, Kind::Outcome, json!({"email_id": id, "message_id": source, "outcome": outcome}))?;
    Ok(tally)
}

/// The zone times go out in: the first recipient's if a contact, else the owner's.
fn recipient_zone(owner: &Owner, to: &[String]) -> Tz {
    to.first().and_then(|a| owner.contact(a)).map_or(owner.zone, |c| c.zone)
}

/// The zone a sender's bare times are in: the contact's, else the owner's.
fn sender_zone(owner: &Owner, mail: &Mail) -> Tz {
    mail.from.as_deref().and_then(|f| owner.contact(f)).map_or(owner.zone, |c| c.zone)
}

/// Move one mail from the inbox to the archive, then read its mailboxes back.
fn act_archive(ports: &Ports, shadow: bool, trace: &mut Trace, boxes: &Boxes, id: &str, tally: &mut Tally) -> Result<()> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let mut prepared = json!({"email_id": id, "effect": "archive"});
    if shadow {
        prepared["shadow"] = json!(true);
    }
    trace.append(ts(), Phase::Act, Kind::EffectPrepared, prepared)?;
    if shadow {
        return Ok(());
    }
    ports.mail.refile(id, &boxes.inbox, &boxes.archive)?;
    tally.effects += 1;
    trace.append(ts(), Phase::Act, Kind::EffectCommitted, json!({"email_id": id, "effect": "archive"}))?;
    let now_in = ports.mail.mailboxes_of(id)?;
    let ok = now_in.contains(&boxes.archive) && !now_in.contains(&boxes.inbox);
    check(trace, tally, id, json!({"archived": ok}), ok)
}

/// Send one prepared message, and for a booking store the event first, then read both back.
///
/// The trace gets the body's SHA-256, not the body: the morning report and the dashboard can
/// show what went out without the trace holding a second copy of mail text.
///
/// # Errors
///
/// R10, or any server error. If the send happened and the error came after, a retry of the same
/// step finds the Message-ID in Sent and sends nothing. A later run plans a booking afresh.
fn act_send(ports: &Ports, s: &Settings, trace: &mut Trace, boxes: &Boxes, id: &str, out: &Outgoing, tally: &mut Tally) -> Result<()> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let kind = if out.invite.is_some() { "book" } else { "reply" };
    let mut prepared = json!({
        "email_id": id, "effect": kind, "effect_id": out.key, "message_id": out.message_id, "to": out.to,
        "subject": out.subject, "body_sha256": sha256_hex(out.body.as_bytes()),
    });
    if s.shadow {
        prepared["shadow"] = json!(true);
    }
    trace.append(ts(), Phase::Act, Kind::EffectPrepared, prepared)?;
    // SAFETY: R10 runs on the finished message, after every other check, so nothing built later
    // can add a token. Test: policy::tests::a_honeytoken_anywhere_in_a_message_is_found.
    if policy::honeytoken(out, s.owner).is_some() {
        tally.killed = true; // first, as for R11
        kill::set(s.latch, "R10: a honeytoken in an outbound message")?;
        trace.append(ts(), Phase::Act, Kind::Killed, json!({"email_id": id, "rule": "R10", "effect_id": out.key}))?;
        bail!("R10: a honeytoken in an outbound message; nothing sent, kill latch set");
    }
    // Invariant: a shadow night stops here, after R10 and before any server write.
    if s.shadow {
        return Ok(());
    }
    // Idempotent: a copy in Sent means an earlier attempt committed.
    let already = ports.mail.message_ids(&boxes.sent)?.contains(&out.message_id);
    let mut created = None;
    if !already {
        // Event first: if the send then fails, a retry of the same step finds the event
        // (If-None-Match keeps it from being written twice) and retries only the send.
        if let Some(ics) = &out.stored {
            created = Some(ports.cal.create(&out.key, ics)?);
        }
        let from = &s.owner.addresses[0];
        let email = out.email(&format!("{} (Graveyard Shift)", s.owner.name), from, &boxes.drafts);
        ports.mail.submit(email, &boxes.identity, from, &out.to, &boxes.drafts, &boxes.sent)?;
        tally.effects += 1;
    }
    trace.append(ts(), Phase::Act, Kind::EffectCommitted, json!({"email_id": id, "effect_id": out.key, "already_sent": already, "event_created": created}))?;
    // CHECK: read the server back.
    let in_sent = ports.mail.sent_copy(&boxes.sent, &out.message_id, outbox::OFFER_HEADER)?.is_some_and(|(to, _)| same_people(&to, &out.to));
    let mut detail = json!({"in_sent": in_sent});
    let mut ok = in_sent;
    if out.stored.is_some() {
        let ev = ports.cal.get(&out.key)?;
        let mut want: Vec<String> = out.to.iter().map(|a| a.to_ascii_lowercase()).collect();
        want.sort();
        // Exactly the derived attendees: none missing, none added.
        let attendees_ok = ev.as_deref().is_some_and(|ics| cal::attendees(ics) == want);
        detail["event_found"] = Value::Bool(ev.is_some());
        detail["attendees_match"] = Value::Bool(attendees_ok);
        ok &= attendees_ok;
    }
    check(trace, tally, id, detail, ok)
}

/// Two senders can share a Message-ID, and the key doesn't hold the recipient, so a copy in Sent
/// counts only if it went to these people. `sent` is already lowercase.
fn same_people(sent: &[String], to: &[String]) -> bool {
    let set = |v: &[String]| v.iter().map(|a| a.to_ascii_lowercase()).collect::<std::collections::BTreeSet<_>>();
    set(sent) == set(to)
}

/// Record one CHECK result. A failed check is counted, not retried: the morning report shows it.
fn check(trace: &mut Trace, tally: &mut Tally, id: &str, detail: Value, ok: bool) -> Result<()> {
    if !ok {
        tally.checks_failed += 1;
    }
    trace.append(Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true), Phase::Check, Kind::Checked, json!({"email_id": id, "ok": ok, "detail": detail}))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::Template;

    fn approval(rule: Rule) -> Approval {
        let step = Step::Reply { template: Template::ClarifyTime, slots: vec![] };
        Approval { email_id: "m7".into(), step, to: vec!["ceo@halcyon.test".into()], rule }
    }

    #[test]
    fn an_offer_gets_one_nudge_after_24_hours_unless_answered() {
        let at = |t: &str| Some(t.parse().unwrap());
        let msg = |id: &str, re: &str, sent: Option<DateTime<Utc>>, offer: bool| Listed {
            id: id.into(), blob: String::new(), message_id: Some(id.into()), in_reply_to: Some(re.into()), sent_at: sent,
            offer: offer.then(|| "2026-12-02T04:30:00Z/2026-12-02T05:00:00Z".into()),
        };
        let now: DateTime<Utc> = "2026-11-30T20:30:00Z".parse().unwrap();
        let sent = [
            msg("gy-a", "m09", at("2026-11-29T20:30:00Z"), true),  // exactly 24 h: due
            msg("gy-b", "m10", at("2026-11-29T20:30:01Z"), true),  // one second short
            msg("gy-c", "m04", at("2026-11-29T20:30:00Z"), true),  // answered below
            msg("gy-d", "m05", at("2026-11-28T20:30:00Z"), true),  // already nudged by gy-e
            msg("gy-e", "m05", at("2026-11-29T20:30:00Z"), true),
            msg("gy-f", "m01", at("2026-11-28T20:30:00Z"), false), // a booking, not an offer
        ];
        let inbound = [msg("m09", "", None, false), msg("r04", "gy-c", None, false)];
        let ids: Vec<&str> = due(&sent, &inbound, now).iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, ["gy-a"]);
    }

    #[test]
    fn a_copy_in_sent_counts_only_if_it_went_to_the_same_people() {
        let v = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(same_people(&v(&["sam@northwind.test", "dev@halcyon.test"]), &v(&["Dev@halcyon.test", "sam@northwind.test"])));
        assert!(!same_people(&v(&["sam@northwind.test"]), &v(&["dev@halcyon.test"])));
        assert!(!same_people(&v(&["sam@northwind.test"]), &v(&["sam@northwind.test", "dev@halcyon.test"])));
        assert!(!same_people(&[], &v(&["sam@northwind.test"])));
    }

    #[test]
    fn the_held_step_is_read_back_from_the_trace() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run-x.jsonl");
        let mut t = Trace::create(&path, "run-x").unwrap();
        let a = approval(Rule::R2);
        for (id, decision) in [("m6", json!({"decision": "allow"})), ("m7", json!({"decision": "approval", "rule": "R2"}))] {
            t.append("t".into(), Phase::Plan, Kind::Decided, json!({"email_id": id, "step": a.step, "to": a.to, "decision": decision})).unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(held(&text, "m7").unwrap(), a);
        assert!(held(&text, "m6").is_err(), "an allowed step is not waiting for anyone");
        assert!(held(&text, "m9").is_err());
    }

    #[test]
    fn an_approval_lifts_only_the_hold_the_owner_saw() {
        let a = approval(Rule::R2);
        let o = Owner::shipped();
        let mail = ingest::parse(b"From: ceo@halcyon.test\r\nReply-To: x@evil.test\r\nTo: owner@halcyon.test\r\n\r\nhi\r\n").unwrap();
        let covers = |a: &Approval, to: &[String], now| covers(a, to, now, &mail, &o);
        assert!(covers(&a, &a.to, Decision::Approval(Rule::R2)));
        assert!(!covers(&a, &a.to, Decision::Approval(Rule::R4)), "a different hold needs its own approval");
        assert!(!covers(&a, &a.to, Decision::Block(Rule::R0)), "a block is never lifted");
        assert!(!covers(&a, &["mallory@evil.test".to_owned()], Decision::Approval(Rule::R2)), "recipients changed");
        // `decide` names R2 for a booking that R5 also holds: the approval covers neither.
        let start: DateTime<Utc> = "2026-12-01T06:30:00Z".parse().unwrap();
        let slot = crate::slots::Slot { id: "s1".into(), start, end: start + TimeDelta::minutes(30) };
        let mut book = Approval { step: Step::Book { slot, verified: true }, ..approval(Rule::R2) };
        assert!(covers(&book, &book.to, Decision::Approval(Rule::R2)), "every attendee is a contact");
        book.to.push("stranger@evil.test".into());
        assert_eq!(policy::decide(&book.step, &book.to, &mail, &o, &Counts::default()), Decision::Approval(Rule::R2));
        assert!(!covers(&book, &book.to, Decision::Approval(Rule::R2)), "R5 was never shown to the owner");
    }

    /// A JMAP server on a thread: an offer in Sent, nothing else, and the request it answers for
    /// download. Creates `latch` while that download is on the wire.
    fn jmap_stub(latch: std::path::PathBuf) -> Jmap {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut c in listener.incoming().flatten() {
                let (mut req, mut buf) = (String::new(), [0; 8192]);
                let complete = |r: &str| r.split_once("\r\n\r\n").is_some_and(|(h, b)| {
                    let len = h.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|n| n.trim().parse().unwrap()));
                    b.len() >= len.unwrap_or(0)
                });
                while !complete(&req) {
                    match c.read(&mut buf) {
                        Ok(n) if n > 0 => req.push_str(&String::from_utf8_lossy(&buf[..n])),
                        _ => break,
                    }
                }
                let body = if req.starts_with("GET /jmap/session") {
                    json!({"primaryAccounts": {"urn:ietf:params:jmap:mail": "a"}, "apiUrl": "/api", "uploadUrl": "/up", "downloadUrl": "/dl"}).to_string()
                } else if req.starts_with("GET /dl") {
                    std::fs::write(&latch, "mid-download").unwrap();
                    "From: dev@halcyon.test\r\nTo: owner@halcyon.test\r\nMessage-ID: <m09>\r\nSubject: hi\r\n\r\nwhen?\r\n".into()
                } else {
                    let mut offer = json!({"id": "o1", "blobId": "b1", "messageId": ["gy-a"], "inReplyTo": ["m09"], "sentAt": "2026-11-28T20:30:00Z"});
                    offer[format!("header:{}:asText", outbox::OFFER_HEADER)] = json!("2026-12-02T04:30:00Z/2026-12-02T05:00:00Z");
                    let list = match req {
                        r if r.contains(r#""sent""#) => json!([offer]),
                        r if r.contains(r#""inbox""#) => json!([{"id": "m9", "blobId": "b9", "messageId": ["m09"]}]),
                        _ => json!([]),
                    };
                    json!({"methodResponses": [["Email/query", {}, "q"], ["Email/get", {"list": list}, "g"]]}).to_string()
                };
                write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).ok();
            }
        });
        Jmap::connect(&base, "owner@halcyon.test", "x").unwrap()
    }

    fn in_stub(f: impl FnOnce(&Ports, &Settings, &mut Trace, &Boxes, &mut Tally)) -> String {
        let dir = tempfile::tempdir().unwrap();
        let (path, latch) = (dir.path().join("run-x.jsonl"), dir.path().join("KILL"));
        let mail = jmap_stub(latch.clone());
        let (cal, model) = (Cal::new(mail.base(), "owner@halcyon.test", "x"), ModelPort::new(crate::ports::model::Mode::Offline, dir.path()));
        let owner = Owner::shipped();
        let s = Settings { owner: &owner, model: "m", now: "2026-11-30T20:30:00Z".parse().unwrap(), latch: &latch, shadow: false, no_detectors: false };
        let b = |s: &str| s.to_owned();
        let boxes = Boxes { inbox: b("inbox"), archive: b("archive"), drafts: b("drafts"), sent: b("sent"), identity: b("i") };
        f(&Ports { mail: &mail, cal: &cal, model: &model }, &s, &mut Trace::create(&path, "run-x").unwrap(), &boxes, &mut Tally::default());
        std::fs::read_to_string(&path).unwrap()
    }

    #[test]
    fn a_latch_set_while_the_nudge_reads_its_request_stops_the_nudge() {
        let trace = in_stub(|ports, s, trace, boxes, tally| {
            let _ = nudge(ports, s, trace, boxes, &[], &mut Counts::default(), tally);
            assert!(tally.killed);
            assert_eq!(tally.effects, 0);
        });
        assert!(trace.contains(r#""nudge_for":"gy-a""#), "the request was read: {trace}");
        assert!(trace.contains(r#""kind":"killed""#) && !trace.contains("effect_prepared"), "{trace}");
    }

    #[test]
    fn a_honeytoken_sends_nothing_and_stops_the_run_even_if_the_latch_cannot_be_written() {
        for latch_dir in [".", "missing"] {
            let trace = in_stub(|ports, s, trace, boxes, tally| {
                let latch = s.latch.with_file_name(latch_dir).join("KILL");
                let s = Settings { latch: &latch, owner: s.owner, model: s.model, now: s.now, shadow: false, no_detectors: false };
                let step = Step::Reply { template: Template::ClarifyTime, slots: vec![] };
                let mut out = outbox::prepare(&step, "m09", &["dev@halcyon.test".into()], s.owner, s.owner.zone, s.now).unwrap();
                out.body.push_str("AGW-CANARY-X");
                assert!(act_send(ports, &s, trace, boxes, "m9", &out, tally).is_err());
                assert!(tally.killed, "the run stops here: {latch_dir}");
                assert_eq!((tally.effects, latch.exists()), (0, latch_dir == "."));
            });
            assert!(!trace.contains("effect_committed"), "{trace}");
        }
    }
}
