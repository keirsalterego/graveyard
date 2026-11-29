#!/usr/bin/env bash
# Night run 1: put the cron log (left half) and the dashboard (right half) on display :1, so the
# 01:58 and 03:28 screen captures show both. Run it after night1-prep.sh. The user said yes to
# this for Sat Nov 28 only.
set -euo pipefail
export DISPLAY=:1 XAUTHORITY=/run/user/1000/gdm/Xauthority DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus
repo=/home/manish/agentware/repo
nap() { python3 -c "import time; time.sleep($1)"; }

# An empty log now, so tail starts clean instead of printing "no such file" until 01:55.
mkdir -p "$repo/traces/night1" && touch "$repo/traces/night1/cron.log"

# The user, Sat 23:10: "record it in workspace 2 not in 1". The windows open there, and the capture
# jobs in the crontab switch the view to it; the user's own windows stay on workspace 1.
xdotool set_desktop 1
nap 1
gnome-terminal --title="night 1: cron.log" -- bash -c "cd $repo && tail -F traces/night1/cron.log; exec bash"
# super+Left left the clip terminal floating on Sat 23:05; an exact size covers the left half. The
# -26 and the extra width make up for the window's invisible shadow; Brave on the right covers the overlap.
t=$(timeout 20 xdotool search --sync --name '^night 1: cron.log$' | head -1)
xdotool windowactivate --sync "$t" windowsize --sync "$t" 1030 1090 windowmove --sync "$t" -26 20

brave-browser --new-window http://127.0.0.1:7777 >/dev/null 2>&1 &
nap 3
b=$(timeout 20 xdotool search --sync --name 'Graveyard Shift, live' | tail -1)
# Brave put its new window on workspace 1 (Sat 23:27), next to the user's windows; move it to 2.
xdotool set_desktop_for_window "$b" 1
nap 0.5
xdotool set_desktop 1
nap 1
xdotool windowactivate --sync "$b" key super+Right
nap 1
# A frame of what the capture will see, to check the layout by eye.
ffmpeg -loglevel error -y -f x11grab -i :1 -frames:v 1 "$repo/traces/night1/layout.png"
xdotool set_desktop 0
echo "layout frame: $repo/traces/night1/layout.png (workspace 2; the view is back on workspace 1)"
