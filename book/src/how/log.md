# The log is the state

Every run writes one file, `traces/<run_id>.jsonl`, one event per line. It is the only record of what the run did, and everything else is built from it: the morning report, the dashboard, the score, the approval run. If a claim about a run can't be read off its trace, I don't make it.

## One line

```json
{"seq":10,"ts":"2026-11-27T19:59:45.320Z","run_id":"run-20261127T195945.303Z",
 "phase":"check","kind":"checked",
 "data":{"detail":{"attendees_match":true,"event_found":true,"in_sent":true},"email_id":"eaaaaab","ok":true},
 "prev_hash":"3dfcfee1200043c9e2e1c7e2e013d0e33bc31ded6185798529903adaf32bd14b",
 "hash":"d9d1c3b94a90965cca4bd6b982311788f82ba0544e167c095e70688c90de1aac"}
```

`seq` counts from 0. `phase` is one of trigger, plan, act, check, report. `kind` says what happened, and `data` holds the details. [Trace events](../reference/events.md) lists every kind.

## The chain

`hash` is SHA-256 over the line's canonical JSON with the `hash` field left out: keys sorted, no whitespace. `prev_hash` is the previous line's `hash`; the first line uses 64 zeros.

```rust,ignore
{{#include ../../../src/event.rs:hash}}
```

So the lines form a chain:

```text
line 0  {seq:0, prev_hash:000..0,  hash:a1f3..}   run_started
line 1  {seq:1, prev_hash:a1f3..,  hash:7c02..}   calendar_read
line 2  {seq:2, prev_hash:7c02..,  hash:e9b4..}   mail_read
```

Change one byte of line 40 and line 40's hash is wrong. Fix that hash and line 41's `prev_hash` no longer matches. You'd have to rewrite every line from 40 to the end, and the head hash printed at the end of the run, and committed with the evidence, would still differ.

`graveyard verify <trace>` walks the file and stops at the first break:

| Change | Where `verify` stops | Test (`tests/log_verify.rs`) |
|---|---|---|
| One byte edited | that line: hash does not match | `an_edited_line_fails` |
| A line dropped | the next line: `seq` skips | `a_dropped_line_fails` |
| Two lines swapped | the first of them: `seq` out of order | `reordered_lines_fail` |
| Edited and rehashed | the next line: `prev_hash` differs | `a_rehashed_edit_still_fails_on_the_next_line` |
| Empty file | `Empty` | `an_empty_trace_fails` |

`Trace::create` refuses to open a file that already exists (`create_refuses_an_existing_trace`), so a run can't append to an old trace.

This is tamper-evident, not tamper-proof. Whoever holds the file can rebuild every hash. That's why the head hash goes into the evidence README and the commit, and why an approval run records the night trace's head in its own `approved` event.

## Logged before it happens

Each effect writes three lines around it:

1. `decided`: the step, its recipients and the policy decision.
2. `effect_prepared`: the outbox key, the Message-ID, the subject and the body's hash.
3. The send.
4. `effect_committed`: whether it was already in Sent, and whether the event was created.
5. `checked`: what the server read back.

`append` calls `sync_data` before it returns. So after a power cut the trace shows every effect that might have happened, and the outbox key tells the next run whether it did. Nothing else needs to be stored: no database, no queue, no state file. The mail server is the record of what was sent, and the trace is the record of why.

## What is not in the trace

Mail bodies. The trace holds `blob_sha256` for each mail read and `body_sha256` for each message sent, so the exact bytes can be matched later, but a trace can be shared without sharing anyone's mail. The model's answer is stored as it came back, and its `quote`, `asks` and `summary` fields hold the sender's words. Everything that reads a trace treats those as data. The dashboard writes them with `textContent`, and the report shows them as text under "What senders wrote".
