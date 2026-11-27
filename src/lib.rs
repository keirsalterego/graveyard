//! Graveyard Shift: works the owner's mail and calendar overnight. Safety rules live in code.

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
