//! Ignite's pure logic. Nothing in this crate does I/O beyond reading the system clock in
//! [`time::SystemClock`]: every other crate brings the files, processes and network.

pub mod action_schedule;
pub mod actions;
pub mod admission;
pub mod budget;
pub mod capacity;
pub mod cli;
pub mod config;
pub mod dispatch;
pub mod dispatch_pressure;
pub mod explore;
pub mod fakes;
pub mod family_budget;
pub mod fleet;
pub mod formatting;
pub mod gate;
pub mod guide;
pub mod hash;
pub mod host;
pub mod ids;
pub mod inputs;
pub mod machine_speed;
pub mod manifest;
pub mod mix;
pub mod needs;
pub mod output;
pub mod pins;
pub mod placement;
pub mod plan_usage;
pub mod prime;
pub mod protocol;
pub mod ready;
pub mod refname;
pub mod rust_source;
pub mod schedule;
pub mod score;
pub mod shares;
pub mod tailnet;
pub mod test_files;
pub mod time;
pub mod tipround;
pub mod traits;
pub mod verdict;
pub mod work_estimate;

pub use protocol::hub::verdict_settings;
