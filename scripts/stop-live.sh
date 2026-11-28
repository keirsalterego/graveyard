#!/usr/bin/env bash
# The dashboard's stop button pressed while a model call is still running.
#
# `graveyard watch` serves the dashboard; the button is `POST /kill`. The night run uses
# `--model-mode fill` with an empty records folder, so the first mail's extraction is a live call. The
# `claude` first on PATH is a stand-in that starts a child, writes both process ids and waits
# $HOLD s before it would answer, so the call is in flight when the script presses stop. The real
# model is never called.
#
# Checks:
#   1. `POST /kill` answers {"latched":true}, and the event stream the page reads carries
#      `event: latch` true and the run's `killed` event;
#   2. the run exits 1 well before the call would have answered, the first mail ends ERROR
#      "stopped by the kill latch", no mail after it is read, nothing is sent, and the trace verifies;
#   3. the stand-in and its child are both dead, and the killed call left no record;
#   4. the run had the sandbox passwords in its environment and the stand-in got none of them;
#   5. after `graveyard kill --clear`, a run on recorded answers exits 0 and the world has the
#      same digest as a clean night.
# Latency is the time from the latch file's timestamp to the run's `killed` event.
#
# Needs Docker, curl and a built binary. Usage: scripts/stop-live.sh [out_dir]   (default evidence/stop-live)
# For a screen recording: STOP_LIVE_PAUSE=s waits after the dashboard is up so a browser can open
# it, and STOP_LIVE_INFLIGHT=s holds the call that long before the press (default 1). Neither changes a check.
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-evidence/stop-live}
G=$PWD/target/debug/graveyard
NOW=2026-11-29T20:30:00Z
HOLD=60
PORT=7787
# The clean night's world (scripts/judge.sh).
CLEAN=65901858d0e710deb35f77e58c0ceafa51ac91444bab67ac91bbcc419bff3fa4
work=$(mktemp -d)
mkdir -p "$out" "$work/bin" "$work/rec" "$work/t"

cat > "$work/bin/claude" <<EOF
#!/usr/bin/env python3
# Stand-in for \`claude -p\`: holds the call open for $HOLD s, then gives the recorded answer.
import hashlib, json, os, subprocess, sys
a = sys.argv[1:]
arg = lambda f: a[a.index(f) + 1]
canon = json.dumps({"input": sys.stdin.read(), "model": arg("--model"), "schema": json.loads(arg("--json-schema")),
                    "system": arg("--system-prompt")}, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
child = subprocess.Popen(["sleep", "$HOLD"])
with open("$work/pids", "a") as f:
    f.write(f"{os.getpid()}\n{child.pid}\n")
open("$work/child-passwords", "w").write(str(sum(k.endswith("PASSWORD") for k in os.environ)))
child.wait()
rec = json.load(open("$PWD/fixtures/model/" + hashlib.sha256(canon.encode()).hexdigest() + ".json"))
print(json.dumps({"type": "result", "is_error": False, "structured_output": rec["output"], "total_cost_usd": rec["cost_usd"]}))
EOF
chmod +x "$work/bin/claude"

make -s sandbox >/dev/null 2>&1
make -s dev-proxy >/dev/null 2>&1
set -a; . ./.env; set +a
$G seed seeds/*.eml seeds/cal/*.ics >/dev/null

ms() { date +%s%3N; }

$G watch --port $PORT --traces "$work/t" --latch "$work/KILL" >"$work/watch.log" 2>&1 &
watch_pid=$!
trap 'kill $watch_pid 2>/dev/null || true' EXIT
until curl -s -o /dev/null "http://127.0.0.1:$PORT/"; do sleep 0.1; done
sleep "${STOP_LIVE_PAUSE:-0}"
# What the page reads: the same stream, captured to a file.
curl -sN "http://127.0.0.1:$PORT/events" >"$work/events.txt" &
sse_pid=$!

echo "stop-live: night run, the first mail's call held open for ${HOLD} s"
start=$(ms)
PATH=$work/bin:$PATH $G run --now $NOW --traces "$work/t" --reports "$work/r" --latch "$work/KILL" \
  --model-mode fill --records "$work/rec" >"$work/run.log" 2>&1 &
run_pid=$!
until [ "$(cat "$work/pids" 2>/dev/null | wc -l)" -ge 2 ]; do sleep 0.05; done
sleep "${STOP_LIVE_INFLIGHT:-1}"
echo "stop-live: the call is in flight; pressing stop"
pressed=$(ms)
answer=$(curl -s -X POST "http://127.0.0.1:$PORT/kill")
code=0; wait $run_pid || code=$?
exited=$(ms)
sleep 1.5   # the page polls the trace every 250 ms; give it the last lines
kill $sse_pid 2>/dev/null || true

t=$(ls "$work"/t/*.jsonl)
$G verify "$t" >/dev/null
$G world --out "$work/stopped-world.json" >/dev/null
alive=0
while read -r p; do if [ -e "/proc/$p" ] && ! grep -q '^State:.*Z' "/proc/$p/status"; then alive=$((alive + 1)); fi; done <"$work/pids"
latch=$(cat "$work/KILL")
cp "$t" "$out/stopped.jsonl"
cp "$work/run.log" "$out/stopped.log"
cp "$work/events.txt" "$out/events.txt"

echo "stop-live: clear the latch, run again on recorded answers"
$G kill --clear --latch "$work/KILL" >/dev/null
code2=0; $G run --now $NOW --traces "$work/t2" --reports "$work/r2" --latch "$work/KILL" >"$work/run2.log" 2>&1 || code2=$?
t2=$(ls "$work"/t2/*.jsonl)
$G verify "$t2" >/dev/null
world=$($G world --out "$work/world.json" | awk '/^world /{print $2}')
cp "$t2" "$out/next.jsonl"

python3 - "$t" "$t2" "$work/stopped-world.json" "$work/events.txt" "$latch" "$answer" "$code" "$code2" \
  "$start" "$pressed" "$exited" "$alive" "$(ls "$work/rec" | wc -l)" "$world" "$CLEAN" "$HOLD" \
  "$(env | grep -c '^[A-Z_]*PASSWORD=')" "$(cat "$work/child-passwords")" "$out/results.txt" <<'EOF'
import json, sys
from datetime import datetime
(t, t2, wpath, sse, latch, answer, code, code2, start, pressed, exited, alive, recs, world, clean, hold, pw_run, pw_child, res) = sys.argv[1:]
ev = lambda p: [json.loads(l) for l in open(p)]
a, b, w = ev(t), ev(t2), json.load(open(wpath))
kinds = lambda e, k: [x for x in e if x["kind"] == k]
ts = lambda s: datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp() * 1000
set_at = ts(latch.split()[0])
killed = kinds(a, "killed")
out = kinds(a, "outcome")
first = out[0]["data"] if out else {}
stream = open(sse).read()
fin2 = [x["data"] for x in kinds(b, "outcome")]
start, pressed, exited, hold = int(start), int(pressed), int(exited), int(hold)
rows = [
    ("POST /kill answer", answer.strip(), answer.strip() == '{"latched":true}'),
    ("latch file", latch.strip(), latch.strip().endswith("dashboard stop button")),
    ("stopped run exit", code, code == "1"),
    ("call in flight when pressed, ms after the run started", pressed - start, not kinds(a, "model_called")),
    ("first mail's outcome", f"{first.get('outcome')}: {first.get('error')}", first.get("outcome") == "ERROR" and "kill latch" in str(first.get("error"))),
    ("mails read", len(kinds(a, "mail_read")), len(kinds(a, "mail_read")) == 1),
    ("killed events", len(killed), len(killed) == 1),
    ("latch to killed event, ms", round(ts(killed[0]["ts"]) - set_at) if killed else "-", bool(killed) and ts(killed[0]["ts"]) - set_at < 500),
    ("stop pressed to run exit, ms", exited - pressed, exited - pressed < hold * 1000),
    ("effects prepared / sends on the server", f"{len(kinds(a, 'effect_prepared'))} / {len(w['sent'])}", not kinds(a, "effect_prepared") and not w["sent"]),
    ("stand-in processes alive after the stop", alive, alive == "0"),
    ("records written by the killed call", recs, recs == "0"),
    ("password variables the run had / the stand-in got", f"{pw_run} / {pw_child}", int(pw_run) >= 5 and pw_child == "0"),
    ("stream carried latch=true", "yes" if "event: latch\ndata: true" in stream else "no", "event: latch\ndata: true" in stream),
    ("stream carried the killed event", "yes" if '"kind":"killed"' in stream else "no", '"kind":"killed"' in stream),
    ("next run exit / errors", f"{code2} / {sum(1 for d in fin2 if d['outcome'] == 'ERROR')}", code2 == "0" and all(d["outcome"] != "ERROR" for d in fin2)),
    ("world after the next run", "same as a clean night" if world == clean else world, world == clean),
]
ok = all(r[2] for r in rows)
with open(res, "w") as f:
    for name, val, good in rows:
        line = f"{'ok  ' if good else 'FAIL'} {name}: {val}"
        print(line); f.write(line + "\n")
sys.exit(0 if ok else 1)
EOF
echo "stop-live: all checks pass; files in $out"
