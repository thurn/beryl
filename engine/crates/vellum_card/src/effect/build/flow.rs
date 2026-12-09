//! Builders for the order of instructions and the choices between them: sequences,
//! "if", "may", "unless", choosing objects, and delayed abilities.

use crate::continuous::ChosenKind;
use crate::cost::Cost;
use crate::effect::{Amount, Condition, Effect, Objects, Players, Stop};
use crate::filter::Filter;
use crate::index::AbilityIx;
use crate::mana::ManaCost;
use crate::prompt::Prompt;

/// [`Effect::Sequence`]: each instruction in turn.
pub const fn sequence(effects: &'static [Effect]) -> Effect {
    Effect::Sequence(effects)
}

/// [`Effect::If`] with nothing otherwise: "if [condition], [then]".
pub const fn if_then(condition: Condition, then: &'static Effect) -> Effect {
    Effect::If {
        condition,
        then,
        otherwise: None,
    }
}

/// [`Effect::If`]: "if [condition], [then]. Otherwise, [otherwise]."
pub const fn if_else(
    condition: Condition,
    then: &'static Effect,
    otherwise: &'static Effect,
) -> Effect {
    Effect::If {
        condition,
        then,
        otherwise: Some(otherwise),
    }
}

/// [`Effect::May`]: "[player] may [effect]".
pub const fn may(player: Players, effect: &'static Effect) -> Effect {
    Effect::May { player, effect }
}

/// [`Effect::Unless`] of mana: "[effect] unless [player] pays [cost]".
pub const fn unless_pays(effect: &'static Effect, player: Players, cost: ManaCost) -> Effect {
    unless(effect, player, Cost::mana(cost))
}

/// [`Effect::Unless`]: "[effect] unless [player] [pays a cost]".
pub const fn unless(effect: &'static Effect, player: Players, cost: Cost) -> Effect {
    Effect::Unless {
        effect,
        player,
        cost,
    }
}

/// [`Effect::Repeat`] that [`Stop::PlayerChooses`]: "[body]. [Player] may repeat this
/// process any number of times."
pub const fn may_repeat(player: Players, body: &'static Effect) -> Effect {
    Effect::Repeat {
        player,
        body,
        stop: Stop::PlayerChooses,
    }
}

/// [`Effect::Repeat`] that stops [`Stop::Unless`] `condition` holds after a pass: "[body]. If
/// [condition], repeat this process."
pub const fn repeat_while(
    player: Players,
    body: &'static Effect,
    condition: &'static Condition,
) -> Effect {
    Effect::Repeat {
        player,
        body,
        stop: Stop::Unless(condition),
    }
}

/// "[Body]. If [condition], [then] and repeat this process."
pub const fn repeat_while_then(
    player: Players,
    body: &'static Effect,
    condition: &'static Condition,
    then: &'static Effect,
) -> Effect {
    Effect::Repeat {
        player,
        body,
        stop: Stop::UnlessThen { condition, then },
    }
}

/// [`Effect::ForEachPlayer`]: `effect` for each of `players`, who is [`that_player`](super::that_player) in it.
pub const fn for_each_player(players: Players, effect: &'static Effect) -> Effect {
    Effect::ForEachPlayer { players, effect }
}

/// [`Effect::ForEachObject`]: `effect` for each of `objects`, which is [`Objects::Each`] in it.
pub const fn for_each_object(objects: Objects, effect: &'static Effect) -> Effect {
    Effect::ForEachObject { objects, effect }
}

/// [`Effect::Choose`]: "[player] chooses one of [among]", for what `prompt` says.
pub const fn choose(player: Players, among: Objects, prompt: Prompt) -> Effect {
    Effect::Choose {
        player,
        among,
        prompt,
        optional: false,
        hidden: false,
    }
}

/// [`Effect::Choose`], optional: "[player] may choose one of [among]", for what `prompt`
/// says.
pub const fn may_choose(player: Players, among: Objects, prompt: Prompt) -> Effect {
    Effect::Choose {
        player,
        among,
        prompt,
        optional: true,
        hidden: false,
    }
}

/// [`Effect::Choose`], optional and hidden: "[player] may choose one of [among]", without
/// revealing which until the effect goes on (CR 101.4a), for what `prompt` says.
pub const fn may_choose_hidden(player: Players, among: Objects, prompt: Prompt) -> Effect {
    Effect::Choose {
        player,
        among,
        prompt,
        optional: true,
        hidden: true,
    }
}

/// [`Effect::ChooseCards`]: "[player] searches [among] for [count] cards", exactly that many
/// or all there are, as Doomsday searches "your library and graveyard for five cards". The
/// cards chosen are [`Objects::Those`] to the next instruction.
pub const fn choose_cards(player: Players, among: Objects, count: u8) -> Effect {
    Effect::ChooseCards {
        player,
        among,
        count: Amount::Fixed(count),
        prompt: Prompt::new(crate::Purpose::Search),
    }
}

/// [`Effect::ChooseCards`] that is no search: "[player] chooses [count] cards from among
/// [among]", exactly that many or all there are, as Sylvan Library has you "choose two cards in
/// your hand drawn this turn" and Gifts Ungiven has "an opponent [choose] two of those cards".
/// The cards chosen are [`Objects::Those`] to the next instruction.
pub const fn choose_cards_among(player: Players, among: Objects, count: u8) -> Effect {
    Effect::ChooseCards {
        player,
        among,
        count: Amount::Fixed(count),
        prompt: Prompt::new(crate::Purpose::Choose),
    }
}

/// [`Effect::ChooseValue`]: "[player] chooses [a card name]", "choose a color", remembered
/// for the rest of the resolution.
pub const fn choose_value(player: Players, kind: ChosenKind) -> Effect {
    Effect::ChooseValue {
        player,
        kind,
        among: None,
    }
}

/// [`Effect::ChooseValue`] of a card name among the names of cards `among` accepts: "choose a
/// nonland card name", as Cabal Therapy and Meddling Mage say.
pub const fn choose_name_among(player: Players, among: &'static Filter) -> Effect {
    Effect::ChooseValue {
        player,
        kind: ChosenKind::CardName,
        among: Some(among),
    }
}

/// [`Effect::ChooseAtRandom`]: one of `among` chosen at random.
pub const fn choose_at_random(among: Objects) -> Effect {
    Effect::ChooseAtRandom(among)
}
/// [`Effect::LookAt`]: "[player] looks at [cards]".
pub const fn look_at(player: Players, cards: Objects) -> Effect {
    Effect::LookAt { player, cards }
}

/// [`Effect::FlipCoin`]: "[player] flips a coin".
pub const fn flip_coin(player: Players) -> Effect {
    Effect::FlipCoin(player)
}

/// [`Effect::Delay`] carrying nothing: "[when], [effect]", the delayed triggered ability
/// that is the `ability`th of its face, counting from 0.
pub const fn delay(ability: u8) -> Effect {
    Effect::Delay {
        ability: AbilityIx::new(ability),
        carrying: None,
        object: None,
    }
}

/// [`Effect::Delay`] carrying a number: "[when], [effect]", the delayed triggered ability
/// that is the `ability`th of its face, counting from 0, which reads `carrying` as
/// [`carried`](super::carried).
pub const fn delay_carrying(ability: u8, carrying: Amount) -> Effect {
    Effect::Delay {
        ability: AbilityIx::new(ability),
        carrying: Some(carrying),
        object: None,
    }
}

/// [`Effect::Delay`] carrying one or more objects: "[when], [effect]", the delayed triggered ability
/// that is the `ability`th of its face, which reads `object` as [`carried_object`](super::carried_object).
pub const fn delay_with(ability: u8, object: Objects) -> Effect {
    Effect::Delay {
        ability: AbilityIx::new(ability),
        carrying: None,
        object: Some(object),
    }
}

/// [`Effect::GrantTrigger`]: "until [duration], whenever [event], [effect]", the delayed
/// triggered ability with a stated duration ([`crate::Trigger::until`]) that is the
/// `ability`th of its face, counting from 0.
pub const fn grant_trigger(ability: u8) -> Effect {
    Effect::GrantTrigger {
        ability: AbilityIx::new(ability),
    }
}

/// [`Effect::Reflexive`]: "when [condition], [effect]", the reflexive triggered ability that is
/// the `ability`th of its face, counting from 0, triggering if `condition` holds as this
/// instruction is reached. `Condition::Is(those(), filter)` triggers once per matching object
/// acted on by the previous instruction, as in "when a creature card is exiled this way".
pub const fn reflexive(condition: Condition, ability: u8) -> Effect {
    Effect::Reflexive {
        condition: Some(condition),
        ability: AbilityIx::new(ability),
        carrying: None,
    }
}

/// [`reflexive`] that carries a number settled as this instruction is reached, which the
/// reflexive ability reads as [`Amount::Carried`]: Seasoned Cryomancer's "when you discard one
/// or more nonland cards this way, tap up to that many target creatures" carries the count of
/// nonland cards discarded, for [`crate::TargetSpec::up_to_carried`].
pub const fn reflexive_carrying(
    condition: Condition,
    ability: u8,
    carrying: &'static Amount,
) -> Effect {
    Effect::Reflexive {
        condition: Some(condition),
        ability: AbilityIx::new(ability),
        carrying: Some(carrying),
    }
}

/// [`Effect::Reflexive`] that always triggers: "when you do", after an instruction that
/// cannot fail to happen.
pub const fn reflexive_always(ability: u8) -> Effect {
    Effect::Reflexive {
        condition: None,
        ability: AbilityIx::new(ability),
        carrying: None,
    }
}
