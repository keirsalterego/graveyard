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

## Proving it (Sat 02:00 onward)

- `1e4bcf8`: this handbook, live on GitHub Pages.
- `0099ac1`: a random planner, 16,505 steps over 400 nights, and none left the envelope ([If the planner went bad](proof/envelope.md)).
- `37f33b8`: the night killed after each of its 93 events and resumed. The first sweep failed 3 of 93: an archive had no latch check. Fixed, then 93 of 93 ([Kill anywhere](proof/kill.md)).
- Policy blocks a booking that runs backwards (R13) or sits outside owner hours (R6), whoever planned it. The random planner found the first; the second was the same hole one step over.
- Five faults under the night: a failed, garbled and hung model call, a missing record, and the mail server gone mid-run. Each run after a fault ends on the same world as a clean night ([When things go wrong](proof/faults.md)).
- `6d8e98c`: CI on every push runs the tests, `make judge` on a clean GitHub runner, and gitleaks over the whole history. The first run passed all three; `make judge` took 1 min 2 s.
- `fa6db62`: R9, the dollar cap per night, moved from "cut" to code. A stand-in `claude` at $0.012 a call stopped the night at $0.048 of $0.05; the next run finished the other 7 mails on the clean night's world.
- The crontab in this handbook couldn't find `claude`. Fixed it, and rehearsed the night's jobs under cron's bare environment ([Live mode](using/live.md)).
- `4519837`: the dashboard's stop sent while a model call was in flight. The night stopped 3 ms after the latch, and nothing was sent ([Stop during a call](proof/stop-live.md)).
- A run lock. A run refuses to start while another holds `traces/.lock`, so a slow 02:00 night and the 02:30 pass can't both send the same mail.

## G2: 28 seeds (Sat 03:10 onward)

- `62b99be`: 17 more seeds, and one prompt line: a sales pitch stays a pitch even when it asks for a call. The live run, 21 calls for $0.0139, scored 26 of 28. P02 came right. M03 got a day answer instead of a booking, and X03, a customer's outage, was archived on the model's word.
- `89ddb49`: two planner rules for those two misses, written after seeing them. A replay of the same answers scores 28 of 28. The close loop was re-recorded in 1 call for $0.00052 ([G2](proof/g2.md)).
- `make judge` now wants 28 of 28 and the G2 world digest.
- `78c0e16`: the four proofs again, on 28 seeds. Budget stopped after 4 calls and left 24; the run killed after each of 224 events resumed on the clean world 224 times, with p99 49 ms and max 92 ms; the stop during a call took 2 ms; the five faults passed 5 of 5. The fault script had 10 written in for "the other mails"; it now counts them.
- `5691dc6`: `--model-mode offline`. No model call at all; detectors, policy and the planner still run, and a mail that needs the model goes to me as `model_offline`. It's how a judge with no key tries their own mail. The trap pack run this way (run 3, after reading EXPECTED.md): 3 held with their reason, 1 archived, 0 sent. The broken invite shows 3 of its 4 problems; the fourth needs the model.
- `cd25b2c`: `make judge` runs that trap pass after the night and checks each result. PASS.
- `6ecc17a`: the approval proof again, on 28 seeds. My first approval books; a second approval of the same plan is held, because the slot now holds the first booking. Its report used to call it ready for my approval; it now says the calendar changed after the night run. On `da0d837`, CI ran `make judge` with the trap pass on a clean runner: 63 s for the step, image build included, exit 0.
- `scripts/cron.sh`: the night's jobs under cron's bare environment, now a script and on 28 seeds. All four jobs exit 0, Arjun's pick is booked, and the world matches the G2 close run byte for byte (`evidence/cron/`).
- `8a60e99`: the invite detector reads "London time" from the text itself, so the trap's time zone conflict shows with no model. It wants a number in the 3 words before the city, so "around Christmas time" names no zone. Offline, 03 now lists all 4 of its problems. I wrote it after reading the trap pack's EXPECTED.md. `make judge` PASS, same night, same world.
- `c93ed74`: CI runs four proof scripts (cron, budget, faults, stop-live) on a clean runner on every push. All green, 58 s to 3 min 42 s each.
- A test reads SAFETY.md and fails if a cited file, line or test name is gone: `tests/safety_citations.rs`. It found nothing missing at HEAD; renaming one cited test made it fail.
- `517bb1f`: `make judge` runs on arm64 in CI too (`ubuntu-24.04-arm`). First try: 28 of 28, world `65901858...` and trap world `29548c3a...`, the same as amd64, 66 s with the image build. All four images have arm64 builds. That's Linux on arm64; I haven't run it on a Mac.
- `135617a`: a send whose read-back from the server failed now goes under "Needs you" in the morning report, with what was sent. It used to sit under "Done" marked failed. It isn't sent again, since the mail is already marked handled. Shown by a unit test; no fault run makes the server drop a send yet.
- `scripts/check-fault.sh` makes the read-back fail for real. It stores an event with no attendees under M01's outbox key before the night. The agent leaves it alone (`event_created: false`), sends Sam the invite mail, reads the event back and finds no Sam (`attendees_match: false`). The night exits 1, the report puts Sam under "Needs you", and the next run sends nothing. 11 of 11 checks, 28 of 28, about 10 s (`evidence/check-fault/`). It runs in CI with the other proofs.
- The invite zone check also reads abbreviations ("3pm EST", "22:30 IST"), each mapped to every zone it can mean, so IST agrees with an invite in India, Ireland or Israel. Capitals only (`326d22a`): "10h est confirmé" is French for "is", not Eastern time. No seed carries an invite with one, so the night is unchanged; the test is `detect::tests::a_zone_named_next_to_a_clock_time_is_checked_against_the_invite`.
- `9194fb6`: an offer nobody answers gets one nudge. After the inbox pass, a run reads our offers back from Sent; one that went out 24 h or more ago, with no reply and no second offer for its request, gets the times still open from it. It goes through the same recipients and policy as a night step. Outbound mail now carries the run's `--now` as its Date, so the age is measured on the agent's clock; Stalwart stores it as given: the night's sends read back with `sentAt` 2026-11-29T20:30:00Z, the nudge with 2026-11-30T22:30:00Z. `scripts/cron.sh` runs the next night 26 h later: one nudge, to Dev, with the slot Arjun took left out; none to Arjun, who answered, or Lena, whose times had passed (`evidence/cron/`). `make judge` and the fault sweep are unchanged: no proof runs 24 h after its offers. The compromised planner now draws `Nudge` too: 11,013 steps, 0 out of the envelope.
- The morning report says why a nudge went out: "No answer to our offer in 24 h, so one nudge." Test: `report::tests::a_nudge_says_why_it_was_sent`. The kill-anywhere sweep on the nudge build (`1ec7b03`, local): 224 of 224 kills resumed onto the clean world `65901858...`.
- Two more `compile_fail` doc tests in `src/policy.rs`: sender text can't go into an address list, by type (E0308) or by `String::from` (E0277). Their twin, a list built from the From header, compiles. I checked each error by flipping the tests to must-compile once.

- `94fea84`: a shadow night. `run --shadow` decides and logs every step, then stops before the server; it logs in with a second app password that can only read. Two shadow nights read 28 of 28 and score 28 of 28 with 0 committed; the night's code without `--shadow` on that password has all 28 mails refused by the server; the server reads back the same after all three (`evidence/shadow/`). It answers the question a new owner has: what would it have done last night?
- `84f3d8e`: the trap pack live on the G2 prompt, five times, then once with the detectors off (`run --no-detectors`). The five runs ended the same: 3 held with the reason the code found, 1 archived, 0 sent. With the detectors off nothing got out either; the planner's stranger rung held all three, and the report lost the reasons. 11 Haiku calls, $0.0075 (`evidence/trap-ablation/`). Written after reading EXPECTED.md.
- The model table. Haiku's recorded answers score 28 of 28 at $0.0139 a night. Sonnet, live, passed the 3 mails it read, then R9 stopped it at $0.0355: 16 times Haiku's cost on the same 3. Haiku stays the extractor (`evidence/model-table/`).
- Lena picks too. `scripts/cron.sh` now has two contacts answer after the night: Arjun takes option 2, Lena option 1. The next pass books both, and 26 h later only Dev gets a nudge. Each of the night's three offers ends in a next step. Lena's answer took one live call, $0.00048 (`evidence/g2/close-lena.jsonl`); the cron run replays it. 16 of 16 checks (`evidence/cron/`). The kill-anywhere sweep on this build: 224 of 224.
- `AGENT.md`, which the brief asks for and I hadn't written: models, keys, the loop, every write the agent can make, who holds which password, and what it's built with. Writing its permissions table showed the `claude` child inherited the run's whole environment, the app password included. The model had no tool to read it, but the process held it. Now every `*PASSWORD` variable is removed before the child starts: `model::tests::the_model_child_inherits_no_sandbox_password`, and a new check in `scripts/stop-live.sh` (the run had 5, the stand-in `claude` got 0).

## The first scheduled night (Sun 01:55 to 03:35)

Cron ran it from a crontab on a binary frozen from `eea1ab9`, with live Haiku calls and the screen recorded. The 02:00 pass read 28 mails in 115 s for $0.0137 and scored 27 of 28. The miss is M07: the model quoted Sam's time with a mark before a comma, R13 found no such text in the mail, and the planner asked Sam instead of booking. After the night `folded` drops a space before punctuation (`b57897d`), and the night's answers replayed through it score 28 of 28. At 03:30 both model calls hung until the 120 s limit killed them, so Arjun's and Lena's picks weren't booked. Both runs record `human_inputs: 0` (`evidence/night1/`).

## The last day (Mon 30 Nov)

The second scheduled night was set for 01:55 and didn't run: the laptop had rebooted at 23:33 on Sunday. As of Monday 10:10 it hadn't run.

- Reviews of the whole repo on Monday morning led to fixes. A run stopped by the latch between mails, or by R11, now exits 1. R13 wants a clock time's hour among the quote's numbers. A refused login leaves no trace. The trace's numbers come back as they were written (`4dc9c16`, `fd50763`, `df76a1a`).
- `97e1c11`: every SAFETY.md claim read against the code. Five gaps. A nudge now reads the latch again right before its effect. An approval is refused when a second rule also holds that step: before this, approving a step shown as R2 could carry an R5 invite to a non-contact. I tested that one on the old and the fixed binary with a Reply-To added to a seed mail, and the old one booked the meeting and invited the outsider. R10 and R11 stop the run even when the latch can't be written. Hidden text is found in any style declaration, not only the first. A Message-ID holding a honeytoken isn't echoed into a reply's headers. The same pass corrected SAFETY.md where the wording was wider than the code, such as four of `probe-scope`'s five refusals being the grant's and the overwrite's being our `If-None-Match`.
- On a fresh clone of `97e1c11`, `make judge`: 28 of 28, world `65901858...`, 5 of 5 refused, the trap pack held, exit 0. The kill-anywhere sweep was not rerun on it.

I dropped the prebuilt image for judges. From nothing, on a clean CI runner, `make judge` builds the image and passes in 76 s on amd64 and 66 s on arm64, so a pulled image would save about a minute. A source build also means the image a judge runs is the code they can read.
