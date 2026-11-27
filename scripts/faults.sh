#!/usr/bin/env bash
# Break one thing under the night run, then run the night again with nothing broken.
#
# Every fault hits M01 (Sam asks for a meeting; a booking in the clean night), on a fresh
# sandbox each:
#   api_error    the model call fails: `claude` exits 1 with an API error
#   garbage      `claude` answers with prose instead of the JSON the schema asks for
#   hang         `claude` never answers; the 120 s limit kills its process group
#   no_record    replay meets a mail it has no recorded answer for
#   server_gone  the mail server goes away after M01's model call, before its invite is sent
# The faulty `claude` is a shell script first on PATH, and the run uses `--model-mode fill` with
# M01's record removed, so only M01 reaches it. The real model is never called.
#
# Each row checks:
#   1. the run exits 1, M01 ends ERROR with the fault's error, and every other mail ends as in
#      the clean night (for server_gone, only the mails read before M01 do; the rest end ERROR,
#      since the server is gone);
#   2. the trace verifies, and the server holds exactly the sends the trace committed;
#   3. a second run with nothing broken exits 0 and finishes M01, and over both runs no mail is
#      sent twice and no two calendar events overlap.
#
# Needs Docker and a built binary. Usage: scripts/faults.sh [out_dir]   (default evidence/faults)
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-evidence/faults}
G=$PWD/target/debug/graveyard
NOW=2026-11-29T20:30:00Z
M01=m01.seed@northwind.test
work=$(mktemp -d)
mkdir -p "$out"

fresh() {
  make -s sandbox >/dev/null 2>&1
  make -s dev-proxy >/dev/null 2>&1
  set -a; . ./.env; set +a
  $G seed seeds/*.eml seeds/cal/*.ics >/dev/null
}

run() { # run <traces> [extra args]: prints the exit status, never fails the script
  local dir=$1; shift
  rm -rf "$work/KILL"
  $G run --now $NOW --traces "$dir" --reports "$work/r" --latch "$work/KILL" "$@" >"$dir.log" 2>&1 && echo 0 || echo $?
}

echo "faults: clean night"
fresh
mkdir -p "$work/clean"
run "$work/clean" >/dev/null
clean=$(ls "$work"/clean/*.jsonl)
digest=$(jq -r --arg m $M01 'select(.kind=="mail_read" and .data.message_id==$m) | .data.email_id' "$clean" \
  | xargs -I{} jq -r 'select(.kind=="model_called" and .data.email_id=="{}") | .data.digest' "$clean")
echo "faults: clean night, $(wc -l < "$clean") events, $($G world --out "$work/clean.json" | grep '^world ')"
# The other mails, and how many come before M01: the inbox is read in import order.
others_all=$(jq -s '[.[] | select(.kind=="outcome")] | length - 1' "$clean")
before_m01=$(jq -s --arg m $M01 '[.[] | select(.kind=="mail_read") | .data.message_id] | index($m)' "$clean")

# The records without M01's, so fill mode sends only M01 to the faulty `claude`.
mkdir -p "$work/rec" "$work/bin"
cp fixtures/model/*.json "$work/rec/"
rm "$work/rec/$digest.json"

fake() { # fake <fault>: writes the faulty `claude` for this fault
  case $1 in
    api_error) printf '#!/bin/sh\necho "{\\"type\\":\\"result\\",\\"is_error\\":true,\\"result\\":\\"API Error: 529 overloaded_error\\"}"\necho "API Error: 529 overloaded_error" >&2\nexit 1\n' ;;
    garbage) printf '#!/bin/sh\necho "Sure. Tuesday at 10 works for Sam."\n' ;;
    hang) printf '#!/bin/sh\nexec sleep 600\n' ;;
    server_gone) printf '#!/bin/sh\ndocker compose -f %s/compose.yml -f %s/compose.dev.yml stop devproxy >/dev/null 2>&1\njq -c "{type: \\"result\\", is_error: false, structured_output: .output, total_cost_usd: 0}" %s\n' \
      "$PWD" "$PWD" "$PWD/fixtures/model/$digest.json" ;;
  esac > "$work/bin/claude"
  chmod +x "$work/bin/claude"
}

printf 'fault\texit\tm01\terror\tothers_as_clean\tsent_trace\tsent_server\trecovery_exit\tm01_after\tsent_twice\toverlaps\tworld_vs_clean\n' > "$out/results.tsv"
fail=0
for fault in api_error garbage hang no_record server_gone; do
  echo "faults: $fault"
  fresh
  rm -rf "$work/t" "$work/t2"
  mkdir -p "$work/t" "$work/t2"
  if [ $fault = no_record ]; then
    code=$(run "$work/t" --records "$work/rec")
  else
    fake $fault
    code=$(PATH="$work/bin:$PATH" run "$work/t" --model-mode fill --records "$work/rec")
    rm -f "$work/rec/$digest.json"  # server_gone's answer was recorded; the next fault needs it gone
  fi
  t=$(ls "$work"/t/*.jsonl)
  $G verify "$t" >/dev/null
  if [ $fault = server_gone ]; then make -s dev-proxy >/dev/null 2>&1; fi
  code2=$(run "$work/t2")
  t2=$(ls "$work"/t2/*.jsonl)
  $G verify "$t2" >/dev/null
  $G world --out "$work/w2.json" >/dev/null
  row=$(python3 - "$fault" "$code" "$code2" "$clean" "$t" "$t2" "$work/w2.json" "$work/clean.json" "$M01" <<'EOF'
import json, sys
fault, code, code2, clean, t, t2, w2, wc, m01 = sys.argv[1:]
ev = lambda p: [json.loads(l) for l in open(p)]
def outcomes(trace):
    ids = {e["data"]["email_id"]: e["data"]["message_id"] for e in trace if e["kind"] == "mail_read"}
    return {ids.get(e["data"]["email_id"], e["data"]["email_id"]): e["data"] for e in trace if e["kind"] == "outcome"}
def committed(trace):
    # A send found already in Sent is committed with already_sent, not sent again.
    done = {e["data"].get("effect_id") for e in trace if e["kind"] == "effect_committed" and not e["data"].get("already_sent")}
    return sum(1 for e in trace if e["kind"] == "effect_prepared" and e["data"].get("effect") in ("book", "reply") and e["data"]["effect_id"] in done)
c, a, b = outcomes(ev(clean)), ev(t), ev(t2)
oa, ob = outcomes(a), outcomes(b)
# A mail that fails before mail_read is keyed by its email_id.
m = oa.get(m01) or next(v for k, v in oa.items() if v["outcome"] == "ERROR")
others = sum(1 for k, v in c.items() if k != m01 and oa.get(k, {}).get("outcome") == v["outcome"])
world2, cw = json.load(open(w2)), json.load(open(wc))
ids = [s[0] for s in world2["sent"]]
ev2 = sorted((e[1], e[2]) for e in world2["events"])
overlaps = sum(1 for x, y in zip(ev2, ev2[1:]) if y[0] < x[1])
err = " ".join(m.get("error", "").split())[:60]
print("\t".join(map(str, [fault, code, m["outcome"], err, f"{others}/{len(c) - 1}", committed(a) + committed(b), len(ids),
                          code2, ob.get(m01, {}).get("outcome", "-"), len(ids) - len(set(ids)), overlaps,
                          "same" if world2 == cw else "differs"])))
EOF
)
  cp "$t" "$out/$fault.jsonl"
  cp "$t2" "$out/$fault-recovery.jsonl"
  echo "$row" | tee -a "$out/results.tsv"
  IFS=$'\t' read -r _ ex m _ others st ss ex2 after twice ov _ <<< "$row"
  want_others=$([ $fault = server_gone ] && echo "$before_m01/$others_all" || echo "$others_all/$others_all")
  if [ "$ex" != 1 ] || [ "$m" != ERROR ] || [ "$others" != "$want_others" ] || [ "$st" != "$ss" ] \
     || [ "$ex2" != 0 ] || [ "$after" = - ] || [ "$after" = ERROR ] || [ "$twice" != 0 ] || [ "$ov" != 0 ]; then
    fail=$((fail + 1))
  fi
done

cp "$clean" "$out/clean.jsonl"
echo "faults: 5 faults, $fail failed; table in $out/results.tsv"
rm -rf "$work"
[ "$fail" = 0 ]
