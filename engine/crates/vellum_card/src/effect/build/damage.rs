//! Builders for dealing and preventing damage, and for gaining and losing life.

use crate::effect::{Amount, Effect, Objects, Players, PreventSide, Prevention, Recipients};
use crate::filter::Filter;
use crate::index::SpecIx;

/// [`Effect::DealDamage`] to players: "this deals [amount] damage to [player]".
pub const fn deal_damage_to(player: Players, amount: u8) -> Effect {
    Effect::DealDamage {
        to: Recipients::Players(player),
        amount: Amount::Fixed(amount),
    }
}

/// Deals two damage divided among one or two targets chosen for the first target spec.
pub const fn deal_two_divided() -> Effect {
    deal_divided(2)
}

/// Deals `total` damage divided among zero or one to `total` targets of the first target spec.
pub const fn deal_divided(total: u8) -> Effect {
    Effect::DealDamage {
        to: Recipients::Divided {
            spec: SpecIx::new(0),
            total,
        },
        amount: Amount::Fixed(total),
    }
}

/// [`Effect::DealDamage`] to the first target, a player or a permanent: "this deals [amount]
/// damage to any target", with [`crate::TargetSpec::any_target`].
pub const fn deal_damage_to_any_target(amount: u8) -> Effect {
    Effect::DealDamage {
        to: Recipients::target(SpecIx::new(0)),
        amount: Amount::Fixed(amount),
    }
}

/// [`Effect::PreventDamage`] of the next `n` damage to the first target, a player or a
/// permanent: "prevent the next [n] damage that would be dealt to any target this turn", with
/// [`crate::TargetSpec::any_target`].
pub const fn prevent_next_damage_to_any_target(n: u8) -> Effect {
    Effect::PreventDamage {
        to: Recipients::target(SpecIx::new(0)),
        prevention: Prevention::Next(n),
        from: None,
        side: PreventSide::To,
        combat_only: false,
    }
}

/// [`Effect::PreventDamage`] of the next damage a source of the controller's choice that
/// `filter` accepts would deal to `players`: "the next time a red source of your choice would
/// deal damage to you this turn, prevent that damage".
pub const fn prevent_next_damage_from_chosen_source(
    players: Players,
    filter: &'static Filter,
) -> Effect {
    Effect::PreventDamage {
        to: Recipients::Players(players),
        prevention: Prevention::NextTime,
        from: Some(filter),
        side: PreventSide::To,
        combat_only: false,
    }
}

/// Prevents all combat damage that would be dealt to, by, or to and by the named permanents
/// this turn.
pub const fn prevent_all_combat_damage(permanents: Objects, side: PreventSide) -> Effect {
    Effect::PreventDamage {
        to: Recipients::Permanents(permanents),
        prevention: Prevention::All,
        from: None,
        side,
        combat_only: true,
    }
}

/// [`Effect::GainLife`]: "[player] gains [amount] life".
pub const fn gain_life(player: Players, amount: u8) -> Effect {
    Effect::GainLife {
        player,
        amount: Amount::Fixed(amount),
    }
}

/// [`Effect::LoseLife`]: "[player] loses [amount] life".
pub const fn lose_life(player: Players, amount: u8) -> Effect {
    Effect::LoseLife {
        player,
        amount: Amount::Fixed(amount),
    }
}

/// [`Effect::Fight`]: "[first] fights [second]"
/// ([CR 701.14a](https://yawgatog.com/resources/magic-rules/#R70114a)): "Each of those creatures
/// deals damage equal to its power to the other creature."
pub const fn fight(first: Objects, second: Objects) -> Effect {
    Effect::Fight(first, second)
}
