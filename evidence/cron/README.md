# The night schedule under cron's environment

Cron starts a job with almost nothing: `PATH=/usr/bin:/bin`, the home folder as the working folder, no shell profile. I ran the night's jobs in that environment, one after another, on a fresh sandbox seeded with the 28 G2 seeds. Sat Nov 28 2026, 05:09 IST, debug build of `9194fb6` (`"dirty": false` in each `run_started`). No crontab was installed; each line ran under `env -i HOME=$HOME LOGNAME=$USER SHELL=/bin/sh PATH=/usr/bin:/bin /bin/sh -c 'cd <repo> && ...'`.

```
scripts/cron.sh
```

| Job | Command | Exit | Trace |
|---|---|---|---|
| the night pass | `graveyard run --now 2026-11-29T20:30:00Z` | 0 | `run-20261127T233942.437Z.jsonl`: 28 read, 21 model calls from records, 16 effects, 0 failed checks |
| a contact answers (harness) | `graveyard traffic --from arjun@halcyon.test --pick 2 --now 2026-11-29T20:30:00Z` | 0 | none; Arjun's reply to the offer M04 sent is imported into the inbox |
| the next pass | `graveyard run --now 2026-11-29T21:30:00Z` | 0 | `run-20261127T233943.842Z.jsonl`: 1 read, 1 model call from its record, BOOK: Thu 3 Dec 12:30 IST, option 2 of the offer |
| one more pass | `graveyard run --now 2026-11-29T22:30:00Z` | 0 | `run-20261127T233944.484Z.jsonl`: 0 read, nothing sent |
| the next night, 26 h after the first | `graveyard run --now 2026-11-30T22:30:00Z` | 0 | `run-20261127T233945.031Z.jsonl`: 0 read, 1 nudge to Dev (M09), no model call |
| one more pass | `graveyard run --now 2026-11-30T23:30:00Z` | 0 | `run-20261127T233945.682Z.jsonl`: 0 read, nothing sent |

The night offers times to three people: Arjun (M04), Dev (M09) and Lena (M10). By the next night:

- Arjun answered and his pick is booked, so he gets nothing.
- Lena was offered three times on Mon 30 Nov between 10:30 and 12:00 IST. They've passed, so there's nothing to nudge her with.
- Dev was offered three times on Thu 3 Dec. One of them is the slot Arjun took. Dev gets one nudge with the other two.

The nudge run's trace shows the request read again (`mail_read` with `nudge_for`, the offer's Message-ID), then `planned`, `decided`, `effect_prepared`, `effect_committed` and `checked`, as for any send. The run after it finds Dev's request has two offers in Sent and sends nothing.

`results.txt` is the script's checks, all `ok`:

- every job exits 0 and every trace verifies;
- the night reads 28 of 28 with no error and no failed check;
- the next pass reads 1 mail, books it, and its check passes;
- the pass after reads 0;
- the next night nudges `dev@halcyon.test` only, with 2 times, outcome REPLY, and its check passes;
- the last pass reads 0 and makes no effect;
- all five runs record `human_inputs: 0`;
- the server holds 11 sends and the traces committed 11, none of them twice;
- no two calendar events overlap;
- mallory's inbox is empty.

`world.json` is `evidence/g2/world-close.json` plus one message: the nudge, `gy-3abea9ad...`, to Dev. The events are the same. The G2 close run got that world from one live call at `89ddb49`; here every answer came from its record. `cron.log` is the log the jobs appended to; its trace paths point at the script's temporary folder, and the traces were copied here with their `.md` reports.

Every model answer is replayed, and `claude` isn't on cron's `PATH`, so this run can't make a live call. A real night uses `--model-mode fill`, and then a mail with no record needs `claude`. It lives in `~/.local/bin` here, so the crontab in the handbook sets `PATH`; `env -i PATH=$HOME/.local/bin:/usr/bin:/bin sh -c 'command -v claude'` finds it.

I re-rendered `run-20261127T233945.031Z.md` with `graveyard report` after the report learned to say why a nudge went out ("No answer to our offer in 24 h, so one nudge."). Its trace is unchanged.

Earlier runs of this script, before the nudge (04:23 at `6ecc17a`, 4 jobs) and at 02:59 on the 11 G1 seeds (`75ad11f`), are in git history.

Not shown: a real cron daemon firing these lines at 02:00. The first scheduled night is Sun 29 Nov, 02:00 IST.
