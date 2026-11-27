//! Adapters to the outside world. Everything else talks to these, never to a socket or a process.
//!
//! Three ports, three trust levels:
//!
//! - [`mail`]: JMAP (RFC 8620, RFC 8621) against Stalwart. Reads the inbox, moves mail, sends
//!   through `EmailSubmission`. It runs with the agent's app password, whose grant has no
//!   destroy and no mailbox create.
//! - [`cal`]: CalDAV (RFC 4791) against the same server. Reads busy time and stores events
//!   with `If-None-Match: *`, so an existing event is never replaced.
//! - [`model`]: `claude -p` with every tool off, or a recorded answer. The only port that
//!   sees mail text, and the only one that can't touch the server.
//!
//! Keeping the network and the child process behind these three types means the rest of the
//! crate is plain functions over data, and the tests can run without a server.

pub mod cal;
pub mod mail;
pub mod model;
