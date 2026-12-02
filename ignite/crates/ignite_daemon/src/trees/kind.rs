//! The two kinds of tree: a ticket tree, leased to one ticket, and a landing tree, leased to
//! one landing at a time.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Ticket,
    Landing,
}

impl Kind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Kind::Ticket => "ticket",
            Kind::Landing => "landing",
        }
    }
}
