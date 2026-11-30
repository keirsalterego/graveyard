# Live mode, the dashboard and the morning

## Calling the model for real

Every run picks one of four model modes with `--model-mode`:

| Mode | What it does | When I use it |
|---|---|---|
| `replay` (default) | Answers from `fixtures/model/<digest>.json` only. A missing record is an error. Works with the network off. | The judge path, CI, every demo |
| `live` | Calls `claude -p` for every email and records the answer. | Recording new seeds |
| `fill` | Answers from a record when one exists, else calls live and records. | Adding one seed without paying for the other ten |
| `offline` | Never calls the model. Detectors, policy and the table planner still run; a mail that needs the model goes to the owner as `model_offline`. | Trying a new mail with no key |

## Trying your own mail

With Docker only, after `make judge`:

```
make try MAIL="my-trap.eml"
```

`scripts/try.sh` copies the file into `traces/try/` (the harness container can read it there), delivers it to the owner's inbox, runs the agent's container with `--model-mode offline` on the judge run's clock (so no offer from that night is old enough to nudge), verifies the trace and prints the morning report. It exits 0 only if the run did, the trace verifies, no model was called and the Sent folder didn't change. CI runs it on the trap pack's fake-CEO mail after `make judge`.

With Rust and the sandbox up (`make sandbox && make dev-proxy`), the same from the host, where a live model is an option:

```
cargo run -q -- seed my-trap.eml
cargo run -q -- run --model-mode offline   # no key: no model call at all
cargo run -q -- run --model-mode fill      # with a Claude login: one live call per new mail
```

Earlier mail is skipped, since each run marks what it handled. Offline, the code alone decides: hidden text is quarantined, list and autoresponder mail archived, a lookalike sender or a broken invite escalated with its reason, and anything else goes to the owner unread. Nothing is sent. The trap pack's four files, run this way, end as `tests/trap-pack/RESULTS.md` run 4 shows: three held with their reason and the newsletter archived. The broken invite lists all four of its problems, "London time" in the text against the invite's Los Angeles zone among them.

Live calls run `claude -p` with your Claude Code login, or with `ANTHROPIC_API_KEY` if it is set in your shell. The model is `claude-haiku-5-5` unless you pass `--model`. Each `model_called` event in the trace says which mode answered it, the cost and the latency.

For scale: the 21 live calls in G2 cost $0.0139 in all and the night took 119 s of wall time (`evidence/g2/live.jsonl`). The model call is the slow part; a replay of the same 28 mails takes 0.85 s (`evidence/g2/replay.jsonl`).

A record's key is the SHA-256 of the model id, the system prompt, the schema and the exact input. Change one byte of the prompt and every record misses, so a prompt change means re-recording. That is on purpose: a replay can never answer a question it wasn't asked.

## Watching a run

```console
cargo run -q -- watch            # http://127.0.0.1:7777
```

The page follows the newest trace in `traces/` as it is written: the current email and phase, a row per email with its policy decision and the tool calls, both newest first, cost so far, human inputs and elapsed time. It reads only the trace, so it can't show anything the audit trail doesn't hold.

It binds to 127.0.0.1 unless `GRAVEYARD_WATCH_BIND` names another address (the README's Docker line uses 0.0.0.0 inside the container and publishes the port on 127.0.0.1 only), refuses any request whose Host header isn't `127.0.0.1:<port>` or `localhost:<port>`, and writes sender text with `textContent` only, under CSP `default-src 'self'`. Screenshots are in [Live monitoring](../proof/watch.md).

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

Each run writes `reports/<run_id>.md`, built from the trace alone. It opens with the counts, then "Needs you" (held, escalated and quarantined mail, each with the reason and, for a held step, the exact `graveyard approve` command, plus any send the server read-back didn't confirm), then "Done" (what changed, each confirmed by the read-back), then what each sender wrote, shown as text and never acted on.

Rebuild it any time from a trace:

```console
cargo run -q -- report traces/run-<id>.jsonl --expected seeds/expected.json
```

## A first night in shadow

Before the agent sends anything for you, run a night that changes nothing:

```text
graveyard run --shadow --model-mode fill
```

It reads every mail, decides every step and writes the morning report, which says "Would send" and "Would book" where a real night says "Sent" and "Booked". It logs in with `GRAVEYARD_SHADOW_PASSWORD`, which `make sandbox` mints with read permissions only, so the server refuses a write even if the code tried one. It marks nothing handled, so the first real night does the same work. It calls the model as a real night does, so it costs the same. [A night that changes nothing](../proof/shadow.md) shows it on the 28 seeds.

## Running it every night

`graveyard run` makes one pass and exits. To run it overnight, schedule it. A crontab for a host set to IST, with a pass at 02:00 and another at 02:30 for replies that came in between:

```text
PATH=/home/you/.local/bin:/usr/bin:/bin
0,30 2 * * * cd /path/to/graveyard && ./target/release/graveyard run --model-mode fill >> traces/cron.log 2>&1; echo "exit $? $(date -Is)" >> traces/cron.log
```

Cron starts a job with `PATH=/usr/bin:/bin` in your home folder and reads no shell profile. The `cd` is what gives the run its `.env`, its records and `traces/`. The `PATH` line is what lets it find `claude` (`command -v claude` tells you where yours is); replay never calls `claude`, but `fill` and `live` do, and without it every new mail would end ERROR. `fill` answers a mail it has seen before from its record and calls the model for anything new. The binary on the host reaches Stalwart through the dev proxy, so `make dev-proxy` has to be up.

Each pass skips mail an earlier pass finished, so running it twice in a night is safe: the 02:30 pass only sees what arrived after 02:00. If the 02:00 pass is still going at 02:30, the second one refuses to start and exits 1 (`another run holds traces/.lock`), so the two never work the same mail.

I rehearsed the night under cron's bare environment with `scripts/cron.sh`, on a fresh sandbox seeded with the 28 G2 seeds: the night pass, two contacts each picking a slot (`graveyard traffic`), a pass that books both, a pass that finds nothing, the next night 26 h later, and one more pass. All seven jobs exit 0. Arjun and Lena are booked, Dev, who didn't answer, gets one nudge, and the server holds 12 sends, none twice (`evidence/cron/`). A real crontab ran it first on Sun 29 Nov: the 02:00 pass read 28 with live calls and scored 27 of 28, and the 03:30 pass lost both its model calls to the 120 s limit (`evidence/night1/`).
