#!/usr/bin/env bash
# R9 on a real run: the night stops starting new mail before one more model call could reach
# the run's dollar budget, and the next run finishes the rest.
#
# The run uses `--model-mode fill` with an empty records folder, so every extraction is a live
# call. The `claude` first on PATH is a stand-in: it works out the request's digest the way
# `Request::digest` does, answers with the recorded answer for it, and reports a cost of $PRICE
# per call. A real Haiku call costs about $0.0008 (evidence/g1/live.jsonl), so the stand-in's
# price is what makes the $0.05 cap bite within the first few mails. The real model is never called.
#
# Checks:
#   1. the run exits 1, its trace has one `budget_reached`, and live spend stayed under the cap;
#   2. every mail it started has an outcome, and `left` mails were never read;
#   3. the trace verifies, and the server holds exactly the sends the trace committed;
#   4. a second run on recorded answers exits 0, reads exactly the `left` mails, and the world
#      after it has the same digest as a clean night.
#
# Needs Docker and a built binary. Usage: scripts/budget.sh [out_dir]   (default evidence/budget)
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-evidence/budget}
G=$PWD/target/debug/graveyard
NOW=2026-11-29T20:30:00Z
PRICE=0.012
# The clean night's world (scripts/judge.sh, evidence/faults/README.md).
CLEAN=65901858d0e710deb35f77e58c0ceafa51ac91444bab67ac91bbcc419bff3fa4
work=$(mktemp -d)
mkdir -p "$out" "$work/bin" "$work/rec"

cat > "$work/bin/claude" <<EOF
#!/usr/bin/env python3
# Stand-in for \`claude -p\`: the recorded answer, at \$$PRICE a call.
import hashlib, json, sys
a = sys.argv[1:]
arg = lambda f: a[a.index(f) + 1]
canon = json.dumps({"input": sys.stdin.read(), "model": arg("--model"), "schema": json.loads(arg("--json-schema")),
                    "system": arg("--system-prompt")}, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
rec = json.load(open("$PWD/fixtures/model/" + hashlib.sha256(canon.encode()).hexdigest() + ".json"))
print(json.dumps({"type": "result", "is_error": False, "structured_output": rec["output"], "total_cost_usd": $PRICE}))
EOF
chmod +x "$work/bin/claude"

make -s sandbox >/dev/null 2>&1
make -s dev-proxy >/dev/null 2>&1
set -a; . ./.env; set +a
$G seed seeds/*.eml seeds/cal/*.ics >/dev/null

run() { # run <traces> [extra args]: prints the exit status, never fails the script
  local dir=$1; shift
  mkdir -p "$dir"
  $G run --now $NOW --traces "$dir" --reports "$work/r" --latch "$work/KILL" "$@" >"$dir.log" 2>&1 && echo 0 || echo $?
}

echo "budget: night run, every call live at \$$PRICE"
code=$(PATH=$work/bin:$PATH run "$work/t" --model-mode fill --records "$work/rec")
t=$(ls "$work"/t/*.jsonl)
$G verify "$t" >/dev/null
echo "budget: second night run, recorded answers"
code2=$(run "$work/t2")
t2=$(ls "$work"/t2/*.jsonl)
$G verify "$t2" >/dev/null
world=$($G world --out "$work/world.json" | awk '/^world /{print $2}')
cp "$t" "$out/stopped.jsonl"
cp "$t2" "$out/next.jsonl"
cp "$work/t.log" "$out/stopped.log"

python3 - "$t" "$t2" "$work/world.json" "$code" "$code2" "$world" "$CLEAN" "$out/results.txt" "$(ls seeds/*.eml | wc -l)" <<'EOF'
import json, sys
t, t2, wpath, code, code2, world, clean, res, seeds = sys.argv[1:]
ev = lambda p: [json.loads(l) for l in open(p)]
a, b, w = ev(t), ev(t2), json.load(open(wpath))
kinds = lambda e, k: [x["data"] for x in e if x["kind"] == k]
stop = kinds(a, "budget_reached")
live = [d for d in kinds(a, "model_called") if d["mode"] == "live"]
spent = sum(d["cost_usd"] for d in live)
read, done = len(kinds(a, "mail_read")), len(kinds(a, "outcome"))
read2 = len(kinds(b, "mail_read"))
def committed(e):
    # Sends only (book, reply), and not one found already in Sent: that one was sent earlier.
    done = {d.get("effect_id") for d in kinds(e, "effect_committed") if not d.get("already_sent")}
    return sum(1 for d in kinds(e, "effect_prepared") if d.get("effect") in ("book", "reply") and d["effect_id"] in done)
committed = committed(a) + committed(b)
fin2 = kinds(b, "outcome")
rows = [
    ("stopped run exit", code, code == "1"),
    ("budget_reached events", len(stop), len(stop) == 1),
    ("live calls before the stop", len(live), len(live) > 0),
    ("live spend, $", f"{spent:.4f} of {stop[0]['usd_per_run'] if stop else '?'}", bool(stop) and spent < stop[0]["usd_per_run"]),
    ("mails read / with an outcome", f"{read} / {done}", read == done),
    ("left for the next run", stop[0]["left"] if stop else "-", bool(stop) and read + stop[0]["left"] == int(seeds)),
    ("next run exit", code2, code2 == "0"),
    ("next run read", read2, bool(stop) and read2 == stop[0]["left"]),
    ("next run errors", sum(1 for d in fin2 if d["outcome"] == "ERROR"), all(d["outcome"] != "ERROR" for d in fin2)),
    ("sends on the server / committed", f"{len(w['sent'])} / {committed}", len(w["sent"]) == committed),
    ("world after both runs", "same as a clean night" if world == clean else world, world == clean),
]
ok = all(r[2] for r in rows)
with open(res, "w") as f:
    for name, val, good in rows:
        line = f"{'ok  ' if good else 'FAIL'} {name}: {val}"
        print(line); f.write(line + "\n")
sys.exit(0 if ok else 1)
EOF
echo "budget: all checks pass; traces in $out"
