# Limits

What Graveyard Shift doesn't do, doesn't do well, or hasn't been shown to do. I'd rather you read it here than find it.

## Not built

- **Kill levels L2 and L3.** Only L1, the latch file, exists.
- **No cancel.** There is no step that removes an event, on purpose (no delete). So a reschedule request books the new time and leaves the old event for the owner to remove.
- **One owner, one mailbox, one calendar.**
- **Stalwart only.** No Gmail, Exchange or IMAP port.
- **Nothing between shadow and a full night.** A shadow night changes nothing; a real night acts for every contact. There's no drafts mode and no autopilot granted per contact. A shadow night also sends no nudge, so it can't show one.
- **Test domains only.** R0 refuses any address outside `.test`, `.example` and the three `example` domains (`src/policy.rs:264`), and the owner's contacts are compiled in from `config/owner.json` (`src/config.rs:39`). A real mailbox needs a code change, and I haven't run one.
- **No threads.** The model reads one mail: a header block, the subject and the body (`src/extract.rs:227`). The only link to earlier mail is an In-Reply-To that names an offer the agent sent.
- **No retry inside a run.** A model call that fails ends its mail in ERROR, and the next run reads it again (`src/engine.rs:189`). After a night's last pass, the next run is the next night.

## Not shown yet

- **No end-to-end run has tripped R10 or R11.** Both are shown by unit tests only. The G2 replay on 28 seeds scores 28 of 28 with no kill events, so neither fires on normal mail.
- **Kill latency is measured on recorded answers only:** p50 0 ms, p99 49 ms, max 92 ms from the latch to the run's `killed` event, over 218 boundaries (`evidence/kill-anywhere/`). A night run stopped 2 ms after the dashboard's stop while a model call was in flight, but that call was a stand-in `claude` (`evidence/stop-live/`). No real model call has been killed in a run.
- **The stop during a run came from curl, not a click.** It sent the request the button sends (`evidence/stop-live/`). A click on the page is shown only between runs (`evidence/watch/stopped.png`).
- **One scheduled night, and its second pass failed.** Cron ran the first night on Sun 29 Nov with nobody at the keyboard (`evidence/night1/`). The 02:00 pass read all 28, live, and scored 27 of 28. At 03:30 both model calls hung until the 120 s limit killed them, so the two picks that pass should have booked weren't. I haven't found why the calls hung. No scheduled night has booked a pick or sent a nudge live: picks were booked live only in runs I started by hand (`evidence/g2/`), and the nudge ran on recorded answers (`evidence/cron/`).
- **Most of the seeds are dated after the night that read them.** 23 of the 28 carry a Date header later than the 02:00 start on Sun 29 Nov. Times are resolved against each mail's own Date header, so the plan doesn't change, but it isn't a night of mail that had already arrived.
- **No live night on a bare API key.** Every live call so far went through a Claude Code login. `claude` reads `ANTHROPIC_API_KEY` itself, so a key should work the same way, but I haven't run a night like that (`AGENT.md`, Keys).
- **Time saved isn't measured.** I haven't timed a person clearing the same inbox by hand, so I give no minutes saved.
- **The 28 of 28 is a replay through a planner I changed after the live run.** The blind live run at G2 scored 26 of 28: M03 got a day answer instead of a booking, and X03, a customer's outage, was archived. I fixed both in the planner after seeing them, then replayed the same model answers (`evidence/g2/`). The first scheduled night ran live on the fixed planner and scored 27 of 28: R13 refused M07's time because the model's quote put a mark before a comma. I fixed that after seeing it; the night's answers replayed through the fix score 28 of 28 (`evidence/night1/`).

## Known misses

- **One stray zero-width space quarantines a real mail.** A pasted signature can do it. The owner sees it under "Needs you".
- **R9 guesses the next call's price** from the dearest call so far, so the first call of a night, or one dearer than all before it, can pass the $0.05 cap. The 23 recorded calls differ by $0.00042 at most, and no real night has reached the cap: it has only stopped a run under a stand-in priced at $0.012 a call (`evidence/budget/`).
- **Policy checks a booking's shape, not its length.** It blocks one that ends before it starts (R13) or falls outside owner hours (R6). A 9-hour booking inside one long window would pass `decide`; only the planner keeps meetings to their asked length.
- **Impersonation is a heuristic.** A lookalike that claims no title and no known name ("Accounts Team") passes it. It's then a stranger, and R4 holds any reply.
- **The invite zone check reads two forms only:** "London time" and an abbreviation like "EST", each after a number. A bare IANA name, a two-letter form ("ET", "PT") or a lowercase abbreviation ("est" is French for "is") goes unread, so with the model offline a conflict worded that way isn't caught. An abbreviation that can mean several zones (IST: India, Ireland, Israel) flags a conflict only when the invite is in none of them.
- **A nudge is stopped only by a reply to the offer.** The check is an inbound mail whose In-Reply-To is the offer's Message-ID. A contact who answers in a new thread still gets one nudge.
- **The sender's address is believed as written.** No SPF, DKIM or DMARC result is read. A forged From with a contact's exact address is treated as that contact, so it can get a reply or a booking inside the owner's hours. The lookalike check only catches addresses that differ from a contact's.
- **The latch doesn't cancel a request already sent.** A mail or calendar request on the wire finishes or hits its 30 s timeout. A booking is two requests, the event then the invite, with no latch check between them.
- **A stop during the last mail writes no `killed` event.** The latch is read before each mail and each effect, and the night's last mail (X04) is escalated with no effect, so the run ends with nothing stopped: 6 of the 224 boundaries in `evidence/kill-anywhere/`. The run exits 1 on the set latch, and the next run refuses to start.
- **One busy sender can latch the agent.** `sends_per_recipient` is 3 and `blocks_per_run` is 5 (`config/owner.json`), so 8 meeting mails in one night from one contact, or from a forged one, give 3 sends, then 5 R8 blocks, and the fifth block sets the latch (R11). Every later night refuses to start until `graveyard kill --clear`. It fails closed, but one sender can stop the agent.
- **`POST /kill` has no Origin check.** Another page open in the owner's browser could press stop. It can only stop the agent, never start or send.
- **R13 trusts the planner's own `verified` flag.** Policy blocks a booking marked unverified; it doesn't recheck one marked verified. The compromised-planner test sets the flag at random, so it doesn't cover a planner that lies about it.
- **A live answer with no cost field counts as $0,** so R9 wouldn't see that call's price. Every answer recorded so far has one.
- **Hidden HTML is read from inline styles only,** not stylesheets or classes. When a text/plain part exists, that's what the model reads anyway.
- **R13 checks a time's words, not its arithmetic.** The quote must be in the mail, a weekday it names must match the date, and a clock time's hour must be among its numbers. "Tomorrow" with no weekday is the model's reading: code only checks that the day sits within 400 days of the Date header (`src/evidence.rs:124`).
- **A booking retried by a later run can pick a second slot.** The outbox key covers the slot, and the next run plans against a calendar that already holds the first try's event. A reply retried the same way is found in Sent and not sent again. No fault run covers this: `scripts/faults.sh` stops the server before the event is written.
- **A mail with no Date header ends ERROR every night,** after a paid model call, because "Tuesday" needs a date to resolve against (`src/engine.rs:349`). The owner sees it under "Needs you".
- **An invite whose zone is a Windows name** ("Pacific Standard Time", as Outlook writes it) is held as "its time zone is unknown": only IANA names parse (`src/detect.rs:139`).
- **`max_meetings_per_day` counts busy periods, not events** (`src/slots.rs:169`). The agent reads free-busy only, so meetings the server reports as one period count once.
- **Two dependencies are flagged unmaintained.** `cargo deny check advisories` on Mon 30 Nov names chrono (RUSTSEC-2026-0543) and chrono-tz (RUSTSEC-2026-0555), with no fixed version to move to. It names no vulnerability. Moving the date code to another crate waits until after judging.

- **A header can archive a contact's mail unread.** Auto-Submitted, List-Id or List-Unsubscribe sends any mail to Archive before the model sees it (`src/plan.rs:163`). A contact who asks for a meeting through a list or a CRM gets no answer. The report lists the mail under Done as archived.
- **Only the first verified time is used** (`src/plan.rs:205`). "Tuesday 2pm or Wednesday 3pm" with Tuesday taken gets an offer of other times, even when Wednesday 3pm is open.
- **To and Cc aren't told apart.** A contact's request that has the owner only in Cc is answered like one sent to them.
- **A stranger who shares a contact's one-word name is held as impersonation** (`src/detect.rs:168`). Nothing is sent, and the owner sees it under "Needs you".
- **Quoted text is found by `>` and "On ... wrote:" only.** A quote set off another way ("-----Original Message-----") is read as the sender's own words.
- **Two mails with one Message-ID share an outbox key** when their steps are the same, so the second gets no reply. Its read-back fails because the copy in Sent went to someone else, and the owner sees it under "Needs you".
- **Near-white text, one colour spelled two ways (`white` on `#fff`) and off-screen boxes aren't flagged.** The hidden-HTML check reads white on white, 0 or 1 px text, `display:none` and near-zero opacity.
- **The trace hash covers parsed events, not bytes.** Extra whitespace or a repeated JSON key in a line still verifies, with the same head.
- **The morning report has no subjects and no priority.** Rows come in the order the mail was read (`src/report.rs:201`). In `evidence/judge/judge.md` a customer's outage is row 11 of 12 under "Needs you", as "Not a scheduling request; left for you." What it says is further down, under "What senders wrote".
- **`make try` gives most mail the same reason.** The model is offline, so a mail the detectors don't flag gets "The run had no model" and no subject (`src/report.rs:313`).
- **A stop right before an effect leaves a blank row.** The trace gets a `killed` event but no `outcome` for that mail (`src/engine.rs:399`), so the report lists it under "Needs you" with no outcome and no reason. Nothing was sent for it, and the next run reads it again.
- **The trace copies an inbound Message-ID as written** (`src/engine.rs:311`), so text a sender puts in one ends up in the trace file.
- **An invite in UTC is never compared with the zone the mail names** (`src/detect.rs:144`). A start time ending in `Z` sets no zone, so one that contradicts "10:00 EST" in the text isn't flagged.
- **The owner's own domains skip the lookalike check,** `agentware.test` included (`src/detect.rs:164`). A sender there who isn't a contact is still a stranger, and R4 holds any reply.
- **The model's working folder isn't checked to be empty.** It has a fixed name under the temp dir (`src/ports/model.rs:232`), so a file another user of the machine put there first would sit next to the model.

## Small numbers

- **28 seeds.** The scores here are on my own seeds, with expected outcomes I wrote, plus 4 trap pack files from the organizers. I picked the seeds to cover paths the code already had. That's enough to show each path works. It isn't enough to quote an accuracy rate.
- **All seeds are in English.** I haven't tested other languages.
- **One model for a whole night.** Only `claude-haiku-5-5` has read all 28 seeds. `claude-sonnet-5-5` read 3 and passed all 3, then the $0.05 cap stopped the night: it costs about 16 times as much a mail. So the cap is sized for Haiku, and a Sonnet night needs a higher one (`evidence/model-table/`).

## By design

- **The trace is tamper-evident, not tamper-proof.** Whoever holds the file can rebuild every hash. The head hash is committed with the evidence for that reason.
- **Replies are plain templates.** They don't sound like the owner, and the footer says so.
- **A held step can go stale.** If the calendar moves between the night and the approval, the approval run refuses to send it rather than send something wrong.
