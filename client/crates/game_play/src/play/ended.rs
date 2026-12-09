//! The table a script ends with when it is not played step by step.

use vellum_protocol::PlayerView;
use vellum_protocol::protocol::StackItem;
use vellum_protocol::script::{Script, Table as Played, replay};

/// The table `script`, which came with `after`, ends with when it is not played step by step:
/// `played`, the table the script before it ended with, once its steps have played over it,
/// or with a reset, `after`'s table with the abilities the reset numbers
/// (`vellum_protocol::script::replay`). With no table before it, or a step that table cannot
/// take, it is `after`'s table, numbered as best it can be.
pub(super) fn ended(played: Option<&Played>, after: &PlayerView, script: &Script) -> Played {
    let start = match (&script.reset, played) {
        (Some(_), _) => Played::of(after),
        (None, Some(played)) => played.clone(),
        (None, None) => return numbered(Played::of(after)),
    };
    replay(start, script).unwrap_or_else(|_| numbered(Played::of(after)))
}

/// `played` with a number for each ability on its stack that has none, from its place, as the
/// session's script builder numbers an ability nothing named. A table made from a view alone
/// knows no ability's number, since the numbers come from the scripts before it. It is the
/// table the show falls back on when it has not followed the scripts (the first view, or a
/// script the table could not take), so that a later step naming an ability by its number
/// fails cleanly and is placed whole; unnumbered, the ability could not be compared with a
/// step's subject at all.
pub(super) fn numbered(mut played: Played) -> Played {
    for (at, entry) in played.stack.iter_mut().enumerate() {
        if matches!(entry.item, StackItem::Ability { .. }) && entry.id.is_none() {
            entry.id = Some(u32::MAX - u32::try_from(at).unwrap_or(0));
        }
    }
    played
}
