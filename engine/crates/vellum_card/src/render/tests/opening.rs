//! Actions from an opening hand ([`Ability::opening_hand`]), each against the Oracle text of a
//! card it is written for.

use super::{one_face, render};
use crate::CounterKind;
use crate::ManaColor;
use crate::ability::{Ability, OpeningHand};
use crate::characteristics::Types;
use crate::definition::{CardDef, Face};
use crate::effect::build::{
    add_mana_of_kind, choose, delay, exile, hand_of, put_onto_battlefield, reveal, sequence, this,
    those, you,
};
use crate::effect::{Amount, Condition, Effect, Objects, Players, PutOnto};
use crate::ids::TurnStep;
use crate::prompt::{Place, Prompt, Purpose};
use crate::trigger::Trigger;

/// "Begin the game with it on the battlefield", under its owner's control.
const fn onto_battlefield(counters: Option<(CounterKind, u8)>) -> PutOnto {
    PutOnto {
        objects: Objects::This,
        under: None,
        tapped: false,
        linked: false,
        attacking: None,
        counters,
    }
}

/// The Leylines' "If this card is in your opening hand, you may begin the game with it on the
/// battlefield."
#[test]
fn a_leyline_begins_the_game_on_the_battlefield() {
    static ONTO: PutOnto = onto_battlefield(None);
    static ACTION: Effect = put_onto_battlefield(&ONTO);
    static LEYLINE: CardDef = one_face(
        "Leyline of the Void",
        &[Face::EMPTY
            .types(Types::ENCHANTMENT)
            .abilities(&[Ability::opening_hand(&OpeningHand {
                only_if: None,
                action: &ACTION,
            })])],
    );
    assert_eq!(
        render(&LEYLINE),
        "If this card is in your opening hand, you may begin the game with it on the battlefield."
    );
}

/// Gemstone Caverns' "If this card is in your opening hand and you're not the starting player,
/// you may begin the game with this card on the battlefield with a luck counter on it. If you
/// do, exile a card from your hand."
#[test]
fn gemstone_caverns_asks_who_starts_and_enters_with_a_counter() {
    static ONTO: PutOnto = onto_battlefield(Some((CounterKind::Luck, 1)));
    static NOT_STARTING: Condition = Condition::Not(&Condition::StartingPlayer(Players::You));
    static ACTION: Effect = sequence(&[
        put_onto_battlefield(&ONTO),
        choose(
            you(),
            hand_of(&you()),
            Prompt::new(Purpose::Choose)
                .most(1)
                .places(Place::Exile, Place::None),
        ),
        exile(those()),
    ]);
    static CAVERNS: CardDef = one_face(
        "Gemstone Caverns",
        &[Face::EMPTY
            .types(Types::LAND)
            .abilities(&[Ability::opening_hand(&OpeningHand {
                only_if: Some(&NOT_STARTING),
                action: &ACTION,
            })])],
    );
    assert_eq!(
        render(&CAVERNS),
        "If this card is in your opening hand and you're not the starting player, you may begin \
         the game with this card on the battlefield with a luck counter on it. If you do, exile \
         a card from your hand."
    );
}

/// Chancellor of the Tangle's "You may reveal this card from your opening hand. If you do, at
/// the beginning of your first main phase, add {G}." Before the first turn, a player's next
/// main phase is their first.
#[test]
fn a_chancellor_reveals_itself_for_a_delayed_ability() {
    static ACTION: Effect = sequence(&[reveal(this()), delay(1)]);
    static MAIN: Trigger = Trigger::step(TurnStep::PrecombatMain, Players::You).next();
    static CHANCELLOR: CardDef = one_face(
        "Chancellor of the Tangle",
        &[Face::EMPTY.types(Types::CREATURE).abilities(&[
            Ability::opening_hand(&OpeningHand {
                only_if: None,
                action: &ACTION,
            }),
            Ability::triggered(&MAIN).effect(&add_mana_of_kind(
                you(),
                ManaColor::Green,
                Amount::Fixed(1),
            )),
        ])],
    );
    assert_eq!(
        render(&CHANCELLOR),
        "You may reveal this card from your opening hand. If you do, at the beginning of your \
         first main phase, add {G}."
    );
}

/// The Leylines' "If a card would be put into an opponent's graveyard from anywhere, exile it
/// instead."
#[test]
fn a_replacement_for_an_opponents_graveyard_says_whose_graveyard() {
    use crate::continuous::Replacement;
    use crate::filter::Filter;
    use crate::ids::Zone;
    static OPPONENTS: Filter = Filter::Owned(&Players::EachOpponent);
    static REPLACEMENT: Replacement =
        Replacement::put_into(&OPPONENTS, Zone::Graveyard, Zone::Exile);
    assert_eq!(
        super::render_ability(&Ability::replacing(&REPLACEMENT)),
        "If a card would be put into an opponent's graveyard from anywhere, exile it instead."
    );
}
