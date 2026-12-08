use std::fmt;

/// Why an operation behind one of these traits failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The hub or the git remote cannot be reached.
    Unreachable(String),
    /// A rebase conflict, a lost claim or a failed precondition.
    Conflict(String),
    /// The named thing does not exist.
    NotFound(String),
    /// The request was malformed or the configuration is wrong.
    Invalid(String),
    /// A local file or process failed.
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unreachable(m) => write!(f, "unreachable: {m}"),
            Error::Conflict(m) => write!(f, "conflict: {m}"),
            Error::NotFound(m) => write!(f, "not found: {m}"),
            Error::Invalid(m) => write!(f, "invalid: {m}"),
            Error::Io(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Io(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
