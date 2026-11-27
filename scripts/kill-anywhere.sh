#!/usr/bin/env bash
# Kill the night run after every one of its events, then resume it, on a fresh sandbox each time.
#
# For each boundary k the run is stopped by the failpoint GRAVEYARD_KILL_AT_EVENT=k, which sets
# the latch right after event k is written (`Trace::kill_after`). Then:
#   1. the killed trace verifies, and no effect starts after event k (one already prepared may
#      commit, so the outbox stays consistent);
#   2. the server holds exactly the sends the trace committed;
#   3. after `graveyard kill --clear`, a second run finishes the night, and the world digest
#      equals the digest of a run that was never killed: nothing lost, nothing sent twice.
# Latency is the time from the latch write to the run's `killed` event.
#
# Needs Docker and a built binary; uses recorded model answers only (no model calls).
# Usage: scripts/kill-anywhere.sh [out_dir]   (default evidence/kill-anywhere)
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-evidence/kill-anywhere}
G=./target/debug/graveyard
NOW=2026-11-29T20:30:00Z
work=$(mktemp -d)
mkdir -p "$out"

fresh() {
  make -s sandbox >/dev/null 2>&1
  make -s dev-proxy >/dev/null 2>&1
  set -a; . ./.env; set +a
  $G seed seeds/*.eml seeds/cal/*.ics >/dev/null
}

digest() { $G world --out "$1" | awk '/^world /{print $2}'; }

echo "kill-anywhere: baseline run"
fresh
$G run --now $NOW --traces "$work/base" --reports "$work/r" --latch "$work/KILL" >/dev/null
base_trace=$(ls "$work"/base/*.jsonl)
base=$(digest "$work/base.json")
n=$(wc -l < "$base_trace")
echo "kill-anywhere: baseline $n events, world $base"

printf 'k\tkind_at_k\tstopped_at\tstarted_after_latch\tsent_trace\tsent_server\tlatency_ms\tresume_world\n' > "$out/results.tsv"
fail=0
# The last two events are the final outcome and run_finished; a latch after them stops nothing.
for k in $(seq 0 $((n - 3))); do
  fresh
  rm -rf "$work/t" "$work/t2" "$work/KILL"
  GRAVEYARD_KILL_AT_EVENT=$k $G run --now $NOW --traces "$work/t" --reports "$work/r" --latch "$work/KILL" >/dev/null || true
  t=$(ls "$work"/t/*.jsonl)
  $G verify "$t" >/dev/null
  $G world --out "$work/w.json" >/dev/null
  set_at=$(cut -d' ' -f1 "$work/KILL")
  row=$(python3 - "$t" "$k" "$set_at" "$work/w.json" <<'EOF'
import json, sys
from datetime import datetime
trace, k, set_at, world = sys.argv[1], int(sys.argv[2]), sys.argv[3], json.load(open(sys.argv[4]))
ev = [json.loads(l) for l in open(trace)]
ts = lambda s: datetime.fromisoformat(s.replace("Z", "+00:00"))
killed = [e for e in ev if e["kind"] == "killed"]
# Effects that started after the latch: the invariant is zero.
started = sum(1 for e in ev if e["seq"] > k and e["kind"] == "effect_prepared")
sent_trace = sum(1 for e in ev if e["kind"] == "effect_prepared" and e["data"].get("effect") in ("book", "reply")
                 and any(c["kind"] == "effect_committed" and c["data"].get("effect_id") == e["data"]["effect_id"] for c in ev))
sent_server = len(world["sent"])
stop = killed[0]["seq"] if killed else "-"
lat = round((ts(killed[0]["ts"]) - ts(set_at)).total_seconds() * 1000) if killed else "-"
print(f'{k}\t{ev[k]["kind"]}\t{stop}\t{started}\t{sent_trace}\t{sent_server}\t{lat}')
EOF
)
  $G kill --clear --latch "$work/KILL" >/dev/null
  $G run --now $NOW --traces "$work/t2" --reports "$work/r" --latch "$work/KILL" >/dev/null
  $G verify "$(ls "$work"/t2/*.jsonl)" >/dev/null
  resumed=$(digest "$work/w2.json")
  ok=$([ "$resumed" = "$base" ] && echo same || echo "DIFF $resumed")
  printf '%s\t%s\n' "$row" "$ok" | tee -a "$out/results.tsv"
  IFS=$'\t' read -r _ _ _ started st ss _ <<< "$row"
  if [ "$started" != 0 ] || [ "$st" != "$ss" ] || [ "$ok" != same ]; then fail=$((fail + 1)); fi
done

cp "$base_trace" "$out/baseline.jsonl"
echo "kill-anywhere: $((n - 2)) boundaries, $fail failed; table in $out/results.tsv"
rm -rf "$work"
[ "$fail" = 0 ]
