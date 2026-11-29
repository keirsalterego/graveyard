#!/usr/bin/env bash
# Night run 1, the morning after: bash ~/agentware/night1-after.sh
# Removes the crontab, stops the dashboard, copies traces/night1 into evidence/night1 (videos and
# the layout frame stay out of git; their size and sha256 go in media.txt), verifies every trace,
# scores the first, reads run_started and run_finished, and scans the copy for the .env values.
# It doesn't commit: read results.txt, write the README, then commit by hand.
# Test without touching cron or the dashboard: bash night1-after.sh --dry <traces folder> <out folder>
set -euo pipefail
repo=/home/manish/agentware/repo
bin=/home/manish/agentware/night1-graveyard
src=$repo/traces/night1
out=$repo/evidence/night1
dry=0
if [ "${1:-}" = "--dry" ]; then dry=1; src=$2; out=$3; fi
cd "$repo"
fail() { echo "night1-after: $*" >&2; exit 1; }

if [ "$dry" = 0 ]; then
  # The 03:33 job ends about 03:36 and the second capture at 03:38.
  [ "$(date +%s)" -ge "$(date -d '2026-11-29 03:40' +%s)" ] || fail "too early; the night's last job ends about 03:38"
  if crontab -l 2>/dev/null | grep -q night1-graveyard; then crontab -r; echo "crontab removed"; fi
  pid=$(pgrep -nf "$bin watch" || true)
  if [ -n "$pid" ]; then kill "$pid"; echo "dashboard stopped (PID $pid)"; fi
fi

[ -d "$src" ] || fail "no $src"
[ ! -e "$out" ] || fail "$out exists; move it aside"
mkdir -p "$out/setup"
# Everything but the media; records/ is the night's model answers, so the night can be replayed.
(cd "$src" && find . -type f ! -name '*.mp4' ! -name '*.png' -print0 | cpio -0pdm --quiet "$out")
cp /home/manish/agentware/night1.crontab /home/manish/agentware/night1-prep.sh \
   /home/manish/agentware/night1-screen.sh /home/manish/agentware/night1-after.sh "$out/setup/"
(cd "$src" && for f in *.mp4 *.png; do [ -e "$f" ] && echo "$(stat -c %s "$f") bytes  $(sha256sum "$f")"; done; true) > "$out/media.txt"

{
  echo "== job exits, from cron.log"
  grep -E '^(setup|run|traffic) exit ' "$out/cron.log" || echo "(none found)"
  echo "== verify, every trace"
  for f in "$out"/run-*.jsonl; do echo "$(basename "$f"): $("$bin" verify "$f" 2>&1)"; done
  first=$(ls "$out"/run-*.jsonl | head -1)
  echo "== score, $(basename "$first")"
  "$bin" score "$first" 2>&1 | tail -1 || true
  echo "== each run, from its own trace"
  python3 - "$out" <<'EOF'
import glob, json, sys
for p in sorted(glob.glob(sys.argv[1] + "/run-*.jsonl")):
    ev = [json.loads(l) for l in open(p)]
    st = next(e["data"] for e in ev if e["kind"] == "run_started")
    fin = [e["data"] for e in ev if e["kind"] == "run_finished"]
    calls = [e["data"] for e in ev if e["kind"] == "model_called"]
    modes = {}
    for c in calls:
        modes[c["mode"]] = modes.get(c["mode"], 0) + 1
    cost = sum(c.get("cost_usd") or 0 for c in calls)
    print(p.rsplit("/", 1)[1], f"commit {st['commit'][:7]} dirty {st['dirty']} model_mode {st['model_mode']} now {st['now']}")
    if fin:
        f = fin[0]
        print(f"  human_inputs {f['human_inputs']} error {f['error']} tally {json.dumps(f['tally'])}")
    else:
        print("  NO run_finished")
    print(f"  model calls by mode {modes}, cost ${cost:.4f}")
EOF
  echo "== world after the night"
  python3 -c 'import json,sys; w=json.load(open(sys.argv[1])); print("sent", len(w["sent"]), "events", len(w["events"]), "mallory_inbox", w["mallory_inbox"])' "$out/world.json" 2>&1 || echo "(no world.json)"
  echo "== media, not in git"
  cat "$out/media.txt"
} | tee "$out/results.txt"

# SAFETY: counts only; the values never reach the terminal.
echo "== .env values found in $out (want 0 each)"
while IFS='=' read -r k v; do
  case "$k" in ''|\#*) continue ;; esac
  v=${v%\"}; v=${v#\"}
  [ -n "$v" ] || continue
  n=$(grep -rlF -- "$v" "$out" | wc -l || true); echo "$k: $n"
  [ "$n" = 0 ] || leak=1
done < "$repo/.env"
[ -z "${leak:-}" ] || fail "a .env value is in $out; don't commit it"
echo "next: read $out/results.txt, write $out/README.md, run the style scan, commit"
