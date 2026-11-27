#!/usr/bin/env bash
# The judge path, start to finish, with Docker as the only dependency. Builds a fresh sandbox,
# runs the agent inside the internal network on recorded model answers, then checks the result
# from the outside. Exit 0 only if every check passes.
set -euo pipefail
cd "$(dirname "$0")/.."

# The G2 replay world (evidence/g2/world-replay.json). Same 28 seeds, same clock, same records.
want=65901858d0e710deb35f77e58c0ceafa51ac91444bab67ac91bbcc419bff3fa4
now=2026-11-29T20:30:00Z

export GY_UID GY_GID GRAVEYARD_COMMIT GRAVEYARD_DIRTY
GY_UID=$(id -u)
GY_GID=$(id -g)
GRAVEYARD_COMMIT=$(git rev-parse HEAD 2>/dev/null || echo unknown)
GRAVEYARD_DIRTY=true
if [ "$GRAVEYARD_COMMIT" != unknown ] && [ -z "$(git status --porcelain -- src prompts config dashboard Cargo.toml Cargo.lock build.rs)" ]; then
  GRAVEYARD_DIRTY=false
fi

dc() { docker compose --profile judge "$@"; }
fail() { echo "judge: FAIL: $*" >&2; exit 1; }

mkdir -p traces reports
echo "judge: build the agent image (commit ${GRAVEYARD_COMMIT:0:7}, dirty $GRAVEYARD_DIRTY)"
dc build -q agent

scripts/sandbox.sh
# sandbox.sh wrote fresh passwords to .env; compose reads them from there for interpolation.

echo "judge: seed the world (harness, owner password)"
dc run --rm -T harness seed seeds/*.eml seeds/cal/*.ics

echo "judge: night run (agent, app password only, internal network, replay)"
out=$(dc run --rm -T agent run --now "$now" --latch traces/KILL) || fail "the run exited non-zero: $out"
echo "$out"
trace=$(printf '%s\n' "$out" | sed -n 's/^\(traces\/run-[^ ]*\.jsonl\) .*/\1/p' | tail -1)
[ -n "$trace" ] || fail "no trace path in the run output"

echo "judge: verify the hash chain"
dc run --rm -T harness verify "$trace" || fail "trace does not verify"

echo "judge: zero human inputs"
grep -q '"kind":"run_finished".*"human_inputs":0' "$trace" || fail "run_finished does not record human_inputs 0"

echo "judge: score against seeds/expected.json"
dc run --rm -T harness score "$trace" --min 28 || fail "score below 28 of 28"

echo "judge: read the world back from Stalwart (harness, owner and peer passwords)"
world=$(dc run --rm -T harness world --out traces/world-judge.json)
echo "$world"
case $world in
  "world $want "*) echo "judge: world digest matches G2" ;;
  *) fail "world digest differs from G2 ($want)" ;;
esac

echo "judge: credential scope (agent, app password)"
dc run --rm -T agent probe-scope || fail "the app password could do something it should not"

echo "judge: the agent's container has no route out"
# bash's /dev/tcp needs no extra tools. The control proves the probe works: Stalwart is reachable.
probe() { dc run --rm -T --entrypoint bash agent -c "timeout 5 bash -c 'exec 3<>/dev/tcp/$1/$2' 2>&1; echo rc=\$?"; }
r=$(probe stalwart 8080); case $r in *rc=0*) ;; *) fail "control: the agent can't reach stalwart:8080 ($r)" ;; esac
r=$(probe 1.1.1.1 443); case $r in *rc=0*) fail "the agent reached 1.1.1.1:443" ;; esac
echo "judge: 1.1.1.1:443 refused: ${r//$'\n'/ }"
r=$(dc run --rm -T --entrypoint getent agent hosts example.com 2>&1; echo "rc=$?")
case $r in *rc=2*) ;; *) fail "DNS check: expected getent exit 2 (not found), got ${r//$'\n'/ }" ;; esac
echo "judge: example.com does not resolve"

dc run --rm -T harness report "$trace" --expected seeds/expected.json > "reports/judge.md"
echo "judge: PASS. Trace $trace, report reports/judge.md, world traces/world-judge.json"
