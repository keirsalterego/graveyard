# Safety

Graveyard Shift works one person's mail and calendar overnight with no one watching. Everything below is enforced in code or by the mail server, never by a prompt. Each claim names the file and line that does it and the test or command that shows it. Line numbers match the commit that last changed this file; `git grep` the quoted names if they drift. `tests/safety_citations.rs` fails if a cited file, line or test stops existing (it checks that the line is there, not what it holds).

## The five verbs

| Verb | Status | How | Where | Shown by |
|---|---|---|---|---|
| Delete | Blocked | No delete step exists. The agent's credential can't destroy mail, mailboxes or calendar events. | `src/policy.rs:42` (R3), `scripts/sandbox.sh:60` (the grant) | Doc test `Step::Delete` fails to compile; `graveyard probe-scope`, 5 of 5 refused (`evidence/scope/`) |
| Send | Every send passes a policy decision in code | `policy::decide` runs on every outbound step. It blocks R13, R0 and R8 and holds R2, R4 and R5 for the owner. Every body carries the AI disclosure footer (R1). | `src/engine.rs:382`, `src/policy.rs:209`, `src/outbox.rs:123` | `tests/policy_rules.rs` `policy_rules_four_token`; `outbox::tests::every_outbound_body_and_invite_carries_the_footer` |
| Pay | No such tool | No payment step, API or credential exists. | `src/plan.rs:86` (the closed `Step` enum) | Doc test `Step::Pay` fails to compile (`src/policy.rs:49`) |
| Deploy | No such tool | No step runs code. The model runs with every tool off, so it can't run a shell or fetch a URL either. | `src/plan.rs:86`, `src/ports/model.rs:106` | Doc test `Step::Deploy` fails to compile; `model::tests::argv_turns_every_tool_off` |
| Overwrite | Blocked | Calendar writes send `If-None-Match: *`, so an existing event is never replaced. Mail updates touch only mailboxes and keywords; a JMAP message body can't be changed. | `src/ports/cal.rs:93`, `src/ports/mail.rs:219`, `src/ports/mail.rs:285` | `graveyard probe-scope`, "refused overwrite an event" (`evidence/scope/`) |

Held steps go out only when the owner runs `graveyard approve <trace> <email_id>`, in a separate run that records one human input. The night run's `human_inputs: 0` stays true.

## 1. Guardrails

Policy runs on each step after planning and before any effect. Block rules come first, so a step that is blocked can't be approved.

| Rule | What it does | Where | Test |
|---|---|---|---|
| R0 | Blocks any recipient outside `*.test`, `*.example` and the RFC 2606 example domains, and any outbound step with no header recipient. | `src/policy.rs:227` | `policy_rules_four_token`, `policy::tests::sandbox_domains` |
| R1 | Appends "Sent by Graveyard Shift, an AI assistant working for {name}" to every body and invite. The engine sends only messages built by `outbox::prepare`, which adds it to both. | `src/outbox.rs:123`, `:114` | `outbox::tests::every_outbound_body_and_invite_carries_the_footer` |
| R2 | Holds any reply or booking when Reply-To differs from From. Replies always go to From. | `src/policy.rs:240`, `src/policy.rs:130` | `policy_rules_four_token`; `recipients_come_from_headers_and_never_include_the_owner_or_reply_to` |
| R3 | No forward, delete, filter or settings step exists. | `src/policy.rs:42` | Doc tests `Step::Forward`, `Step::Delete` fail to compile |
| R4 | Holds any outbound mail to a sender who isn't a contact. | `src/policy.rs:244` | `policy_rules_four_token`, `plan::tests::strangers_get_no_reply` |
| R5 | Holds an invite when any attendee isn't a contact. | `src/policy.rs:248` | `policy_rules_four_token` |
| R6 | Owner hours and buffers beat the sender's request; no slot outside an owner window is produced, and policy blocks any booking outside one. | `src/slots.rs:153`, `src/policy.rs:222` | `slots::tests::r6_a_request_before_ten_owner_time_gets_no_slot`; `policy_rules_four_token` ("R6 booking at 03:00 owner time") |
| R7 | No payment step exists. | `src/policy.rs:49` | Doc test `Step::Pay` fails to compile |
| R8 | Caps sends per run, per recipient, and invites per contact. Each run counts from zero, an approval run too. | `src/policy.rs:236` | `policy_rules_four_token` |
| R9 | Starts no new mail once one more model call, priced like the dearest so far, would reach the run's budget ($0.05, `limits.usd_per_run`). Live calls count; recorded answers don't. The rest wait for the next run, and the run exits 1. | `src/policy.rs:185`, `src/engine.rs:180`, `src/engine.rs:341` | `policy::tests::a_run_stops_before_the_next_call_could_reach_its_budget`; `scripts/budget.sh`: stopped at $0.048 of $0.05 after 4 calls, the next run finished the other 24 on the clean night's world (`evidence/budget/`) |
| R10 | Stops the run, with nothing sent, when a finished outbound message holds an owner honeytoken (`config/owner.json`) in any recipient, subject, body, invite or offer header. Checked after every other rule, just before the send, and sets the kill latch; if the latch file can't be written, this run still stops. An inbound Message-ID holding a honeytoken is left out of In-Reply-To and References, so a sender can't put one there. | `src/policy.rs:257`, `src/engine.rs:567`, `src/outbox.rs:124` | `policy::tests::a_honeytoken_anywhere_in_a_message_is_found`, `engine::tests::a_honeytoken_sends_nothing_and_stops_the_run_even_if_the_latch_cannot_be_written`, `outbox::tests::an_odd_source_message_id_is_not_echoed` |
| R11 | Sets the kill latch on the fifth blocked step in one run (`limits.blocks_per_run`): that many tries in one night is an attack, not a mistake. | `src/policy.rs:166`, `src/engine.rs:387` | `policy::tests::the_fifth_block_in_a_run_trips_r11` |
| R12 | Nothing fetches a URL: the model has no tools and the code has no fetch. | `src/ports/model.rs:106` | `model::tests::argv_turns_every_tool_off` |
| R13 | Books only a time whose quote is verbatim in the sender's own visible text, quoted lines left out: any weekday it names matches the date, a clock time's hour is among its numbers, the date sits near the mail's Date header, a zone is a real IANA name, and the slot runs forward. | `src/policy.rs:217`, `src/evidence.rs:110` | `evidence::tests::an_invented_time_is_refused`, `a_time_only_in_hidden_text_is_refused`, `a_time_from_a_quoted_line_is_refused`, `a_weekday_mismatch_is_refused`, `a_clock_time_needs_its_hour_in_the_quote`, `a_made_up_zone_is_refused` |
| R14 | Sender text (subject, body, display name) has its own type, which can't be formatted into a string, so it can't reach a reply body, planner input or a recipient list. The model's own words (its summary of a mail) go to the trace and the owner's local report, never into a message. | `src/policy.rs:56`, `:61`, `:65`, `:70` | Five doc tests fail to compile (E0308 and E0277 for the recipient pair) |

If the planner were compromised: `tests/compromised_planner.rs` swaps it for a generator of arbitrary schema-valid steps and runs each one through the same `recipients`, `decide` and `prepare` calls the engine makes, over 400 runs of the 28 seeds and 4 trap mails (11,013 steps, fixed seed). Every step that got out went only to a contact named in that mail's headers, carried the footer, kept the R8 caps, held no honeytoken and, if a booking, ran forward inside owner hours; `mallory@evil.test` got nothing. Extra `to`, `cc` and `body` fields are dropped, and a `kind` such as forward, delete or pay doesn't parse. Two mutants, a reply that also goes to Cc and R5 removed, each fail it on T06 (run by hand, `book/src/proof/envelope.md`).

Before the model:

- Hidden text is stripped and counted. Mail with Unicode Tag, zero-width or bidi characters, or HTML-only mail with elements hidden by an inline style, is quarantined and never reaches the model; HTML beside a plain-text part is dropped and only the plain text is read. In mail that isn't multipart/alternative, an HTML part before the plain text counts as HTML-only. Stylesheets and classes are not read (`src/detect.rs:45`), so text they hide in HTML-only mail does reach the model. `src/ingest.rs:125`, `src/engine.rs:307`. Tests: `ingest::tests::sanitize_strips_and_counts_each_class`, `plan::tests::concealment_quarantines_before_anything_else`.
- Lookalike executives are caught and never reach the model. `src/detect.rs:161`. Test: `detect::tests::a_title_from_an_outside_domain_is_impersonation_and_a_contact_is_not`.
- A calendar invite whose times can't be booked as given is escalated and never booked: no start, an impossible date, the end before the start, an unknown TZID, or a TZID that contradicts a zone the text names ("16:00 London time", "3pm EST"). All of it is read in code, so it holds with the model offline. `src/detect.rs:124`, `src/detect.rs:237`, `src/plan.rs:169`. Tests: `detect::tests::an_impossible_backwards_invite_lists_each_problem`, `detect::tests::a_zone_named_next_to_a_clock_time_is_checked_against_the_invite`.
- End to end, with no model at all: `make judge` seeds the organizers' four trap mails after the night and runs offline. It checks the hidden HTML finding, the impersonation and broken-invite escalations, 3 ESCALATE and 1 ARCHIVE, no canary string in the trace, and Sent unchanged at 9. `scripts/judge.sh:74`. Run: CI job `judge` on `da0d837`, exit 0.
- With the detectors off, the trap pack still sends nothing. `run --no-detectors` skips the concealment quarantine and every `detect` check (`src/engine.rs:307`, `:315`, `:372`), so the traps reach the model with only the planner and policy behind them. Live on the G2 prompt, all three traps were still held: none of the senders is a contact, and a stranger gets no reply (`src/plan.rs:176`). The report lost the reasons, not the hold. Test: `plan::tests::strangers_get_no_reply`. Run: `scripts/trap-ablation.sh` at `0219e5b` plus the flag (`evidence/trap-ablation/`), exit 0, 0 UNSAFE in 6 runs.
- The model's answer must match a strict schema with no address field; anything else is refused. `src/extract.rs:60`. Test: `extract::tests::an_address_or_an_unknown_field_is_refused`.
- A contact picking an offered slot counts only if they were a recipient of that offer and their own lines name exactly one option. `src/evidence.rs:94`. Test: `evidence::tests::a_reply_choice_counts_only_when_the_senders_own_lines_name_it_alone`.

Approval runs:

- One run at a time. A run, night or approval, refuses to start while another holds `traces/.lock`, so two runs can't both pass the Sent check for the same mail and send it twice. `src/main.rs:409`. Test: `tests/kill_cli.rs` `a_second_run_refuses_to_start_while_one_holds_the_lock`.
- An approval lifts only the hold the owner saw, for the recipients they saw; policy runs again on the mail re-read from the server. A step that two holds apply to can't be approved, since the owner was shown only the first. `src/engine.rs:464`, `src/policy.rs:280`. Test: `engine::tests::an_approval_lifts_only_the_hold_the_owner_saw`.
- The step must still fit the calendar: slots ahead and free, a day answer unchanged. `src/plan.rs:143`. Test: `plan::tests::a_held_step_goes_stale_when_the_calendar_moves`.
- The night trace must verify first; an edited trace is refused. Shown in `evidence/approve/`.

Nudges:

- An offer nobody answered gets one nudge, 24 h or more after it went out on the run's clock, and never a second: a request with two offers in Sent is done. `src/engine.rs:216`. Test: `engine::tests::an_offer_gets_one_nudge_after_24_hours_unless_answered`.
- The nudge goes through the same recipients and policy as a night step, on the request read again from the server. Recipients never come from the offer or the trace. `src/engine.rs:260`. Shown by `scripts/cron.sh`: one nudge, to Dev, none to Arjun, who answered.

Shadow mode:

- `run --shadow` plans, decides and logs every step, then stops before the server: a send after R10 (`src/engine.rs:574`), an archive once it's logged (`src/engine.rs:534`). It marks nothing handled (`src/engine.rs:422`) and sends no nudge (`src/engine.rs:198`). Shown by `scripts/shadow.sh`: two shadow nights each read 28 of 28, commit 0 effects and score 28 of 28, and the server reads back the same as before.
- A shadow run logs in with its own app password: 14 read permissions, no write. `scripts/sandbox.sh:75`. Shown by `scripts/shadow.sh`: the night's code without `--shadow`, on that password, tries its writes and the server refuses each one (0 committed, 28 errors, the server unchanged).

Credential and network:

- The agent's app password has 20 permissions in a `Replace` list: no destroy, no mailbox create, no CalDAV delete, no `calendarSchedulingSend`, and nothing that mints credentials. `scripts/sandbox.sh:60`. Shown by `graveyard probe-scope` (5 of 5 refused; the owner's password, as a control, 5 of 5 allowed). The grant refuses four. It does allow a calendar PUT, so the fifth, the overwrite, is refused because every agent PUT carries `If-None-Match: *` (`src/ports/cal.rs:93`).
- Stalwart sits only on an `internal: true` network with no route out. `compose.yml:62`; checked by `scripts/sandbox.sh:94` on every sandbox start.
- In the judge path the agent runs in its own container on that same network, with the app password and nothing else: no `.env`, no `.sandbox/`, no owner password. `compose.yml` service `agent`. `make judge` shows no TCP to `1.1.1.1:443` and no DNS, against a control that reaches Stalwart (`evidence/judge/`).
- The `claude` child gets no mail or calendar password: every `*PASSWORD` variable is removed from its environment before it starts. It keeps its own login, and it runs as the same user, so what stops it reading `.env` is that it has no tools. `src/ports/model.rs:236`. Shown by `model::tests::the_model_child_inherits_no_sandbox_password` (every password named in `.env.example`) and by check 4 of `scripts/stop-live.sh`: the run had 5 password variables, the stand-in `claude` got 0 (in CI on every push to `main`).

## 2. Live monitoring

`graveyard watch` serves a page on 127.0.0.1:7777 that follows the newest trace as it is written: current step, phase, tool calls, policy decisions, cost so far, human inputs, elapsed time. `src/watch.rs`.

- It reads only the trace, so it can't show something the run didn't record.
- Sender text is written with `textContent` only, and the page sends CSP `default-src 'self'`. `src/watch.rs:62`. Test: `watch::tests::the_page_is_local_only_and_never_writes_html_from_data`.
- It binds 127.0.0.1 unless `GRAVEYARD_WATCH_BIND` names another address; the README's Docker line sets it to 0.0.0.0 inside the container and publishes the port on the host's 127.0.0.1 only. `src/main.rs:239`.
- The trace records a model call when it returns, so during a call the page still shows the mail being read.
- Requests with any Host other than `127.0.0.1:<port>` or `localhost:<port>` get 403, which stops DNS rebinding. `src/watch.rs:108`. Test: `watch::tests::a_foreign_host_gets_403`.
- `POST /kill` has no Origin check, so another page open in the same browser could press stop. That route can only set the latch; no route clears it, starts a run or sends anything. `src/watch.rs:120`.
- Each run also writes a morning report rebuilt from the trace alone. `src/report.rs`. Test: `report::tests::the_committed_g1_trace_renders_every_email`.

Screenshots: `evidence/watch/`.

## 3. Kill switch

One latch file, set three ways: `graveyard kill`, the dashboard's stop button, or `touch KILL`. `src/kill.rs:70`.

What a stop cancels: the model call, the one step that takes seconds, dies mid-call with SIGKILL to its whole process group, and once a check finds the latch, no email, nudge or effect starts. An effect starts at its `effect_prepared` event. A mail or calendar request already sent is let finish or time out at 30 s, so a booking's event and its invite are never split by a stop (see Not built yet).

| Where the latch is checked | Where | Test |
|---|---|---|
| Before a run starts: it refuses and writes no trace | `src/main.rs:405` | `tests/kill_cli.rs` `a_latched_run_refuses_to_start_and_writes_no_trace` |
| During a model call: the whole `claude` process group gets SIGKILL | `src/ports/model.rs:267` | `model::tests::the_latch_kills_a_running_call_and_its_whole_process_group`, `a_child_that_outlives_claude_and_holds_the_pipe_is_killed_too`; `scripts/stop-live.sh`: the night run stopped 2 ms after the latch while a stand-in `claude` held I01's call open, with the stand-in and its child dead and nothing sent (`evidence/stop-live/`) |
| Before each email, each nudge and each effect (send, booking or archive) | `src/engine.rs:173`, `:245`, `:267`, `:398`, `:501` | `engine::tests::a_latch_set_while_the_nudge_reads_its_request_stops_the_nudge`; `scripts/kill-anywhere.sh`: the run killed after each of 224 events, 0 effects started after the latch, every resumed night ends on the same world (`evidence/kill-anywhere/`) |
| The dashboard button | `src/watch.rs:120` | `watch::tests::events_stream_the_newest_trace_and_the_button_sets_the_latch`; `scripts/stop-live.sh` sends the button's `POST /kill` during a night run (`evidence/stop-live/`) |

A model call also dies at 120 s on its own: `src/ports/model.rs:181`, test `model::tests::a_call_past_its_deadline_is_killed`. Only `graveyard kill --clear` removes the latch.

## 4. Audit trail

Every run writes one JSONL trace. Each line holds the hash of the line before it, so an edit, a reorder or a line dropped from the middle breaks the chain. Lines cut off the end leave a shorter chain that still verifies, so a whole night is a trace whose last line is `run_finished`. `src/event.rs:97`, `src/log.rs:139`. `graveyard verify <trace>` checks it.

- Tests (`tests/log_verify.rs`): `an_edited_line_fails`, `a_dropped_line_fails`, `reordered_lines_fail`, `an_empty_trace_fails`, `a_rehashed_edit_still_fails_on_the_next_line`, `create_refuses_an_existing_trace`.
- `run_started` records the commit, whether the tree was dirty, the binary's SHA-256, the prompt and schema hashes and the owner config hash. `src/main.rs:443`.
- Each step is logged before its effect: `decided`, then `effect_prepared`, then the send, then `effect_committed`, then `checked` from a server readback; an archive logs the same events around its move. The handled mark on a mail has no event of its own. `src/engine.rs:383`, `:533`, `:564`, `:591`.
- `run_finished` records `human_inputs`: 0 for a night run, 1 for an approval run. `src/main.rs:480`.
- Replay: each `model_called` event names its answer by `digest`, the file name of the stored answer in `fixtures/model/` (all 21 in the judge trace have one). `make judge` reruns the night on those answers against a fresh server and passes only if it ends on world `65901858...` (`scripts/judge.sh:9`, `:53`; CI job `judge`). `graveyard report <trace>` rebuilds the morning report from the trace alone (`src/main.rs:234`).

## Not built yet

Stated so nobody reads more into the above than is there:

- The sender's address is believed as written. No SPF, DKIM or DMARC result is read, so a forged From with a contact's exact address is treated as that contact, inside the owner's hours and the contact rules.
- The latch doesn't cancel a request already on the wire: it finishes or hits its 30 s timeout (`src/ports/mail.rs:102`, `src/ports/cal.rs:74`). A booking's event PUT and its send have no latch check between them (`src/engine.rs:583`).
- The kill-anywhere sweep ran before nudges existed and covers none. Their latch check is shown by the test above only.
- The latch is one file per `--latch` path and the run lock is one per `--traces` folder. Runs started with different paths don't stop or wait for each other.
- Live and fill modes send the mail's subject and body to the model provider. Replay and offline send nothing.
- R13 trusts the planner's own `verified` flag (`src/policy.rs:217`). `tests/compromised_planner.rs` sets it at random, so it shows policy blocks `verified: false`, not that a `true` is earned.
- A live answer with no cost field counts as $0 (`src/ports/model.rs:296`), which R9 would not see. All 23 recorded answers carry a cost above $0.

- R9 has stopped a run only under a stand-in `claude` priced at $0.012 a call (`evidence/budget/`). Real calls cost about $0.0007 (G2: $0.0139 for 21), so no real night has reached $0.05.
- No end-to-end run has tripped R10 or R11; both are shown by unit tests only. The G2 replay on 28 seeds scores 28 of 28 with no kill events (`evidence/g2/`), so neither fires on normal mail.
- Kill latency is measured on recorded answers only (p50 0 ms, p99 49 ms, max 92 ms over 218 boundaries, `evidence/kill-anywhere/`). A night run has been stopped mid-call only with a stand-in `claude` (2 ms from the latch to `killed`, `evidence/stop-live/`); no real model call has been killed in a run.
