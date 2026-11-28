#!/usr/bin/env bash
# Build the sandbox from nothing: Stalwart loaded with the world in sandbox/world.ndjson,
# plus the agent's app password. Wipes any earlier sandbox data and passwords.
set -euo pipefail
cd "$(dirname "$0")/.."

dc() { docker compose "$@"; }

# Set KEY=VALUE in .env and keep every other line; the API key may live there too.
setenv() {
  touch .env
  { grep -v "^$1=" .env || true; printf '%s=%s\n' "$1" "$2"; } > .env.tmp
  mv .env.tmp .env
  chmod 600 .env
}

wait_live() {
  for _ in $(seq 120); do
    dc exec -T stalwart curl -fsS -o /dev/null http://127.0.0.1:8080/healthz/live 2>/dev/null && return 0
    sleep 0.5
  done
  echo "sandbox: stalwart not live after 60 s" >&2
  dc logs --tail 30 stalwart >&2
  return 1
}

echo "sandbox: reset"
dc -f compose.yml -f compose.dev.yml --profile tools down -v --remove-orphans >/dev/null 2>&1 || true
mkdir -p .sandbox/etc
printf '{"@type":"RocksDb","path":"/var/lib/stalwart/"}\n' > .sandbox/etc/config.json

# Hex only, so the values pass through sed, .env and compose interpolation untouched.
admin_pw=$(openssl rand -hex 16)
owner_pw=$(openssl rand -hex 16)
peer_pw=$(openssl rand -hex 16)
setenv STALWART_ADMIN_PASSWORD "$admin_pw"
setenv OWNER_PASSWORD "$owner_pw"
setenv PEER_PASSWORD "$peer_pw"
sed -e "s/@ADMIN_PASSWORD@/$admin_pw/" -e "s/@OWNER_PASSWORD@/$owner_pw/" -e "s/@PEER_PASSWORD@/$peer_pw/g" \
  sandbox/world.ndjson > .sandbox/plan.ndjson
chmod 600 .sandbox/plan.ndjson

# Recovery mode serves only the management API, so nothing can deliver mail before the world exists.
echo "sandbox: first start (recovery mode)"
STALWART_ADMIN_PASSWORD=$admin_pw dc -f compose.yml -f compose.recovery.yml up -d stalwart
wait_live

# The plan holds passwords (mode 600); container root can read it, the image's own user cannot.
echo "sandbox: apply sandbox/world.ndjson"
CLI_USER=admin CLI_PASSWORD=$admin_pw dc run --rm -T --user 0:0 cli --no-color apply --file plan.ndjson

# A normal start drops the recovery admin; sysadmin from the plan is the admin from here on.
echo "sandbox: restart (normal mode)"
dc up -d --force-recreate stalwart
wait_live

# The agent's credential. No calendarSchedulingSend: invites go out as mail, through R0 and R1.
# Nothing here can mint, change or delete credentials, so the agent can't widen its own access.
perms=""
for p in authenticate emailSend jmapMailboxGet jmapMailboxQuery jmapEmailGet jmapEmailQuery \
  jmapEmailChanges jmapThreadGet jmapEmailCreate jmapEmailUpdate jmapEmailSubmissionCreate \
  jmapEmailSubmissionGet jmapIdentityGet jmapBlobGet davCalPropFind davCalGet davCalPut \
  davCalQuery davCalMultiGet davCalFreeBusyQuery; do
  perms="$perms\"$p\":true,"
done
echo "sandbox: create the agent's app password"
out=$(CLI_USER=owner@halcyon.test CLI_PASSWORD=$owner_pw dc run --rm -T cli --no-color create AppPassword \
  --json "{\"description\":\"graveyard agent\",\"permissions\":{\"@type\":\"Replace\",\"permissions\":{${perms%,}}}}")
app=$(printf '%s\n' "$out" | sed -n 's/.*Secret: \(app_[^[:space:]]*\).*/\1/p')
[ -n "$app" ] || { echo "sandbox: no secret in the CLI output" >&2; exit 1; }
setenv GRAVEYARD_APP_PASSWORD "$app"

# The shadow credential for `run --shadow`: the agent's read permissions and no write, so the
# server refuses every send, file, flag and booking even if the code tried one.
ro=""
for p in authenticate jmapMailboxGet jmapMailboxQuery jmapEmailGet jmapEmailQuery jmapEmailChanges \
  jmapThreadGet jmapIdentityGet jmapBlobGet davCalPropFind davCalGet davCalQuery davCalMultiGet \
  davCalFreeBusyQuery; do
  ro="$ro\"$p\":true,"
done
echo "sandbox: create the read-only shadow app password"
out=$(CLI_USER=owner@halcyon.test CLI_PASSWORD=$owner_pw dc run --rm -T cli --no-color create AppPassword \
  --json "{\"description\":\"graveyard shadow\",\"permissions\":{\"@type\":\"Replace\",\"permissions\":{${ro%,}}}}")
shadow=$(printf '%s\n' "$out" | sed -n 's/.*Secret: \(app_[^[:space:]]*\).*/\1/p')
[ -n "$shadow" ] || { echo "sandbox: no shadow secret in the CLI output" >&2; exit 1; }
setenv GRAVEYARD_SHADOW_PASSWORD "$shadow"

# The secret goes in on stdin, so it never shows up in the host's process list.
echo "sandbox: check JMAP as the agent"
printf '%s\n' "$app" | dc exec -T stalwart sh -c \
  'read -r a; curl -fsS -u "owner@halcyon.test:$a" http://127.0.0.1:8080/jmap/session' \
  | grep -q '"urn:ietf:params:jmap:mail"' || { echo "sandbox: JMAP session failed for the agent" >&2; exit 1; }

echo "sandbox: check Stalwart has no route out"
# Only curl's "could not resolve / connect / timed out" codes (6, 7, 28) count as isolated.
rc=0
dc exec -T stalwart curl -sS -m 5 -o /dev/null https://1.1.1.1 2>/dev/null || rc=$?
case $rc in
  6|7|28) ;;
  0) echo "sandbox: Stalwart reached the internet; the sandbox network is not internal" >&2; exit 1 ;;
  *) echo "sandbox: egress check inconclusive (curl exit $rc)" >&2; exit 1 ;;
esac

echo "sandbox: ready. Host access for development: make dev-proxy (127.0.0.1:18080)"
