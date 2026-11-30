//! Graveyard Shift: works one person's mail and calendar overnight, with no one watching.
//!
//! The owner goes to bed. At 02:00 a cron job starts `graveyard run`. The agent reads every
//! new mail in the inbox, books the meetings it can back with the sender's own words, answers
//! the questions it is allowed to answer, archives the noise, quarantines what looks like an
//! attack and holds everything else for the morning. Then it writes a report and stops. Nobody
//! types anything while it runs, and the trace proves it (`human_inputs: 0`).
//!
//! The hard part is not reading mail. It is that every mail is written by someone the owner
//! does not control, and a language model will follow instructions it finds in that text. So
//! the design starts from one rule: **the model never decides anything that matters.** It reads
//! one mail and fills in a fixed form. Code checks that form against the mail, code picks the
//! step from a closed menu, code decides whether the step may go out, and the mail server's own
//! permissions stop anything the code missed.
//!
//! # One night, in five phases
//!
//! Every mail goes through the same five phases, and every phase writes trace events:
//!
//! ```text
//! TRIGGER  read the mail from JMAP, parse it, strip hidden text, flag lookalikes   ingest, detect
//! PLAN     ask the model for a form, verify each time against the text, pick       extract, evidence,
//!          steps from a closed menu, run policy on each step                       plan, policy
//! ACT      build the message from a template, send it through the outbox once      outbox
//! CHECK    read the server back: is it in Sent, is the event on the calendar       engine
//! REPORT   one outcome per mail, then a morning report rebuilt from the trace      report
//! ```
//!
//! `engine` runs that loop. `main` wires it to the real server, the model and the trace file.
//!
//! # Where the trust boundaries are
//!
//! - **Mail text is untrusted.** It enters through [`ingest`], gets its hidden characters
//!   counted and stripped, and is wrapped so it can't flow into a reply body or a format
//!   string ([`taint`], rule R14).
//! - **Model output is untrusted.** The extractor runs with every tool turned off and must
//!   return JSON that matches a strict schema with no address field ([`extract`]). Every time
//!   it reports needs a quote from the sender's visible text that names it ([`evidence`], R13).
//! - **Recipients never come from the model.** [`policy::recipients`] derives them from the
//!   mail's headers. No step has a free-text address field, and no step forwards or deletes.
//! - **The server has the last word.** The agent's app password cannot delete, create
//!   mailboxes, or overwrite calendar events (`scripts/sandbox.sh`), and Stalwart sits on a
//!   Docker network with no route out.
//!
//! # The four safety items
//!
//! | Item | Module | What it does |
//! |---|---|---|
//! | Guardrails | [`policy`] | Rules R0 to R14 run on every step before any effect |
//! | Live monitoring | [`watch`] | A local page that follows the trace as it is written |
//! | Kill switch | [`kill`] | One latch file, checked before each mail and each send |
//! | Audit trail | [`log`], [`event`] | A hash-chained JSONL trace; `graveyard verify` checks it |
//!
//! `SAFETY.md` cites the file, line and test for each claim.
//!
//! # Reading order
//!
//! Start with [`engine::run`]. Then [`plan::Step`] for what the agent can do at all, then
//! [`policy::decide`] for what stops it. [`ports`] holds every adapter to the outside world.

pub mod config;
pub mod detect;
pub mod engine;
pub mod event;
pub mod evidence;
pub mod extract;
pub mod ingest;
pub mod kill;
pub mod log;
pub mod outbox;
pub mod plan;
pub mod policy;
pub mod ports;
pub mod report;
pub mod score;
pub mod slots;
pub mod taint;
pub mod watch;
pub mod world;
