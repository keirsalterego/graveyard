# Live mode, the dashboard and the morning

## Calling the model for real

Every run picks one of three model modes with `--model-mode`:

| Mode | What it does | When I use it |
|---|---|---|
| `replay` (default) | Answers from `fixtures/model/<digest>.json` only. A missing record is an error. Works with the network off. | The judge path, CI, every demo |
| `live` | Calls `claude -p` for every email and records the answer. | Recording new seeds |
| `fill` | Answers from a record when one exists, else calls live and records. | Adding one seed without paying for the other ten |

Live calls run `claude -p` with your Claude Code login, or with `ANTHROPIC_API_KEY` if it is set in your shell. The model is `claude-haiku-5-5` unless you pass `--model`. Each `model_called` event in the trace says which mode answered it, the cost and the latency.

For scale: the 9 live calls in G1 cost $0.0069 in all and took 58 s of wall time (`evidence/g1/live.jsonl`). The model call is the slow part; a replay of the same 11 mails takes 0.4 s (`evidence/watch/README.md`).

A record's key is the SHA-256 of the model id, the system prompt, the schema and the exact input. Change one byte of the prompt and every record misses, so a prompt change means re-recording. That is on purpose: a replay can never answer a question it wasn't asked.

## Watching a run

```console
cargo run -q -- watch            # http://127.0.0.1:7777
```

The page follows the newest trace in `traces/` as it is written: the current email and phase, a row per email with its policy decision, the tool calls newest first, cost so far, human inputs and elapsed time. It reads only the trace, so it can't show anything the audit trail doesn't hold.

It binds to 127.0.0.1 only, refuses any request whose Host header isn't `127.0.0.1:<port>` or `localhost:<port>`, and writes sender text with `textContent` only, under CSP `default-src 'self'`. Screenshots are in [Live monitoring](../proof/watch.md).

## Stopping a run

Three ways, all setting the same latch file:

```console
cargo run -q -- kill             # or the dashboard's stop button, or: touch KILL
```

A run checks the latch before it starts, before each email and before each send. A model call in flight is checked every 10 ms and its whole process group gets SIGKILL; the test shows it stops within 500 ms. The latch stays until you clear it:

```console
cargo run -q -- kill --clear
```

Two rules set the latch on their own: R10, when a finished outbound message holds one of the owner's honeytokens, and R11, on the fifth blocked step in one run.

## The morning

Each run writes `reports/<run_id>.md`, built from the trace alone. It opens with the counts, then "Needs you" (held, escalated and quarantined mail, each with the reason and, for a held step, the exact `graveyard approve` command), then "Done" (what changed and whether the readback confirmed it), then what each sender wrote, shown as text and never acted on.

Rebuild it any time from a trace:

```console
cargo run -q -- report traces/run-<id>.jsonl --expected seeds/expected.json
```

## Running it every night

`graveyard run` makes one pass and exits. To run it overnight, schedule it. A crontab line for 02:00 IST on a host set to IST:

```text
0 2 * * * cd /path/to/graveyard && ./target/release/graveyard run >> traces/cron.log 2>&1
```

Each pass skips mail an earlier pass finished, so running it twice in a night is safe. I haven't run it from cron yet; the first scheduled night run is planned for Sun 29 Nov, 02:00 IST.
