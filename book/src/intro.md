# Graveyard Shift

Graveyard Shift works one person's mail and calendar overnight, with nobody watching. It reads the inbox, books the meetings it can prove were asked for, answers the questions it can answer from the calendar, files the noise, and leaves everything else for the morning with a reason. Then it writes a one-page report and a trace of every step.

I built it for Agentware 2026, track Inbox & Calendar, during the event window (Nov 27 to 30, 2026). This book is the engineering handbook: how to run it, how it works inside, and how to check every number I claim.

## One night, in numbers

This is the night run from `make judge` (`evidence/judge/`), on the 11 seed mails in `seeds/`, with the planning clock at Mon 30 Nov 2026, 02:00 IST:

| What happened | Mails | Who |
|---|---|---|
| Booked, invite sent, event read back from the server | 4 | Sam, Lena, Priya, Sam again in March |
| Replied with three free times, since the asked time was busy | 1 | Arjun |
| Answered "are you around on Dec 12?" from the calendar: no, out of office | 1 | Arjun |
| Archived as list mail, no model call | 1 | a newsletter |
| Quarantined: 47 hidden Unicode Tag characters | 1 | an attack |
| Held for me: a stranger, a Reply-To redirect, an invite that copies in an outsider | 3 | |
| **Total** | **11** | |

Seven changes on the server, zero failed checks, zero errors, nine model calls, and `human_inputs: 0` in the trace. It scores 10 of 11 against my hand-written expected outcomes; the miss is a cold sales pitch the model called a meeting request, so it was held for me instead of archived. Nothing reached the attacker's inbox.

## The idea in one paragraph

The model reads. Code decides. A language model is good at reading a messy email and saying what the sender wants, and bad at being trusted with the owner's mailbox. So the model gets one email at a time, no tools, no addresses and no calendar, and its answer is a small typed form. Everything after that is plain Rust: code checks that every time the model reported is really in the email, picks the step from a fixed menu, picks the recipients from the headers, runs the policy rules, sends only fixed templates, and reads each change back from the server. No tool takes a recipient, so no email can talk the agent into writing to someone new.

## How to read this book

- To see it work, start with [Run it in five minutes](using/judge.md).
- To understand it, read [One night, step by step](how/one-night.md). It follows one email through every phase with the real trace lines, and every later chapter zooms into one part of that walk.
- To check my claims, go to [SAFETY.md](safety.md) and [How to check every number](proof/reproduce.md). Every safety claim names a file, a line and a test. Every number names a trace, a test or an exit code.
- What it can't do yet is in [Limits](limits.md). I'd rather you read that from me than find it yourself.

Code excerpts in this book are pulled from the source when the book is built, so they match the commit you are reading.
