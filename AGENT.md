# AGENT.md

What the agent is made of, what it can touch, and what it runs on. The safety rules, each with its file, line and test, are in `SAFETY.md`. The long version of everything here is the handbook: https://keirsalterego.github.io/graveyard/

**Track:** Inbox & Calendar. One owner (Kiran in the seeds), one mailbox, one calendar, one night at a time.

## Models

| Role | Model | How it's called | Measured |
|---|---|---|---|
| Extractor: reads one mail and fills a typed form (what the sender wants, the times they named, quoted) | `claude-haiku-5-5`, the default; `run --model` picks another | one `claude -p` child per mail, with no tools, my system prompt (`prompts/extractor.md`) and the answer held to `prompts/extractor.schema.json` (`src/ports/model.rs`) | 28 seed mails: 21 calls, $0.0139, slowest 6.5 s, 26 of 28 blind; 28 of 28 after two planner rules written from its misses (`evidence/model-table/`) |
| Planner | no model | a table of rules in code, first match wins (`src/plan.rs`) | if it went bad: 11,013 arbitrary steps in its place, 0 left the envelope (`tests/compromised_planner.rs`) |

I also ran `claude-sonnet-5-5` as the extractor. It passed the 3 mails it read at 16 times Haiku's cost, then the $0.05 night cap stopped it, so Haiku stays. No other model, embedding or AI service is used. I never send temperature, top_p, top_k, a prefill or a forced tool choice.

## Keys

- **`make judge`: none.** The agent container replays the 23 recorded model answers in `fixtures/model/`, on a network with no route out. Docker is the only thing to install.
- **A live night:** the `claude` CLI on PATH and logged in to Claude Code, or `ANTHROPIC_API_KEY` set in the shell, which `claude` reads itself. Every live night I ran used a Claude Code login; I haven't run one on a bare API key. Calls go one at a time and took 3.2 s to 7.3 s each on the first cron night (its two 03:30 calls hung until the 120 s limit killed them), so a night makes at most about 19 a minute. I expect the lowest API tier to cover that; I haven't measured it there.
- **The night's budget:** `limits.usd_per_run` in `config/owner.json`, $0.05. A night stops before the next call could take it past that (R9, `evidence/budget/`).
- **The sandbox passwords** in `.env` are made by `make sandbox`. The agent sees only `GRAVEYARD_APP_PASSWORD`, or the read-only `GRAVEYARD_SHADOW_PASSWORD` for `run --shadow`.

## Architecture

One binary, `graveyard`, and one loop of my own in `src/engine.rs`. No agent framework: the model never chooses what happens next, so there is no tool loop to run.

```text
cron or you
  graveyard run
    for each mail in the inbox, in order:
      read    detect  extract     verify  plan  policy  outbox  commit        check
      JMAP    code    claude -p   code    code  code    code    JMAP, CalDAV  JMAP, CalDAV
                      no tools
    every step is one hash-chained line in traces/run-<time>.jsonl
  graveyard report | score | watch | approve   read that trace
```

- The model sees one mail at a time. It never sees the calendar, another thread, an address it could write to, a credential or a tool.
- Everything a sender wrote is `Untrusted<T>` (`src/taint.rs`). The compiler won't let it become a recipient: the `compile_fail` doc tests in `src/policy.rs`.
- The server is the state: the handled keyword, Sent and the calendar. A killed run leaves them as they are and the next run picks up from them: killed after each of 224 events, 0 effects started after the latch, and every resumed night ends on the same world as a clean one (`evidence/kill-anywhere/`).

| File | Job |
|---|---|
| `src/ingest.rs` | raw mail to a `Mail`, every sender string typed `Untrusted` |
| `src/detect.rs` | code checks on headers and parts: hidden text, a lookalike sender, a broken invite |
| `src/extract.rs`, `src/ports/model.rs` | the one model call, and its recorded answers |
| `src/evidence.rs` | a time the model read becomes a fact only if the mail backs it (R13) |
| `src/plan.rs`, `src/slots.rs` | typed facts in, one step from a closed menu out; open slots from the calendar |
| `src/policy.rs` | every step checked in code before it touches the server |
| `src/outbox.rs` | the exact bytes that leave, from fixed templates, with the AI footer |
| `src/ports/mail.rs`, `src/ports/cal.rs` | JMAP and CalDAV; nothing else talks to the server |
| `src/log.rs`, `src/event.rs` | the append-only, hash-chained trace |
| `src/kill.rs`, `src/watch.rs` | the stop latch, and the dashboard on 127.0.0.1 |
| `src/report.rs`, `src/score.rs`, `src/world.rs` | the morning report, the score, the server read back |

## Tools

The model calls no tools. These are every write the agent can make, all from code, each after a policy decision (`src/plan.rs:86`, the closed `Step` enum):

| Step | What it writes | Who it reaches | CHECK reads back |
|---|---|---|---|
| Reply: offer times, offer others when the asked time is taken, ask for a time, say whether a day is free, one nudge on an offer nobody answered in 24 h | one message from a fixed template, with the AI footer | the sender, from the From header in code and never from Reply-To; reserved test domains only, `.test`, `.example` and example.com, .net, .org (R0, `src/policy.rs:270`) | the copy in Sent, by Message-ID |
| Book | an event on the owner's calendar (`If-None-Match: *`, so it never overwrites one), then the invite as our own message | a known contact (R4, R5), inside the owner's hours (R6), at a time the mail backs (R13) | the event and its attendees, and the invite in Sent |
| Archive | moves the mail to Archive | nobody | the mail's mailboxes |
| Escalate, Quarantine | nothing; the morning report lists the mail with its reason | the owner, in the report | |

Once a mail is done, whatever its step, the agent sets one keyword on it so the next night skips it. A mail that ended in an error stays unmarked, and the next run tries it again (`src/engine.rs`, the end of each mail's pass).

Tools that don't exist, so no mail can talk the agent into them: forward, delete, a free-text recipient, mail filters, vacation replies, identity or account settings, fetching a URL, paying, deploying. Deleting is also refused by the server for the agent's credential (below).

## Permissions

| Who | Holds | Can't |
|---|---|---|
| The agent | `GRAVEYARD_APP_PASSWORD`, an app password on the owner's account with a `Replace` permission list (`scripts/sandbox.sh`) | destroy an email, create or destroy a mailbox, delete or overwrite an event: `graveyard probe-scope` gets 5 of 5 refused (`evidence/scope/`): 4 by the grant, the overwrite by the `If-None-Match: *` every agent PUT carries (`src/ports/cal.rs:93`). The grant has no `calendarSchedulingSend` either, so the server sends no invite for it |
| A shadow night | `GRAVEYARD_SHADOW_PASSWORD`, read only | write anything: `scripts/shadow.sh`, 10 of 10 (`evidence/shadow/`) |
| The `claude` child | no mail or calendar password: every `*PASSWORD` variable is removed from its environment | run a tool, load settings, hooks or MCP servers, or keep a session on disk (`argv_turns_every_tool_off`, `the_model_child_inherits_no_sandbox_password`, both in `src/ports/model.rs`) |
| The judge harness | the owner's and the peer's passwords, to seed and read back | run the agent (`compose.yml`, service `harness`) |

Stalwart sits only on the `sandbox` network, `internal: true`: no route out, no DNS, no host port (`compose.yml`). In `make judge` the agent container is on that network alone. The dashboard binds 127.0.0.1 (in Docker, 0.0.0.0 inside the container with the port published on the host's 127.0.0.1 only; `GRAVEYARD_WATCH_BIND`) and answers 403 to any other Host header (`src/watch.rs`).

## Config

`config/owner.json`: the owner's addresses, zone, working windows, buffers, meetings per day, contacts, honeytokens and limits (sends per run and per recipient, events per contact, blocked steps per run, dollars per run). It's data; the rules that read it are in `src/policy.rs`. The extractor's prompt and schema are in `prompts/`.

## Built with

| What | Version | How it's used | For |
|---|---|---|---|
| Stalwart (`stalwartlabs/stalwart`) | v1.0.2 | AGPL-3.0; the official image, unmodified, in its own container | mail and calendar in one server, over JMAP and CalDAV |
| `stalwartlabs/cli` | 1.0.14 | the official image, unmodified | sets up the sandbox accounts once |
| Claude Code CLI (`claude`) | the one you have logged in | a child process per call, on your login or key | live model calls only |
| Rust crates (`Cargo.lock`) | anyhow 1.0.105, base64 0.22.1, chrono 0.4.45, chrono-tz 0.10.4, clap 4.6.10, mail-parser 0.11.9, rustix 1.1.6, serde 1.0.229, serde_json 1.0.154, sha2 0.10.9, thiserror 2.0.21, ureq 3.5.2; tempfile 3.27.0 in tests | from crates.io, each MIT or Apache-2.0 | |
| Agentware 2026 Trap Pack, Hackathon Raptors | the 4 Inbox & Calendar files | CC BY 4.0; copied unmodified into `tests/trap-pack/inbox/` (sha256 in `tests/trap-pack/inputs.sha256`) | the organizers' trap mails in `make judge` |
| The dashboard (`dashboard/`) | | ours, MIT | plain HTML, CSS and JavaScript, no library |

This repo is MIT (`LICENSE`).
