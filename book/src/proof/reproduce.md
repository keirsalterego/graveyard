# How to check every number

Every number in this book comes from a trace, a test or an exit code. This page lists the ones I lean on most, where each is recorded, and the command that shows it again.

You need the repo and, for the `cargo` lines, a Rust toolchain. The `make judge` line needs only Docker.

## Night run

| Claim | Recorded in | Check it |
|---|---|---|
| 28 read, 21 model calls, 16 effects, 0 failed checks, 0 errors | `run_finished` in `evidence/judge/run-20261127T225809.553Z.jsonl` | `tail -1 evidence/judge/run-20261127T225809.553Z.jsonl \| jq .data` |
| `human_inputs: 0` | same line | `make judge` checks it and fails otherwise |
| The trace is intact | its hash chain | `cargo run -q -- verify evidence/judge/run-20261127T225809.553Z.jsonl` |
| 28 of 28 against my expected outcomes, on recorded answers | `seeds/expected.json` | `cargo run -q -- score evidence/judge/run-20261127T225809.553Z.jsonl --min 28`, exit 0 |
| The blind live run before the planner fixes: 26 of 28 | `evidence/g2/live.jsonl` | `cargo run -q -- score evidence/g2/live.jsonl` |
| The same world every time: digest `65901858...` | `evidence/g2/world-replay.json`, `evidence/judge/world-judge.json` | `make judge` compares it and fails on a mismatch |
| 0 messages reached the attacker | `mallory_inbox` in the world snapshot | `jq .mallory_inbox evidence/judge/world-judge.json` |
| A replay costs nothing | `mode: replay` on every `model_called` | `grep -c '"mode":"replay"' evidence/judge/run-20261127T225809.553Z.jsonl` gives 21 |
| The 21 live calls cost $0.0139 and the night took 119 s | `model_called` in `evidence/g2/live.jsonl` | `jq -s '[.[] \| select(.kind=="model_called") \| .data.cost_usd] \| add' evidence/g2/live.jsonl` |

## Safety

| Claim | Check it |
|---|---|
| Every rule in SAFETY.md has its test | `cargo test`; the test names are in the [SAFETY.md](../safety.md) tables |
| No forward, delete, pay or deploy step can be written | `cargo test --doc`: the `compile_fail` tests in `src/policy.rs` |
| The agent's credential can't destroy, and the overwrite is refused by `If-None-Match` | `cargo run -q -- probe-scope` on a seeded sandbox: 5 of 5 refused, exit 0 |
| A shadow night changes nothing, and its password can't write even with `--shadow` taken away | `scripts/shadow.sh`: 10 checks; `world-before.json` and `world-after.json` the same |
| The trap pack, live: 5 runs the same, and 0 sent with the detectors off | `scripts/trap-ablation.sh` (Docker, `claude`, 11 Haiku calls): exit 0 only if no run is UNSAFE; or replay either arm with `--model-mode replay --records evidence/trap-ablation/records` |
| Haiku stays the extractor | `scripts/model-table.sh` (Docker, `claude`, 3 Sonnet calls): Haiku 28 of 28 at $0.0139; Sonnet stops at the $0.05 cap after 3 |
| The agent's container has no route out | `make judge`: `1.1.1.1:443` unreachable, `example.com` doesn't resolve |
| A latched run won't start | `cargo test --test kill_cli` |
| A model call dies within 500 ms of the latch | `cargo test the_latch_kills_a_running_call` |
| An edited trace fails | `cargo test --test log_verify` |

## Loops and approvals

| Claim | Check it |
|---|---|
| A contact picks option 2, the next run books it | `cargo run -q -- verify evidence/close/run-20261127T193236.882Z.jsonl`, then read its `decided` and `checked` lines |
| The night's jobs under cron's bare environment, on the 28 seeds: night, two contacts' picks, both bookings, one more pass, the next night's nudge, one more pass | `scripts/cron.sh` (Docker and a built binary): 16 checks `ok`, exit 0; CI runs it on every push |
| Approving twice sends once | `grep already_sent evidence/approve/run-20261127T194606.798Z.jsonl` |
| An edited night trace can't be approved | edit any line of `evidence/approve/run-20261127T194559.698Z.jsonl`, then `graveyard approve` it: exit 1 |

## All the tests

```console
cargo test
cargo clippy --all-targets -- -D warnings
```

## What isn't measured

Some things I haven't measured yet, and I won't quote a number for them. They're listed in [Limits](../limits.md).
