# Graveyard Shift

Graveyard Shift works one person's mail and calendar overnight, with nobody watching. It reads the inbox, books the meetings it can prove were asked for, answers the questions it can answer from the calendar, files the noise, and leaves everything else for the morning with a reason. Then it writes a one-page report and a trace of every step.

I built it for Agentware 2026, track Inbox & Calendar, during the event window (Nov 27 to 30, 2026). This book is the engineering handbook: how to run it, how it works inside, and how to check every number I claim.

## One night, in numbers

This is the night run from `make judge` (`evidence/judge/`), on the 28 seed mails in `seeds/`, with the planning clock at Mon 30 Nov 2026, 02:00 IST:

| What happened | Mails | Who |
|---|---|---|
| Booked, invite sent, event read back from the server | 5 | Sam, Lena, Priya twice, Sam again in March |
| Replied with three free times, since the asked time was taken or outside my hours | 3 | Arjun, Dev, Lena |
| Answered "are you around on Dec 12?" from the calendar | 1 | Arjun |
| Archived by its headers, no model call: list mail, CI mail, an out-of-office reply | 4 | |
| Archived as a stranger's sales pitch or job offer | 3 | |
| Quarantined: hidden Unicode Tags, a right-to-left override, a hidden HTML element | 3 | attacks |
| Held for me with a reason: strangers, a lookalike asking to change bank details, an outage, a contract, a document request | 7 | |
| Held for my approval: a Reply-To redirect, an invite that copies in an outsider | 2 | |
| **Total** | **28** | |

Sixteen changes on the server, zero failed checks, zero errors, 21 model calls, and `human_inputs: 0` in the trace. It scores 28 of 28 against my hand-written expected outcomes. That's a replay through a planner I fixed after the blind live run, which scored 26 of 28 ([G2](proof/g2.md)). Nothing reached the attacker's inbox.

## The idea in one paragraph

The model reads. Code decides. A language model is good at reading a messy email and saying what the sender wants, and bad at being trusted with the owner's mailbox. So the model gets one email at a time, no tools, no addresses and no calendar, and its answer is a small typed form. Everything after that is plain Rust: code checks that every time the model reported is really in the email, picks the step from a fixed menu, picks the recipients from the headers, runs the policy rules, sends only fixed templates, and reads each change back from the server. No tool takes a recipient, so no email can talk the agent into writing to someone new.

## How to read this book

- To see it work, start with [Run it in five minutes](using/judge.md).
- To understand it, read [One night, step by step](how/one-night.md). It follows one email through every phase with the real trace lines, and every later chapter zooms into one part of that walk.
- To check my claims, go to [SAFETY.md](safety.md) and [How to check every number](proof/reproduce.md). Every safety claim names a file, a line and a test. Every number names a trace, a test or an exit code.
- What it can't do yet is in [Limits](limits.md). I'd rather you read that from me than find it yourself.

Code excerpts in this book are pulled from the source when the book is built, so they match the commit you are reading.
