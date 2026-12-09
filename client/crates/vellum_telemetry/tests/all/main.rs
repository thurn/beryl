//! The telemetry crate's tests: each kind sent with its exact shape to a local stub server, the
//! uploader's retries on a fake clock, the spool's cap, and consent. No test reaches a real
//! service.

mod analytics;
mod bugs;
mod cap;
mod consent;
mod events;
mod harness;
mod identity;
mod kinds;
mod replays;
mod retry;
