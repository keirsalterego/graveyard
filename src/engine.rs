//! Engine: one pass over the inbox. Each email goes through the five phases in order:
//! TRIGGER (read, detect), PLAN (extract, verify, plan, decide), ACT (effects through the
//! outbox), CHECK (read the server back), REPORT (one outcome line). Every step is a trace event.
//!
//! The run takes no input from a person once it starts; `run_finished` records
//! `human_inputs: 0`, and nothing in this module can read a terminal or wait on one.

use std::path::Path;

use anyhow::{Context, Result};
use chrono::{DateTime, FixedOffset, SecondsFormat, TimeDelta, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::Owner;
use crate::detect;
use crate::event::{Kind, Phase, sha256_hex};
use crate::evidence;
use crate::extract::{self, Intent, QuestionKind};
use crate::ingest::{self, Mail};
use crate::kill;
use crate::log::Trace;
use crate::outbox::{self, Outgoing};
use crate::plan::{self, Facts, Step};
use crate::policy::{self, Counts, Decision};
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

pub fn run(ports: &Ports, s: &Settings, trace: &mut Trace) -> Result<Tally> {
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let m = ports.mail;
    let sender = &s.owner.addresses[0];
    let boxes = Boxes {
        inbox: m.mailbox_id("inbox")?,
        archive: m.mailbox_id("archive").context("no archive mailbox (run graveyard seed)")?,
        drafts: m.mailbox_id("drafts")?,
        sent: m.mailbox_id("sent")?,
        identity: m.identity_id(sender)?,
    };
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
            (Decision::Block(_), _) => Outcome::Blocked,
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
                let zone = to.first().and_then(|a| owner.contact(a)).map_or(owner.zone, |c| c.zone);
                let out = outbox::prepare(step, &source, &to, owner, zone, s.now).context("outbound step built no message")?;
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
