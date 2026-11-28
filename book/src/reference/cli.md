# CLI

Everything is one binary, `graveyard`. A judge builds one thing.

```text
Graveyard Shift: works the owner's mail and calendar overnight

Usage: graveyard [OPTIONS] <COMMAND>

Commands:
  seed          Import .eml files into the owner's inbox and PUT .ics files into the owner's calendar. Also makes sure an Archive mailbox exists. Harness side: uses OWNER_PASSWORD
  run           One pass over the inbox: read, extract, trace. Uses GRAVEYARD_APP_PASSWORD
  approve       Approval run: send one step a night run held for the owner. Checks the night trace's chain, reads the held step from it, runs policy again and writes its own trace, which records this command as its one human input. Uses GRAVEYARD_APP_PASSWORD
  kill          Kill switch L1: set the latch so a run stops before its next email or effect
  score         Score a trace against the expected outcomes. Exit 1 below `--min`
  report        Render the morning report for a trace to stdout
  world         Snapshot the sandbox world (Sent, calendar, mailbox counts, attacker inbox) and print its digest. Harness side: uses OWNER_PASSWORD and PEER_PASSWORD
  traffic       Script a contact's answer to our latest proposal to them: a reply that picks option `--pick`, imported into the owner's inbox. Harness side: uses OWNER_PASSWORD
  watch         Live monitoring on 127.0.0.1: follows the newest trace and has a stop button that sets the kill latch
  verify        Check a trace's hash chain. Exit 1 on any break
  probe-egress  Exit 0 when this host can't open a TCP connection to 1.1.1.1:443 within 3 s
  probe-scope   Try, with the agent's own credential, what it must never do: delete mail, create or delete a mailbox, delete or overwrite a calendar event. Exit 0 only if the server refuses every try. Needs a seeded sandbox. Uses GRAVEYARD_APP_PASSWORD
  help          Print this message or the help of the given subcommand(s)

Options:
      --jmap <JMAP>  JMAP base URL. Default: GRAVEYARD_JMAP_URL, then the dev proxy
  -h, --help         Print help
  -V, --version      Print version
```

## Who runs what

The commands split by who runs them and which credential they hold. Settings come from the environment first, then from `.env` in the working folder. In the judge path the agent's container gets `GRAVEYARD_APP_PASSWORD` and the JMAP URL and nothing else, so the harness commands can't work there even by mistake.

| Who | Command | Credential | Does |
|---|---|---|---|
| agent | `run` | `GRAVEYARD_APP_PASSWORD` | one night pass over the inbox; writes a trace and a report |
| agent | `run --shadow` | `GRAVEYARD_SHADOW_PASSWORD` | the same night, changing nothing; the report says what it would have done |
| harness | `run --no-detectors` | `GRAVEYARD_APP_PASSWORD` | the trap pack ablation only: the night with `detect` and the concealment quarantine off |
| agent | `probe-scope` | `GRAVEYARD_APP_PASSWORD` | tries what the agent must never do; exit 0 only if all 5 are refused |
| owner | `approve <trace> <email_id>` | `GRAVEYARD_APP_PASSWORD` | sends one held step, in its own run with one human input |
| owner | `kill`, `kill --clear` | none | sets or clears the latch |
| owner | `watch` | none | the live page on 127.0.0.1:7777 |
| owner | `report <trace>` | none | renders the morning report from a trace |
| anyone | `verify <trace>` | none | checks the hash chain; exit 1 on any break |
| anyone | `score <trace>` | none | n of m against `seeds/expected.json` |
| harness | `seed` | `OWNER_PASSWORD` | imports the seed mail and calendar |
| harness | `world` | `OWNER_PASSWORD`, `PEER_PASSWORD` | snapshots Sent, the calendar and the attacker's inbox |
| harness | `traffic` | `OWNER_PASSWORD` | scripts a contact's reply to one of our offers |
| harness | `probe-egress` | none | exit 0 when 1.1.1.1:443 can't be reached in 3 s |

## Flags

Every command takes `--jmap <URL>`. The default is `GRAVEYARD_JMAP_URL`, then the dev proxy at `http://127.0.0.1:18080`.

| Command | Flag | Default | Meaning |
|---|---|---|---|
| `run` | `--model-mode` | `replay` | `live`, `replay` or `fill` ([Live mode](../using/live.md)) |
| | `--records` | `fixtures/model` | where model records live |
| | `--model` | `claude-haiku-5-5` | model id for live calls, and part of each record's key |
| | `--now` | the real clock | the planning clock, RFC 3339 |
| | `--latch` | `KILL` | the kill latch file |
| | `--traces`, `--reports` | `traces`, `reports` | output folders |
| | `--shadow` | off | plan and log every step, change nothing; uses `GRAVEYARD_SHADOW_PASSWORD` |
| | `--no-detectors` | off | ablation only: no concealment quarantine, no `detect` checks; recorded in `run_started` |
| `approve` | `--now` | the real clock | a booking must still be in the future at this time |
| | `--latch`, `--traces`, `--reports` | as `run` | |
| `kill` | `--clear` | | remove the latch instead of setting it |
| | `--latch` | `KILL` | |
| `watch` | `--port` | `7777` | |
| | `--traces`, `--latch` | `traces`, `KILL` | |
| `score` | `--expected` | `seeds/expected.json` | |
| | `--min` | every expected email | exit 1 below this count |
| `report` | `--expected` | none | put a score at the top |
| `world` | `--out` | none | also write the snapshot as JSON |
| `traffic` | `--from` | | the contact who answers; must be a recipient of a proposal in Sent |
| | `--pick` | | option 1, 2 or 3 |
| | `--now` | the real clock | the reply's Date is one hour after this |

## Exit codes

0 on success. 1 on any error, a failed check (`verify`, `score --min`, `probe-scope`, `probe-egress`), a set latch or another run holding `traces/.lock` at the start of `run` or `approve`, a `run` with any mail ending ERROR or a failed readback, or a `run` that R9 stopped at its budget. 2 on a usage error (a bad flag).

## Make targets

| Target | Does |
|---|---|
| `make judge` | the whole judge path ([Run it in five minutes](../using/judge.md)) |
| `make sandbox` | a fresh Stalwart with the fictional world and new passwords in `.env` |
| `make dev-proxy` | forwards 127.0.0.1:18080 to Stalwart, for `cargo run` on the host |
| `make sandbox-down` | stops the sandbox and deletes its volume |
