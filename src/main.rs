//! `graveyard`: seed the sandbox, run one pass over the inbox, verify a trace.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{SecondsFormat, Utc};
use clap::{Parser, Subcommand};
use serde_json::json;

use graveyard::event::{Kind, Phase, sha256_hex};
use graveyard::extract;
use graveyard::ingest;
use graveyard::log::{Trace, verify};
use graveyard::ports::mail::Jmap;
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
    /// Import .eml files into the owner's inbox. Harness side: uses OWNER_PASSWORD.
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
    },
    /// Check a trace's hash chain. Exit 1 on any break.
    Verify { trace: PathBuf },
    /// Exit 0 when this host can't open a TCP connection to 1.1.1.1:443 within 3 s.
    ProbeEgress,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let env = dotenv(Path::new(".env"));
    let setting = |k: &str| std::env::var(k).ok().or_else(|| env.get(k).cloned());
    let base = cli.jmap.or_else(|| setting("GRAVEYARD_JMAP_URL")).unwrap_or_else(|| "http://127.0.0.1:18080".into());
    let result = match cli.cmd {
        Cmd::Seed { files } => seed(&base, setting("OWNER_PASSWORD"), &files),
        Cmd::Run { model_mode, records, traces, model } => {
            run(&base, setting("GRAVEYARD_APP_PASSWORD"), model_mode, &records, &traces, &model)
        }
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
    for f in files {
        let raw = std::fs::read(f).with_context(|| format!("read {}", f.display()))?;
        let id = mail.import(&raw, &inbox)?;
        println!("seeded {} as {id}", f.display());
    }
    Ok(())
}

fn run(base: &str, password: Option<String>, mode: Mode, records: &Path, traces: &Path, model: &str) -> Result<()> {
    let password = password.context("GRAVEYARD_APP_PASSWORD is not set (run make sandbox)")?;
    let now = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let run_id = format!("run-{}", Utc::now().format("%Y%m%dT%H%M%S%.3fZ"));
    let path = traces.join(format!("{run_id}.jsonl"));
    let mut trace = Trace::create(&path, &run_id)?;
    let exe = std::env::current_exe().and_then(std::fs::read).map(|b| sha256_hex(&b)).unwrap_or_default();
    trace.append(now(), Phase::Trigger, Kind::RunStarted, json!({
        // Baked in by build.rs: the commit the binary was built from, and whether its sources
        // had uncommitted changes then.
        "commit": env!("GRAVEYARD_COMMIT"),
        "dirty": env!("GRAVEYARD_DIRTY") == "true",
        "binary_sha256": exe,
        "model": model,
        "model_mode": mode,
        "prompts": {
            "extractor.md": sha256_hex(extract::SYSTEM.as_bytes()),
            "extractor.schema.json": sha256_hex(extract::SCHEMA.as_bytes()),
        },
    }))?;

    let mail = Jmap::connect(base, OWNER, &password)?;
    let inbox = mail.mailbox_id("inbox")?;
    let port = ModelPort::new(mode, records);
    let (mut read, mut extracted, mut failed) = (0u32, 0u32, 0u32);
    for (id, blob) in mail.list(&inbox)? {
        let raw = mail.download(&blob)?;
        read += 1;
        let Some(m) = ingest::parse(&raw) else {
            trace.append(now(), Phase::Trigger, Kind::MailRead, json!({"email_id": id, "error": "not a message"}))?;
            failed += 1;
            continue;
        };
        trace.append(now(), Phase::Trigger, Kind::MailRead, json!({
            "email_id": id, "blob_sha256": sha256_hex(&raw), "message_id": m.message_id,
            "from": m.from, "flags": m.flags,
        }))?;
        match extract::extract(&port, model, &m) {
            Ok((_, rec, used)) => {
                trace.append(now(), Phase::Plan, Kind::ModelCalled, json!({
                    "email_id": id, "digest": rec.digest, "mode": used, "cost_usd": rec.cost_usd,
                    "latency_ms": rec.latency_ms,
                }))?;
                trace.append(now(), Phase::Plan, Kind::Extracted, json!({"email_id": id, "output": rec.output}))?;
                extracted += 1;
            }
            Err(e) => {
                trace.append(now(), Phase::Plan, Kind::ModelCalled, json!({"email_id": id, "error": e.to_string()}))?;
                failed += 1;
            }
        }
    }
    let ev = trace.append(now(), Phase::Report, Kind::RunFinished, json!({
        "read": read, "extracted": extracted, "failed": failed,
    }))?;
    println!("{} read={read} extracted={extracted} failed={failed} head={}", path.display(), ev.hash);
    if failed > 0 {
        bail!("{failed} of {read} emails failed; see {}", path.display());
    }
    Ok(())
}
