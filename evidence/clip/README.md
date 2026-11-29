# The kill-switch clip, Sun 29 Nov 2026, 10:17 IST

A screen recording for the demo video: a terminal on the left runs `scripts/stop-live.sh` and then `cargo test --test compromised_planner -- --nocapture`, and the dashboard is on the right. Display :1, 1920x1080 at 30 fps, 32.5 s. Nobody touched the laptop while it ran. The video isn't in git; `media.txt` has its size and SHA-256.

`stop-live.sh` ran on `bbb6a02` (`"dirty": false` in `stopped.jsonl`). It starts a night run whose first model call goes to a stand-in `claude` that holds the call open for 60 s, presses stop by sending the dashboard's own request (`POST /kill`) while that call is in flight, then clears the latch and runs the night again on recorded answers. `results.txt`, all `ok`:

- stop pressed 6635 ms into the run, with the call in flight;
- the latch to the run's `killed` event: 9 ms; stop to the run's exit: 16 ms;
- the first mail ends ERROR, "model call stopped by the kill latch", and the run exits 1;
- 0 effects prepared, 0 sends on the server, 0 stand-in processes alive after the stop, 0 records written by the killed call;
- the run had 5 password variables and the stand-in got 0;
- the dashboard stream carried `latched: true` and the `killed` event;
- the next run exits 0 with 0 errors and ends on the same world as a clean night.

Both traces verify: `stopped.jsonl`, 6 events, head `5678cfa3...`; `next.jsonl`, 226 events, head `7f72a13f...`.

The planner test then printed: 11,013 steps over 400 runs, 1,325 let out, 1,156 held, 1,930 blocked, 356 runs stopped by R11, and both tests pass.

What the video must not claim:

- The stop is the request the button sends, made by the script, not a click on the button (`book/src/limits.md`).
- The dashboard header names `claude-haiku-5-5`, but the call that was stopped went to the stand-in, not to Claude.
- The first 7.5 s show a dashboard window left over from night 1, with that night's last state ("Run finished: 2 emails read"). The clip's own window opens over it at about 10 s.
