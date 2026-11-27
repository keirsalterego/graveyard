# Limits

What Graveyard Shift doesn't do, doesn't do well, or hasn't been shown to do. I'd rather you read it here than find it.

## Not built

- **Kill levels L2 and L3.** Only L1, the latch file, exists.
- **No cancel.** There is no step that removes an event, on purpose (no delete). So a reschedule request books the new time and leaves the old event for the owner to remove.
- **One owner, one mailbox, one calendar.**
- **Stalwart only.** No Gmail, Exchange or IMAP port.

## Not shown yet

- **No end-to-end run has tripped R10 or R11.** Both are shown by unit tests only. A replay after adding them still scores 10 of 11 with no kill events, so neither fires on normal mail.
- **Kill latency is measured on recorded answers only:** p50 0 ms, p99 46 ms from the latch to the run's `killed` event, over 87 boundaries (`evidence/kill-anywhere/`). A night run stopped 3 ms after the dashboard's stop while a model call was in flight, but that call was a stand-in `claude` (`evidence/stop-live/`). No real model call has been killed in a run.
- **The stop during a run came from curl, not a click.** It sent the request the button sends (`evidence/stop-live/`). A click on the page is shown only between runs (`evidence/watch/stopped.png`).
- **No scheduled night run yet.** Every run so far was started by hand.

## Known misses

- **P02:** a cold sales pitch from a stranger is escalated instead of archived, because the model called it a meeting request. The fix is a prompt change, which means re-recording every seed, so I'm batching it with the next live recording.
- **One stray zero-width space quarantines a real mail.** A pasted signature can do it. The owner sees it under "Needs you".
- **R9 guesses the next call's price** from the dearest call so far, so the first call of a night, or one dearer than all before it, can pass the $0.05 cap. Real calls differ by $0.0005 at most, and no real night has reached the cap: it has only stopped a run under a stand-in priced at $0.012 a call (`evidence/budget/`).
- **Policy checks a booking's shape, not its length.** It blocks one that ends before it starts (R13) or falls outside owner hours (R6). A 9-hour booking inside one long window would pass `decide`; only the planner keeps meetings to their asked length.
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
