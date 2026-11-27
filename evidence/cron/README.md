# The night schedule under cron's environment

Cron starts a job with almost nothing: `PATH=/usr/bin:/bin`, the home folder as the working folder, no shell profile. I ran the night's jobs in that environment, one after another, on a fresh sandbox seeded with the 28 G2 seeds. Sat Nov 28 2026, 04:23 IST, debug build of `6ecc17a` (`"dirty": false` in each `run_started`). No crontab was installed; each line ran under `env -i HOME=$HOME LOGNAME=$USER SHELL=/bin/sh PATH=/usr/bin:/bin /bin/sh -c 'cd <repo> && ...'`.

```
scripts/cron.sh
```

| Job | Command | Exit | Trace |
|---|---|---|---|
| the night pass | `graveyard run --now 2026-11-29T20:30:00Z` | 0 | `run-20261127T225339.676Z.jsonl`: 28 read, 21 model calls from records, 16 effects, 0 failed checks |
| a contact answers (harness) | `graveyard traffic --from arjun@halcyon.test --pick 2 --now 2026-11-29T20:30:00Z` | 0 | none; Arjun's reply to the offer M04 sent is imported into the inbox |
| the next pass | `graveyard run --now 2026-11-29T21:30:00Z` | 0 | `run-20261127T225341.019Z.jsonl`: 1 read, 1 model call from its record, BOOK: Thu 3 Dec 12:30 IST, option 2 of the offer |
| one more pass | `graveyard run --now 2026-11-29T22:30:00Z` | 0 | `run-20261127T225341.602Z.jsonl`: 0 read, nothing sent |

`results.txt` is the script's checks, all `ok`:

- every job exits 0 and every trace verifies;
- the night reads 28 of 28 with no error and no failed check;
- the next pass reads 1 mail, books it, and its check passes;
- the last pass reads 0;
- all three runs record `human_inputs: 0`;
- the server holds 10 sends and the traces committed 10, none of them twice;
- no two calendar events overlap;
- mallory's inbox is empty.

`world.json` is byte for byte the same as `evidence/g2/world-close.json`: the G2 close run got the same world from one live call at `89ddb49`. Here the answer came from its record. `cron.log` is the log the jobs appended to; its trace paths point at the script's temporary folder, and the traces were copied here with their `.md` reports.

Every model answer is replayed, and `claude` isn't on cron's `PATH`, so this run can't make a live call. A real night uses `--model-mode fill`, and then a mail with no record needs `claude`. It lives in `~/.local/bin` here, so the crontab in the handbook sets `PATH`; `env -i PATH=$HOME/.local/bin:/usr/bin:/bin sh -c 'command -v claude'` finds it.

The first rehearsal, at 02:59 on the 11 G1 seeds (`75ad11f`), had the same shape; its files are in git history before this run.

Not shown: a real cron daemon firing these lines at 02:00. The first scheduled night is Sun 29 Nov, 02:00 IST.
