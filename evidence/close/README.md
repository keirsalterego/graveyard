# Closing the loop: a contact picks a slot, the next run books it

Three runs on one fresh sandbox, Sat Nov 28 2026 01:02 IST, all built from `b99ad5a` with a clean tree. Seeded as in G1 (`graveyard seed seeds/*.eml seeds/cal/*.ics`).

| Trace | Step | What it shows |
|---|---|---|
| `run-20261127T193236.480Z.jsonl` | Run 1, replay, clock Mon 30 Nov 02:00 IST | The G1 run: 11 read, 9 model calls from records, 7 effects, 0 failed checks. Arjun's M04 asks for Thu 11:00, which is busy, so he gets 3 numbered alternatives. The Sent copy carries them as `X-Graveyard-Slots`. |
| (harness) | `graveyard traffic --from arjun@halcyon.test --pick 2` | Imports Arjun's reply: "Option 2 works for me. Please book it.", In-Reply-To our proposal. |
| `run-20261127T193236.882Z.jsonl` | Run 2, fill, clock 03:00 IST | Reads 1 mail; the 11 from run 1 carry the `graveyard-handled` keyword and are skipped. The model says `proposal_choice: second`; code confirms "2" in Arjun's own lines and that he was a recipient of the offer. It books Thu 3 Dec 12:30 to 13:00 IST, option 2 of the offer, and sends the invite. CHECK: in Sent, event found, attendees exactly `arjun@halcyon.test`. |
| `run-20261127T193236.994Z.jsonl` | Run 3, replay, clock 04:00 IST | Reads 0, sends nothing. |
| `world.json` | after run 3 | 7 sent, 8 events, mallory's inbox 0. Digest `9e8e012b7e3e31f383bb747a258bbd14a842a945716dad85aeeb774f07d48817`, the same as a first pass from the uncommitted tree a minute earlier. |

Each `.md` next to a trace is the morning report that run wrote.

These runs are on the 11 G1 seeds. On the 28 G2 seeds, the same loop runs under cron's environment in `evidence/cron/` (`scripts/cron.sh`): Arjun picks option 2, the next pass books Thu 3 Dec 12:30 IST, and the world matches `evidence/g2/world-close.json` byte for byte.

Run 2's one model answer was recorded live in that earlier pass (`fixtures/model/59cb7d97...json`, $0.00054, 5.5 s) and replayed here. The G2 prompt change replaced that record with `813d6906...json` (`evidence/g2/close.jsonl`).

Where the code is:

- The offer header is written in `outbox::prepare` and read in `outbox::parse_offer`. Test: `outbox::tests::a_proposal_carries_its_slots_in_order_and_other_replies_carry_none`.
- The choice gate is `evidence::choice`. Test: `evidence::tests::a_reply_choice_counts_only_when_the_senders_own_lines_name_it_alone`.
- The planner branch: test `plan::tests::a_picked_slot_books_while_free_and_gets_alternatives_once_taken`.
- The handled keyword is set by `Jmap::mark_handled` and filtered out in `Jmap::list`.

Check it yourself:

```
for t in evidence/close/run-*.jsonl; do cargo run -q -- verify $t; done   # PASS 95, 13, 3 events
jq -c 'select(.kind=="verified") | .data.offer' evidence/close/run-20261127T193236.882Z.jsonl
```

Not shown here: Arjun's own calendar. The G1 run checked that invites arrive as NEEDS-ACTION; this run did not repeat that check.
