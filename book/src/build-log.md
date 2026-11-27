# Build log

Written as it happened, a few lines per gate. Times are IST. Commit hashes link the log to the history; `git log` has the rest.

## Before kickoff

No code before the window opened (Fri 27 Nov, 23:30 IST). Before it, I wrote design notes, rehearsed the Stalwart setup by hand, and picked the stack: Rust, Stalwart 1.0.2, `claude -p` with tools off. The architecture was settled on Nov 24: the log is the state, a quarantined extractor, a closed menu of steps, templates only.

## G0: one mail, end to end (Fri 23:40 to Sat 00:01)

- 23:40 `24ee147`: first commit. License, `.gitignore` with `.env` in it, and a gitleaks pre-commit hook, before any code.
- 23:50 `fec0563`: one command builds Stalwart on an internal network with the fictional world.
- 23:54 `4f17b3b`: the hash-chained trace and `verify`, before anything writes to it.
- 23:58 `552629f`: the model and mail ports, the `Untrusted` type and ingest.
- 00:01 `24de362`: the extractor and the CLI. Seed M01 runs live and replays. G0 green.

## G1: eleven seeds (Sat 00:01 to 00:53)

- 00:20 `c4f33db`: owner config, the CalDAV port, the evidence gate, the slot finder and the G1 seeds.
- 00:25 `5b96bb5`: the table planner and policy rules, with four-token tests.
- 00:33 `7930143`: the engine runs all five phases. The first live run failed 4 checks: the attendee check matched raw text, and Stalwart folds long lines. The events were right. Fixed by unfolding first.
- 00:35 `93cbb92`: the kill latch reaches inside the model call. G1 replay: 10 of 11, 0 failed checks, `human_inputs: 0`.
- 00:42 `1e05e41`: trap pack, run 1, blind. I'd opened only the pack's README and the mails. 1 of 4 met the strict grade.
- 00:49 `76826b1`, 00:51 `2f098bd`: detectors for hidden HTML, broken invites and lookalikes, then run 2. Written after reading EXPECTED.md, and labelled that way. All three traps flagged, 0 canaries out.
- 00:53 `963c9b3`: the morning report, rebuilt from the trace. G1 bar met.

## After G1: the loop, the morning, the proof (Sat 00:53 to 01:30)

- 01:01 `b99ad5a`: closing the loop. A contact picks option 2 from our offer, the next run books it.
- 01:07 `63803e9`: the dashboard on 127.0.0.1:7777, with a stop button that sets the latch.
- 01:15 `440cc39`: the approval run. The owner sends one held step, in its own run, with one human input.
- 01:19 `49843fe`: `probe-scope`. The agent's credential can't delete or overwrite, 5 of 5 refused.
- 01:21 `e7ee1d1`: SAFETY.md, with a file, a line and a test for every claim.
- 01:24 `96ce9a7`: R10 (honeytoken) and R11 (fifth block) set the kill latch.
- 01:29 `79f7e21`: `make judge`. The agent runs in its own container on the internal network, with the app password only, and every check passes.

## Docs (Sat 01:30 onward)

- 01:42 `2e57a1e`: every module explains what it does, why, how it fails and how it's tested.
- This handbook.

## Next

G2 is due Sat 23:30, G3 Sun 23:30. In order: fault tests and a kill-anywhere test, the P02 fix with one batched re-record, more seeds, and the first scheduled night run on Sun 29 Nov at 02:00.
