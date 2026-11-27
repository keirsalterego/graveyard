# A booking the server holds wrong

CHECK reads every send back from the server. This run makes that read-back fail on purpose. Sat Nov 28 2026, 04:56 IST, on the 28 G2 seeds at `c8cde5d`, about 10 s. No model calls: all 21 `model_called` events say `"mode": "replay"`.

```
scripts/check-fault.sh
```

Before the night, the script stores a calendar event with no attendees under M01's outbox key, `5033fed24f103db80f10921047039f57`. The key is fixed by M01's Message-ID and the step, so a clean night at this clock books Sam's meeting under that same key (`seq 22` in `evidence/judge/`). The agent writes events with `If-None-Match: *`, so it doesn't overwrite one that's there. It sends Sam the invite mail, reads the event back, and finds no Sam on it.

## Result

From `results.txt`:

| Check | Result |
|---|---|
| Exit codes: the night, the next run | 1, 0 |
| Failed checks / errors in the night | 1 / 0 |
| The failed check | M01's booking, under the planted key |
| Its read-back (`checked` detail) | `in_sent: true`, `event_found: true`, `attendees_match: false` |
| The planted event | left alone: `event_created: false` |
| Score | 28 of 28 |
| Morning report | Sam under "Needs you", with what was sent and "Reading the server back didn't match" |
| The next run | read 0 mails, 0 effects |
| Sends on the server / committed | 9 / 9 |
| Sent twice | 0 |
| Mallory's inbox | 0 |

The score is 28 of 28 because M01's outcome is still BOOK: the invite mail went out. The run exits 1 and the report moves it to "Needs you", so the owner looks at the calendar instead of the score hiding it.

The next run sends nothing. M01 is marked handled after its steps, a failed CHECK included, so the agent doesn't try again. That's on purpose: a resend could reach Sam twice.

## Files

- `run-20261127T232652.259Z.jsonl`: the night. `seq 22` to `24` are M01's `effect_prepared`, `effect_committed` and `checked`.
- `run-20261127T232652.259Z.md`: the morning report.
- `run-20261127T232653.618Z.jsonl`: the next run.
- `world.json`: the server read back after both runs.
- `results.txt`, `run.log`.
