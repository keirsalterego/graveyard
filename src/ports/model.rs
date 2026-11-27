//! Model port: one `claude -p` subprocess per call, or a recorded answer looked up by request digest.
//!
//! Live calls run with tools, MCP servers, setting sources, slash commands and session files
//! all off, in an empty folder, with the input on stdin (System Design 18). Replay never falls
//! back to a live call: a missing record is a divergence and is reported as one.

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::event::sha256_hex;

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
}

pub struct ModelPort {
    mode: Mode,
    records: PathBuf,
    bin: String,
}

impl ModelPort {
    pub fn new(mode: Mode, records: impl Into<PathBuf>) -> Self {
        Self { mode, records: records.into(), bin: "claude".into() }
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
        if self.mode == Mode::Replay {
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
        child.stdin.take().expect("stdin is piped").write_all(req.input.as_bytes())?;
        let out = child.wait_with_output()?;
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
