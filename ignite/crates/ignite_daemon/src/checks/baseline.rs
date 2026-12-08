use std::fmt;

use ignite_core::ids::TicketId;
use ignite_core::traits::Error;

/// A reported staging failure that the gate still has to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnfiledRegression {
    Filing(Error),
    Verification(TicketId),
    Passed,
}

impl fmt::Display for UnfiledRegression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Filing(error) => write!(f, "the hub could not file its regression ({error})"),
            Self::Verification(ticket) => write!(f, "fleet verification is tracked in {ticket}"),
            Self::Passed => f.write_str("the fleet passed this check on staging"),
        }
    }
}
