//! The phrases for holding and taking a player designation (the monarch, the initiative and the
//! city's blessing), for a permanent's designation (monstrous, renowned), and for the game's day
//! and night.

use super::{Ctx, be};
use crate::PlayerDesignation;
use crate::effect::Objects;

impl Ctx {
    /// "This creature is monstrous", "it's renowned", or with `is` false, "isn't monstrous":
    /// `objects` having a permanent's designation, `word`.
    pub(super) fn designated(&mut self, objects: Objects, word: &str, is: bool) -> String {
        let what = self.objects(objects);
        format!("{} {word}", be(&what, self.is_plural(objects), is))
    }

    /// "This creature is paired with another creature", or "isn't" (soulbond, see CR 702.95d).
    pub(super) fn paired(&mut self, objects: Objects, is: bool) -> String {
        self.designated(objects, "paired with another creature", is)
    }

    /// "You controlled it", or with `did` false, "you didn't control it": `players` having
    /// controlled `objects` as they last were on the battlefield.
    pub(super) fn was_controlled(
        &mut self,
        objects: Objects,
        players: &crate::Players,
        did: bool,
    ) -> String {
        let who = self.player(*players);
        let what = self.objects(objects);
        if did {
            format!("{who} controlled {what}")
        } else {
            format!("{who} didn't control {what}")
        }
    }
}

/// "You're the monarch", "you aren't the monarch", "an opponent has the initiative": `who`
/// holding a designation or not, said of "you" when `you`.
pub(super) fn holding(who: &str, designation: PlayerDesignation, you: bool, holds: bool) -> String {
    match (designation, you, holds) {
        (PlayerDesignation::CitysBlessing, true, true) => "you have the city's blessing".to_owned(),
        (PlayerDesignation::CitysBlessing, true, false) => {
            "you don't have the city's blessing".to_owned()
        }
        (PlayerDesignation::CitysBlessing, false, true) => {
            format!("{who} has the city's blessing")
        }
        (PlayerDesignation::CitysBlessing, false, false) => {
            format!("{who} doesn't have the city's blessing")
        }
        (PlayerDesignation::Monarch, true, true) => "you're the monarch".to_owned(),
        (PlayerDesignation::Monarch, true, false) => "you aren't the monarch".to_owned(),
        (PlayerDesignation::Monarch, false, true) => format!("{who} is the monarch"),
        (PlayerDesignation::Monarch, false, false) => format!("{who} isn't the monarch"),
        (PlayerDesignation::Initiative, true, true) => "you have the initiative".to_owned(),
        (PlayerDesignation::Initiative, true, false) => "you don't have the initiative".to_owned(),
        (PlayerDesignation::Initiative, false, true) => format!("{who} has the initiative"),
        (PlayerDesignation::Initiative, false, false) => {
            format!("{who} doesn't have the initiative")
        }
    }
}

/// The verb and the words of taking a designation: "become the monarch", "take the
/// initiative".
pub(in crate::render) fn taking(
    designation: PlayerDesignation,
) -> ((&'static str, &'static str), &'static str) {
    match designation {
        PlayerDesignation::Monarch => (("become", "becomes"), "the monarch"),
        PlayerDesignation::Initiative => (("take", "takes"), "the initiative"),
        PlayerDesignation::CitysBlessing => (("get", "gets"), "the city's blessing"),
    }
}

/// "day", "night" or "neither day nor night", as "it's" or "it becomes" goes on.
pub(in crate::render) fn time_of_day(time: crate::TimeOfDay) -> &'static str {
    match time {
        crate::TimeOfDay::Day => "day",
        crate::TimeOfDay::Night => "night",
        crate::TimeOfDay::Neither => "neither day nor night",
    }
}
