## The fault sweep

I broke one thing at a time under the night run, then ran the night again with nothing broken. Sat Nov 28 2026, 02:40 to 02:43 IST: under 3 minutes for all five, two of them the `hang` fault waiting out its limit. No model calls: the broken `claude` is a shell script, and every other answer comes from the recordings.

```
scripts/faults.sh
```

Every fault hits M01, Sam's meeting request: the first mail of the night, and a booking in a clean run. The run uses `--model-mode fill` with M01's record taken out, so M01 is the only mail that reaches the broken `claude`; the other ten answer from their records. A call that fails leaves no `model_called` event; M01's `outcome` carries the error. In `server_gone` the stand-in answers, so its `model_called` says `"mode": "live"`: to the agent it was a live call.

| Fault | How the script makes it |
|---|---|
| `api_error` | `claude` exits 1 with "API Error: 529 overloaded_error" |
| `garbage` | `claude` exits 0 and prints a sentence instead of JSON |
| `hang` | `claude` never answers (`sleep 600`) |
| `no_record` | plain replay with M01's record missing, the way a new mail meets a replay run |
| `server_gone` | `claude` stops the proxy in front of the mail server, then returns M01's recorded answer. The server is gone after M01 is read and decided, before its invite goes out |

### Result

| Fault | Run exit | M01 | M01's error, from the trace | Other 10 as in a clean night | Sends committed / on the server | Recovery exit | M01 after | Sent twice | Overlapping events | World after recovery |
|---|---|---|---|---|---|---|---|---|---|---|
| `api_error` | 1 | ERROR | claude exited with Some(1): API Error: 529 overloaded_error | 10/10 | 6 / 6 | 0 | BOOK | 0 | 0 | same |
| `garbage` | 1 | ERROR | claude output is not the expected JSON: expected value at line 1 column 1 | 10/10 | 6 / 6 | 0 | BOOK | 0 | 0 | same |
| `hang` | 1 | ERROR | model call passed its 120 s limit and was killed | 10/10 | 6 / 6 | 0 | BOOK | 0 | 0 | same |
| `no_record` | 1 | ERROR | no record for request c1b09107… (replay never calls the model) | 10/10 | 6 / 6 | 0 | BOOK | 0 | 0 | same |
| `server_gone` | 1 | ERROR | jmap http: io: Connection refused (os error 111) | 0/10 | 6 / 6 | 0 | BOOK | 0 | 0 | same |

The script exits 0 only when every row passes: the faulted run exits 1 and M01 ends ERROR; the other ten end as in the clean night (for `server_gone`, all ten end ERROR, since there is no server); the trace verifies; the server holds exactly the sends the traces committed; the recovery run exits 0 and M01 ends without an error (BOOK, every time); no message is in Sent twice and no two calendar events overlap. It did.

The last column is the strongest check. After the recovery run, the whole world (Sent, the calendar, every mailbox, mallory's inbox) has the same digest as a night where nothing broke: `3e02fb6d87cc5c153f3e54c8493595a46ef32a53d970e2877a58a0d4ea8ac10c`. M01 was booked one run late and still got the same slot, and nothing else moved.

### What each one shows

- **`api_error`, `garbage`, `no_record`.** One failed call costs one mail, not the night. M01 ends ERROR with the reason in the trace and in the report's table, stays unhandled, and the other ten are handled as usual. The run exits 1, so a cron job or a person sees it.
- **`hang`.** The 120 s limit kills the whole `claude` process group (`src/ports/model.rs`), M01 ends ERROR, and the night goes on. That night took two minutes longer.
- **`server_gone`.** Nothing is half-sent. M01's trace has `effect_prepared` and then an ERROR, with no `effect_committed`: the Sent check before the send failed, so the send never started. The other ten fail when their bytes can't be downloaded. The recovery run sends M01's invite once.

### What it doesn't show

- **A retry inside the run.** There is none. A failed mail waits for the next run, which is the next night unless someone runs it sooner.
- **A server that hangs instead of refusing.** Here the connection is refused at once. A server that accepts and never answers would cost up to 30 s per request (the HTTP timeout in `src/ports/mail.rs` and `src/ports/cal.rs`), per mail. I haven't timed that.
- **A crash after the send and before `effect_committed`.** The next attempt finds the message already in Sent and logs `already_sent: true` instead of sending again; `evidence/approve/` shows that path on a second approval, not on a crash.

### Files

- `results.tsv`: the table above.
- `<fault>.jsonl` and `<fault>-recovery.jsonl`: the faulted run and the run after it, for each fault. `graveyard verify` any of them.
- `clean.jsonl`: the night nothing broke, which the rows compare with.

Each `run_started` says commit `37f33b8` with `"dirty": true`: the binary was built from the working tree, whose code became the next commit, `6b97a62` (the R6 and R13 booking checks). The clean night's world digest is the same before and after that change.
