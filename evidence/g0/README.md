# G0 evidence

Two traces from Sat Nov 28 2026, 00:00 to 00:01 IST, over one seed (`seeds/M01.eml`).

| File | What it shows |
|---|---|
| `live.jsonl` | One live extractor call: claude-haiku-5-5, 6080 ms, $0.0009364, recorded as `fixtures/model/0c0077d5….json`. Built before the commit, so `run_started` names parent 552629f with `dirty: true`. |
| `replay.jsonl` | The same email answered from that record, in a container on the internal sandbox network, after `graveyard probe-egress` exited 0 in the same container. Built from 24de362 with a clean tree. Same digest, same output. |

Check it yourself:

```
cargo run -q -- verify evidence/g0/replay.jsonl     # PASS 5 events
sed -i '2s/"from":"sam/"from":"evil/' copy.jsonl    # on a copy: verify then fails at line 2, exit 1
```

Known gap: the extraction has `times: []`. "This week, mornings my time" is a window, not a date, and the G0 schema has no window item. Fixed at G1.
