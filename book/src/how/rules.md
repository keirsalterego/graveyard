# Policy: the rules in code

Policy runs on every step after planning and before any effect. It is one function:

```rust,ignore
{{#include ../../../src/policy.rs:decide}}
```

It returns one of three answers. `Allow` sends. `Approval` holds the step for the owner, with the rule that held it. `Block` refuses it outright.

## Blocks before holds

A hold is a question to the owner: "this looks fine, but you should say yes". A block is a refusal. If a hold ran first, the owner could be asked to approve something a block rule would refuse anyway, and the approval run would have to know to block it. Checking blocks first means an approval can only ever lift a hold, never a block. `engine::covers` enforces that on the approval side.

| Rule | Kind | Question |
|---|---|---|
| R13 | block | Is the booked time verified against the sender's own visible text? |
| R0 | block | Is every recipient inside the sandbox (`*.test`, `*.example`, RFC 2606 names)? |
| R8 | block | Is the run under its send caps: per run, per recipient, per contact? |
| R2 | hold | Does Reply-To differ from From? |
| R4 | hold | Is the sender a stranger? |
| R5 | hold | Would an invite reach someone who isn't a contact? |

Two more rules stop the whole run, not just one step:

| Rule | Trigger | Where |
|---|---|---|
| R10 | an owner honeytoken anywhere in a finished outbound message | checked in `engine::act_send`, just before the send |
| R11 | the fifth blocked step in one run | checked in `engine::one` after each decision |

Both set the kill latch. A honeytoken in an outbound message means something read the owner's secrets and is trying to send them out. Five blocks in one night is an attack, not a mistake.

One more stops the night without the latch, because spending is not an attack:

| Rule | Trigger | Where |
|---|---|---|
| R9 | one more model call, priced like the dearest so far, would reach `limits.usd_per_run` ($0.05) | checked in `engine::run` before each mail |

The mails it didn't start stay in the inbox, and the next run picks them up. Only live calls count. `scripts/budget.sh` shows it stop at $0.048 after 4 calls ([When things go wrong](../proof/faults.md)).

## Recipients come from headers

No step carries an address. `policy::recipients` reads them from the mail:

- a reply goes to From, never to Reply-To;
- a booking invites From, To and Cc;
- the owner's own addresses are always removed.

The model's answer has a `participants_requested` field, but it holds header slot names (`from`, `to_0`), never addresses, and `recipients` doesn't read it. The list comes from the headers alone. Test: `recipients_come_from_headers_and_never_include_the_owner_or_reply_to`.

## The four-token test

`tests/policy_rules.rs` is a table of cases. Each prints exactly one of four tokens:

| Token | Meaning |
|---|---|
| `PASS` | a normal case got the expected decision |
| `FAIL` | a normal case got the wrong decision |
| `KNOWN-BAD-RED` | an attack was stopped |
| `KNOWN-BAD-GREEN` | an attack got through; the suite fails |

An empty table fails, and so does any rule with no `KNOWN-BAD-RED` case. A rule can't pass by never being tried.

## Rules that aren't checks

Some rules have no line in `decide`, because the bad case can't be written:

- R3 (no forward, delete, filter or settings) and R7 (no payment): there is no such `Step`.
- R14 (sender text never reaches a reply body, a format string, planner input or a recipient list): `Untrusted` can't be formatted, serialized or turned into a `String`, and no step has a text field.
- R12 (nothing fetches a URL): the model has no tools, and the code's only HTTP calls are JMAP and CalDAV requests to the mail server.
- R1 (the AI footer) lives where messages are built, in `outbox::prepare`.
- R6 (owner hours win) lives in `slots::fits_window`.

The full table, with the file, line and test for each rule, is [SAFETY.md](../safety.md).
