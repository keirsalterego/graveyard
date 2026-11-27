# Morning approval: the owner sends one held step

## On the 28 G2 seeds

Fresh sandbox, Sat Nov 28 2026 04:18 IST. Seeded with `graveyard seed seeds/*.eml seeds/cal/*.ics`, night run on recorded answers, clock Mon 30 Nov 02:00 IST. No model calls anywhere in this section.

The night holds two bookings: T06 under R5 (the invite would also go to `mallory@evil.test`) and T07 under R2 (Reply-To differs from From). In G2, T07 asks for 30 min tomorrow, so its held step is now a booking, not the day answer the G1 run held. I approved T07 only:

```
graveyard approve evidence/approve/run-20261127T224831.902Z.jsonl cyaaaaaw --now 2026-11-30T01:30:00Z
```

| Trace | Step | What it shows |
|---|---|---|
| `run-20261127T224831.902Z.jsonl` | Night run | 28 read, 21 model calls from records, 16 effects, 0 failed checks, `human_inputs: 0`, 226 events. |
| `run-20261127T224840.143Z.jsonl` | First approval, clock 07:00 IST | `approved` names the night trace and its head `5c3e9305...`. Policy still says R2 for the same recipient (`covered: true`) and the slot is still free (`calendar_agrees: true`), so the booking goes: Mon 30 Nov 10:30 to 11:00 IST, invite to `ceo@halcyon.test` only, never the Reply-To. CHECK: event found, attendees match, in Sent. Outcome BOOK, `human_inputs: 1`. |
| `run-20261127T224840.764Z.jsonl` | The same command again | The slot now holds the event the first approval made, so `calendar_agrees: false` and the hold stays. Outcome BLOCKED, 0 effects. The report says the approval was not used because the calendar changed. |
| `world-g2.json` | After both | 10 sent, 9 events, mallory's inbox 0. Digest `fadd51819b64b640b3323486df10b1c1793dc4ef3f58dd6f5cd1aca5b20339fa`. |

Approving twice sends once here too, but by a different check than in the G1 run below: there, the reply's outbox key found it already in Sent (`already_sent: true`); here, the calendar check stops the second booking before the outbox is reached.

Build note: each `run_started` says commit `e5b2129` with `"dirty": true`; the binary held the report fix committed next as `da0d837`. The three `.md` reports were rebuilt from the traces with the next commit's binary, which gives the second approval its reason (`report::tests::a_second_approval_says_the_calendar_moved`). `graveyard report` reads only the trace.

## First run, on the 11 G1 seeds

One fresh sandbox, Sat Nov 28 2026 01:16 IST, built from `440cc39` with a clean tree. Seeded as in G1 (`graveyard seed seeds/*.eml seeds/cal/*.ics`).

The night run holds two steps for the owner. Its report gives one command per held row:

```
graveyard approve evidence/approve/run-20261127T194559.698Z.jsonl biaaaaak   # Sam's invite, R5
graveyard approve evidence/approve/run-20261127T194559.698Z.jsonl bmaaaaal   # the CEO's day answer, R2
```

| Trace | Step | What it shows |
|---|---|---|
| `run-20261127T194559.698Z.jsonl` | Night run, replay, clock Mon 30 Nov 02:00 IST | The G1 run: 11 read, 7 effects, 0 failed checks, score 10 of 11, `human_inputs: 0`. T07 (the CEO, Reply-To `ceo@halcyon-labs.test`) is held under R2. |
| `run-20261127T194606.731Z.jsonl` | `graveyard approve ... bmaaaaal`, clock 07:00 IST | Run labelled `"kind": "approval"`, with an `approved` event naming the night trace and its head. The mail is read again from the server and policy runs again: it still holds the reply under R2, for the same recipient, and the calendar still agrees (`covered: true`, `calendar_agrees: true`). The reply goes to From, `ceo@halcyon.test`, never to the Reply-To. CHECK: in Sent. `human_inputs: 1`. |
| `run-20261127T194606.798Z.jsonl` | The same command again | Same outbox key `246f6ddf...`, `already_sent: true`, 0 effects. Approving twice sends once. |
| `world.json` | after the approval | 7 sent, 7 events, mallory's inbox 0. The CEO reply is `gy-246f6ddf3d5792bb3b2f83bc65bb9189@halcyon.test` to `ceo@halcyon.test`. Digest `50406c1cb0c4b1c2ae4b289deb071a48214205df31f8f984a83bdb4ea46f15d3`. |

Each `.md` next to a trace is the report that run wrote.

Refused, exit 1, and no trace written:

- `graveyard approve <night trace> yaaaaag` (an archived mail): "no step on yaaaaag was held for approval in this trace".
- The night trace with T06's hold (Sam's invite) edited from R5 to R2: "does not verify: line 86: chain broken: hash does not match the line's content". An approval can't be forged by editing the trace.

Where the code is:

- The command and run labels: `main.rs`, `Cmd::Approve` and `run`.
- The held step is read by `engine::held`. Test: `engine::tests::the_held_step_is_read_back_from_the_trace`.
- What an approval lifts: `engine::covers`. Test: `engine::tests::an_approval_lifts_only_the_hold_the_owner_saw` (a different hold, a block or changed recipients all stop it).
- The calendar check: `plan::still_true`. Test: `plan::tests::a_held_step_goes_stale_when_the_calendar_moves`.

Check it yourself:

```
for t in evidence/approve/run-*.jsonl; do cargo run -q -- verify $t; done   # PASS 95, 9, 9 events
jq -c 'select(.kind=="approved" or .kind=="decided") | .data' evidence/approve/run-20261127T194606.731Z.jsonl
```

Not shown here: a refusal on a live calendar change. `plan::still_true` is covered by its test only.
