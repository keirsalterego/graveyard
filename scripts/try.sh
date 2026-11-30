#!/usr/bin/env bash
# Your own mail through the agent, Docker only, no key: `make try MAIL=my.eml` after `make judge`.
# The agent runs with the model offline, so the code alone decides and nothing is sent. Uses the
# sandbox and image `make judge` left up. Exit 0 only if the run exits 0, its trace verifies, it
# made no model call and the Sent folder did not change.
set -euo pipefail
cd "$(dirname "$0")/.."
[ $# -gt 0 ] || { echo "usage: make try MAIL=\"one.eml [two.eml ...]\"" >&2; exit 2; }

export GY_UID GY_GID
GY_UID=$(id -u)
GY_GID=$(id -g)
dc() { docker compose --profile judge "$@"; }
fail() { echo "try: FAIL: $*" >&2; exit 1; }

[ -n "$(docker compose ps -q stalwart 2>/dev/null)" ] || fail "no sandbox running; run make judge first"

# The harness sees the host only through its volumes; traces/ is the one it can read that is
# not part of the repo.
mkdir -p traces/try
files=()
for f in "$@"; do
  [ -f "$f" ] || fail "$f is not a file"
  cp -- "$f" "traces/try/$(basename -- "$f")"
  files+=("traces/try/$(basename -- "$f")")
done

before=$(dc run --rm -T harness world --out traces/world-try-before.json)
echo "try: seed ${#files[@]} mail into the owner's inbox"
dc run --rm -T harness seed "${files[@]}" || fail "could not seed ${files[*]}"

# The judge run's clock. On the real clock, from Nov 30 20:30 UTC its offers are 24 h old and the
# run would nudge them.
out=$(dc run --rm -T agent run --model-mode offline --now 2026-11-29T20:30:00Z --latch traces/KILL) || fail "the run exited non-zero: $out"
echo "$out"
trace=$(printf '%s\n' "$out" | sed -n 's/^\(traces\/run-[^ ]*\.jsonl\) .*/\1/p' | tail -1)
[ -n "$trace" ] || fail "no trace path in the run output"
dc run --rm -T harness verify "$trace" || fail "trace does not verify"
case $out in *'"model_calls":0,'*) ;; *) fail "the run called the model" ;; esac

after=$(dc run --rm -T harness world --out traces/world-try.json)
sent() { printf '%s\n' "$1" | grep -o ' sent=[0-9]*'; }
[ "$(sent "$before")" = "$(sent "$after")" ] || fail "Sent changed: $(sent "$before") before, $(sent "$after") after"

dc run --rm -T harness report "$trace" > reports/try.md
cat reports/try.md
echo "try: PASS. Trace $trace, report reports/try.md; nothing sent ($(sent "$after" | tr -d ' '))"
