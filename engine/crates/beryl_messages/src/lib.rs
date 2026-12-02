//! Which message to show a player, without its wording. The engine session, the manual table
//! and the protocol say what to show with a `Msg`; only the client's formatter turns one into
//! text, from the Fluent files in `data/words/`.
//!
//! The build script generates `MessageId` (one value per message and per attribute of a
//! message), `ArgName` (one value per variable) and one constructor per id on `Msg` from the
//! English files, so a misspelt id or argument fails to compile. A constructor takes exactly the
//! variables its message uses, except those declared with `# client: ...` above the message,
//! which the client adds when it formats. A variable that selects a plural is an `i64`; any
//! other takes an `Arg`.

#[cfg(feature = "serde")]
mod json;

include!(concat!(env!("OUT_DIR"), "/messages.rs"));

/// A message to show, or text that is already final.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Msg {
    /// A message with its arguments.
    Id(MessageId, Vec<(ArgName, Arg)>),
    /// Text that is already final: data, or a view recorded before ids existed.
    Literal(String),
}

/// The value of one variable in a message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Arg {
    Number(i64),
    /// Text that is data, such as a card's or a player's name.
    Text(String),
    /// Another message, formatted where the variable appears.
    Msg(Box<Msg>),
}

impl From<i64> for Arg {
    fn from(number: i64) -> Self {
        Arg::Number(number)
    }
}

impl From<&str> for Arg {
    fn from(text: &str) -> Self {
        Arg::Text(text.to_owned())
    }
}

impl From<String> for Arg {
    fn from(text: String) -> Self {
        Arg::Text(text)
    }
}

impl From<Msg> for Arg {
    fn from(msg: Msg) -> Self {
        Arg::Msg(Box::new(msg))
    }
}
