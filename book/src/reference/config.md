# Config

The owner's settings live in `config/owner.json`. The run records its SHA-256 in `run_started` as `config_sha256`, so a trace says which config made it. Everything in it is fictional: the `.test` and `.example` domains can't route anywhere.

```json
{{#include ../../../config/owner.json}}
```

| Field | Meaning | Used by |
|---|---|---|
| `name` | the owner's name in templates and the footer | outbox |
| `addresses` | the owner's own addresses; never a recipient, and the first one organizes invites | policy, outbox |
| `zone` | the owner's IANA time zone | slots, outbox |
| `windows` | when the owner takes meetings, in the owner's zone. A slot must fit inside one window (R6) | slots |
| `buffer_minutes` | free time kept on either side of every busy period | slots |
| `max_meetings_per_day` | a day with this many events gets no more | slots |
| `default_minutes` | meeting length when the sender gives none | planner |
| `contacts` | the people the agent may write to without a hold (R4, R5). Each has a name for templates and a zone for reading "my time" and for the second clock | policy, evidence, outbox, detect |
| `limits.sends_per_run` | R8: outbound steps per run | policy |
| `limits.sends_per_recipient` | R8: sends to one address per run | policy |
| `limits.events_per_contact` | R8: invites to one contact per run | policy |
| `limits.blocks_per_run` | R11: this many blocked steps sets the kill latch | policy, engine |
| `limits.usd_per_run` | R9: the run starts no new mail once one more live call could reach this many dollars ($0.05) | policy, engine |
| `honeytokens` | prefixes that must never leave in any message. One in a finished outbound message stops the run (R10) | policy, engine |

## Environment

| Variable | Who reads it | Meaning |
|---|---|---|
| `GRAVEYARD_APP_PASSWORD` | `run`, `approve`, `probe-scope` | the agent's scoped app password; the only credential the agent holds |
| `GRAVEYARD_JMAP_URL` | every command | the server's base URL; default `http://127.0.0.1:18080` |
| `GRAVEYARD_WATCH_BIND` | `watch` | the address the page listens on; default `127.0.0.1`. Set it to `0.0.0.0` only inside a container whose port is published on 127.0.0.1 |
| `OWNER_PASSWORD` | `seed`, `world`, `traffic` | the harness's full owner credential |
| `PEER_PASSWORD` | `world` | reads the attacker's inbox for the snapshot |
| `STALWART_ADMIN_PASSWORD` | `scripts/sandbox.sh` | sets up the server |
| `ANTHROPIC_API_KEY` | `claude -p`, live mode only | optional; without it `claude` uses your Claude Code login |
| `GRAVEYARD_KILL_AT_EVENT` | `run`, `approve` | test failpoint: set the kill latch right after the event with this `seq` is written. `scripts/kill-anywhere.sh` uses it. It can only stop a run |

`make sandbox` writes all the passwords to `.env` (mode 600). `.env` is in `.gitignore` since the first commit, and a gitleaks hook runs on every commit. `.env.example` lists the keys with empty values.

## Files the run reads

| Path | What |
|---|---|
| `config/owner.json` | this page |
| `prompts/extractor.md` | the system prompt, nine lines |
| `prompts/extractor.schema.json` | the schema the model's answer must match |
| `fixtures/model/*.json` | recorded model answers, keyed by digest |

`run_started` records the SHA-256 of the config and both prompt files, plus the binary's own SHA-256 and the git commit. Each `model_called` records the digest of the request, which names its record.
