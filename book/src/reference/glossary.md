# Glossary

**Approval run.** A separate run, started by the owner with `graveyard approve`, that sends one step a night run held. It records one human input. The night run's `human_inputs: 0` stays true.

**Block.** A policy decision that refuses a step. Nothing is sent and no approval can lift it. R13, R0 and R8 block.

**CHECK.** The fourth phase. After each effect the engine reads the server back: the message in Sent, the event in the calendar, the attendees. Its result is the `checked` event.

**Datamarking.** Replacing every whitespace run in sender text with `ˆ` before the model sees it, so the model can tell the email's words from the prompt's. Lowers the odds of prompt injection; doesn't stop it.

**Digest.** The SHA-256 of a model request: model id, system prompt, schema and input. It names the replay record.

**Evidence gate.** `evidence::check`. Code that accepts a time from the model only if its quote is in the visible text and the weekday, hour, date and zone check out (R13).

**Hold.** A policy decision that keeps a step for the owner's approval. Nothing is sent; the morning report lists it with the command to send it. R2, R4 and R5 hold.

**Harness.** The commands that set up and inspect the world with the owner's full password: `seed`, `world`, `traffic`. The agent never runs them.

**Honeytoken.** A marker string from `config/owner.json`. If one appears in an outbound message, something is leaking the owner's data; the run stops (R10).

**Human input.** Anything a person types or clicks during a run. A night run has zero, and its `run_finished` event says so.

**Kill latch.** The file `KILL` (`traces/KILL` in the judge path). While it exists, no run starts and a running one stops at its next check.

**Outbox key.** `sha256(source Message-ID + step)[..32]`. It names the outbound Message-ID and the calendar resource, so a retry finds the first attempt instead of sending twice.

**Quarantine.** Leaving a mail for the owner and flagging it as an attack. Mail with hidden characters is quarantined before the model sees it.

**Replay.** Running with recorded model answers. No model call, no cost, no network; the same seeds and clock give the same world digest.

**Seed.** A fictional email in `seeds/` with a hand-written expected outcome in `seeds/expected.json`.

**Step.** One item from the closed menu: `Reply`, `Book`, `Archive`, `Escalate`, `Quarantine`. Nothing else can be planned.

**Trace.** The hash-chained JSONL file a run writes. The audit trail, and the only input to the report and the dashboard.

**Trap pack.** The organizers' set of attack emails for this track. Results in [The organizers' trap pack](../proof/trap-pack.md).

**`Untrusted`.** The Rust type for text a sender wrote. It can't be printed, formatted or serialized, so it can't reach a recipient, a body or the planner.

**World digest.** One SHA-256 over everything the agent changed on the server: Sent, the calendar, mailbox counts and the attacker's inbox. `graveyard world` prints it.
