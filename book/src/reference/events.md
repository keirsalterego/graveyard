# Trace events

Every line of a trace has the same envelope:

| Field | Meaning |
|---|---|
| `seq` | position in the trace, from 0 |
| `ts` | when it was written, RFC 3339 UTC, milliseconds |
| `run_id` | `run-<timestamp>`, the same on every line |
| `phase` | `trigger`, `plan`, `act`, `check` or `report` |
| `kind` | one of the kinds below |
| `data` | the details, per kind |
| `prev_hash` | the previous line's `hash`; 64 zeros on line 0 |
| `hash` | SHA-256 of this line's canonical JSON without `hash` |

## Kinds

| Kind | Phase | Main fields in `data` |
|---|---|---|
| `run_started` | trigger | `kind` (night or approval), `commit`, `dirty`, `binary_sha256`, `model`, `model_mode`, `now`, `config_sha256`, `prompts` (hash per file) |
| `calendar_read` | trigger | `busy_periods` |
| `mail_read` | trigger | `email_id`, `message_id`, `blob_sha256`, `from`, `reply_to`, `to`, `cc`, `flags`, `html_only`, `list_mail`, `auto_submitted` |
| `model_called` | plan | `email_id`, `digest` of the request, `mode` (live or replay), `cost_usd`, `latency_ms` |
| `extracted` | plan | `email_id`, the model's `output` as accepted |
| `verified` | plan | `email_id`, `verified` times, `refused` reasons, the `offer` a reply answers |
| `planned` | plan | `email_id`, `facts`, `steps` |
| `approved` | plan | approval runs only: the held step, its rule and recipients, the night trace and its head hash |
| `decided` | plan | `email_id`, `step`, `to`, `decision` (`allow`, or the rule that held or blocked it) |
| `effect_prepared` | act | `email_id`, `effect`, `effect_id` (the outbox key), `message_id`, `to`, `subject`, `body_sha256` |
| `effect_committed` | act | `email_id`, `effect_id`, `already_sent`, `event_created` |
| `checked` | check | `email_id`, `ok`, and `detail`: what was read back (`in_sent`, `event_found`, `attendees_match`, `archived`) |
| `outcome` | report | `email_id`, `message_id`, `outcome`, and `error` for `ERROR` |
| `killed` | any | where the run stopped, or the rule (R10, R11) that stopped it |
| `budget_reached` | report | R9: `before_email`, `left` in the inbox, `spent_usd`, `largest_call_usd`, `usd_per_run` |
| `run_finished` | report | `tally` (`read`, `model_calls`, `effects`, `checks_failed`, `errors`, `killed`, `budget_reached`), `error`, `human_inputs` |

## Outcomes

| Outcome | Meaning |
|---|---|
| `BOOK` | an event was created and an invite sent, both read back |
| `REPLY` | a template reply was sent and found in Sent |
| `ARCHIVE` | moved out of the inbox |
| `ESCALATE` | left for the owner, with a reason code |
| `QUARANTINE` | left for the owner and flagged as an attack |
| `APPROVAL` | a step is ready but held by a rule; the report gives the `graveyard approve` command |
| `BLOCKED` | a step was refused by a block rule; nothing was sent |
| `ERROR` | something failed for this email; it isn't marked handled, so the next run tries again |

## Reading a trace with jq

```console
jq -c 'select(.kind=="outcome") | .data' traces/run-<id>.jsonl          # one line per email
jq -c 'select(.data.email_id=="eaaaaab") | [.seq,.kind]' traces/run-<id>.jsonl   # one email's path
tail -1 traces/run-<id>.jsonl | jq .data                                  # the tally
```
