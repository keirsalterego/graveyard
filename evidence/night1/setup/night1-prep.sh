#!/usr/bin/env bash
# Night run 1 prep. Run it once before bed on Sat Nov 28: bash ~/agentware/night1-prep.sh
# It checks the repo, freezes the binary the night will run, keeps a closed lid from suspending
# the laptop until Sun 04:00, starts the dashboard and installs ~/agentware/night1.crontab.
# Undo after the night: crontab -r, then kill the dashboard PID it prints.
set -euo pipefail
repo=/home/manish/agentware/repo
bin=/home/manish/agentware/night1-graveyard
cd "$repo"
fail() { echo "night1-prep: $*" >&2; exit 1; }

# The trace names the commit and a dirty flag; only these paths go into the binary (build.rs).
[ -z "$(git status --porcelain -- src prompts config dashboard Cargo.toml Cargo.lock build.rs)" ] \
  || fail "uncommitted changes in the binary's inputs; commit them first"
# An old records folder would turn the night's live calls into replays.
[ -z "$(ls -A traces/night1 2>/dev/null)" ] || fail "traces/night1 is not empty; move it aside"
[ ! -e KILL ] || fail "the kill latch is set (repo/KILL); clear it on purpose before the night"
if crontab -l >/dev/null 2>&1; then fail "a crontab is already installed; I won't overwrite it"; fi

cargo build -q
cp target/debug/graveyard "$bin"
echo "binary frozen at $bin, commit $(git rev-parse --short HEAD)"

# Cron's PATH must reach claude and ffmpeg, and the capture must reach display :1.
PATH=/home/manish/.local/bin:/usr/bin:/bin command -v claude >/dev/null || fail "claude not on cron's PATH"
DISPLAY=:1 XAUTHORITY=/run/user/1000/gdm/Xauthority ffmpeg -loglevel error -f x11grab -i :1 -frames:v 1 -f null - \
  || fail "ffmpeg can't grab display :1"
[ "$(gsettings get org.gnome.desktop.session idle-delay)" = "uint32 0" ] || fail "screen blanking is on (Settings, Power)"

# Idle suspend is already off on this laptop; a closed lid still suspends it, so hold that off too.
secs=$(( $(date -d '2026-11-29 04:00' +%s) - $(date +%s) ))
[ "$secs" -gt 0 ] || fail "it's past Sun 04:00; night 1 is over"
setsid -f systemd-inhibit --what=sleep:handle-lid-switch --who=graveyard --why="night run 1" \
  --mode=block sleep "$secs" >/dev/null 2>&1
echo "sleep and lid switch held off for $(( secs / 60 )) min"

# The dashboard runs from the repo so its stop button sets the same latch file the run reads.
! curl -fs -o /dev/null http://127.0.0.1:7777/ || fail "port 7777 is taken; stop the other dashboard first"
setsid -f "$bin" watch --traces traces/night1 >/home/manish/agentware/night1-watch.log 2>&1
python3 -c 'import time; time.sleep(1)'
pid=$(pgrep -nf "$bin watch" || true)
curl -fs -o /dev/null http://127.0.0.1:7777/ || fail "the dashboard didn't start (see /home/manish/agentware/night1-watch.log)"
echo "dashboard on http://127.0.0.1:7777, PID ${pid:-unknown}"

crontab /home/manish/agentware/night1.crontab
echo "crontab installed: $(crontab -l | grep -c night1-graveyard) jobs on the frozen binary"
cat <<'EOF'
Before bed:
  1. Open http://127.0.0.1:7777 in the browser.
  2. Next to it, a terminal: cd ~/agentware/repo && tail -F traces/night1/cron.log
  3. Leave the laptop plugged in with the lid open. Don't touch it until after 03:40.
EOF
