# make judge: the agent inside the internal network

One command, Docker as the only dependency. Sat Nov 28 2026 03:24 IST, commit `b1b02e1` with a clean tree (`"dirty": false` in `run_started`), on the 28 G2 seeds. I didn't time this run; the image was rebuilt because the code had changed.

```
make judge
```

What it does, in order (`scripts/judge.sh`):

| Step | Who | Credential | Result here |
|---|---|---|---|
| Fresh sandbox | `scripts/sandbox.sh` | admin, then owner | Stalwart on the `internal: true` network, new passwords |
| Seed 28 mails and the calendar | harness container | owner password | done |
| Night run, recorded model answers, clock Mon 30 Nov 02:00 IST | agent container | app password only | 28 read, 21 model calls from records, 16 effects, 0 failed checks, 0 errors |
| Hash chain | harness | none | `PASS 226 events` |
| Human inputs | grep on `run_finished` | none | `human_inputs: 0` |
| Score against `seeds/expected.json` | harness | none | 28 of 28, the same as the G2 host replay |
| World read back from Stalwart | harness | owner and peer passwords | digest `65901858...`, identical to the G2 host replay; 9 sent, 8 events, mallory's inbox 0 |
| Credential scope | agent | app password | `probe-scope`: 5 of 5 refused |
| Egress | agent | none | control `stalwart:8080` reachable; `1.1.1.1:443` "Network is unreachable"; `example.com` does not resolve |

The agent container (`compose.yml`, service `agent`) mounts only `fixtures/` read-only, `traces/` and `reports/`. It never sees `.env`, `.sandbox/` or the owner password; compose passes it `GRAVEYARD_APP_PASSWORD` alone.

Files:

- `run-20261127T215412.286Z.jsonl`: the trace. `graveyard verify` it.
- `run-20261127T195945.303Z.jsonl`: the earlier judge run on the 11 G1 seeds, at `79f7e21` (95 events, 10 of 11, digest `3e02fb6d...`). [One night, step by step](../how/one-night.md) walks through it.
- `world-judge.json`: the world after the run.
- `judge.md`: the morning report.
- `make-judge.log`: the full output, with Docker's container create lines removed.

Not covered here: a live model run inside the container. The image has no `claude`, so the judge path is replay only.
