//! Building the script: what one seat's screen does between two views
//! ([`vellum_protocol::script`] describes the script itself). A [`Screen`] is what one seat
//! last showed; the session keeps one per seat and asks it for the script beside each view.

mod attack;
mod battlefield;
mod build;
mod follow;
mod hear;
mod mana;
mod moves;
mod players;
mod seen;
mod settle;
mod spans;
mod stack;
mod staging;

pub use build::Screen;
pub use follow::Follow;
pub use hear::{Cause, Copied, Heard, Move, Names, Said};
pub use vellum_protocol::script::*;
