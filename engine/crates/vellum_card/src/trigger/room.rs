//! The rooms of a dungeon card, each a triggered ability of the dungeon's face.

use super::{Subject, Trigger, TriggerEvent};
use crate::Ability;

/// A room of a dungeon card ([CR 309.4]): "Each dungeon card has a series of rooms connected
/// to one another with arrows." Its name is flavor ([CR 309.4b]): "These names are considered
/// flavor text and do not affect game play." It names the rooms its arrows point to, as its
/// card prints them after "Leads to:"; the bottommost room leads nowhere.
///
/// A dungeon's face lists one [`Ability::room`] for each room, in printed order, the topmost
/// first:
///
/// ```
/// use vellum_card::prelude::*;
///
/// // "Forge — Put two +1/+1 counters on target creature. (Leads to: Trap!, Arena)"
/// const FORGE: Ability = Ability::room(&Trigger::room(&Room::new("Forge", &["Trap!", "Arena"])));
/// ```
///
/// [CR 309.4]: https://yawgatog.com/resources/magic-rules/#R3094
/// [CR 309.4b]: https://yawgatog.com/resources/magic-rules/#R3094b
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// The room's name, as its card prints it.
    pub name: &'static str,
    /// The names of the rooms its arrows point to, as its card prints them, each a room of
    /// the same face.
    pub leads_to: &'static [&'static str],
}

impl Room {
    /// The room `name`, whose arrows point to the rooms named `leads_to`.
    pub const fn new(name: &'static str, leads_to: &'static [&'static str]) -> Room {
        Room { name, leads_to }
    }

    /// Whether this is the bottommost room, whose arrows point nowhere (see CR 309.5b).
    pub const fn is_bottommost(&self) -> bool {
        self.leads_to.is_empty()
    }
}

impl Trigger {
    /// "When you move your venture marker into this room", the trigger of the ability of
    /// `room` ([`Ability::room`]).
    pub const fn room(room: &'static Room) -> Trigger {
        Trigger::of(TriggerEvent::Room(room), Subject::This)
    }
}

impl Ability {
    /// A room of a dungeon, with its ability ([CR 309.4c]): "Each room has a triggered
    /// ability called a room ability whose effect is printed on the card. They all have the
    /// same trigger condition not printed on the card. The full text of each room ability is
    /// “When you move your venture marker into this room, [effect.]”" Its trigger is
    /// [`Trigger::room`]'s; put its instructions in [`Ability::effect`]. The room is held by
    /// its trigger, which an ability holds by reference, so the ability stays 128 bytes.
    ///
    /// # Panics
    ///
    /// If `trigger` is no room's.
    ///
    /// [CR 309.4c]: https://yawgatog.com/resources/magic-rules/#R3094c
    pub const fn room(trigger: &'static Trigger) -> Ability {
        assert!(
            matches!(trigger.event, TriggerEvent::Room(_)),
            "a room's trigger is `Trigger::room`"
        );
        Ability::triggered(trigger)
    }

    /// The room this is the ability of, if it is a room ability.
    #[inline]
    pub const fn room_of(&self) -> Option<&'static Room> {
        match self.trigger() {
            Some(Trigger {
                event: TriggerEvent::Room(room),
                ..
            }) => Some(*room),
            _ => None,
        }
    }
}
