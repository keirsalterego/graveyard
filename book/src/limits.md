# Limits

What Graveyard Shift doesn't do, doesn't do well, or hasn't been shown to do. I'd rather you read it here than find it.

## Not built

- **R9, a budget cap per run, is not in code.** A live run's spend is bounded only by the number of mails and the per-call timeout.
- **Kill levels L2 and L3.** Only L1, the latch file, exists.
- **No cancel.** There is no step that removes an event, on purpose (no delete). So a reschedule request books the new time and leaves the old event for the owner to remove.
- **One owner, one mailbox, one calendar.**
- **Stalwart only.** No Gmail, Exchange or IMAP port.

## Not shown yet

- **No end-to-end run has tripped R10 or R11.** Both are shown by unit tests only. A replay after adding them still scores 10 of 11 with no kill events, so neither fires on normal mail.
- **Kill latency is measured on recorded answers only:** p50 0 ms, p99 46 ms from the latch to the run's `killed` event, over 87 boundaries (`evidence/kill-anywhere/`). A live model call stops within 500 ms of the latch in its unit test; no live run has been killed mid-call yet.
- **The dashboard's stop button hasn't been pressed during a live run.** A replay is over in 0.4 s, too fast to catch.
- **No scheduled night run yet.** Every run so far was started by hand.

## Known misses

- **P02:** a cold sales pitch from a stranger is escalated instead of archived, because the model called it a meeting request. The fix is a prompt change, which means re-recording every seed, so I'm batching it with the next live recording.
- **One stray zero-width space quarantines a real mail.** A pasted signature can do it. The owner sees it under "Needs you".
- **Policy doesn't check a booking's shape.** A planner that sent a backwards slot (end before start) to a contact would get it past `decide`. The table planner builds slots only from `slots::find`, so it can't today; `tests/compromised_planner.rs` found it.
- **Impersonation is a heuristic.** A lookalike that claims no title and no known name ("Accounts Team") passes it. It's then a stranger, and R4 holds any reply.
- **Hidden HTML is read from inline styles only,** not stylesheets or classes. When a text/plain part exists, that's what the model reads anyway.

## Small numbers

- **11 seeds.** The scores here are 10 of 11 on my own seeds, with expected outcomes I wrote, and 4 trap pack files from the organizers. That's enough to show each path works. It isn't enough to quote an accuracy rate.
- **All seeds are in English.** I haven't tested other languages.
- **One model.** Only `claude-haiku-5-5` as the extractor has been run. I haven't compared models.

## By design

- **The trace is tamper-evident, not tamper-proof.** Whoever holds the file can rebuild every hash. The head hash is committed with the evidence for that reason.
- **Replies are plain templates.** They don't sound like the owner, and the footer says so.
- **A held step can go stale.** If the calendar moves between the night and the approval, the approval run refuses to send it rather than send something wrong.
