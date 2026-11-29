.PHONY: sandbox dev-proxy sandbox-down judge try

# Fresh Stalwart with the fictional world and the agent's app password.
sandbox:
	scripts/sandbox.sh

# Development only: forward 127.0.0.1:18080 to Stalwart. Not part of the judge path.
dev-proxy:
	docker compose -f compose.yml -f compose.dev.yml up -d devproxy
	@# Return only once Stalwart answers through the forwarder: one seed right after a cold boot
	@# (Sat Nov 28) lost its first connection.
	@for i in $$(seq 50); do curl -fs -m 2 -o /dev/null http://127.0.0.1:18080/healthz/live && exit 0; sleep 0.2; done; \
	  echo "dev-proxy: 127.0.0.1:18080 not answering after 50 tries" >&2; exit 1

sandbox-down:
	docker compose -f compose.yml -f compose.dev.yml --profile tools down -v --remove-orphans

# The judge path: fresh sandbox, agent in the internal network on recorded answers, checks from outside.
judge:
	scripts/judge.sh

# Your own mail, after `make judge`: make try MAIL="my.eml". Model offline, nothing sent.
try:
	scripts/try.sh $(MAIL)
