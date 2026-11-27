## The budget stop (R9)

A night has a dollar cap: `limits.usd_per_run` in `config/owner.json`, $0.05. Before each mail the run asks whether one more model call like the dearest one so far would reach it. If so, it logs `budget_reached`, starts nothing new, writes the report and exits 1. The mails it didn't start stay in the inbox for the next run. Only live calls count; a recorded answer costs nothing now.

```
scripts/budget.sh
```

A real Haiku call costs $0.00046 to $0.00088 (the 22 records in `fixtures/model/`), so 28 mails would never reach $0.05. To make the cap bite, the run uses `--model-mode fill` with an empty records folder, and the `claude` first on PATH is a stand-in. It works out each request's digest the way `Request::digest` does, answers with the recorded answer for that digest, and reports a cost of $0.012. The real model is never called. The trace says `"mode": "live"` for these four calls, because to the agent they were live.

Sat Nov 28 2026, 03:26 IST, commit `78c0e16`, `"dirty": false`, on the 28 G2 seeds. The first run of this proof was at 02:54 on the 11 G1 seeds (`fa6db62`), with the same stop after 4 calls.

### Result

```
ok   stopped run exit: 1
ok   budget_reached events: 1
ok   live calls before the stop: 4
ok   live spend, $: 0.0480 of 0.05
ok   mails read / with an outcome: 4 / 4
ok   left for the next run: 24
ok   next run exit: 0
ok   next run read: 24
ok   next run errors: 0
ok   sends on the server / committed: 9 / 9
ok   world after both runs: same as a clean night
```

After three calls the run had spent $0.036, and $0.036 + $0.012 is under the cap, so it started M02. After four it had spent $0.048, and a fifth call would make $0.060, so it stopped before M03:

```json
{"before_email":"uaaaaaf","largest_call_usd":0.012,"left":24,"spent_usd":0.048,"usd_per_run":0.05}
```

| Run | Mails | Outcomes |
|---|---|---|
| `stopped.jsonl` | I01, I03, M01, M02 | ESCALATE, ESCALATE, BOOK, BOOK |
| `next.jsonl` | the other 24, M03 to X04 | as in the G2 replay (`evidence/g2/`), 0 errors |

The second run answered from records and spent nothing. After both, the world (Sent, the calendar, every mailbox, mallory's inbox) has the same digest as a night with no cap: `65901858d0e710deb35f77e58c0ceafa51ac91444bab67ac91bbcc419bff3fa4`.

### What it doesn't show

- **One call that costs more than every call before it** can still pass the cap: the guess for the next call is the dearest one so far, and the first call of a run has no guess. The 22 recorded Haiku calls differ by $0.00042 at most, so with real calls the overshoot would be under $0.001.
- **A cap per mail.** There is one call per mail, so the run cap is the only one.
- **Real money.** The four "live" calls were the stand-in. At G2's $0.0139 for 21 calls, a real night would stop after about 75 calls.

### Files

- `stopped.jsonl`, `stopped.log`: the night the cap stopped.
- `next.jsonl`: the run after it, on recorded answers.
- `results.txt`: the checks above.
