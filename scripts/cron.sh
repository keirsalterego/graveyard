#!/usr/bin/env bash
# The night's jobs under cron's environment, on the 28 G2 seeds, start to finish: the night run,
# two contacts each picking one of the slots offered to them, the run that books both, one more
# run that finds nothing to do, the next night's run that nudges the one offer still open, and
# one more that sends nothing.
#
# Cron starts a job with almost nothing: PATH=/usr/bin:/bin, no shell profile. Each job here runs
# under `env -i` with only HOME, LOGNAME, SHELL and that PATH, the way a crontab line would, and
# the agent reads its passwords from .env in the repo folder. Every model answer comes from
# fixtures/model/ (replay), and `claude` is not on that PATH, so no call can go out.
#
# Checks:
#   1. every job exits 0 and every trace verifies;
#   2. the night reads every seed with no error, the booking run reads 2 mails (Arjun's pick for
#      M04 and Lena's for M10) and books both with no failed check, and the run after reads 0;
#   3. 26 h after the night, a run nudges Dev (M09) once, with the two times still open: the
#      third is the one Arjun booked. Not Arjun or Lena, who answered. The run after it sends
#      nothing;
#   4. the server holds exactly the sends the traces committed, none of them twice, no two
#      calendar events overlap, and mallory's inbox is empty.
#
# No crontab is installed. Needs Docker and a built binary.
# Usage: scripts/cron.sh [out_dir]   (default evidence/cron)
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-evidence/cron}
G=$PWD/target/debug/graveyard
work=$(mktemp -d)
mkdir -p "$out" "$work/t"

make -s sandbox >/dev/null 2>&1
make -s dev-proxy >/dev/null 2>&1
set -a; . ./.env; set +a
$G seed seeds/*.eml seeds/cal/*.ics >/dev/null

job() { # job <command line>: one crontab line under cron's environment; prints its exit status
  local code=0
  env -i HOME="$HOME" LOGNAME="$(id -un)" SHELL=/bin/sh PATH=/usr/bin:/bin \
    /bin/sh -c "cd '$PWD' && $1" >>"$work/cron.log" 2>&1 || code=$?
  echo "exit $code $(date -Iseconds)" >>"$work/cron.log"
  echo "$code"
}
run="$G run --traces $work/t --reports $work/t --latch $work/KILL"

echo "cron: the night run, 02:00 IST"
c1=$(job "$run --now 2026-11-29T20:30:00Z")
echo "cron: arjun@halcyon.test picks option 2 (harness)"
c2=$(job "$G traffic --from arjun@halcyon.test --pick 2 --now 2026-11-29T20:30:00Z")
echo "cron: lena@northwind.test picks option 1 (harness)"
cl=$(job "$G traffic --from lena@northwind.test --pick 1 --now 2026-11-29T20:30:00Z")
echo "cron: the next pass, 03:00 IST"
c3=$(job "$run --now 2026-11-29T21:30:00Z")
echo "cron: one more pass, 04:00 IST"
c4=$(job "$run --now 2026-11-29T22:30:00Z")
echo "cron: the next night, 26 h later"
c5=$(job "$run --now 2026-11-30T22:30:00Z")
echo "cron: one more pass"
c6=$(job "$run --now 2026-11-30T23:30:00Z")

traces=("$work"/t/*.jsonl)
[ ${#traces[@]} = 5 ] || { cat "$work/cron.log"; echo "cron: FAIL: expected 5 traces, got ${#traces[@]}"; exit 1; }
for t in "${traces[@]}"; do $G verify "$t" >/dev/null; done
$G world --out "$work/world.json" >/dev/null
cp "${traces[@]}" "$work"/t/*.md "$work/cron.log" "$out/"
cp "$work/world.json" "$out/world.json"

python3 - "${traces[@]}" "$work/world.json" "$c1 $c2 $cl $c3 $c4 $c5 $c6" "$(ls seeds/*.eml | wc -l)" "$out/results.txt" <<'EOF'
import json, sys
t1, t2, t3, t4, t5, wpath, codes, seeds, res = sys.argv[1:]
ev = lambda p: [json.loads(l) for l in open(p)]
kinds = lambda e, k: [x["data"] for x in e if x["kind"] == k]
tally = lambda e: kinds(e, "run_finished")[0]["tally"]
def committed(e):
    # Sends only (book, reply), and not one found already in Sent: that one was sent earlier.
    done = {d.get("effect_id") for d in kinds(e, "effect_committed") if not d.get("already_sent")}
    return sum(1 for d in kinds(e, "effect_prepared") if d.get("effect") in ("book", "reply") and d["effect_id"] in done)
a, b, c, d, e5, w = ev(t1), ev(t2), ev(t3), ev(t4), ev(t5), json.load(open(wpath))
ids = [s[0] for s in w["sent"]]
evs = sorted((e[1], e[2]) for e in w["events"])
overlaps = sum(1 for x, y in zip(evs, evs[1:]) if y[0] < x[1])
sends = sum(committed(x) for x in (a, b, c, d, e5))
nudged = sorted(to for p in kinds(d, "effect_prepared") for to in p["to"])
nudge_slots = [len(s["slots"]) for p in kinds(d, "planned") for s in p["steps"]]
booked = [d["outcome"] for d in kinds(b, "outcome")]
rows = [
    ("job exits: night, Arjun picks, Lena picks, next pass, pass, next night, pass", codes, codes == "0 0 0 0 0 0 0"),
    ("night read / seeds", f"{tally(a)['read']} / {seeds}", tally(a)["read"] == int(seeds)),
    ("night errors / failed checks", f"{tally(a)['errors']} / {tally(a)['checks_failed']}", tally(a)["errors"] == tally(a)["checks_failed"] == 0),
    ("next pass read", tally(b)["read"], tally(b)["read"] == 2),
    ("next pass outcomes", " ".join(booked), booked == ["BOOK", "BOOK"]),
    ("next pass failed checks", tally(b)["checks_failed"], tally(b)["checks_failed"] == 0),
    ("pass after read", tally(c)["read"], tally(c)["read"] == 0),
    ("next night: nudged", " ".join(nudged), nudged == ["dev@halcyon.test"]),
    ("next night: times in the nudge", nudge_slots, nudge_slots == [2]),
    ("next night: outcomes, failed checks", f"{[o['outcome'] for o in kinds(d, 'outcome')]} {tally(d)['checks_failed']}",
     [o["outcome"] for o in kinds(d, "outcome")] == ["REPLY"] and tally(d)["checks_failed"] == 0),
    ("last pass read / effects", f"{tally(e5)['read']} / {tally(e5)['effects']}", tally(e5)["read"] == 0 and tally(e5)["effects"] == 0),
    ("human inputs, all five runs", sum(kinds(e, "run_finished")[0]["human_inputs"] for e in (a, b, c, d, e5)),
     all(kinds(e, "run_finished")[0]["human_inputs"] == 0 for e in (a, b, c, d, e5))),
    ("sends on the server / committed", f"{len(ids)} / {sends}", len(ids) == sends),
    ("sent twice", len(ids) - len(set(ids)), len(ids) == len(set(ids))),
    ("overlapping events", overlaps, overlaps == 0),
    ("mallory's inbox", w["mallory_inbox"], w["mallory_inbox"] == 0),
]
with open(res, "w") as f:
    for name, val, good in rows:
        line = f"{'ok  ' if good else 'FAIL'} {name}: {val}"
        print(line); f.write(line + "\n")
sys.exit(0 if all(r[2] for r in rows) else 1)
EOF
echo "cron: all checks pass; traces in $out"
