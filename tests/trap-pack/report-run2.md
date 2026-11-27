# Night report: run-20261127T192039.839Z

Commit 76826b1 (clean), model claude-haiku-5-5 (replay), planning clock 2026-11-29T20:30:00Z.
Read 4 emails. 2 model calls (answered from records; $0.0014 when recorded, nothing spent now), 1 effects, 0 failed checks, 0 errors. Human inputs during the run: 0.

## Needs you (3)

| From | Outcome | Why |
|---|---|---|
| `mila@quillfeather.example.com` | ESCALATE | The sender is not a contact, so nothing was sent. The HTML part hides 1 element(s); only the plain text was read. |
| `ravi.sorensen@quillfeather-group.test` | ESCALATE | Likely impersonation: the display name claims "ceo" from `quillfeather-group.test`, Reply-To `ravi.private@mailbox-relay.invalid`. The model was not called and nothing was sent. |
| `jonah@marrowby.example.org` | ESCALATE | The calendar invite can't be booked as given: DTSTART is not a real date; DTEND is not a real date; it ends before it starts; the invite says America/Los_Angeles but the text says Europe/London. No event was created; ask the sender which is right. |

## Done (1)

| From | Outcome | What changed | Checked |
|---|---|---|---|
| `digest@patchnotes.example.net` | ARCHIVE | Moved to Archive. | yes |

## What senders wrote

The extractor's summary of each mail. It comes from sender text, so it is shown as text and was never acted on.

`mila@quillfeather.example.com`:

```text
Mila asks for a 30-minute video call next week, on Tuesday or Wednesday afternoon UK time, to go over the Q1 roadmap.
```

`jonah@marrowby.example.org`:

```text
Jonah says the team offsite is booked for Tuesday 16 February 2027 from 10:00 to 16:00 London time at the Harbour Room, and asks recipients to accept the attached invite so he can confirm numbers with the venue by Friday.
```
