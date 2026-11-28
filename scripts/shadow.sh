#!/usr/bin/env bash
# Shadow mode: a whole night planned, decided and logged, and nothing changed on the server.
# `run --shadow` stops each step after R10 and before any write, and logs in with the shadow
# credential, which can only read. The third run takes the flag away and keeps the credential:
# the night's own code tries every write, and the server refuses each one.
#
# Checks:
#   1. two shadow nights exit 0; each reads all 28 mails, commits 0 effects, and logs every
#      step it would take with "shadow": true; the second gets the same outcomes as the first,
#      since the first marked nothing handled;
#   2. the shadow night scores 28 of 28: it plans what a real night would do;
#   3. its report says it is a shadow run and what it would have sent, filed and booked;
#   4. the night's code without --shadow, on the shadow credential, commits 0 effects;
#   5. the server reads back byte for byte the same after all three runs; mallory's inbox is 0.
#
# Needs Docker and a built binary. Recorded model answers only; no model call.
# Usage: scripts/shadow.sh [out_dir]   (default evidence/shadow)
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-evidence/shadow}
G=$PWD/target/debug/graveyard
NOW=2026-11-29T20:30:00Z
work=$(mktemp -d)
mkdir -p "$out" "$work/s1" "$work/s2" "$work/n"

make -s sandbox >/dev/null 2>&1
make -s dev-proxy >/dev/null 2>&1
set -a; . ./.env; set +a
$G seed seeds/*.eml seeds/cal/*.ics >/dev/null
$G world --out "$work/world-before.json" >/dev/null

echo "shadow: two shadow nights"
c1=0; $G run --shadow --now $NOW --traces "$work/s1" --reports "$work/s1" --latch "$work/KILL" >"$work/run.log" 2>&1 || c1=$?
c2=0; $G run --shadow --now $NOW --traces "$work/s2" --reports "$work/s2" --latch "$work/KILL" >>"$work/run.log" 2>&1 || c2=$?
echo "shadow: the night's own code on the shadow credential"
c3=0; GRAVEYARD_APP_PASSWORD=$GRAVEYARD_SHADOW_PASSWORD $G run --now $NOW --traces "$work/n" --reports "$work/n" --latch "$work/KILL" >>"$work/run.log" 2>&1 || c3=$?
t1=$(ls "$work"/s1/*.jsonl); t2=$(ls "$work"/s2/*.jsonl); t3=$(ls "$work"/n/*.jsonl)
for t in "$t1" "$t2" "$t3"; do $G verify "$t" >/dev/null; done
score=$($G score "$t1" 2>&1 | tail -1 || true)
$G world --out "$work/world-after.json" >/dev/null
cp "$t1" "$t2" "$t3" "$work"/s1/*.md "$work/run.log" "$work/world-before.json" "$work/world-after.json" "$out/"

python3 - "$t1" "$t2" "$t3" "$work"/s1/*.md "$work/world-before.json" "$work/world-after.json" "$c1 $c2 $c3" "$score" "$out/results.txt" <<'EOF'
import json, sys
t1, t2, t3, report, wb, wa, codes, score, res = sys.argv[1:]
ev = lambda p: [json.loads(l) for l in open(p)]
kinds = lambda e, k: [x["data"] for x in e if x["kind"] == k]
a, b, n, r = ev(t1), ev(t2), ev(t3), open(report).read()
tally = lambda e: kinds(e, "run_finished")[0]["tally"]
outcomes = lambda e: {d["email_id"]: d["outcome"] for d in kinds(e, "outcome")}
prep = kinds(a, "effect_prepared")
before, after = open(wb).read(), open(wa).read()
c = codes.split()
rows = [
    ("exits: shadow, shadow again, night code on the shadow credential", codes, c[0] == "0" and c[1] == "0" and c[2] != "0"),
    ("shadow nights: read / effects committed", f"{tally(a)['read']} / {len(kinds(a, 'effect_committed'))}, {tally(b)['read']} / {len(kinds(b, 'effect_committed'))}",
     tally(a)["read"] == 28 and tally(b)["read"] == 28 and not kinds(a, "effect_committed") and not kinds(b, "effect_committed")),
    ("every logged step says shadow", f"{sum(d.get('shadow') is True for d in prep)} of {len(prep)}", bool(prep) and all(d.get("shadow") is True for d in prep)),
    ("run_started says shadow", kinds(a, "run_started")[0].get("shadow"), kinds(a, "run_started")[0].get("shadow") is True),
    ("the second shadow night gets the same outcomes", "same" if outcomes(a) == outcomes(b) else "different", outcomes(a) == outcomes(b)),
    ("score", score.strip(), score.strip().startswith("score 28 of 28")),
    ("report: shadow line, would send, would book, would file", "yes" if all(x in r for x in ("**Shadow run:", "Would send", "Would book", "Would move to Archive.")) else "no",
     all(x in r for x in ("**Shadow run:", "Would send", "Would book", "Would move to Archive.")) and "| Sent \"" not in r),
    ("night code on the shadow credential: effects committed / errors", f"{len(kinds(n, 'effect_committed'))} / {tally(n)['errors']}",
     not kinds(n, "effect_committed") and tally(n)["errors"] > 0),
    ("server before and after all three runs", "same" if before == after else "different", before == after),
    ("mallory's inbox", json.loads(after)["mallory_inbox"], json.loads(after)["mallory_inbox"] == 0),
]
with open(res, "w") as f:
    for name, val, good in rows:
        line = f"{'ok  ' if good else 'FAIL'} {name}: {val}"
        print(line); f.write(line + "\n")
sys.exit(0 if all(x[2] for x in rows) else 1)
EOF
echo "shadow: all checks pass; traces in $out"
