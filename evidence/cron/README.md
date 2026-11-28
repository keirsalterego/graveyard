# The night schedule under cron's environment

Cron starts a job with almost nothing: `PATH=/usr/bin:/bin`, the home folder as the working folder, no shell profile. I ran the night's jobs in that environment, one after another, on a fresh sandbox seeded with the 28 G2 seeds. Sat Nov 28 2026, 07:26 IST, debug build of `b09255d` (`"dirty": false` in each `run_started`). No crontab was installed; each line ran under `env -i HOME=$HOME LOGNAME=$USER SHELL=/bin/sh PATH=/usr/bin:/bin /bin/sh -c 'cd <repo> && ...'`.

```
scripts/cron.sh
```

| Job | Command | Exit | Trace |
|---|---|---|---|
| the night pass | `graveyard run --now 2026-11-29T20:30:00Z` | 0 | `run-20261128T015638.855Z.jsonl`: 28 read, 21 model calls from records, 16 effects, 0 failed checks |
| a contact answers (harness) | `graveyard traffic --from arjun@halcyon.test --pick 2 --now 2026-11-29T20:30:00Z` | 0 | none; Arjun's reply to the offer M04 sent is imported into the inbox |
| another contact answers (harness) | `graveyard traffic --from lena@northwind.test --pick 1 --now 2026-11-29T20:30:00Z` | 0 | none; Lena's reply to the offer M10 sent is imported into the inbox |
| the next pass | `graveyard run --now 2026-11-29T21:30:00Z` | 0 | `run-20261128T015640.403Z.jsonl`: 2 read, 2 model calls from their records, 2 BOOK: Arjun Thu 3 Dec 12:30 IST (option 2), Lena Mon 30 Nov 10:30 IST (option 1) |
| one more pass | `graveyard run --now 2026-11-29T22:30:00Z` | 0 | `run-20261128T015641.159Z.jsonl`: 0 read, nothing sent |
| the next night, 26 h after the first | `graveyard run --now 2026-11-30T22:30:00Z` | 0 | `run-20261128T015641.717Z.jsonl`: 0 read, 1 nudge to Dev (M09), no model call |
| one more pass | `graveyard run --now 2026-11-30T23:30:00Z` | 0 | `run-20261128T015642.321Z.jsonl`: 0 read, nothing sent |

The night offers times to three people: Arjun (M04), Dev (M09) and Lena (M10). By the next night:

- Arjun and Lena answered, and their picks are booked, so they get nothing.
- Dev was offered three times on Thu 3 Dec. One of them is the slot Arjun took. Dev gets one nudge with the other two.

So each of the night's three offers ends in a next step: two bookings and a nudge.

The nudge run's trace shows the request read again (`mail_read` with `nudge_for`, the offer's Message-ID), then `planned`, `decided`, `effect_prepared`, `effect_committed` and `checked`, as for any send. The run after it finds Dev's request has two offers in Sent and sends nothing.

`results.txt` is the script's checks, all `ok`:

- every job exits 0 and every trace verifies;
- the night reads 28 of 28 with no error and no failed check;
- the next pass reads 2 mails, books both, and both checks pass;
- the pass after reads 0;
- the next night nudges `dev@halcyon.test` only, with 2 times, outcome REPLY, and its check passes;
- the last pass reads 0 and makes no effect;
- all five runs record `human_inputs: 0`;
- the server holds 12 sends and the traces committed 12, none of them twice;
- no two calendar events overlap;
- mallory's inbox is empty.

`world.json` is the server at the end: 12 sent (the night's 9, two booking invites, the nudge to Dev) and 10 events. Arjun's answer was recorded live at `89ddb49` (`evidence/g2/close.jsonl`) and Lena's at `b09255d` (`evidence/g2/close-lena.jsonl`); here every answer came from its record. `cron.log` is the log the jobs appended to; its trace paths point at the script's temporary folder, and the traces were copied here with their `.md` reports.

Every model answer is replayed, and `claude` isn't on cron's `PATH`, so this run can't make a live call. A real night uses `--model-mode fill`, and then a mail with no record needs `claude`. It lives in `~/.local/bin` here, so the crontab in the handbook sets `PATH`; `env -i PATH=$HOME/.local/bin:/usr/bin:/bin sh -c 'command -v claude'` finds it.

Earlier runs of this script are in git history: at 05:09 on `9194fb6`, before Lena's pick, when her offered times had passed by the next night and only Arjun's offer closed; before the nudge (04:23 at `6ecc17a`, 4 jobs); and at 02:59 on the 11 G1 seeds (`75ad11f`).

Not shown: a real cron daemon firing these lines at 02:00. The first scheduled night is Sun 29 Nov, 02:00 IST.
