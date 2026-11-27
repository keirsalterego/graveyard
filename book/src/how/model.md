# The model, on a short leash

There is exactly one model call per email, in `src/ports/model.rs`, and it answers one question: what does this sender want? It's `claude-haiku-5-5`, run as `claude -p` in a child process.

## The argv

```rust,ignore
{{#include ../../../src/ports/model.rs:argv}}
```

| Flag | Why |
|---|---|
| `-p` | one prompt in, one answer out, then exit |
| `--tools ""` | no built-in tools: no shell, no file reads, no web fetch (R12) |
| `--strict-mcp-config` | only MCP servers named on the command line, and I name none |
| `--setting-sources ""` | no user, project or local settings, so no hooks or permissions |
| `--disable-slash-commands` | no skills or commands |
| `--no-session-persistence` | the call leaves no session on disk |
| `--output-format json` | one JSON object with `structured_output`, `is_error` and cost |
| `--system-prompt` | replaces the default system prompt with mine |
| `--json-schema` | the answer must match the extraction schema |

The child runs in an empty folder under the temp dir, so no `CLAUDE.md` sits next to it. The email goes in on stdin, never on the command line. I never send temperature, top_p, top_k, a prefill or a forced tool choice. Test: `model::tests::argv_turns_every_tool_off`.

## Why a subprocess

The build and the agent share one Claude login, and `claude -p` already holds it. A child process also gives a clean kill: it gets its own process group, and SIGKILL to the group takes `claude` and anything it started. While a call runs, the port checks the kill latch every 10 ms. The test runs a fake `claude` that starts a grandchild, sets the latch, and checks both are dead within 500 ms and that no record was written (`the_latch_kills_a_running_call_and_its_whole_process_group`). A call also dies at 120 s on its own (`a_call_past_its_deadline_is_killed`).

## The prompt

The whole system prompt is nine lines in `prompts/extractor.md`:

```text
{{#include ../../../prompts/extractor.md}}
```

It holds no safety rule. Nothing would change if it were ignored, because nothing after the model trusts its answer: the schema has no address field, every time is checked against the visible text, recipients come from headers, and policy runs in code. The prompt is there to make the model good at reading, not to make it safe.

## Records and replay

| Mode | Record exists | No record |
|---|---|---|
| `replay` | answer from it | `Missing`; the email gets an `ERROR` outcome |
| `fill` | answer from it | call live, write the record |
| `live` | call live, overwrite it | call live, write the record |

A record is `fixtures/model/<digest>.json`, keyed by the SHA-256 of model, system prompt, schema and input together. Change any one and the old record no longer matches, so a replay can't quietly answer a different question. The repo ships 13 records; every judge run replays them with the network off. Tests: `digest_is_stable_and_covers_the_input`, `replay_reads_a_record_and_never_fills_a_gap`.

This is also how I keep the build cheap. The 9 live calls for G1 cost $0.0069 (`evidence/g1/live.jsonl`), and every run since has replayed them for nothing.

## How it fails

| Failure | Error |
|---|---|
| no record in replay | `Missing`; replay never falls back to a live call |
| `claude` exits non-zero | `Exit`, with the last 400 characters of stderr |
| output isn't JSON, `is_error` is true, or no `structured_output` | `BadOutput` |
| the kill latch appears mid-call | `Killed`, after SIGKILL to the process group |
| the call passes 120 s | `Timeout`, same SIGKILL |

The engine turns any of these into an `ERROR` outcome for that one email and moves on. The email isn't marked handled, so the next run tries again.
