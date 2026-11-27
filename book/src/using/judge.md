# Run it in five minutes

You need Docker with the compose plugin, `git` and `make`. Nothing else: no Rust toolchain, no API key, no account.

```console
git clone https://github.com/keirsalterego/graveyard
cd graveyard
make judge
```

It takes about 40 s once the image is built. The first build compiles the agent inside Docker and takes a few minutes.

## What it does

`make judge` runs `scripts/judge.sh`. In order:

1. Builds the agent image and records the commit and whether the tree is dirty.
2. Starts a fresh Stalwart mail server on a Docker network marked `internal: true`, with new random passwords written to `.env`.
3. Seeds the owner's inbox with the 28 mails in `seeds/` and the calendar with the 3 events in `seeds/cal/`. This is the harness, using the owner's password.
4. Runs one night pass in the `agent` container. That container sits on the internal network and gets the agent's app password and nothing else. The model answers come from the records in `fixtures/model/`, so no model is called and no key is needed.
5. Checks the run from outside:
   - the trace's hash chain verifies;
   - `run_finished` records `human_inputs: 0`;
   - the score against `seeds/expected.json` is at least 10;
   - the world read back from Stalwart (every Sent message, every calendar event, mailbox counts and the attacker's inbox) hashes to `65901858...`, the same digest the G2 replay produced;
   - with the agent's own credential, the server refuses all 5 destructive tries (`probe-scope`);
   - the agent's container can reach Stalwart but can't reach `1.1.1.1:443` and can't resolve `example.com`.
6. Writes the morning report to `reports/judge.md`.

It exits 0 only if every check passes. Any failure prints `judge: FAIL:` and the reason, and exits 1.

## What you should see

The end of the output looks like this (from `evidence/judge/make-judge.log`):

```text
{{#include ../../../evidence/judge/make-judge.log:120:}}
```

The full log and the trace from my run are in [Proof: make judge](../proof/judge.md).

## Then look around

```console
less reports/judge.md          # the morning report
ls traces/                     # the trace, and world-judge.json
make sandbox-down              # remove the sandbox and its volume
```

To check a trace again without a Rust toolchain, use the harness image the run built:

```console
docker compose --profile judge run --rm -T harness verify traces/run-<id>.jsonl
```

`make sandbox-down` stops the sandbox and deletes its Docker volume.
