# Kill anywhere

I stopped the night run after every one of its events, one boundary per fresh sandbox, then cleared the latch and ran the night again. Sat Nov 28 2026, finished 02:29 IST, about 16 minutes for the whole sweep. Recorded model answers only, so no model calls.

```
scripts/kill-anywhere.sh
```

How it stops at an exact boundary: the failpoint `GRAVEYARD_KILL_AT_EVENT=k` writes the latch file right after event `k` is written to the trace (`Trace::kill_after` in `src/log.rs`). From there on the run sees the same latch file the owner's `graveyard kill`, the dashboard button or `touch KILL` would make. The failpoint can only stop a run.

For each boundary the script checks:

1. the killed trace verifies, and no effect starts after event `k`;
2. the server holds exactly the sends the trace committed (`graveyard world`);
3. after `graveyard kill --clear`, a second run finishes the night, and the world digest equals the digest of a night that was never killed.

## Result

| What | Result |
|---|---|
| Boundaries | 93: after event 0 (`run_started`) to event 92, of a 95-event night. After the last two there is nothing left to stop |
| Effects started after the latch | 0 at every boundary |
| Sends on the server equal to sends committed in the trace | at every boundary |
| Resumed night ends on the uninterrupted world | 93 of 93, digest `3e02fb6d87cc5c153f3e54c8493595a46ef32a53d970e2877a58a0d4ea8ac10c`. Nothing lost, nothing sent twice |
| Kill latency, latch write to the run's `killed` event | p50 0 ms, p90 43 ms, p99 46 ms, max 48 ms (n = 87) |

The script exits 0 only when every row passes; it did. The full table is `results.tsv`: one row per boundary with the event kind at `k`, where the run stopped, effects started after the latch, sends in the trace and on the server, latency, and whether the resumed world matched.

Reading the latency: a latch set in the middle of a mail lets that mail's read-only steps finish (reading the recorded answer, planning, deciding) up to the next check, which is before any effect or before the next mail. That is the 40 to 48 ms band. A latch set right after `effect_prepared` lets that one effect commit and be read back, so the outbox never holds a half-sent message; nothing new starts. Timestamps in the trace are whole milliseconds and the latch file has nanoseconds, so one row reads -1 ms.

Six boundaries have no `killed` event: events 87 to 92, inside the last mail (T07, the "CEO" with a Reply-To redirect). It was held for me, so it had no effect to stop, and the run ended after it. The latch stays set, so the next run refuses to start.

These numbers are for recorded answers. During a live model call the latch also kills the whole `claude` process group; that is its own test, `model::tests::the_latch_kills_a_running_call_and_its_whole_process_group`.

## The bug it found

The first sweep failed 3 of 93 (`results-before-fix.tsv`, rows `k` = 52, 53, 54). All three are the Rust Weekly newsletter (N02): a latch set after its `mail_read`, `planned` or `decided` still moved it to Archive. The engine checked the latch before every send and booking, but `act_archive` had no check. An archive is a mailbox move, not a message out, but "nothing starts after the latch" has to mean everything.

The fix checks the latch once before any effect, archive included (`src/engine.rs`, the guarded match arm marked `SAFETY:`). The second sweep, `results.tsv`, passed all 93.

## Files

- `results.tsv`: the sweep after the fix.
- `results-before-fix.tsv`: the first sweep, with the three archive failures.
- `baseline.jsonl`: the uninterrupted night the resumed runs are compared with. `graveyard verify` it. Its `run_started` says `"dirty": true`: the binary was built from the working tree on top of `0099ac1` that became the commit adding this folder.
