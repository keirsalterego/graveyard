## The stop button during a model call

The dashboard's stop button is `POST /kill` to `graveyard watch`. Here I press it while the night run is waiting on a model call, the slowest step of a night and one a replay never shows, since a replay reads its answer from a file.

```
scripts/stop-live.sh
```

The run uses `--model-mode fill` with an empty records folder, so M01's extraction is a live call. The `claude` first on PATH is a stand-in. It starts a child (`sleep 60`), writes both process ids, and would give the recorded answer after 60 s. The script waits until both ids are written, waits 1 s more, and sends the same `POST /kill` the button sends. The real model is never called.

Sat Nov 28 2026, 03:04 IST. The binary is commit `662a67c`, `"dirty": false`; the script is `4519837`, which changed no code.

### Result

```
ok   POST /kill answer: {"latched":true}
ok   latch file: 2026-11-27T21:34:55.909499506+00:00 dashboard stop button
ok   stopped run exit: 1
ok   call in flight when pressed, ms after the run started: 1582
ok   M01 outcome: ERROR: model call stopped by the kill latch
ok   mails read: 1
ok   killed events: 1
ok   latch to killed event, ms: 3
ok   stop pressed to run exit, ms: 10
ok   effects prepared / sends on the server: 0 / 0
ok   stand-in processes alive after the stop: 0
ok   records written by the killed call: 0
ok   stream carried latch=true: yes
ok   stream carried the killed event: yes
ok   next run exit / errors: 0 / 0
ok   world after the next run: same as a clean night
```

The trace, `stopped.jsonl`, has six events. After `run_started` and `calendar_read`:

| seq | ts (UTC) | kind | data |
|---|---|---|---|
| 2 | 21:34:54.864 | `mail_read` | M01, `eaaaaab` |
| 3 | 21:34:55.912 | `outcome` | M01 ERROR, "model call stopped by the kill latch" |
| 4 | 21:34:55.912 | `killed` | `before_email: iaaaaac`, the next mail |
| 5 | 21:34:55.912 | `run_finished` | `killed: true`, `errors: 1`, `model_calls: 0` |

M01's call had been running for 1.05 s when the latch was written at 21:34:55.909. The model port polls the latch every 10 ms, sent SIGKILL to the call's process group, and the stand-in and its `sleep` child both died (`src/ports/model.rs`). The run logged M01 as ERROR, found the latch before the next mail, logged `killed` and exited 1. The latch file names the dashboard as the source.

The killed call left no record, so the next run asks again. After `graveyard kill --clear`, a run on recorded answers handled all 11 mails with no errors, and the world (Sent, the calendar, every mailbox, mallory's inbox) has the clean night's digest, `3e02fb6d87cc5c153f3e54c8493595a46ef32a53d970e2877a58a0d4ea8ac10c`.

`events.txt` is the Server-Sent Events stream the page reads, captured with curl during the run, in this order: `event: latch` false, `event: run`, the first three trace lines, `event: latch` true, then the `outcome`, `killed` and `run_finished` lines. The page turns the `killed` line into "Stopped by the kill switch." (`dashboard/app.js`).

`run_finished` says `"human_inputs": 0`. That field counts the inputs the agent waits for, which is one approval on an approval run. A stop isn't one: the agent never asked for it, and the `killed` event and the latch file record it.

### What it doesn't show

- **A real model call killed.** The call was the stand-in. The kill path is the same code for any child: the unit test `model::tests::the_latch_kills_a_running_call_and_its_whole_process_group` runs a script that starts a grandchild and checks both die within 500 ms.
- **A person clicking.** curl sent the button's request. The button itself is `fetch("/kill", { method: "POST" })` in `dashboard/app.js`, and `evidence/watch/stopped.png` shows the page after a stop.
- **A stop during a send.** The latch is checked before each effect, not during one; `evidence/kill-anywhere/` covers every boundary between events.

### Files

- `stopped.jsonl`, `stopped.log`: the run the button stopped.
- `events.txt`: the dashboard's event stream during that run.
- `next.jsonl`: the run after `graveyard kill --clear`.
- `results.txt`: the checks above.
