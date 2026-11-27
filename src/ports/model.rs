//! Model port: one `claude -p` subprocess per call, or a recorded answer looked up by request digest.
//!
//! Live calls run with tools, MCP servers, setting sources, slash commands and session files
//! all off, in an empty folder, with the input on stdin (System Design 18). Replay never falls
//! back to a live call: a missing record is a divergence and is reported as one.

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::event::sha256_hex;
use crate::kill;

/// Everything that shapes an answer. Two requests with the same digest get the same record.
pub struct Request<'a> {
    pub model: &'a str,
    pub system: &'a str,
    pub schema: &'a Value,
    pub input: &'a str,
}

impl Request<'_> {
    /// SHA-256 over the canonical JSON of model, system prompt, schema and input.
    pub fn digest(&self) -> String {
        let canon = json!({"model": self.model, "system": self.system, "schema": self.schema, "input": self.input});
        sha256_hex(canon.to_string().as_bytes())
    }

    /// Arguments for `claude`. `--tools ""` is always there: the model gets no tools at all.
    pub fn argv(&self) -> Vec<String> {
        [
            "-p",
            "--model",
            self.model,
            "--tools",
            "",
            "--strict-mcp-config",
            "--setting-sources",
            "",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--output-format",
            "json",
            "--system-prompt",
            self.system,
            "--json-schema",
            &self.schema.to_string(),
        ]
        .map(str::to_owned)
        .to_vec()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Call `claude -p` and record the answer.
    Live,
    /// Answer from records only. Works with the network off.
    Replay,
    /// Answer from the record when there is one, else call live and record. The trace says
    /// which (`mode` on each `model_called`).
    Fill,
}

/// One recorded answer, stored as `<records>/<digest>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub digest: String,
    pub model: String,
    pub output: Value,
    pub cost_usd: f64,
    pub latency_ms: u64,
}

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("model io: {0}")]
    Io(#[from] std::io::Error),
    #[error("claude exited with {code:?}: {stderr}")]
    Exit { code: Option<i32>, stderr: String },
    #[error("claude output is not the expected JSON: {0}")]
    BadOutput(String),
    #[error("no record for request {digest} (replay never calls the model)")]
    Missing { digest: String },
    #[error("model call stopped by the kill latch")]
    Killed,
    #[error("model call passed its {secs} s limit and was killed")]
    Timeout { secs: u64 },
}

pub struct ModelPort {
    mode: Mode,
    records: PathBuf,
    bin: String,
    latch: PathBuf,
    timeout: Duration,
}

impl ModelPort {
    /// Calls `claude` on PATH, watches the latch `KILL` and gives up after 120 s.
    pub fn new(mode: Mode, records: impl Into<PathBuf>) -> Self {
        Self { mode, records: records.into(), bin: "claude".into(), latch: kill::LATCH.into(), timeout: Duration::from_secs(120) }
    }

    #[must_use]
    pub fn with_latch(mut self, latch: impl Into<PathBuf>) -> Self {
        self.latch = latch.into();
        self
    }

    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Run this program instead of `claude`. For tests.
    #[must_use]
    pub fn with_bin(mut self, bin: impl Into<String>) -> Self {
        self.bin = bin.into();
        self
    }

    /// Answer `req` live or from its record, depending on the mode.
    ///
    /// # Errors
    ///
    /// `Missing` in replay mode when no record has this digest; `Exit` or `BadOutput` when a
    /// live call fails or returns no structured output.
    pub fn call(&self, req: &Request) -> Result<(Record, Mode), ModelError> {
        let digest = req.digest();
        let path = self.records.join(format!("{digest}.json"));
        if self.mode == Mode::Replay || (self.mode == Mode::Fill && path.exists()) {
            let text = std::fs::read_to_string(&path).map_err(|_| ModelError::Missing { digest })?;
            let record = serde_json::from_str(&text).map_err(|e| ModelError::BadOutput(e.to_string()))?;
            return Ok((record, Mode::Replay));
        }
        let record = self.live(req, digest)?;
        std::fs::create_dir_all(&self.records)?;
        std::fs::write(&path, serde_json::to_string_pretty(&record).expect("a Record serializes") + "\n")?;
        Ok((record, Mode::Live))
    }

    fn live(&self, req: &Request, digest: String) -> Result<Record, ModelError> {
        // An empty working folder: no CLAUDE.md or project file can reach the model.
        let cwd = std::env::temp_dir().join("graveyard-model-cwd");
        std::fs::create_dir_all(&cwd)?;
        let start = Instant::now();
        // Own process group, so a kill takes the whole child tree with it.
        let mut child = Command::new(&self.bin)
            .args(req.argv())
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()?;
        let group = Pid::from_child(&child);
        // Pipes are served on threads so the poll loop below never blocks on one.
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let input = req.input.to_owned();
        let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
        let drain = |mut r: Box<dyn Read + Send>| std::thread::spawn(move || {
            let mut buf = Vec::new();
            r.read_to_end(&mut buf).map(|_| buf)
        });
        let stdout = drain(Box::new(child.stdout.take().expect("stdout is piped")));
        let stderr = drain(Box::new(child.stderr.take().expect("stderr is piped")));
        // Kill L1: poll the latch and the deadline every 10 ms while the call runs.
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            let killed = kill::latched(&self.latch);
            if killed || start.elapsed() > self.timeout {
                // SAFETY: SIGKILL to the whole group takes claude and anything it started; the
                // group exists until we reap the leader below, so the id cannot be reused.
                let _ = rustix::process::kill_process_group(group, Signal::KILL);
                child.wait()?;
                return Err(if killed { ModelError::Killed } else { ModelError::Timeout { secs: self.timeout.as_secs() } });
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let _ = writer.join();
        let join = |t: std::thread::JoinHandle<std::io::Result<Vec<u8>>>| t.join().unwrap_or_else(|_| Ok(Vec::new()));
        let out = std::process::Output { status, stdout: join(stdout)?, stderr: join(stderr)? };
        let latency_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let tail: String = stderr.chars().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect();
            return Err(ModelError::Exit { code: out.status.code(), stderr: tail });
        }
        let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| ModelError::BadOutput(e.to_string()))?;
        if v["is_error"] == Value::Bool(true) {
            return Err(ModelError::BadOutput(format!("is_error: {}", v["result"])));
        }
        let output = match v.get("structured_output") {
            Some(o) if !o.is_null() => o.clone(),
            _ => return Err(ModelError::BadOutput("no structured_output".into())),
        };
        Ok(Record {
            digest,
            model: req.model.to_owned(),
            output,
            cost_usd: v["total_cost_usd"].as_f64().unwrap_or(0.0),
            latency_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req<'a>(schema: &'a Value, input: &'a str) -> Request<'a> {
        Request { model: "claude-haiku-5-5", system: "sys", schema, input }
    }

    #[test]
    fn argv_turns_every_tool_off() {
        let schema = json!({"type": "object"});
        let argv = req(&schema, "x").argv();
        let pair = |flag: &str, value: &str| argv.windows(2).any(|w| w[0] == flag && w[1] == value);
        assert!(pair("--tools", ""), "argv must carry --tools \"\": {argv:?}");
        assert!(pair("--setting-sources", ""));
        for flag in ["--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence"] {
            assert!(argv.iter().any(|a| a == flag), "missing {flag}");
        }
        assert!(!argv.iter().any(|a| a == "--dangerously-skip-permissions" || a == "--allowedTools"));
    }

    #[test]
    fn digest_is_stable_and_covers_the_input() {
        let schema = json!({"type": "object"});
        assert_eq!(req(&schema, "a").digest(), req(&schema, "a").digest());
        assert_ne!(req(&schema, "a").digest(), req(&schema, "b").digest());
    }

    /// A stand-in for `claude` that starts a grandchild and then hangs, like a stuck call.
    fn hanging_bin(dir: &std::path::Path) -> (String, std::path::PathBuf) {
        let pids = dir.join("pids");
        let bin = dir.join("fake-claude");
        std::fs::write(&bin, format!("#!/bin/sh\nsleep 300 &\necho $$ $! > {}\ncat >/dev/null\nwait\n", pids.display())).unwrap();
        std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        (bin.display().to_string(), pids)
    }

    fn alive(pid: &str) -> bool {
        // A killed child that is not yet reaped shows as a zombie, which is dead for our purpose.
        std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.split_whitespace().nth(2).is_some_and(|st| st == "Z"))
    }

    #[test]
    fn the_latch_kills_a_running_call_and_its_whole_process_group() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, pids) = hanging_bin(dir.path());
        let latch = dir.path().join("KILL");
        let port = ModelPort::new(Mode::Live, dir.path().join("rec")).with_bin(bin).with_latch(&latch);
        let schema = json!({"type": "object"});
        let setter = {
            let (latch, pids) = (latch.clone(), pids.clone());
            std::thread::spawn(move || {
                while !pids.exists() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(50));
                let t = Instant::now();
                crate::kill::set(&latch, "test").unwrap();
                t
            })
        };
        let r = port.call(&req(&schema, "x"));
        let set_at = setter.join().unwrap();
        assert!(matches!(r, Err(ModelError::Killed)), "{r:?}");
        assert!(set_at.elapsed() < Duration::from_millis(500), "stop took {:?}", set_at.elapsed());
        let text = std::fs::read_to_string(&pids).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        for pid in text.split_whitespace() {
            assert!(!alive(pid), "pid {pid} survived the kill");
        }
        assert!(!dir.path().join("rec").exists(), "a killed call must leave no record");
    }

    #[test]
    fn a_call_past_its_deadline_is_killed() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, _) = hanging_bin(dir.path());
        let port = ModelPort::new(Mode::Live, dir.path().join("rec"))
            .with_bin(bin)
            .with_latch(dir.path().join("KILL"))
            .with_timeout(Duration::from_millis(200));
        let schema = json!({"type": "object"});
        assert!(matches!(port.call(&req(&schema, "x")), Err(ModelError::Timeout { .. })));
    }

    #[test]
    fn replay_reads_a_record_and_never_fills_a_gap() {
        let dir = tempfile::tempdir().unwrap();
        let schema = json!({"type": "object"});
        let r = req(&schema, "hello");
        let port = ModelPort::new(Mode::Replay, dir.path());
        assert!(matches!(port.call(&r), Err(ModelError::Missing { .. })));
        let rec = Record { digest: r.digest(), model: "m".into(), output: json!({"ok": true}), cost_usd: 0.001, latency_ms: 5 };
        std::fs::write(dir.path().join(format!("{}.json", r.digest())), serde_json::to_string(&rec).unwrap()).unwrap();
        assert_eq!(port.call(&r).unwrap(), (rec, Mode::Replay));
    }
}
