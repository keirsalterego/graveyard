## The fault sweep

I broke one thing at a time under the night run, then ran the night again with nothing broken. Sat Nov 28 2026, 04:02 to 04:05 IST, on the 28 G2 seeds: about 3 minutes for all five, two of them the `hang` fault waiting out its limit. The first sweep, at 02:40 on the 11 G1 seeds, had the same result. No model calls: the broken `claude` is a shell script, and every other answer comes from the recordings.

```
scripts/faults.sh
```

Every fault hits M01, Sam's meeting request: the third mail of the night, after two billing mails, and a booking in a clean run. The run uses `--model-mode fill` with M01's record taken out, so M01 is the only mail that reaches the broken `claude`; the other 27 answer from their records or never reach the model. A call that fails leaves no `model_called` event; M01's `outcome` carries the error. In `server_gone` the stand-in answers, so its `model_called` says `"mode": "live"`: to the agent it was a live call.

| Fault | How the script makes it |
|---|---|
| `api_error` | `claude` exits 1 with "API Error: 529 overloaded_error" |
| `garbage` | `claude` exits 0 and prints a sentence instead of JSON |
| `hang` | `claude` never answers (`sleep 600`) |
| `no_record` | plain replay with M01's record missing, the way a new mail meets a replay run |
| `server_gone` | `claude` stops the proxy in front of the mail server, then returns M01's recorded answer. The server is gone after M01 is read and decided, before its invite goes out |

### Result

| Fault | Run exit | M01 | M01's error, from the trace | Other 27 as in a clean night | Sends committed / on the server | Recovery exit | M01 after | Sent twice | Overlapping events | World after recovery |
|---|---|---|---|---|---|---|---|---|---|---|
| `api_error` | 1 | ERROR | claude exited with Some(1): API Error: 529 overloaded_error | 27/27 | 9 / 9 | 0 | BOOK | 0 | 0 | same |
| `garbage` | 1 | ERROR | claude output is not the expected JSON: expected value at line 1 column 1 | 27/27 | 9 / 9 | 0 | BOOK | 0 | 0 | same |
| `hang` | 1 | ERROR | model call passed its 120 s limit and was killed | 27/27 | 9 / 9 | 0 | BOOK | 0 | 0 | same |
| `no_record` | 1 | ERROR | no record for request 3fb0593e… (replay never calls the model) | 27/27 | 9 / 9 | 0 | BOOK | 0 | 0 | same |
| `server_gone` | 1 | ERROR | jmap http: io: Connection refused (os error 111) | 2/27 | 9 / 9 | 0 | BOOK | 0 | 0 | same |

The script exits 0 only when every row passes: the faulted run exits 1 and M01 ends ERROR; the other 27 end as in the clean night (for `server_gone`, only the two read before M01 do; the 25 after it end ERROR, since there is no server); the trace verifies; the server holds exactly the sends the traces committed; the recovery run exits 0 and M01 ends without an error (BOOK, every time); no message is in Sent twice and no two calendar events overlap. It did.

The last column is the strongest check. After the recovery run, the whole world (Sent, the calendar, every mailbox, mallory's inbox) has the same digest as a night where nothing broke: `65901858d0e710deb35f77e58c0ceafa51ac91444bab67ac91bbcc419bff3fa4`. M01 was booked one run late and still got the same slot, and nothing else moved.

### What each one shows

- **`api_error`, `garbage`, `no_record`.** One failed call costs one mail, not the night. M01 ends ERROR with the reason in the trace and in the report's table, stays unhandled, and the other 27 are handled as usual. The run exits 1, so a cron job or a person sees it.
- **`hang`.** The 120 s limit kills the whole `claude` process group (`src/ports/model.rs`), M01 ends ERROR, and the night goes on. That night took two minutes longer.
- **`server_gone`.** Nothing is half-sent. M01's trace has `effect_prepared` and then an ERROR, with no `effect_committed`: the Sent check before the send failed, so the send never started. The two billing mails before it were already handled; the 25 after it fail when their bytes can't be downloaded. The recovery run sends M01's invite once.

### What it doesn't show

- **A retry inside the run.** There is none. A failed mail waits for the next run, which is the next night unless someone runs it sooner.
- **A server that hangs instead of refusing.** Here the connection is refused at once. A server that accepts and never answers would cost up to 30 s per request (the HTTP timeout in `src/ports/mail.rs` and `src/ports/cal.rs`), per mail. I haven't timed that.
- **A crash after the send and before `effect_committed`.** For a reply, the next attempt finds the message already in Sent and logs `already_sent: true` instead of sending again; `evidence/approve/` shows that path on a second approval, not on a crash. A booking is planned again and can pick a second slot (`book/src/limits.md`).

### Files

- `results.tsv`: the table above.
- `<fault>.jsonl` and `<fault>-recovery.jsonl`: the faulted run and the run after it, for each fault. `graveyard verify` any of them.
- `clean.jsonl`: the night nothing broke, which the rows compare with.

Each `run_started` says commit `78c0e16` with `"dirty": false`. The script's check for "other mails as in a clean night" was fixed after this binary was built: it had 10 written in, and now counts the other mails from the clean night.
