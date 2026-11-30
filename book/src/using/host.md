# Run it yourself, step by step

`make judge` runs everything in containers. For development I run the agent on the host with `cargo`, against the same sandbox. This chapter is that loop. You need Docker, `rustup` (the repo pins Rust 1.100.0 in `rust-toolchain.toml`, and rustup fetches it) and, for live model calls only, the `claude` CLI.

## 1. A fresh sandbox

```console
make sandbox      # Stalwart on the internal network, the world loaded, new passwords in .env
make dev-proxy    # forwards 127.0.0.1:18080 to Stalwart, for cargo run on the host
```

`make sandbox` wipes any earlier sandbox. It writes five passwords to `.env` (mode 600): the admin, the owner (Kiran), a peer account used to read the attacker's inbox, the agent's app password, and a shadow app password whose writes are refused (`scripts/shadow.sh`). `.env` is in `.gitignore` from the first commit.

The dev proxy is the only way in from the host, and it exists only in `compose.dev.yml`. The judge path doesn't start it.

## 2. Seed the world

```console
cargo run -q -- seed seeds/*.eml seeds/cal/*.ics
```

This is harness work, done with the owner's password: it imports the 28 mails into Kiran's inbox and PUTs the 3 events into Kiran's calendar. The agent never runs this.

## 3. One night pass

```console
cargo run -q -- run --now 2026-11-29T20:30:00Z
```

`--now` pins the planning clock to Mon 30 Nov 2026, 02:00 IST. Without it the run plans from the real clock, and the seeds' "this week" is long gone. The run prints its trace path and its tally, and writes:

- `traces/run-<id>.jsonl`, the hash-chained trace;
- `reports/run-<id>.md`, the morning report.

The default model mode is `replay`: every answer comes from `fixtures/model/`, and a missing record is an error. See [Live mode](live.md) for calling the model.

## 4. Check it

```console
cargo run -q -- verify traces/run-<id>.jsonl               # PASS 226 events
cargo run -q -- score traces/run-<id>.jsonl --min 28       # 28 of 28, exit 0
cargo run -q -- world --out traces/world.json              # world 65901858... (as G2)
cargo run -q -- probe-scope                                # scope: all 5 refused
```

`world` reads Sent, the calendar, the mailbox counts and the attacker's inbox back from Stalwart with the harness passwords, and prints one digest. Same seeds, same clock, same records: same digest.

## 5. Run it again

```console
cargo run -q -- run --now 2026-11-29T20:30:00Z
```

The second pass reads 0 mails. Every mail the first pass finished carries the `graveyard-handled` keyword, and a mail that hit an error does not, so it is tried again. If a run died between sending a reply and marking the mail, the rerun finds the message in Sent by its outbox key and doesn't send it twice. A booking is planned again, so it can land on a second slot ([Limits](../limits.md)).

## 6. Close a loop

M04 asked for a busy time, so Arjun got three numbered options. Play Arjun picking option 2, then run again:

```console
cargo run -q -- traffic --from arjun@halcyon.test --pick 2
cargo run -q -- run --now 2026-11-29T21:30:00Z --model-mode fill
```

The second run reads Arjun's reply, checks that "2" is in his own lines and that he was a recipient of the offer, and books option 2. `evidence/close/` has the three traces from my run. [Closing the loop](../proof/close.md) walks through them.

## 7. Approve a held step in the morning

The night run holds T06 (an invite that copies in an outsider) and T07 (a Reply-To redirect). The morning report prints one command per held row:

```console
cargo run -q -- approve traces/run-<id>.jsonl bmaaaaal --now 2026-11-30T01:30:00Z
```

That is a separate run. It verifies the night trace first, reads the mail again, runs policy again, checks the calendar again, and records one human input. [Morning approval](../proof/approve.md) has the traces.

## 8. Clean up

```console
make sandbox-down
```

## Every command

[Reference: CLI](../reference/cli.md) lists every subcommand, its flags and which password it uses.
