# Templates and the outbox

An allowed step becomes bytes on the wire in one place, `outbox::prepare`:

```rust,ignore
{{#include ../../../src/outbox.rs:prepare}}
```

## Templates only

Every body comes from a template filled with typed values: slot times, names from `config/owner.json`, and dates. No sender text and no model text is rendered. There's no way to write one: `Step` has no text field, and `Untrusted` can't be formatted (R14).

The booking body for Sam's M01, from the template above:

```text
Hello,

Booked: Tue 1 Dec, 21:00 to 21:30 IST (07:30 to 08:00 PST), 30 minutes. The calendar invite is attached.

-- 
Sent by Graveyard Shift, an AI assistant working for Kiran. Kiran hasn't read this message yet.
```

Its SHA-256 is `c41f72d1...`, the `body_sha256` in that run's `effect_prepared` event. [One night](one-night.md#act-one-message-built-from-a-template) shows the one-liner that checks it.

Every time shows both clocks when the zones differ, so nobody has to do zone arithmetic in their head. That's also where most scheduling mistakes happen, so I'd rather show it twice.

## The footer is not optional

`prepare` adds the AI disclosure footer to every body and to the invite's description (R1). The engine sends only messages `prepare` built: the one other `Outgoing { .. }` literal in the crate is inside a policy test. So no send path skips the footer. Test: `outbox::tests::every_outbound_body_and_invite_carries_the_footer`.

## Exactly once, without a database

Each effect gets a key:

```text
key        = sha256("<source Message-ID>\n<step as JSON>")[..32 hex]
Message-ID = gy-<key>@halcyon.test
event      = /dav/cal/owner%40halcyon.test/default/<key>.ics
```

The same mail and the same step always give the same key. Before sending, the engine looks for that Message-ID in Sent. Before booking, it PUTs the event with `If-None-Match: *`, so a second PUT gets 412 and changes nothing.

So the server is the record. A run that crashed after a reply's send and before `effect_committed` leaves no local state to repair. The next run builds the same key, finds the message in Sent, and logs `already_sent: true`. `evidence/approve/` shows it: approving the same held step twice sends once.

The event goes in before the mail. If the send then fails, a retry of the same step finds the event already there and still sends the mail. A later night is different: it plans the booking again against a calendar that now holds the first try, so it can pick another slot, and another key ([Limits](../limits.md)).

## Closing the loop

A proposal carries its slots in an `X-Graveyard-Slots` header on our own Sent copy. When Arjun answers "Option 2 works for me", the engine reads the offer back from Sent, never from his reply. So a reply that rewrites the slot list changes nothing; the only thing taken from the reply is a number from 1 to 3, and only if Arjun's own lines (not the quoted ones) name exactly one option. Tests: `outbox::tests::a_proposal_carries_its_slots_in_order_and_other_replies_carry_none`, `evidence::tests::a_reply_choice_counts_only_when_the_senders_own_lines_name_it_alone`.
