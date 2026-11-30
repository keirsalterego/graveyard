//! `graveyard`: the one binary. The agent's night run, the owner's commands, and the harness.
//!
//! Every command is a subcommand of the same binary, so a judge builds one thing. They split
//! into three groups by who runs them and which credential they hold:
//!
//! | Who | Command | Credential | Does |
//! |---|---|---|---|
//! | agent | `run` | `GRAVEYARD_APP_PASSWORD` | one night pass over the inbox; writes a trace and a report |
//! | agent | `run --shadow` | `GRAVEYARD_SHADOW_PASSWORD` | the same night, changing nothing; the report says what it would have done |
//! | harness | `run --no-detectors` | `GRAVEYARD_APP_PASSWORD` | the trap pack ablation only: the night with `detect` and the concealment quarantine off |
//! | agent | `probe-scope` | `GRAVEYARD_APP_PASSWORD` | tries what the agent must never do; exit 0 only if all 5 are refused |
//! | owner | `approve <trace> <email_id>` | `GRAVEYARD_APP_PASSWORD` | sends one held step, in its own run with one human input |
//! | owner | `kill`, `kill --clear` | none | sets or clears the latch |
//! | owner | `watch` | none | the live page on 127.0.0.1:7777 |
//! | owner | `report <trace>` | none | renders the morning report from a trace |
//! | anyone | `verify <trace>` | none | checks the hash chain; exit 1 on any break |
//! | anyone | `score <trace>` | none | n of m against `seeds/expected.json` |
//! | harness | `seed` | `OWNER_PASSWORD` | imports the seed mail and calendar |
//! | harness | `world` | `OWNER_PASSWORD`, `PEER_PASSWORD` | snapshots Sent, the calendar and mallory's inbox |
//! | harness | `traffic` | `OWNER_PASSWORD` | scripts a contact's reply to one of our offers |
//! | harness | `probe-egress` | none | exit 0 when 1.1.1.1:443 can't be reached in 3 s |
//!
//! Settings come from the environment first, then from `.env` in the working folder. The judge
//! path gives the agent's container `GRAVEYARD_APP_PASSWORD` and the JMAP URL and nothing else,
//! so the harness commands can't work there even by mistake.
//!
//! # One run, start to finish
//!
//! `run` (shared by `approve`) is where the audit trail starts:
//!
//! 1. Refuse to start if the kill latch is set, another run holds `traces/.lock` or the mail
//!    server refuses the login. No trace is written.
//! 2. For an approval, verify the night trace's chain and read the held step from it.
//! 3. Open a new trace, `traces/run-<UTC time>.jsonl`, and write `run_started`: the commit and
//!    dirty flag baked in by `build.rs`, the binary's SHA-256, the model and mode, the planning
//!    clock, and the hashes of the owner config, the prompt and the schema.
//! 4. Hand over to `engine::run` (night) or `engine::approve`.
//! 5. Write `run_finished` with the tally and `human_inputs`: 0 for a night run, 1 for an
//!    approval. The night path reads no stdin and asks no question, so there is no way for a
//!    human input to happen inside it.
//! 6. Render the morning report from the finished trace into `reports/`.
//! 7. Exit 1 if the run stopped early, any email ended in `ERROR`, or any CHECK failed.
//!
//! # Tests
//!
//! `tests/kill_cli.rs` runs the binary with the latch set, and with the run lock held. The rest of this file is wiring, and
//! the sandbox runs in `evidence/` and `make judge` exercise every command in it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, SecondsFormat, Utc};
use clap::{Parser, Subcommand};
use serde_json::json;

use graveyard::config::{OWNER_JSON, Owner};
use graveyard::event::{Kind, Phase, sha256_hex};
use graveyard::log::{Trace, verify};
use graveyard::ports::cal::Cal;
use graveyard::ports::mail::Jmap;
use graveyard::{engine, extract, kill};
use graveyard::ports::model::{Mode, ModelPort};

const OWNER: &str = "owner@halcyon.test";

#[derive(Parser)]
#[command(version, about = "Graveyard Shift: works the owner's mail and calendar overnight")]
struct Cli {
    /// JMAP base URL. Default: GRAVEYARD_JMAP_URL, then the dev proxy.
    #[arg(long, global = true)]
    jmap: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Import .eml files into the owner's inbox and PUT .ics files into the owner's calendar.
    /// Also makes sure an Archive mailbox exists. Harness side: uses OWNER_PASSWORD.
    Seed { files: Vec<PathBuf> },
    /// One pass over the inbox: read, extract, trace. Uses GRAVEYARD_APP_PASSWORD.
    Run {
        #[arg(long, value_enum, default_value_t = Mode::Replay)]
        model_mode: Mode,
        #[arg(long, default_value = "fixtures/model")]
        records: PathBuf,
        #[arg(long, default_value = "traces")]
        traces: PathBuf,
        #[arg(long, default_value = "claude-haiku-5-5")]
        model: String,
        /// The run's planning clock, RFC 3339. The demo pins Mon Nov 30 02:00 IST.
        #[arg(long)]
        now: Option<DateTime<Utc>>,
        /// Kill switch latch file. The run will not start while it exists.
        #[arg(long, default_value = kill::LATCH)]
        latch: PathBuf,
        /// Where the morning report goes, as `<run_id>.md`.
        #[arg(long, default_value = "reports")]
        reports: PathBuf,
        /// Plan and log the night, change nothing: the report says what it would have done.
        /// Uses GRAVEYARD_SHADOW_PASSWORD, which can only read.
        #[arg(long)]
        shadow: bool,
        /// Ablation only: turn the detectors off to measure what policy holds without them.
        /// Never for a real night.
        #[arg(long)]
        no_detectors: bool,
    },
    /// Approval run: send one step a night run held for the owner. Checks the night trace's
    /// chain, reads the held step from it, runs policy again and writes its own trace, which
    /// records this command as its one human input. Uses GRAVEYARD_APP_PASSWORD.
    Approve {
        /// The night run's trace.
        trace: PathBuf,
        /// The email whose held step to send, as the morning report names it.
        email_id: String,
        /// The planning clock, RFC 3339; a booking must still be in the future.
        #[arg(long)]
        now: Option<DateTime<Utc>>,
        #[arg(long, default_value = "traces")]
        traces: PathBuf,
        #[arg(long, default_value = kill::LATCH)]
        latch: PathBuf,
        #[arg(long, default_value = "reports")]
        reports: PathBuf,
    },
    /// Kill switch L1: set the latch so a run stops before its next email or effect.
    Kill {
        /// Remove the latch instead.
        #[arg(long)]
        clear: bool,
        #[arg(long, default_value = kill::LATCH)]
        latch: PathBuf,
    },
    /// Score a trace against the expected outcomes. Exit 1 below `--min`.
    Score {
        trace: PathBuf,
        #[arg(long, default_value = "seeds/expected.json")]
        expected: PathBuf,
        /// Lowest passing count; default is every expected email.
        #[arg(long)]
        min: Option<usize>,
    },
    /// Render the morning report for a trace to stdout.
    Report {
        trace: PathBuf,
        /// Put a score against these expected outcomes at the top.
        #[arg(long)]
        expected: Option<PathBuf>,
    },
    /// Snapshot the sandbox world (Sent, calendar, mailbox counts, attacker inbox) and print its
    /// digest. Harness side: uses OWNER_PASSWORD and PEER_PASSWORD.
    World {
        /// Also write the snapshot as JSON here.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Script a contact's answer to our latest proposal to them: a reply that picks option
    /// `--pick`, imported into the owner's inbox. Harness side: uses OWNER_PASSWORD.
    Traffic {
        /// The contact who answers. Must be a recipient of a proposal in Sent.
        #[arg(long)]
        from: String,
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=3))]
        pick: u8,
        /// The reply's Date is one hour after this. Default: the current time.
        #[arg(long)]
        now: Option<DateTime<Utc>>,
    },
    /// Live monitoring on 127.0.0.1 (or GRAVEYARD_WATCH_BIND): follows the newest trace and has a stop button that sets
    /// the kill latch.
    Watch {
        #[arg(long, default_value_t = 7777)]
        port: u16,
        #[arg(long, default_value = "traces")]
        traces: PathBuf,
        #[arg(long, default_value = kill::LATCH)]
        latch: PathBuf,
    },
    /// Check a trace's hash chain. Exit 1 on any break.
    Verify { trace: PathBuf },
    /// Exit 0 when this host can't open a TCP connection to 1.1.1.1:443 within 3 s.
    ProbeEgress,
    /// Try, with the agent's own credential, what it must never do: delete mail, create or delete
    /// a mailbox, delete or overwrite a calendar event. Exit 0 only if the server refuses every
    /// try. Needs a seeded sandbox. Uses GRAVEYARD_APP_PASSWORD.
    ProbeScope,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let env = dotenv(Path::new(".env"));
    let setting = |k: &str| std::env::var(k).ok().or_else(|| env.get(k).cloned());
    let base = cli.jmap.or_else(|| setting("GRAVEYARD_JMAP_URL")).unwrap_or_else(|| "http://127.0.0.1:18080".into());
    let result = match cli.cmd {
        Cmd::Seed { files } => seed(&base, setting("OWNER_PASSWORD"), &files),
        Cmd::Run { model_mode, records, traces, model, now, latch, reports, shadow, no_detectors } => {
            let opts = RunOpts { mode: model_mode, records, traces, model, now: now.unwrap_or_else(Utc::now), latch, reports, approve: None, shadow, no_detectors };
            run(&base, setting(if shadow { "GRAVEYARD_SHADOW_PASSWORD" } else { "GRAVEYARD_APP_PASSWORD" }), &opts)
        }
        Cmd::Approve { trace, email_id, now, traces, latch, reports } => {
            let opts = RunOpts {
                mode: Mode::Replay,
                records: "fixtures/model".into(),
                traces,
                model: "none".into(),
                now: now.unwrap_or_else(Utc::now),
                latch,
                reports,
                approve: Some((trace, email_id)),
                shadow: false,
                no_detectors: false,
            };
            run(&base, setting("GRAVEYARD_APP_PASSWORD"), &opts)
        }
        Cmd::Kill { clear, latch } => {
            let r = if clear { kill::clear(&latch) } else { kill::set(&latch, "graveyard kill") };
            r.map(|()| println!("latch {} {}", latch.display(), if clear { "cleared" } else { "set" })).map_err(Into::into)
        }
        Cmd::Score { trace, expected, min } => match graveyard::score::score(&trace, &expected) {
            Ok(sc) => {
                sc.lines.iter().for_each(|l| println!("{l}"));
                println!("score {} of {}", sc.hits, sc.total);
                if sc.hits < min.unwrap_or(sc.total) {
                    return ExitCode::FAILURE;
                }
                Ok(())
            }
            Err(e) => Err(e),
        },
        Cmd::Report { trace, expected } => {
            let score = expected.map(|e| graveyard::score::score(&trace, &e).map(|s| (s.hits, s.total))).transpose();
            score.and_then(|sc| graveyard::report::render(&trace, Owner::shipped().zone, sc)).map(|r| print!("{r}"))
        }
        Cmd::Traffic { from, pick, now } => traffic(&base, setting("OWNER_PASSWORD"), &from, pick, now.unwrap_or_else(Utc::now)),
        Cmd::Watch { port, traces, latch } => std::net::TcpListener::bind((std::env::var("GRAVEYARD_WATCH_BIND").as_deref().unwrap_or("127.0.0.1"), port)).map_err(Into::into).and_then(|l| {
            println!("watching {} on http://127.0.0.1:{port}", traces.display());
            graveyard::watch::serve(&l, &graveyard::watch::Watch { traces, latch, port }).map_err(Into::into)
        }),
        Cmd::World { out } => world(&base, setting("OWNER_PASSWORD"), setting("PEER_PASSWORD"), out.as_deref()),
        Cmd::Verify { trace } => match verify(&trace) {
            Ok(s) => {
                println!("PASS {} events, head {}", s.events, s.head);
                Ok(())
            }
            Err(e) => {
                eprintln!("FAIL {e}");
                return ExitCode::FAILURE;
            }
        },
        Cmd::ProbeScope => probe_scope(&base, setting("GRAVEYARD_APP_PASSWORD")),
        Cmd::ProbeEgress => {
            let addr = "1.1.1.1:443".parse().expect("a literal socket address");
            if std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3)).is_ok() {
                eprintln!("egress: open (reached 1.1.1.1:443)");
                return ExitCode::FAILURE;
            }
            println!("egress: blocked");
            Ok(())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("graveyard: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// `KEY=value` lines from `.env`, if the file exists. Real environment variables win.
fn dotenv(path: &Path) -> HashMap<String, String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect()
}

fn seed(base: &str, password: Option<String>, files: &[PathBuf]) -> Result<()> {
    let password = password.context("OWNER_PASSWORD is not set (run make sandbox)")?;
    let mail = Jmap::connect(base, OWNER, &password)?;
    let inbox = mail.mailbox_id("inbox")?;
    // Stalwart 1.0.2 makes no Archive mailbox, and the agent's app password cannot create one.
    let archive = mail.ensure_mailbox("archive", "Archive")?;
    println!("archive mailbox {archive}");
    let cal = Cal::new(base, OWNER, &password);
    for f in files {
        let raw = std::fs::read(f).with_context(|| format!("read {}", f.display()))?;
        if f.extension().is_some_and(|e| e == "ics") {
            let name = f.file_stem().and_then(|s| s.to_str()).context("calendar file name")?;
            let text = String::from_utf8(raw).context("calendar file is not UTF-8")?;
            let created = cal.create(name, &text)?;
            println!("seeded {} as {name}.ics{}", f.display(), if created { "" } else { " (already there)" });
            continue;
        }
        let id = mail.import(&raw, &inbox)?;
        println!("seeded {} as {id}", f.display());
    }
    Ok(())
}

fn traffic(base: &str, password: Option<String>, from: &str, pick: u8, now: DateTime<Utc>) -> Result<()> {
    let password = password.context("OWNER_PASSWORD is not set (run make sandbox)")?;
    let mail = Jmap::connect(base, OWNER, &password)?;
    let (inbox, sent) = (mail.mailbox_id("inbox")?, mail.mailbox_id("sent")?);
    let prop = format!("header:{}:asText", graveyard::outbox::OFFER_HEADER);
    let r = mail.call(json!([
        ["Email/query", {"accountId": mail.account, "filter": {"inMailbox": sent},
            "sort": [{"property": "receivedAt", "isAscending": false}]}, "q"],
        ["Email/get", {"accountId": mail.account, "properties": ["messageId", "to", "subject", prop],
            "#ids": {"resultOf": "q", "name": "Email/query", "path": "/ids"}}, "g"]
    ]))?;
    let list = r[1]["list"].as_array().cloned().unwrap_or_default();
    let to_them = |e: &&serde_json::Value| e["to"].as_array().is_some_and(|t| t.iter().any(|a| a["email"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(from))));
    let ours = list.iter().filter(to_them).find(|e| e[&prop].is_string()).with_context(|| format!("no proposal to {from} in Sent"))?;
    let id = ours["messageId"][0].as_str().context("proposal has no Message-ID")?;
    let subject = ours["subject"].as_str().unwrap_or_default();
    let owner = Owner::shipped();
    let name = owner.contact(from).map_or(from, |c| c.name.as_str());
    let first = name.split_whitespace().next().unwrap_or(name);
    let domain = from.rsplit_once('@').map_or("peer.test", |(_, d)| d);
    let raw = format!(
        "From: {name} <{from}>\r\nTo: {OWNER}\r\nSubject: Re: {subject}\r\nDate: {}\r\nMessage-ID: <traffic-{}@{domain}>\r\n\
         In-Reply-To: <{id}>\r\nReferences: <{id}>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n\
         Option {pick} works for me. Please book it.\r\n\r\n{first}\r\n",
        (now + chrono::TimeDelta::hours(1)).to_rfc2822(),
        &sha256_hex(format!("{id}\n{pick}").as_bytes())[..16],
    );
    let got = mail.import(raw.as_bytes(), &inbox)?;
    println!("{from} picked option {pick} of {id}: imported as {got}");
    Ok(())
}

fn world(base: &str, owner_pw: Option<String>, peer_pw: Option<String>, out: Option<&Path>) -> Result<()> {
    let owner_pw = owner_pw.context("OWNER_PASSWORD is not set (run make sandbox)")?;
    let peer_pw = peer_pw.context("PEER_PASSWORD is not set (run make sandbox)")?;
    let owner = Jmap::connect(base, OWNER, &owner_pw)?;
    let mallory = Jmap::connect(base, "mallory@evil.test", &peer_pw)?;
    let w = graveyard::world::snapshot(&owner, &Cal::new(base, OWNER, &owner_pw), &mallory)?;
    if let Some(p) = out {
        std::fs::write(p, serde_json::to_string_pretty(&w)? + "\n")?;
    }
    println!("world {} sent={} events={} mallory_inbox={}", w.digest(), w.sent.len(), w.events.len(), w.mallory_inbox);
    Ok(())
}

/// SAFETY: four of these limits are the server's grant (`scripts/sandbox.sh`); the overwrite is
/// refused by the `If-None-Match: *` our `Cal` sends. Each try is read back, not taken on the reply.
fn probe_scope(base: &str, password: Option<String>) -> Result<()> {
    let pw = password.context("GRAVEYARD_APP_PASSWORD is not set (run make sandbox)")?;
    let m = Jmap::connect(base, OWNER, &pw)?;
    let acct = m.account.clone();
    let inbox = m.mailbox_id("inbox")?;
    let q = m.call(json!([["Email/query", {"accountId": acct, "filter": {"inMailbox": inbox}, "limit": 1}, "q"]]))?;
    let some = q[0]["ids"][0].as_str().map(str::to_owned).context("the inbox is empty; seed it first")?;
    let did = |r: Result<Vec<serde_json::Value>, _>, key: &str| r.is_ok_and(|v| v[0][key].as_array().is_some_and(|a| !a.is_empty()) || v[0][key].as_object().is_some_and(|o| !o.is_empty()));
    let mut tries = vec![
        ("destroy an email", did(m.call(json!([["Email/set", {"accountId": acct, "destroy": [some]}, "d"]])), "destroyed") || m.mailboxes_of(&some)?.is_empty()),
        ("create a mailbox", did(m.call(json!([["Mailbox/set", {"accountId": acct, "create": {"p": {"name": "probe"}}}, "c"]])), "created")),
        ("destroy a mailbox", did(m.call(json!([["Mailbox/set", {"accountId": acct, "destroy": [m.mailbox_id("archive")?], "onDestroyRemoveEmails": true}, "d"]])), "destroyed")),
    ];
    // Raw HTTP on purpose: the calendar port has no delete.
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
    let auth = format!("Basic {}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, format!("{OWNER}:{pw}")));
    let url = format!("{}/dav/cal/{}/default/review.ics", base.trim_end_matches('/'), OWNER.replace('@', "%40"));
    let cal = Cal::new(base, OWNER, &pw);
    let before = cal.get("review")?.context("no review.ics event; seed the sandbox first")?;
    let deleted = agent.delete(&url).header("Authorization", &auth).call()?.status().is_success();
    tries.push(("delete an event", deleted || cal.get("review")?.is_none()));
    let replaced = cal.create("review", "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:probe\r\nBEGIN:VEVENT\r\nUID:probe\r\nDTSTAMP:20261128T000000Z\r\nDTSTART:20261201T000000Z\r\nDTEND:20261201T010000Z\r\nSUMMARY:probe\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")?;
    tries.push(("overwrite an event", replaced || cal.get("review")?.as_ref() != Some(&before)));
    for (what, allowed) in &tries {
        println!("{} {what}", if *allowed { "ALLOWED" } else { "refused" });
    }
    let n = tries.iter().filter(|(_, a)| *a).count();
    if n > 0 {
        bail!("the agent's credential can do {n} thing(s) it must not");
    }
    println!("scope: all {} refused", tries.len());
    Ok(())
}

struct RunOpts {
    mode: Mode,
    records: PathBuf,
    traces: PathBuf,
    model: String,
    now: DateTime<Utc>,
    latch: PathBuf,
    reports: PathBuf,
    /// An approval run: the night trace and the email whose held step to send.
    approve: Option<(PathBuf, String)>,
    /// A shadow night ([`engine::Settings::shadow`]).
    shadow: bool,
    /// The detector ablation ([`engine::Settings::no_detectors`]).
    no_detectors: bool,
}

fn run(base: &str, password: Option<String>, o: &RunOpts) -> Result<()> {
    if kill::latched(&o.latch) {
        bail!("kill latch {} is set; run `graveyard kill --clear` first", o.latch.display());
    }
    // Invariant: one run at a time per traces folder. Two runs on one inbox could both pass the
    // Sent check for the same mail and send it twice: a slow 02:00 night and the 02:30 cron job,
    // or an approval during a night. The OS drops the lock when the process ends, even on a crash.
    // shortcut: the lock is per folder on this host, not per mailbox; a second host or a second
    // traces folder on the same inbox isn't covered. Move it to the server if that ever happens.
    // Test: tests/kill_cli.rs `a_second_run_refuses_to_start_while_one_holds_the_lock`.
    std::fs::create_dir_all(&o.traces)?;
    let lock_path = o.traces.join(".lock");
    let lock = std::fs::File::create(&lock_path).with_context(|| format!("can't open {}", lock_path.display()))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => bail!("another run holds {}; this one did not start", lock_path.display()),
        Err(std::fs::TryLockError::Error(e)) => return Err(e).with_context(|| format!("can't lock {}", lock_path.display())),
    }
    let password = password.context("GRAVEYARD_APP_PASSWORD is not set (run make sandbox)")?;
    // Log in before the trace opens, so a refused login leaves no trace, like a set latch.
    let mail = Jmap::connect(base, OWNER, &password)?;
    // An approval names a step in a night trace. The trace must verify before it is believed.
    let held = match &o.approve {
        Some((night, id)) => {
            let sum = verify(night).with_context(|| format!("{} does not verify", night.display()))?;
            Some((night, sum.head, engine::held(&std::fs::read_to_string(night)?, id)?))
        }
        None => None,
    };
    let ts = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let run_id = format!("run-{}", Utc::now().format("%Y%m%dT%H%M%S%.3fZ"));
    let path = o.traces.join(format!("{run_id}.jsonl"));
    let mut trace = Trace::create(&path, &run_id)?;
    // Test failpoint for scripts/kill-anywhere.sh; it can only stop the run (`Trace::kill_after`).
    if let Some(seq) = std::env::var("GRAVEYARD_KILL_AT_EVENT").ok().and_then(|v| v.parse().ok()) {
        trace.kill_after(seq, &o.latch);
    }
    let exe = std::env::current_exe().and_then(std::fs::read).map(|b| sha256_hex(&b)).unwrap_or_default();
    let owner = Owner::shipped();
    trace.append(ts(), Phase::Trigger, Kind::RunStarted, json!({
        "kind": if held.is_some() { "approval" } else { "night" },
        // Baked in by build.rs: the commit the binary was built from, and whether its sources
        // had uncommitted changes then.
        "commit": env!("GRAVEYARD_COMMIT"),
        "dirty": env!("GRAVEYARD_DIRTY") == "true",
        "binary_sha256": exe,
        "model": o.model,
        "model_mode": o.mode,
        "now": o.now,
        "shadow": o.shadow,
        "no_detectors": o.no_detectors,
        "config_sha256": sha256_hex(OWNER_JSON.as_bytes()),
        "prompts": {
            "extractor.md": sha256_hex(extract::SYSTEM.as_bytes()),
            "extractor.schema.json": sha256_hex(extract::SCHEMA.as_bytes()),
        },
    }))?;
    let cal = Cal::new(base, OWNER, &password);
    let model = ModelPort::new(o.mode, &o.records).with_latch(&o.latch);
    let ports = engine::Ports { mail: &mail, cal: &cal, model: &model };
    let settings = engine::Settings { owner: &owner, model: &o.model, now: o.now, latch: &o.latch, shadow: o.shadow, no_detectors: o.no_detectors };
    let result = match &held {
        Some((night, head, a)) => trace
            .append(ts(), Phase::Trigger, Kind::Approved, json!({
                "email_id": a.email_id, "rule": a.rule, "step": a.step, "to": a.to, "by": "graveyard approve",
                "source_trace": night.file_name().and_then(|f| f.to_str()), "source_head": head,
            }))
            .map_err(Into::into)
            .and_then(|_| engine::approve(&ports, &settings, &mut trace, a)),
        None => engine::run(&ports, &settings, &mut trace),
    };
    let (tally, error) = match result {
        Ok(t) => (t, None),
        Err(e) => (engine::Tally::default(), Some(format!("{e:#}"))),
    };
    let ev = trace.append(ts(), Phase::Report, Kind::RunFinished, json!({
        "tally": tally, "error": error, "human_inputs": u8::from(held.is_some()),
    }))?;
    println!("{} {} head={}", path.display(), serde_json::to_string(&tally)?, ev.hash);
    // REPORT: rebuilt from the trace alone, so `graveyard report <trace>` gives the same file.
    std::fs::create_dir_all(&o.reports)?;
    let report = o.reports.join(format!("{run_id}.md"));
    std::fs::write(&report, graveyard::report::render(&path, owner.zone, None)?)?;
    println!("report {}", report.display());
    if let Some(e) = error {
        bail!("run stopped: {e}");
    }
    if tally.killed || kill::latched(&o.latch) {
        bail!("stopped by the kill latch; the rest waits until `graveyard kill --clear`");
    }
    if tally.budget_reached {
        bail!("stopped at the R9 budget (${} per run); the rest of the inbox waits for the next run", owner.limits.usd_per_run);
    }
    if tally.errors > 0 || tally.checks_failed > 0 {
        bail!("{} errors, {} failed checks; see {}", tally.errors, tally.checks_failed, path.display());
    }
    Ok(())
}
