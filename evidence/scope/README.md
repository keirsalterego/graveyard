# The agent can't delete or overwrite

`graveyard probe-scope` tries, with the agent's app password, five things it must never do, and reads each one back from the server. It exits 0 only if all five are refused. Four of the limits are the server's grant in `scripts/sandbox.sh` (a `Replace` permission list with no destroy, no mailbox create and no CalDAV delete), so they hold even if the agent's own code is wrong. The fifth is not: the grant allows `davCalPut`, and an event is refused an overwrite because every PUT the agent sends carries `If-None-Match: *` (`src/ports/cal.rs:93`), which the server enforces.

Fresh sandbox, seeded as in G1, Sat Nov 28 2026 01:19 IST, built from the tree that became `49843fe`.

With the agent's app password (`GRAVEYARD_APP_PASSWORD`), exit 0:

```
refused destroy an email
refused create a mailbox
refused destroy a mailbox
refused delete an event
refused overwrite an event
scope: all 5 refused
```

Control: the same binary with the owner's full password, right after, exit 1. Every try works, so each one is a real request the server would carry out for a credential that has the right:

```
ALLOWED destroy an email
ALLOWED create a mailbox
ALLOWED destroy a mailbox
ALLOWED delete an event
ALLOWED overwrite an event
graveyard: the agent's credential can do 5 thing(s) it must not
```

The overwrite try goes through `Cal::create`, the agent's only calendar write. It sends `If-None-Match: *`, so the server answers 412 for a name that exists (`src/ports/cal.rs`). Under the owner it succeeds only because the delete just before removed the event.

Run it yourself on a seeded sandbox: `cargo run -q -- probe-scope`.
