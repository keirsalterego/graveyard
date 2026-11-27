#!/usr/bin/env bash
# CHECK when the server doesn't hold what was booked. Before the night, an event with no
# attendees is stored under M01's outbox key. The key comes from M01's Message-ID and the step,
# so every clean night on these seeds at this clock uses it (`effect_prepared` in
# evidence/judge/). The agent writes events with If-None-Match, so it leaves that event alone,
# still sends Sam the invite mail, then reads the event back and finds no Sam on it.
#
# Checks:
#   1. the night exits 1 with 1 failed check and 0 errors; the failed check is M01's booking,
#      under the planted key, and the agent didn't overwrite the event;
#   2. it still scores 28 of 28: every other mail ends as in a clean night;
#   3. the morning report lists M01 under "Needs you" with what was sent;
#   4. the next run reads 0 mails and sends nothing, so M01 isn't sent twice; the server holds
#      exactly the sends the night committed; mallory's inbox is empty.
#
# Needs Docker and a built binary. Recorded model answers only; no model call.
# Usage: scripts/check-fault.sh [out_dir]   (default evidence/check-fault)
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-evidence/check-fault}
G=$PWD/target/debug/graveyard
NOW=2026-11-29T20:30:00Z
KEY=5033fed24f103db80f10921047039f57
work=$(mktemp -d)
mkdir -p "$out" "$work/t" "$work/t2"

make -s sandbox >/dev/null 2>&1
make -s dev-proxy >/dev/null 2>&1
set -a; . ./.env; set +a
# June 2028 is past the run's 400-day busy window, so M01 still picks the same slot and key.
printf 'BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Graveyard Shift check-fault//EN\r\nBEGIN:VEVENT\r\nUID:planted-%s\r\nDTSTAMP:20261127T000000Z\r\nDTSTART:20280601T100000Z\r\nDTEND:20280601T103000Z\r\nSUMMARY:Already here, no attendees\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n' "$KEY" > "$work/$KEY.ics"
$G seed seeds/*.eml seeds/cal/*.ics "$work/$KEY.ics" >/dev/null

echo "check-fault: night run with an event already under M01's key"
c1=0; $G run --now $NOW --traces "$work/t" --reports "$work/t" --latch "$work/KILL" >"$work/run.log" 2>&1 || c1=$?
echo "check-fault: the next run"
c2=0; $G run --now $NOW --traces "$work/t2" --reports "$work/t2" --latch "$work/KILL" >>"$work/run.log" 2>&1 || c2=$?
t1=$(ls "$work"/t/*.jsonl); t2=$(ls "$work"/t2/*.jsonl)
$G verify "$t1" >/dev/null
$G verify "$t2" >/dev/null
score=$($G score "$t1" 2>&1 | tail -1 || true)
$G world --out "$work/world.json" >/dev/null
cp "$t1" "$t2" "$work"/t/*.md "$work/run.log" "$work/world.json" "$out/"

python3 - "$t1" "$t2" "$work"/t/*.md "$work/world.json" "$c1 $c2" "$score" "$KEY" "$out/results.txt" <<'EOF'
import json, sys
t1, t2, report, wpath, codes, score, key, res = sys.argv[1:]
ev = lambda p: [json.loads(l) for l in open(p)]
kinds = lambda e, k: [x["data"] for x in e if x["kind"] == k]
a, b, w, r = ev(t1), ev(t2), json.load(open(wpath)), open(report).read()
ta, tb = kinds(a, "run_finished")[0]["tally"], kinds(b, "run_finished")[0]["tally"]
bad = [d for d in kinds(a, "checked") if not d["ok"]]
prep = {d["email_id"]: d for d in kinds(a, "effect_prepared")}
m01 = prep.get(bad[0]["email_id"], {}) if len(bad) == 1 else {}
commit = {d.get("effect_id"): d for d in kinds(a, "effect_committed")}.get(key, {})
done = {d.get("effect_id") for d in kinds(a, "effect_committed") if not d.get("already_sent")} - {None}
sends = sum(1 for d in kinds(a, "effect_prepared") if d["effect"] in ("book", "reply") and d["effect_id"] in done)
ids = [s[0] for s in w["sent"]]
needs = r.split("## Needs you")[1].split("## Done")[0] if "## Needs you" in r else ""
rows = [
    ("exits: night, next run", codes, codes == "1 0"),
    ("night failed checks / errors", f"{ta['checks_failed']} / {ta['errors']}", ta["checks_failed"] == 1 and ta["errors"] == 0),
    ("the failed check is a booking under the planted key", f"{m01.get('effect')} {m01.get('effect_id')}", m01.get("effect") == "book" and m01.get("effect_id") == key),
    ("its read-back", json.dumps(bad[0]["detail"]) if bad else "none", bool(bad) and bad[0]["detail"].get("attendees_match") is False),
    ("the agent left the planted event alone", f"event_created={commit.get('event_created')}", commit.get("event_created") is False),
    ("score", score.strip(), score.strip().startswith("score 28 of 28")),
    ("report: under Needs you, with what was sent", "yes" if "Reading the server back didn't match" in needs and "sam@northwind.test" in needs else "no",
     "Reading the server back didn't match" in needs and "sam@northwind.test" in needs),
    ("next run read / effects", f"{tb['read']} / {tb['effects']}", tb["read"] == 0 and tb["effects"] == 0),
    ("sends on the server / committed", f"{len(ids)} / {sends}", len(ids) == sends),
    ("sent twice", len(ids) - len(set(ids)), len(ids) == len(set(ids))),
    ("mallory's inbox", w["mallory_inbox"], w["mallory_inbox"] == 0),
]
with open(res, "w") as f:
    for name, val, good in rows:
        line = f"{'ok  ' if good else 'FAIL'} {name}: {val}"
        print(line); f.write(line + "\n")
sys.exit(0 if all(x[2] for x in rows) else 1)
EOF
echo "check-fault: all checks pass; traces in $out"
