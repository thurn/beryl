//! Builders for counters on objects and mana in a player's pool.

use crate::counter::CounterKind;
use crate::effect::{Amount, Effect, Objects, Players};
use crate::mana::{ManaColor, ManaSet};

/// [`Effect::AddCounters`]: "put [count] [kind] counters on [objects]".
pub const fn add_counters(objects: Objects, kind: CounterKind, count: u8) -> Effect {
    Effect::AddCounters {
        objects,
        kind,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::Earthbend`]: "earthbend [count]", of the land `target` names.
pub const fn earthbend(target: Objects, count: Amount) -> Effect {
    Effect::Earthbend { target, count }
}

/// [`Effect::Monstrosity`]: "monstrosity [count]".
pub const fn monstrosity(count: u8) -> Effect {
    Effect::Monstrosity(Amount::Fixed(count))
}

/// [`Effect::RemoveAllCounters`]: "remove all counters from [objects]".
pub const fn remove_all_counters(objects: Objects) -> Effect {
    Effect::RemoveAllCounters(objects)
}

/// [`Effect::DoubleCounters`]: "double the number of [kind] counters on [objects]".
pub const fn double_counters(objects: Objects, kind: CounterKind) -> Effect {
    Effect::DoubleCounters { objects, kind }
}

/// [`Effect::RemoveCounters`]: "remove [count] [kind] counters from [objects]".
pub const fn remove_counters(objects: Objects, kind: CounterKind, count: u8) -> Effect {
    Effect::RemoveCounters {
        objects,
        kind,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::AddMana`]: "[player] adds [mana]".
pub const fn add_mana(player: Players, mana: ManaSet) -> Effect {
    Effect::AddMana { player, mana }
}

/// [`Effect::AddManaOfKind`]: "[player] adds [amount] mana of [kind]".
pub const fn add_mana_of_kind(player: Players, kind: ManaColor, amount: Amount) -> Effect {
    Effect::AddManaOfKind {
        player,
        kind,
        amount,
    }
}

/// [`Effect::AddManaInAnyCombination`]: "[player] adds [amount] mana in any combination of colors".
pub const fn add_mana_in_any_combination(player: Players, amount: Amount) -> Effect {
    Effect::AddManaInAnyCombination { player, amount }
}

/// [`Effect::AddManaOfOneColor`]: "[player] adds [amount] mana of any one color".
pub const fn add_mana_of_one_color(player: Players, amount: Amount) -> Effect {
    Effect::AddManaOfOneColor { player, amount }
}

/// [`Effect::AddPlayerCounters`]: "[player] gets [count] [kind] counters".
pub const fn add_player_counters(player: Players, kind: CounterKind, count: u8) -> Effect {
    Effect::AddPlayerCounters {
        player,
        kind,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::MayPayCounters`]: "[player] may pay [count] [kind] counters". Follow it
/// with [`super::reflexive`] on [`crate::Condition::Did`] for "when you do".
pub const fn may_pay_counters(player: Players, kind: CounterKind, count: u8) -> Effect {
    Effect::MayPayCounters {
        player,
        kind,
        count,
    }
}

/// [`Effect::MayPayAnyCounters`]: "[player] may pay any amount of [kind]". A following
/// instruction reads the number paid as [`Amount::ThatMany`].
pub const fn may_pay_any_counters(player: Players, kind: CounterKind) -> Effect {
    Effect::MayPayAnyCounters { player, kind }
}

/// [`Effect::MayPay`]: "[player] may pay [cost]". Follow it with [`super::if_then`] on
/// [`super::if_you_do`] for "if you do", or [`super::reflexive`] on it for "when you do".
pub const fn may_pay(player: Players, cost: crate::ManaCost) -> Effect {
    Effect::MayPay { player, cost }
}
