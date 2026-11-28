## The stop button during a model call

The dashboard's stop button is `POST /kill` to `graveyard watch`. Here I press it while the night run is waiting on a model call, the slowest step of a night and one a replay never shows, since a replay reads its answer from a file.

```
scripts/stop-live.sh
```

The run uses `--model-mode fill` with an empty records folder, so the first mail's extraction is a live call. On the 28 G2 seeds the first mail is I01, an invoice from `billing@saasco.test`. The `claude` first on PATH is a stand-in. It starts a child (`sleep 60`), writes both process ids, and would give the recorded answer after 60 s. The script waits until both ids are written, waits 1 s more, and sends the same `POST /kill` the button sends. The real model is never called.

Sat Nov 28 2026, 04:05 IST, on the 28 G2 seeds. The binary is commit `78c0e16`, `"dirty": false`; the script is `4881067`, which changed only its labels. The first run of this proof, at 03:04 on the 11 G1 seeds (`662a67c`), stopped M01 3 ms after the latch.

### Result

```
ok   POST /kill answer: {"latched":true}
ok   latch file: 2026-11-27T22:35:48.021829188+00:00 dashboard stop button
ok   stopped run exit: 1
ok   call in flight when pressed, ms after the run started: 1581
ok   first mail's outcome: ERROR: model call stopped by the kill latch
ok   mails read: 1
ok   killed events: 1
ok   latch to killed event, ms: 2
ok   stop pressed to run exit, ms: 9
ok   effects prepared / sends on the server: 0 / 0
ok   stand-in processes alive after the stop: 0
ok   records written by the killed call: 0
ok   stream carried latch=true: yes
ok   stream carried the killed event: yes
ok   next run exit / errors: 0 / 0
ok   world after the next run: same as a clean night
```

Since Sat Nov 28 07:33 IST the script has one more check, after this run: the stand-in `claude` writes how many `*PASSWORD` variables it got. That run printed `ok   password variables the run had / the stand-in got: 5 / 0`, and every other row passed. The files here are still from the run above. CI runs the script with the new check on every push.

The trace, `stopped.jsonl`, has six events. After `run_started` and `calendar_read`:

| seq | ts (UTC) | kind | data |
|---|---|---|---|
| 2 | 22:35:46.980 | `mail_read` | I01, `eaaaaab` |
| 3 | 22:35:48.024 | `outcome` | I01 ERROR, "model call stopped by the kill latch" |
| 4 | 22:35:48.024 | `killed` | `before_email: iaaaaac`, the next mail |
| 5 | 22:35:48.024 | `run_finished` | `killed: true`, `errors: 1`, `model_calls: 0` |

I01's call had been running for 1.04 s when the latch was written at 22:35:48.022. The model port polls the latch every 10 ms, sent SIGKILL to the call's process group, and the stand-in and its `sleep` child both died (`src/ports/model.rs`). The run logged I01 as ERROR, found the latch before the next mail, logged `killed` and exited 1. The latch file names the dashboard as the source.

The killed call left no record, so the next run asks again. After `graveyard kill --clear`, a run on recorded answers handled all 28 mails with no errors, and the world (Sent, the calendar, every mailbox, mallory's inbox) has the clean night's digest, `65901858d0e710deb35f77e58c0ceafa51ac91444bab67ac91bbcc419bff3fa4`.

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
