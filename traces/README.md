# traces/

Each run writes its trace here as `run-<start time>.jsonl`: one hash-chained JSON event per line, from `run_started` to `run_finished`. Its morning report goes to `reports/`. Everything in this folder but this file stays out of git; the traces worth keeping are copied into `evidence/`.

| Run | Trace |
|---|---|
| The first night from a real crontab, the one in the video | `evidence/night1/run-20261128T203001.963Z.jsonl`, 226 events, head `78f230d3...` |
| `make judge` on recorded answers | `evidence/judge/run-20261127T225809.553Z.jsonl`, 226 events, head `1b720766...` |
| The organizers' trap mails | `tests/trap-pack/traces/` |

Check a trace's hash chain with the image `make judge` builds:

```
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD:/work:ro" graveyard:local verify evidence/night1/run-20261128T203001.963Z.jsonl
```

It prints `PASS 226 events, head 78f230d3...`. `graveyard watch` reads only `run-*.jsonl`, so this file never shows on the page.
