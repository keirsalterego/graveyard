# Live monitoring: `graveyard watch`

`graveyard watch` serves http://127.0.0.1:7777. It follows the newest trace in `traces/` over Server-Sent Events and has a stop button that sets the kill latch. The trace is its only input, so the page shows exactly the events the audit trail holds.

| File | What it shows |
|---|---|
| `dashboard.png` | `evidence/g1/replay.jsonl` played into the page (Sat Nov 28, 01:06 IST): current step, the five phases, totals with cost so far and human inputs, one row per email with its policy decision, and the tool calls newest first. Taken before outcomes were put in sentence case. |
| `stopped.png` | The same page after `POST /kill` (01:07 IST). The latch file read `2026-11-27T19:37:08.946Z dashboard stop button`, and `graveyard run` then refused to start: `kill latch ... is set; run graveyard kill --clear first`, exit 1. |

Tests, in `src/watch.rs`:

- `the_page_is_local_only_and_never_writes_html_from_data`: CSP `default-src 'self'`, no remote URL in the page, script or style, and no HTML-writing call in the script.
- `a_foreign_host_gets_403`: a request whose Host is not 127.0.0.1 or localhost is refused, and the latch stays unset (DNS rebinding).
- `events_stream_the_newest_trace_and_the_button_sets_the_latch`: the newest trace is streamed, a half-written line is held back, and the button's POST sets the latch.

Both pictures were taken before the totals tile's label became "changes made" and the decision rows went newest first (Mon 30 Nov).

The button's request sent during a night run, while a model call was in flight, is in `evidence/stop-live/`: the run stopped 2 ms after the latch and sent nothing.
