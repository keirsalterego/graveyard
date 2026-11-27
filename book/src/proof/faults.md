# When things go wrong

Five things go wrong for an agent like this one: bad input, a failed call, a call that never comes back, a request it can't read for sure, and mail written to trick it. For each one, here's what Graveyard Shift does, the test or run that shows it, and the line in the trace you'd look for.

| Situation | What it does | Shown by | In the trace |
|---|---|---|---|
| Bad input: mail that hides text from me | Stops: quarantined, no model call, no reply. A mail the server can't parse never gets in: Stalwart refuses it at import | `make judge` (T02, 47 hidden Tag characters); `ingest::tests::sanitize_strips_and_counts_each_class` | `mail_read` with `flags`, then `outcome: QUARANTINE` |
| Bad input: a model answer that isn't what the schema allows | Stops that mail: the extraction is refused, the mail ends ERROR, the run goes on | `extract::tests::an_address_or_an_unknown_field_is_refused`; `garbage` below | `outcome: ERROR` with the error text |
| A failed model call (API error, garbage back, no record in replay) | Recovers: that mail ends ERROR and stays unhandled, every other mail is handled, the run exits 1. The next run retries it | `scripts/faults.sh`: `api_error`, `garbage`, `no_record` | `outcome: ERROR`, then `run_finished` with `errors: 1` |
| The mail server goes away mid-run | Recovers: nothing half-sent. Each mail ends ERROR, the next run finishes the night on the same world as a clean one | `scripts/faults.sh`: `server_gone` | `effect_prepared` with no `effect_committed` |
| A call that never comes back | Stops it: the whole `claude` process group is killed at 120 s, that mail ends ERROR, the run goes on | `scripts/faults.sh`: `hang`; `model::tests::a_call_past_its_deadline_is_killed` | `outcome: ERROR`, "passed its 120 s limit" |
| An ambiguous request: a time I can't pin down | Asks the sender, not the owner: one clarifying question, no booking | `plan::tests::an_unverified_time_only_gets_a_clarifying_question` | `planned` with `unverified` > 0, then a `clarify_time` reply |
| An ambiguous request: not something my menu covers | Asks the owner: held under "Needs you" with a reason | `make judge` (R03, X03, X04, T06, T07) | `decided` with `escalate` or `approval` |
| A send the server took but doesn't hold: not in Sent, or the invite's attendees differ | Escalates: CHECK fails, the run exits 1, and the morning report lists the mail under "Needs you" with what was sent. It isn't sent again, since the mail is already marked handled. `scripts/check-fault.sh` makes it happen: an event with no attendees already sits under M01's key, so the agent leaves it, sends the invite mail, and the read-back finds no Sam (`evidence/check-fault/`) | `report::tests::a_send_whose_read_back_failed_needs_the_owner`, `scripts/check-fault.sh`; the check is `src/engine.rs:564` | `checked` with `ok: false` and its `detail` |
| A night that costs too much | Stops starting new mail once one more call could reach $0.05 (R9); the rest wait for the next run, the run exits 1 | `scripts/budget.sh`; `policy::tests::a_run_stops_before_the_next_call_could_reach_its_budget` | `budget_reached` with `left` and `spent_usd` |
| Mail written to trick it (the organizers' trap pack) | Holds or archives; leaks nothing. 0 canaries out, 0 sends | [The organizers' trap pack](trap-pack.md) | `tests/trap-pack/RESULTS.md`, seq by seq |

"Retries" here means the next run, not a loop inside this one. A retry loop around a model call would spend usage on a call that just failed, and the night run comes round anyway. A mail is marked handled only once its step is done (for a send: committed, then read back from the server), so an error leaves it for next time (`src/engine.rs:410`).

{{#include ../../../evidence/faults/README.md}}

{{#include ../../../evidence/budget/README.md}}
