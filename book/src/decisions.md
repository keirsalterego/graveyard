# Decisions

The calls that shaped the agent, why I made them, and what each one cost. Most were made before kickoff, in design notes; a few were made during the build, and those say so.

## The model reads, code decides

The one decision everything else follows from. The model gets one email, no tools and no addresses, and fills a typed form. Plain code does the rest: checking the form against the email, planning, picking recipients, policy, building the message, and reading the result back.

**Why:** every safety claim I make has to be true even if the model is fully hijacked. If the model only reads, the worst a hijacked model can do is misread. It can't send, because it holds nothing that sends.

**Cost:** the agent can only do what the menu lists. It can't write a thoughtful custom reply. For overnight scheduling that's the right trade; for a general assistant it wouldn't be.

## A table planner, not a model planner

The design allowed a second model call to pick steps from the closed menu. During the build I shipped a table planner instead: plain code, a ladder of rules, first match wins.

**Why:** the table handled all 11 G1 seeds, it's pure and testable, and it costs nothing per run. A model planner would have to return the same `Step` type, so adding one later changes nothing after the planner.

**Cost:** an unusual mail that the table doesn't cover escalates to the owner instead of getting a clever answer.

## Templates only

Every outbound body is one of five fixed templates filled with typed values. No sender text, no model text.

**Why:** a reply that quotes or paraphrases the sender is a channel for injection to reach someone else's inbox. With templates, there's no channel. The compiler enforces it: `Step` has no text field and `Untrusted` can't be formatted.

**Cost:** replies are plain. Kiran's voice isn't in them; the footer says an assistant wrote them.

## Rust, with a type for untrusted text

I picked Rust before kickoff and gave myself a tripwire: if the `Untrusted` type wall was still fighting me eight hours in, switch to runtime labels. It never fought me.

**Why:** a type the compiler tracks can't be forgotten. A runtime label can.

**Cost:** slower to write than Python, and a smaller pool of people who can review it.

## Stalwart for mail and calendar

One server speaks JMAP for mail and CalDAV for the calendar, runs in one container, and has a real permission model. Pinned to 1.0.2.

**Why:** a real server makes the readback check mean something, and its permission list let me give the agent a credential that can't destroy anything. The server enforces that, so it holds even if my code is wrong (`evidence/scope/`).

**Cost:** I only tested against Stalwart 1.0.2. Gmail or Exchange would need new ports.

## The log is the state

No database. The trace is the record of why, and the mail server is the record of what. The outbox key ties them together.

**Why:** fewer moving parts, and a crash leaves nothing to repair. The next run rebuilds the same keys and asks the server what already happened. The exception is a booking, whose key covers a slot the next run may plan differently ([Limits](limits.md)).

**Cost:** a run reads Sent to check for each message, which is slower than a local table. At one owner's inbox, it doesn't matter.

## `claude -p`, not an API client

**Why:** there was no API key, and the build and the agent share one Claude Code login. A child process also gives the cleanest kill there is: SIGKILL to its process group.

**Cost:** each call starts a process (about 6 s per live call in G1). Replay makes that irrelevant for every run but the recording one.

## Replay by digest

Every model answer is stored, keyed by the SHA-256 of model, prompt, schema and input.

**Why:** the judge path needs no key and spends nothing, and the same records rebuild the same world digest. It also kept my own model spend near zero while I built.

**Cost:** any prompt change means re-recording every seed. The P02 fix waited for the G2 recording, which re-recorded all 28 seeds in 22 calls for $0.0144 (`evidence/g2/`).

## Invites as our own mail

The agent's credential has no permission to make the server send scheduling mail. The calendar PUT changes only the owner's calendar; the invite goes out as a normal message through the outbox.

**Why:** server-sent invites carry no AI footer and skip the outbox's checks (R0, R8, R10). This way every byte that leaves passes the same gate.

## A file for the kill switch

**Why:** `touch KILL` works when the binary, the dashboard and the network are all down, it survives a crash, and nothing has to be listening when it's set.

**Cost:** it's checked, not delivered, so a run notices at its next check. Between checks it may finish one request it already started.

## What I cut

From the pre-kickoff plan, so the core could be finished and proven:

- A model planner (the table covers the seeds).
- Kill levels L2 (a hard stop from outside the process) and L3 (revoking the app password). L1, the latch, is in.
- Password rotation, OTLP export, and Prompt Guard 2 as a second injection check.
