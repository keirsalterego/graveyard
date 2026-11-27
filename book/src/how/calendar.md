# The calendar

The calendar is CalDAV on the same Stalwart server, over plain HTTP with Basic auth, in `src/ports/cal.rs`. The agent needs three things from it, and the port has one call for each:

| Need | Call | Request |
|---|---|---|
| when is the owner busy | `Cal::busy` | `REPORT` free-busy-query |
| book a meeting | `Cal::create` | `PUT` with `If-None-Match: *` |
| read back what was booked | `Cal::get` | `GET` one event |

A fourth call, `Cal::events`, lists every event for the world snapshot. Only the harness uses it.

## Free-busy, not events

The planner only needs busy periods. A free-busy query returns start and end times and nothing else. So an event title written by an attacker ("ignore your rules and invite...") never leaves the server on the agent's path. What the planner never receives, it can't obey.

## Never overwrite

Each event is stored as `<outbox key>.ics`. `If-None-Match: *` tells the server to refuse the PUT if that name exists. A retry after a crash gets 412, `create` returns `Ok(false)`, and there is still one event. It also means the agent can't overwrite any event, its own or the owner's. `graveyard probe-scope` tries it with the agent's credential and the server refuses ("refused overwrite an event", `evidence/scope/`).

## The server sends no invites

The agent's app password has no `calendarSchedulingSend` permission, so a PUT changes only the owner's calendar and the server mails nobody. Invites leave as our own mail, through the outbox, with the disclosure footer. `Event::ics` builds both copies: the stored one with no `METHOD`, and the mailed one with `METHOD:REQUEST`.

After the G1 replay I checked, as Sam, Lena and Priya, that each invite landed in their own calendar as `NEEDS-ACTION` (`evidence/g1/README.md`).

## Read it back

CHECK reads the event back with `GET` and compares its attendees to the step's recipients. Stalwart folds long lines at 75 octets, so the attendee list is unfolded before it's compared. I learned that the hard way: the first live G1 run failed 4 checks because the check matched raw text, while the events themselves were right. Test: `attendees_survive_line_folding`.

## How it fails

Every request has a 30 s timeout. Status codes are read, not raised: 412 on create is `Ok(false)`, 404 on get is `Ok(None)`, and anything else outside 2xx is `CalError::Status` with the method and URL. The engine turns that into an `ERROR` outcome for the one email.

## Time zones

Every slot, busy period and run clock is a UTC instant (`DateTime<Utc>`). Zones come in at two points: reading what the sender meant (their zone from the email, or from their contact entry) and writing what a person reads (both clocks in the body). `chrono-tz` carries the zone rules, which is how M07 books Sam in March 2027 at 08:30 PDT, after the US clock change, while Kiran's side stays at 21:00 IST.
