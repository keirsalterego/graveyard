# The planner and its closed menu

The planner takes the checked facts about one email and says what would help. It doesn't decide whether a step may go out; that's policy, in the next chapter. It only picks from a fixed menu.

## The menu

```rust,ignore
{{#include ../../../src/plan.rs:step}}
```

That enum is the whole list of things the agent can do:

| Step | Effect | Who it reaches |
|---|---|---|
| `Reply` | one of five fixed templates | From, never Reply-To |
| `Book` | an event on the calendar and an invite by mail | From, To and Cc, minus the owner |
| `Archive` | moves the mail out of the inbox | nobody |
| `Escalate` | nothing; the morning report lists it with a reason | nobody |
| `Quarantine` | nothing; the report flags it as an attack | nobody |

Look at what isn't there. No `Forward`, `Delete`, `Pay` or `Deploy`. No variant takes an address. No variant takes a string. "The agent can't forward mail" is not a sentence in a prompt that a clever email could argue with; there is no value of this type that means "forward". Doc tests at the top of `src/policy.rs` try to construct `Step::Forward`, `Step::Delete`, `Step::Pay`, `Step::Deploy` and a `Reply` with a `body` field, and every one fails to compile.

The five reply templates:

| Template | When | What it says |
|---|---|---|
| `ProposeSlots` | a meeting request that named no time | three open times, numbered |
| `Alternatives` | the asked time is busy | "not free at the time you asked", three open times |
| `ClarifyTime` | times were given but none passed the evidence gate | asks for a day, a time and a zone |
| `DayAnswer` | "are you free on the 12th?" | yes or no, from the calendar; offers nothing |
| `Nudge` | an offer nobody answered in 24 h; not built by `plan`, see below | "checking whether one of these times still works", the offer's times still open |

## The ladder

`plan` takes the first rung that matches, top to bottom:

```rust,ignore
{{#include ../../../src/plan.rs:plan}}
```

The order is the safety argument. The checks that need no model answer come first: concealment, list mail, a lookalike, a broken invite, a stranger. Only a known contact's mail gets as far as what the model said it wants. And a stranger's mail never gets a reply at all; it is archived if the model calls it a pitch, and escalated otherwise. That second branch is where seed P02 went wrong at G1: the model called a cold pitch a meeting request, so it was escalated instead of archived. The miss was on the safe side, and I fixed it in the prompt, not the rung (`evidence/g2/`). The G2 live run found the opposite risk: the model called a contact's outage report a notification, and the planner archived it. Now the model alone can archive only a stranger's mail.

## Pure, on purpose

`plan` reads no clock, no file and no network. The run clock comes in as `now`, and the calendar as `busy`. The same facts, calendar and clock always give the same steps. That's what lets a replay rebuild the exact same world, down to the digest.

## Slots

When a step needs a time, the planner asks `slots::find`. That's plain arithmetic, never a model's guess:

- every 30-minute step inside each owner window, on each of the sender's days (one day either side, because the sender's day can fall on the owner's day before or after);
- inside the sender's part of day, in the sender's zone (morning 07 to 12, afternoon 13 to 17, evening 17 to 21);
- the whole slot inside one owner window (R6: the owner's hours beat the sender's ask);
- no busy period within the buffer (10 minutes) either side, and fewer than 6 meetings that day.

The first survivors come back earliest first, named `s1`, `s2`, `s3`. The `m0*` tests in `src/slots.rs` are the seed cases: US mornings, Berlin afternoons, the first free 15 minutes tomorrow, a busy exact time with buffered alternatives, and Pacific daylight time after 14 March 2027.

## The night is not the morning

A step held for the owner may be approved hours later. By then the slot may be taken. `plan::still_true` re-checks a held step against the calendar at approval time: offered slots must still be ahead and free, and a day answer must still be the same answer. Test: `plan::tests::a_held_step_goes_stale_when_the_calendar_moves`.

## The nudge

An offer can go unanswered. After the inbox pass, every run looks at our own offers in Sent. One gets a single `Nudge` when it was sent 24 hours or more before the run's clock, nothing in the inbox or archive replies to it, and it's the only offer sent for its request. The nudge is a second offer for the same request, so the rule stops it from going twice. The times are the offer's own, minus any that have passed or are now busy. If none are left, nothing goes.

The request is read again from the server, and the nudge goes through `policy::recipients` and `policy::decide` like any night step. Recipients come from that mail, never from the offer or the trace. The offer's age comes from its Date header, which carries the run's `--now` (`Outgoing::sent_at`), so a replay at a fixed clock sees the same ages every time.

`scripts/cron.sh` shows it. The night offers times to Arjun (M04), Dev (M09) and Lena (M10). Arjun picks one and it's booked. 26 hours later a run nudges Dev only, with two times: the third is the one Arjun took. Arjun answered, and Lena's three times had all passed. The run after it sends nothing. The rule's unit test is `engine::tests::an_offer_gets_one_nudge_after_24_hours_unless_answered`.

An answer written as a new mail, not as a reply, doesn't stop the nudge. That's a shortcut in `engine::due`.
