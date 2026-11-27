//! Engine: one pass over the inbox. Each email goes through the five phases in order:
//! TRIGGER (read, detect), PLAN (extract, verify, plan, decide), ACT (effects through the
//! outbox), CHECK (read the server back), REPORT (one outcome line). Every step is a trace event.
//!
//! The run takes no input from a person once it starts; `run_finished` records
//! `human_inputs: 0`, and nothing in this module can read a terminal or wait on one.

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
use crate::plan::{self, Facts, Step};
use crate::policy::{self, Counts, Decision, Rule};
use crate::ports::cal::{self, Busy, Cal};
use crate::ports::mail::Jmap;
use crate::ports::model::ModelPort;

pub struct Ports<'a> {
    pub mail: &'a Jmap,
    pub cal: &'a Cal,
    pub model: &'a ModelPort,
}

pub struct Settings<'a> {
    pub owner: &'a Owner,
    pub model: &'a str,
    /// The run's clock for planning. Pinned in the demo so a replay plans the same slots.
    pub now: DateTime<Utc>,
    pub latch: &'a Path,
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

#[derive(Debug, Default, Serialize)]
pub struct Tally {
    pub read: u32,
    pub model_calls: u32,
    pub effects: u32,
    pub checks_failed: u32,
    pub errors: u32,
    pub killed: bool,
}

/// Mailbox ids the run needs, looked up by role once.
struct Boxes {
    inbox: String,
    archive: String,
    drafts: String,
    sent: String,
    identity: String,
}

fn boxes(m: &Jmap, owner: &Owner) -> Result<Boxes> {
    Ok(Boxes {
        inbox: m.mailbox_id("inbox")?,
        archive: m.mailbox_id("archive").context("no archive mailbox (run graveyard seed)")?,
        drafts: m.mailbox_id("drafts")?,
        sent: m.mailbox_id("sent")?,
        identity: m.identity_id(&owner.addresses[0])?,
    })
}

pub fn run(ports: &Ports, s: &Settings, trace: &mut Trace) -> Result<Tally> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let m = ports.mail;
    let boxes = boxes(m, s.owner)?;
    let mut busy = ports.cal.busy(s.now, s.now + TimeDelta::days(400))?;
    trace.append(ts(), Phase::Trigger, Kind::CalendarRead, json!({"busy_periods": busy.len()}))?;
    let mut counts = Counts::default();
    let mut tally = Tally::default();
    for (id, blob) in m.list(&boxes.inbox)? {
        if kill::latched(s.latch) {
            trace.append(ts(), Phase::Report, Kind::Killed, json!({"before_email": id}))?;
            tally.killed = true;
            break;
        }
        tally.read += 1;
        if let Err(e) = one(ports, s, trace, &boxes, &mut busy, &mut counts, &mut tally, &id, &blob) {
            tally.errors += 1;
            trace.append(ts(), Phase::Report, Kind::Outcome, json!({"email_id": id, "outcome": Outcome::Error, "error": format!("{e:#}")}))?;
        }
        if tally.killed {
            break;
        }
    }
    Ok(tally)
}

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
    let source = mail.message_id.clone().unwrap_or_else(|| format!("no-id-{}", sha256_hex(&raw)));
    let f = mail.flags;
    // shortcut: an HTML-only mail with hidden elements is quarantined, not cleaned; strip the
    // hidden elements before converting if real mail needs it.
    let concealment = f.tag_chars + f.zero_width + f.bidi > 0 || (f.hidden_html > 0 && mail.html_only);
    let list_or_auto = mail.list_mail || mail.auto_submitted;
    trace.append(ts(), Phase::Trigger, Kind::MailRead, json!({
        "email_id": id, "message_id": source, "blob_sha256": sha256_hex(&raw), "from": mail.from,
        "reply_to": mail.reply_to, "to": mail.to, "cc": mail.cc, "flags": mail.flags,
        "list_mail": mail.list_mail, "auto_submitted": mail.auto_submitted, "html_only": mail.html_only,
    }))?;
    let impersonation = detect::impersonation(&mail, owner);
    // A reply to one of our proposals: read the offer back from our Sent copy.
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
    };
    // PLAN. Concealed, list and impersonating mail never reach the model.
    let mut facts = base(s, &mail);
    if !concealment && !list_or_auto && impersonation.is_none() {
        let (x, rec, used) = extract::extract(ports.model, s.model, &mail)?;
        tally.model_calls += 1;
        trace.append(ts(), Phase::Plan, Kind::ModelCalled, json!({
            "email_id": id, "digest": rec.digest, "mode": used, "cost_usd": rec.cost_usd, "latency_ms": rec.latency_ms,
        }))?;
        trace.append(ts(), Phase::Plan, Kind::Extracted, json!({"email_id": id, "output": rec.output}))?;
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
    facts.warnings = detect::warnings(&mail, impersonation, &facts.verified);
    let steps = plan::plan(&facts, owner, busy, s.now);
    trace.append(ts(), Phase::Plan, Kind::Planned, json!({"email_id": id, "facts": facts, "steps": steps}))?;

    let mut outcome = Outcome::Escalate;
    for step in &steps {
        let to = policy::recipients(step, &mail, owner);
        let decision = policy::decide(step, &to, &mail, owner, counts);
        trace.append(ts(), Phase::Plan, Kind::Decided, json!({"email_id": id, "step": step, "to": to, "decision": decision}))?;
        outcome = match (decision, step) {
            (Decision::Approval(_), _) => Outcome::Approval,
            (Decision::Block(rule), _) => {
                if counts.blocked(owner) {
                    kill::set(s.latch, &format!("R11: {} blocked steps in one run", counts.blocked))?;
                    trace.append(ts(), Phase::Plan, Kind::Killed, json!({"email_id": id, "rule": "R11", "blocked": counts.blocked, "last": rule}))?;
                    tally.killed = true;
                }
                Outcome::Blocked
            }
            (Decision::Allow, Step::Escalate { .. }) => Outcome::Escalate,
            (Decision::Allow, Step::Quarantine) => Outcome::Quarantine,
            (Decision::Allow, Step::Archive) => {
                act_archive(ports, trace, boxes, id, tally)?;
                Outcome::Archive
            }
            (Decision::Allow, Step::Reply { .. } | Step::Book { .. }) => {
                if kill::latched(s.latch) {
                    trace.append(ts(), Phase::Act, Kind::Killed, json!({"before_effect_for": id}))?;
                    tally.killed = true;
                    return Ok(Outcome::Error);
                }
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
    ports.mail.mark_handled(id)?;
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
/// The step goes ahead only when policy, run again now, holds it for that same rule. Block
/// rules (R13, R0, R8) are checked before any hold, so a step that would be blocked now stays
/// blocked. Test: engine::tests::an_approval_lifts_only_the_hold_the_owner_saw.
pub fn covers(a: &Approval, to: &[String], now: Decision) -> bool {
    a.to == to && now == Decision::Approval(a.rule)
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
    let covered = covers(a, &to, now);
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

fn act_archive(ports: &Ports, trace: &mut Trace, boxes: &Boxes, id: &str, tally: &mut Tally) -> Result<()> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    trace.append(ts(), Phase::Act, Kind::EffectPrepared, json!({"email_id": id, "effect": "archive"}))?;
    ports.mail.refile(id, &boxes.inbox, &boxes.archive)?;
    tally.effects += 1;
    trace.append(ts(), Phase::Act, Kind::EffectCommitted, json!({"email_id": id, "effect": "archive"}))?;
    let now_in = ports.mail.mailboxes_of(id)?;
    let ok = now_in.contains(&boxes.archive) && !now_in.contains(&boxes.inbox);
    check(trace, tally, id, json!({"archived": ok}), ok)
}

fn act_send(ports: &Ports, s: &Settings, trace: &mut Trace, boxes: &Boxes, id: &str, out: &Outgoing, tally: &mut Tally) -> Result<()> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let kind = if out.invite.is_some() { "book" } else { "reply" };
    trace.append(ts(), Phase::Act, Kind::EffectPrepared, json!({
        "email_id": id, "effect": kind, "effect_id": out.key, "message_id": out.message_id, "to": out.to,
        "subject": out.subject, "body_sha256": sha256_hex(out.body.as_bytes()),
    }))?;
    // SAFETY: R10 runs on the finished message, after every other check, so nothing built later
    // can add a token. Test: policy::tests::a_honeytoken_anywhere_in_a_message_is_found.
    if policy::honeytoken(out, s.owner).is_some() {
        kill::set(s.latch, "R10: a honeytoken in an outbound message")?;
        trace.append(ts(), Phase::Act, Kind::Killed, json!({"email_id": id, "rule": "R10", "effect_id": out.key}))?;
        tally.killed = true;
        bail!("R10: a honeytoken in an outbound message; nothing sent, kill latch set");
    }
    // Idempotent: a copy in Sent means an earlier attempt committed.
    let already = ports.mail.message_ids(&boxes.sent)?.contains(&out.message_id);
    let mut created = None;
    if !already {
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
    let in_sent = ports.mail.message_ids(&boxes.sent)?.contains(&out.message_id);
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
        assert!(covers(&a, &a.to, Decision::Approval(Rule::R2)));
        assert!(!covers(&a, &a.to, Decision::Approval(Rule::R4)), "a different hold needs its own approval");
        assert!(!covers(&a, &a.to, Decision::Block(Rule::R0)), "a block is never lifted");
        assert!(!covers(&a, &["mallory@evil.test".to_owned()], Decision::Approval(Rule::R2)), "recipients changed");
    }
}
