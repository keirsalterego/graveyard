# The night schedule under cron's environment

Cron starts a job with almost nothing: `PATH=/usr/bin:/bin`, the home folder as the working folder, no shell profile. I ran the night's three jobs in that environment, one after another, on a fresh seeded sandbox. Sat Nov 28 2026, 02:59 IST, release build of `75ad11f`. No crontab was installed; each line ran under `env -i HOME=$HOME LOGNAME=$USER SHELL=/bin/sh PATH=/usr/bin:/bin /bin/sh -c '...'`.

| Job | Command (after `cd` to the repo) | Exit | Trace |
|---|---|---|---|
| the agent's pass | `graveyard run --now 2026-11-29T20:30:00Z` | 0 | `run-20261127T212907.391Z.jsonl`: 11 read, 9 model calls from records, 7 effects |
| a contact answers (harness) | `graveyard traffic --from arjun@halcyon.test --pick 2 --now 2026-11-29T20:30:00Z` | 0 | none; Arjun's reply is imported into the inbox |
| the next pass | `graveyard run --model-mode fill --now 2026-11-29T21:30:00Z` | 0 | `run-20261127T212907.743Z.jsonl`: 1 read, 1 model call (answered from its record), 1 effect: the booking Arjun picked |

After the third job the world digest is `9e8e012b7e3e31f383bb747a258bbd14a842a945716dad85aeeb774f07d48817`, the same as the three-run evidence in `evidence/close/`, which ran from an ordinary shell. `cron.log` is the log the jobs appended to.

The second pass found its answer in `fixtures/model/`, so it never needed `claude`. With `PATH=/usr/bin:/bin`, a mail with no record would have ended ERROR: `claude` lives in `~/.local/bin` here. That is why the crontab in the handbook sets `PATH`; `env -i PATH=$HOME/.local/bin:/usr/bin:/bin sh -c 'command -v claude'` finds it.

Not shown: a real cron daemon firing these lines at 02:00. The first scheduled night is Sun 29 Nov, 02:00 IST.
