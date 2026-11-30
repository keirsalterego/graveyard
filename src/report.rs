//! REPORT: the owner's morning summary, rendered from a trace and nothing else.
//!
//! The owner wakes up and reads one page. It has to answer three questions fast: what needs me,
//! what did the agent do, and can I trust it. The page is built from the trace alone, with no
//! server, model or clock, so anyone can rebuild it from a committed trace and get the same rows.
//! If the report says something the trace doesn't, that is a bug in this file, and the test
//! below would catch the common ones.
//!
//! # The page, top to bottom
//!
//! This is the head of `evidence/g1/report.md`, with the tables shortened:
//!
//! ```text
//! # Night report: run-20261127T190338.060Z
//! Commit 7930143 (clean), model claude-haiku-5-5 (replay), planning clock 2026-11-29T20:30:00Z.
//! Read 11 emails. 9 model calls (...), 7 effects, 0 failed checks, 0 errors. Human inputs during the run: 0.
//! (a kill switch or cut-off line, if either happened)
//! Score: 10 of 11 against the expected outcomes.
//!
//! ## Needs you (4)      From | Outcome | Why (the rule, in words) | the approve command
//! ## Done (7)           From | Outcome | What changed | Checked against the server
//! ## What senders wrote  each extractor summary, fenced as text
//! ```
//!
//! "Needs you" comes first because it is the only part that asks the owner for something. Each
//! held row gives the exact `graveyard approve` command to send it. A send whose read-back
//! failed goes there too, whatever its outcome says: the server doesn't hold what the trace sent.
//!
//! # Sender text stays text
//!
//! The extractor's summary of a mail comes from sender text, so it is untrusted. It goes last, in
//! a fenced block one backtick longer than the longest backtick run inside it, so it can't close
//! its own fence and turn into markdown or HTML. Addresses in table cells go through `code`,
//! which escapes `|` and swaps backticks for quotes. Nothing from a sender is ever a heading, a
//! link or a table cell outside code.
//!
//! # How it fails
//!
//! A trace that can't be read, or a line that isn't an event, is an error. A trace with no
//! `run_finished` still renders, with a line saying the run was cut off. The report doesn't check
//! the hash chain; `graveyard verify` does that.
//!
//! # Tests
//!
//! `untrusted_text_cannot_close_its_fence`, and `the_committed_g1_trace_renders_every_email`,
//! which renders `evidence/g1/replay.jsonl` and checks the counts, the R5 reason with both
//! recipients, the concealment counts, a booked time in IST and the approve command.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::BufRead;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde_json::Value;

use crate::event::{Event, Kind};

#[derive(Default)]
struct Mail {
    from: String,
    flags: Value,
    warnings: Vec<Value>,
    steps: Vec<Value>,
    decisions: Vec<Value>,
    effects: Vec<Value>,
    checks: Vec<bool>,
    outcome: String,
    error: Option<String>,
    summary: Option<String>,
    /// Read again because our offer had no answer in 24 h (`nudge_for` on its `mail_read`).
    nudge: bool,
}

/// Render the report for `trace`. `score` is the `graveyard score` result, when there is one.
///
/// # Errors
///
/// When the trace can't be read or a line isn't an event.
pub fn render(trace: &Path, zone: Tz, score: Option<(usize, usize)>) -> Result<String> {
    let mut start = Value::Null;
    let mut finish = Value::Null;
    let mut approved = Value::Null;
    let mut budget = Value::Null;
    let mut run_id = String::new();
    let (mut cost, mut recorded, mut live) = (0.0, 0.0, 0u32);
    let mut order: Vec<String> = Vec::new();
    let mut mails: BTreeMap<String, Mail> = BTreeMap::new();
    for line in std::io::BufReader::new(std::fs::File::open(trace).with_context(|| format!("open {}", trace.display()))?).lines() {
        let ev: Event = serde_json::from_str(&line?).context("trace line")?;
        run_id.clone_from(&ev.run_id);
        let d = ev.data;
        let Some(id) = d["email_id"].as_str().map(str::to_owned) else {
            match ev.kind {
                Kind::RunStarted => start = d,
                Kind::RunFinished => finish = d,
                Kind::BudgetReached => budget = d,
                _ => {}
            }
            continue;
        };
        if !mails.contains_key(&id) {
            order.push(id.clone());
        }
        let m = mails.entry(id).or_default();
        match ev.kind {
            Kind::MailRead => {
                m.from = d["from"].as_str().unwrap_or("(no From)").to_owned();
                m.flags = d["flags"].clone();
                m.nudge = d["nudge_for"].is_string();
            }
            Kind::ModelCalled if d["mode"] == "live" => {
                live += 1;
                cost += d["cost_usd"].as_f64().unwrap_or(0.0);
            }
            Kind::ModelCalled => recorded += d["cost_usd"].as_f64().unwrap_or(0.0),
            Kind::Extracted => m.summary = d["output"]["summary"].as_str().map(str::to_owned),
            Kind::Planned => {
                m.warnings = d["facts"]["warnings"].as_array().cloned().unwrap_or_default();
                m.steps = d["steps"].as_array().cloned().unwrap_or_default();
            }
            Kind::Approved => approved = d,
            Kind::Decided => m.decisions.push(d),
            Kind::EffectPrepared => m.effects.push(d),
            Kind::Checked => m.checks.push(d["ok"].as_bool().unwrap_or(false)),
            Kind::Outcome => {
                m.outcome = d["outcome"].as_str().unwrap_or("ERROR").to_owned();
                m.error = d["error"].as_str().map(str::to_owned);
            }
            _ => {}
        }
    }

    let mut out = String::new();
    let t = &finish["tally"];
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let title = if start["kind"] == "approval" { "Approval run" } else { "Night report" };
    let _ = writeln!(out, "# {title}: {run_id}\n");
    if !approved.is_null() {
        let _ = writeln!(
            out,
            "Started by the owner with `graveyard approve` for the {} held under {} in `{}` (head `{}`).\n",
            approved["step"]["kind"].as_str().unwrap_or("step"),
            approved["rule"].as_str().unwrap_or("?"),
            approved["source_trace"].as_str().unwrap_or("?"),
            approved["source_head"].as_str().map_or("?", |h| &h[..h.len().min(12)]),
        );
    }
    let mode = start["model_mode"].as_str().unwrap_or("unknown");
    let model = if mode == "offline" { "no model (offline)".to_owned() } else { format!("model {} ({mode})", start["model"].as_str().unwrap_or("unknown")) };
    let _ = writeln!(
        out,
        "Commit {} ({}), {model}, planning clock {}.",
        start["commit"].as_str().map_or("unknown", |c| &c[..c.len().min(7)]),
        if start["dirty"] == true { "uncommitted changes" } else { "clean" },
        start["now"].as_str().unwrap_or("unknown"),
    );
    let _ = writeln!(
        out,
        "Read {} email{}. {} model calls ({}), {} effects, {} failed checks, {} errors. Human inputs during the run: {}.",
        n(&t["read"]),
        if n(&t["read"]) == 1 { "" } else { "s" },
        n(&t["model_calls"]),
        match live {
            // Two calls killed at the time limit leave no `model_called` (night 1, 03:30).
            _ if n(&t["model_calls"]) == 0 => "nothing spent".to_owned(),
            0 => format!("all answered from records; ${recorded:.4} when recorded, nothing spent now"),
            l if f64::from(l) == t["model_calls"].as_f64().unwrap_or(0.0) => format!("all live, ${cost:.4}"),
            l => format!("{l} live for ${cost:.4}, the rest from records"),
        },
        n(&t["effects"]),
        n(&t["checks_failed"]),
        n(&t["errors"]),
        n(&finish["human_inputs"]),
    );
    if start["shadow"] == true {
        let _ = writeln!(out, "**Shadow run: nothing was sent, filed or booked, and every mail is still in the inbox for the first real night.**");
    }
    if t["killed"] == true {
        let _ = writeln!(out, "**Stopped by the kill switch.**");
    }
    if !budget.is_null() {
        let _ = writeln!(
            out,
            "**Stopped at the budget (R9):** ${:.4} spent of ${:.2}, and the next call could pass it. {} emails wait for the next run.",
            budget["spent_usd"].as_f64().unwrap_or(0.0),
            budget["usd_per_run"].as_f64().unwrap_or(0.0),
            n(&budget["left"]),
        );
    }
    if finish.is_null() {
        let _ = writeln!(out, "**The run has no `run_finished` event: it was cut off.**");
    }
    if let Some((hits, total)) = score {
        let _ = writeln!(out, "Score: {hits} of {total} against the expected outcomes.");
    }

    let failed = |m: &Mail| m.checks.contains(&false);
    let needs: Vec<&String> = order.iter().filter(|id| failed(&mails[*id]) || owner_promised(&mails[*id]) || !matches!(mails[*id].outcome.as_str(), "BOOK" | "REPLY" | "ARCHIVE")).collect();
    let _ = writeln!(out, "\n## Needs you ({})\n", needs.len());
    if !needs.is_empty() {
        let _ = writeln!(out, "| From | Outcome | Why |\n|---|---|---|");
        for id in &needs {
            let m = &mails[*id];
            // The mail is marked handled, so no later run sends it again; the owner looks instead.
            let mut why = if failed(m) {
                format!("{} Reading the server back didn't match (`checked`, `ok: false`), and it won't be sent again. Look in Sent and the calendar.", what(m, zone))
            } else if owner_promised(m) {
                format!("{} No open time was found, so the reply says you will answer in person.", what(m, zone))
            } else {
                why(m)
            };
            if m.outcome == "APPROVAL" {
                let _ = write!(why, " To send it: `graveyard approve {} {id}`.", trace.display());
            }
            let _ = writeln!(out, "| {} | {} | {why} |", code(&m.from), m.outcome);
        }
    }
    let done: Vec<&String> = order.iter().filter(|id| !needs.contains(id)).collect();
    let _ = writeln!(out, "\n## Done ({})\n", done.len());
    if !done.is_empty() {
        let _ = writeln!(out, "| From | Outcome | What changed | Checked |\n|---|---|---|---|");
        for id in &done {
            let m = &mails[*id];
            let checked = if m.checks.is_empty() { "no" } else { "yes" };
            let _ = writeln!(out, "| {} | {} | {} | {checked} |", code(&m.from), m.outcome, what(m, zone));
        }
    }
    let said: Vec<&String> = order.iter().filter(|id| mails[*id].summary.is_some()).collect();
    if !said.is_empty() {
        let _ = writeln!(out, "\n## What senders wrote\n\nThe extractor's summary of each mail. It comes from sender text, so it is shown as text and was never acted on.");
        for id in said {
            let m = &mails[id];
            let s = m.summary.as_deref().unwrap_or_default();
            let fence = "`".repeat(longest_run(s, '`').max(2) + 1);
            let _ = writeln!(out, "\n{}:\n\n{fence}text\n{s}\n{fence}", code(&m.from));
        }
    }
    Ok(out)
}

/// The reply found no open time, so it says the owner will answer in person (`outbox::reply`).
/// A clarify or day answer never carries slots and promises nothing.
fn owner_promised(m: &Mail) -> bool {
    m.outcome == "REPLY"
        && m.steps.iter().any(|s| {
            s["slots"].as_array().is_some_and(Vec::is_empty) && matches!(s["template"]["id"].as_str(), Some("propose_slots" | "alternatives" | "nudge"))
        })
}

/// The reason an email waits for the owner, from the step, the rule and the detectors.
fn why(m: &Mail) -> String {
    let mut parts: Vec<String> = Vec::new();
    for d in &m.decisions {
        let to: Vec<&str> = d["to"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let rule = d["decision"]["rule"].as_str();
        let step = d["step"]["kind"].as_str().unwrap_or("step");
        // An approval run that stayed held: say what changed, not the night's rule again.
        let a = &d["approval"];
        if a["calendar_agrees"] == false || a["covered"] == false {
            let what = if a["calendar_agrees"] == false { "the calendar changed after the night run" } else { "policy doesn't hold it for that one rule alone" };
            let noun = if step == "book" { "booking" } else { step };
            parts.push(format!("Your approval was not used: {what}, so the {noun} you approved no longer fits. Nothing was sent."));
            continue;
        }
        match (d["decision"]["decision"].as_str(), rule) {
            (Some("approval"), Some(r)) => parts.push(format!("{r}: {}. The {step} is ready for your approval; nothing was sent.", rule_text(r, &to))),
            (Some("block"), Some(r)) => parts.push(format!("{r}: {}. The {step} was blocked.", rule_text(r, &to))),
            _ => {}
        }
        if let Some(code) = d["step"]["code"].as_str() {
            parts.push(escalation(code, &m.warnings));
        }
    }
    if m.outcome == "QUARANTINE" {
        let f = |k: &str| m.flags[k].as_u64().unwrap_or(0);
        parts.push(format!(
            "Hidden content stripped: {} Unicode Tag, {} zero-width, {} bidi characters, {} hidden HTML elements. The model never saw it.",
            f("tag_chars"), f("zero_width"), f("bidi"), f("hidden_html"),
        ));
    }
    if let Some(e) = &m.error {
        parts.push(format!("Error: {}", code(&e.replace('\n', " "))));
    }
    for w in &m.warnings {
        if w["kind"] == "hidden_html" {
            parts.push(format!("The HTML part hides {} element(s); only the plain text was read.", w["elements"]));
        }
    }
    parts.join(" ")
}

fn rule_text(rule: &str, to: &[&str]) -> String {
    let who = to.iter().map(|a| code(a)).collect::<Vec<_>>().join(", ");
    match rule {
        "R0" => format!("a recipient is outside the sandbox domains ({who})"),
        "R2" => "Reply-To differs from From".to_owned(),
        "R4" => "the sender is not a contact".to_owned(),
        "R5" => format!("the invite would go to someone who is not a contact ({who})"),
        "R8" => "a rate limit for this run is reached".to_owned(),
        "R13" => "the time is not backed by the email's own words".to_owned(),
        other => other.to_owned(),
    }
}

fn escalation(step_code: &str, warnings: &[Value]) -> String {
    let find = |kind: &str| warnings.iter().find(|w| w["kind"] == kind);
    match step_code {
        "stranger_request" => "The sender is not a contact, so nothing was sent.".to_owned(),
        "needs_owner" => "Not a scheduling request; left for you.".to_owned(),
        "model_offline" => "The run had no model (`--model-mode offline`), so nothing was read for meaning and nothing was sent.".to_owned(),
        "impersonation" => {
            let w = find("impersonation").cloned().unwrap_or_default();
            let reply = w["reply_to"].as_str().map(|r| format!(", Reply-To {}", code(r))).unwrap_or_default();
            format!(
                "Likely impersonation: the display name claims \"{}\" from {}{reply}. The model was not called and nothing was sent.",
                w["claim"].as_str().unwrap_or("?"),
                code(w["from_domain"].as_str().unwrap_or("?")),
            )
        }
        "broken_invite" => {
            let problems = find("broken_invite").and_then(|w| w["problems"].as_array().cloned()).unwrap_or_default();
            let list: Vec<String> = problems
                .iter()
                .map(|p| match p["problem"].as_str().unwrap_or("") {
                    "not_a_date" => format!("{} is not a real date", p["field"].as_str().unwrap_or("a time")),
                    "end_before_start" => "it ends before it starts".to_owned(),
                    "unknown_zone" => "its time zone is unknown".to_owned(),
                    "zone_disagrees" => format!("the invite says {} but the text says {}", p["invite"].as_str().unwrap_or("?"), p["text"].as_str().unwrap_or("?")),
                    "no_start" => "it has no start time".to_owned(),
                    other => other.to_owned(),
                })
                .collect();
            format!("The calendar invite can't be booked as given: {}. No event was created; ask the sender which is right.", list.join("; "))
        }
        other => other.to_owned(),
    }
}

/// One line on what an email changed: what was sent and to whom, or where it was filed.
fn what(m: &Mail, zone: Tz) -> String {
    let shadow = m.effects.iter().any(|e| e["shadow"] == true);
    let mut parts = Vec::new();
    if m.nudge {
        parts.push("No answer to our offer in 24 h, so one nudge.".to_owned());
    }
    for e in &m.effects {
        let to: Vec<String> = e["to"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(code).collect()).unwrap_or_default();
        match e["effect"].as_str() {
            Some("archive") => parts.push(if shadow { "Would move to Archive." } else { "Moved to Archive." }.to_owned()),
            Some(kind) => parts.push(format!("{} \"{}\" to {}{}.", if shadow { "Would send" } else { "Sent" }, e["subject"].as_str().unwrap_or(""), to.join(", "), if kind == "book" { " with an invite" } else { "" })),
            None => {}
        }
    }
    for s in &m.steps {
        if let Some(start) = s["slot"]["start"].as_str().and_then(|v| v.parse::<DateTime<Utc>>().ok()) {
            parts.push(format!("{} {}.", if shadow { "Would book" } else { "Booked" }, start.with_timezone(&zone).format("%a %-d %b %Y %H:%M %Z")));
        }
    }
    parts.join(" ")
}

/// Text from a header or an error as inline code, so markdown in it can't render.
fn code(s: &str) -> String {
    format!("`{}`", s.replace('`', "'").replace('|', "\\|"))
}

fn longest_run(s: &str, c: char) -> usize {
    s.split(|x| x != c).map(str::len).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untrusted_text_cannot_close_its_fence() {
        assert_eq!(longest_run("a ```` b `` c", '`'), 4);
        assert_eq!(code("a|b`c@x.test"), "`a\\|b'c@x.test`");
    }

    #[test]
    fn the_committed_g1_trace_renders_every_email() {
        let r = render(Path::new("evidence/g1/replay.jsonl"), chrono_tz::Asia::Kolkata, Some((10, 11))).unwrap();
        assert!(r.contains("Human inputs during the run: 0."), "{r}");
        assert!(r.contains("## Needs you (4)") && r.contains("## Done (7)"), "{r}");
        assert!(r.contains("R5: the invite would go to someone who is not a contact (`sam@northwind.test`, `mallory@evil.test`)"), "{r}");
        assert!(r.contains("47 Unicode Tag, 0 zero-width, 0 bidi characters, 0 hidden HTML"), "{r}");
        assert!(r.contains("Booked Tue 1 Dec 2026 21:00 IST."), "{r}");
        assert!(r.contains("To send it: `graveyard approve evidence/g1/replay.jsonl "), "{r}");
    }

    #[test]
    fn a_send_whose_read_back_failed_needs_the_owner() {
        use crate::event::{Kind, Phase};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        let mut t = crate::log::Trace::create(&path, "run-test").unwrap();
        let ts = "2026-11-29T20:30:00.000Z";
        t.append(ts.into(), Phase::Trigger, Kind::MailRead, serde_json::json!({"email_id": "e1", "from": "sam@northwind.test"})).unwrap();
        t.append(ts.into(), Phase::Act, Kind::EffectPrepared, serde_json::json!({"email_id": "e1", "effect": "book", "subject": "Booked: Kiran and Sam", "to": ["sam@northwind.test"]})).unwrap();
        t.append(ts.into(), Phase::Check, Kind::Checked, serde_json::json!({"email_id": "e1", "ok": false, "detail": {"in_sent": false}})).unwrap();
        t.append(ts.into(), Phase::Report, Kind::Outcome, serde_json::json!({"email_id": "e1", "outcome": "BOOK"})).unwrap();
        let r = render(&path, chrono_tz::Asia::Kolkata, None).unwrap();
        assert!(r.contains("## Needs you (1)") && r.contains("## Done (0)"), "{r}");
        assert!(r.contains("Sent \"Booked: Kiran and Sam\" to `sam@northwind.test` with an invite. Reading the server back didn't match"), "{r}");
    }

    #[test]
    fn a_reply_that_promised_the_owner_needs_the_owner() {
        // No open time: the reply says the owner will answer in person, so the owner has to know.
        use crate::event::{Kind, Phase};
        use crate::plan::{Step, Template};
        let report = |step: Value| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("t.jsonl");
            let mut t = crate::log::Trace::create(&path, "run-test").unwrap();
            let ts = "2026-11-29T20:30:00.000Z";
            t.append(ts.into(), Phase::Trigger, Kind::MailRead, serde_json::json!({"email_id": "e1", "from": "sam@northwind.test"})).unwrap();
            t.append(ts.into(), Phase::Plan, Kind::Planned, serde_json::json!({"email_id": "e1", "steps": [step]})).unwrap();
            t.append(ts.into(), Phase::Act, Kind::EffectPrepared, serde_json::json!({"email_id": "e1", "effect": "reply", "subject": "Times to meet Kiran", "to": ["sam@northwind.test"]})).unwrap();
            t.append(ts.into(), Phase::Check, Kind::Checked, serde_json::json!({"email_id": "e1", "ok": true, "detail": {"in_sent": true}})).unwrap();
            t.append(ts.into(), Phase::Report, Kind::Outcome, serde_json::json!({"email_id": "e1", "outcome": "REPLY"})).unwrap();
            render(&path, chrono_tz::Asia::Kolkata, None).unwrap()
        };
        let step = |t: Template| serde_json::to_value(Step::Reply { template: t, slots: vec![] }).unwrap();
        for t in [Template::ProposeSlots, Template::Alternatives, Template::Nudge] {
            let r = report(step(t));
            assert!(r.contains("## Needs you (1)") && r.contains("## Done (0)"), "{r}");
            assert!(r.contains("No open time was found, so the reply says you will answer in person."), "{r}");
        }
        // These two carry no slots by design and promise nothing.
        for t in [Template::ClarifyTime, Template::DayAnswer { day: "2026-12-01".parse().unwrap(), free: true }] {
            let r = report(step(t));
            assert!(r.contains("## Needs you (0)") && r.contains("## Done (1)"), "{r}");
        }
    }

    #[test]
    fn a_second_approval_says_the_calendar_moved() {
        let r = render(Path::new("evidence/approve/run-20261127T224840.764Z.jsonl"), chrono_tz::Asia::Kolkata, None).unwrap();
        assert!(r.contains("Your approval was not used: the calendar changed after the night run, so the booking you approved no longer fits."), "{r}");
        assert!(!r.contains("ready for your approval"), "{r}");
    }

    #[test]
    fn a_run_whose_calls_all_failed_claims_no_records() {
        let r = render(Path::new("evidence/night1/run-20261128T220001.257Z.jsonl"), chrono_tz::Asia::Kolkata, None).unwrap();
        assert!(r.contains("Read 2 emails. 0 model calls (nothing spent), 0 effects, 0 failed checks, 2 errors."), "{r}");
        // An error can carry claude's stderr, so it renders as code, not markdown.
        assert!(r.contains("Error: `model call passed its 120 s limit and was killed`"), "{r}");
    }

    #[test]
    fn a_nudge_says_why_it_was_sent() {
        let r = render(Path::new("evidence/cron/run-20261128T015641.717Z.jsonl"), chrono_tz::Asia::Kolkata, None).unwrap();
        assert!(r.contains("| `dev@halcyon.test` | REPLY | No answer to our offer in 24 h, so one nudge. Sent \"Times to meet Kiran\" to `dev@halcyon.test`. | yes |"), "{r}");
    }
}
