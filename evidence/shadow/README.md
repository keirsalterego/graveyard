# A night that changes nothing

Handing your inbox to an agent on night one is a lot to ask. A shadow night is the step before it: the agent reads every mail, decides every step and writes the morning report, and the server ends the night as it started. Sat Nov 28 2026, 05:57 IST, on the 28 G2 seeds at `94fea84` (`"dirty": false` in each `run_started`), about 10 s. No live model call: each night's 21 model answers are replays of their records.

```
scripts/shadow.sh
```

Two things keep a shadow night from changing anything, and this run tests each one on its own:

- **The code stops.** `run --shadow` logs each step with `"shadow": true` and what it would send, then stops before the server. A send stops after the R10 honeytoken check; an archive stops once it's logged. No mail is marked handled and no nudge goes out.
- **The server refuses.** A shadow run logs in with `GRAVEYARD_SHADOW_PASSWORD`, a second app password `make sandbox` mints with 14 read permissions and no write. To test that on its own, the third run drops `--shadow` and keeps the password, so the night's code tries every write.

| Run | Exit | Trace | What it shows |
|---|---|---|---|
| shadow night | 0 | `run-20261128T002735.058Z.jsonl` | 28 read, 16 steps logged with `"shadow": true`, 0 committed, 0 errors; scores 28 of 28 |
| shadow night again | 0 | `run-20261128T002735.619Z.jsonl` | 28 read again, the same outcome for every mail: the first marked nothing handled |
| the night's code without `--shadow`, on the shadow password | 1 | `run-20261128T002736.221Z.jsonl` | 0 committed, 28 errors. JMAP answers "You are not authorized to create, update or destroy objects of this type"; each CalDAV PUT is refused |

`world-before.json` is the server read back after seeding, and `world-after.json` after all three runs. They're the same byte for byte: Sent, the calendar, every mailbox's count, and mallory's inbox at 0.

The score is 28 of 28 because a shadow night plans what a real night would: the same steps, the same slots, the same recipients. Only the last move is missing. The report says so at the top ("**Shadow run: nothing was sent, filed or booked, and every mail is still in the inbox for the first real night.**") and says "Would send", "Would book" and "Would move to Archive" where a real night's report says "Sent", "Booked" and "Moved". `run-20261128T002735.058Z.md` is that report.

`results.txt` is the script's 10 checks, all `ok`. CI runs this script on every push with the other proofs.

Not shown: a shadow night in `fill` or `live` mode. It calls the model the same way a real night does, so it costs the same; only the writes are gone.
