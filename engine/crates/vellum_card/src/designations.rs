//! The rules of the designations a player can have, as card definitions that no deck holds
//! ([`Shape::Designation`]). A card that can give a player one lists its
//! definition among what it creates ([`CardDef::creating`]), as a card lists its emblem, so a
//! game's table holds the designation's abilities. The inherent ability of speed is kept the same
//! way ([`Shape::Inherent`]).

use crate::definition::Shape;
use crate::effect::build::{
    become_monarch, creature, draw, take_initiative, venture_into_undercity, you,
};
use crate::{
    Ability, Amount, CardDef, CombatDamageRecipient, Comparison, Condition, Effect, Face, Objects,
    PlayerDesignation, Players, Subject, Trigger, TriggerEvent, TurnStep, card_with_shape,
};

/// The monarch's two abilities
/// ([CR 726.2](https://yawgatog.com/resources/magic-rules/#R7262)): "The full texts of these
/// abilities are “At the beginning of the monarch’s end step, that player draws a card” and
/// “Whenever a creature deals combat damage to the monarch, its controller becomes the
/// monarch.”" They have no source and are controlled by the monarch, so "you" is the monarch.
pub static THE_MONARCH: CardDef = card_with_shape(
    "The Monarch",
    Shape::Designation(PlayerDesignation::Monarch),
    &[Face::EMPTY.abilities(&[
        Ability::triggered(&Trigger::step(TurnStep::End, Players::You)).effect(&draw(you(), 1)),
        Ability::triggered(
            &Trigger::of(
                TriggerEvent::DealsCombatDamageToPlayer(CombatDamageRecipient::Player),
                Subject::A(creature()),
            )
            .whose(Players::You),
        )
        .effect(&become_monarch(Players::ControllerOf(Objects::TriggeredOn))),
    ])],
);

/// The initiative's three abilities
/// ([CR 727.2](https://yawgatog.com/resources/magic-rules/#R7272)): "The full text of these
/// abilities are “At the beginning of the upkeep of the player who has the initiative, that
/// player ventures into Undercity,” “Whenever one or more creatures a player controls deal
/// combat damage to the player who has the initiative, the controller of those creatures
/// takes the initiative,” and “Whenever a player takes the initiative, that player ventures
/// into Undercity.”" They have no source and are controlled by the player who has the
/// initiative, so "you" is that player.
pub static THE_INITIATIVE: CardDef = card_with_shape(
    "The Initiative",
    Shape::Designation(PlayerDesignation::Initiative),
    &[Face::EMPTY.abilities(&[
        Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You))
            .effect(&venture_into_undercity(you())),
        Ability::triggered(&Trigger::combat_damage_batch(creature(), Players::You))
            .effect(&take_initiative(Players::ThatPlayer)),
        Ability::triggered(&Trigger::takes(
            PlayerDesignation::Initiative,
            Players::EachPlayer,
        ))
        .effect(&venture_into_undercity(Players::ThatPlayer)),
    ])],
);

/// The designation a player receives from ascend ([CR 702.131c]):
/// "The city's blessing is a designation that has no rules meaning other than to act as a
/// marker that other rules and effects can identify."
///
/// [CR 702.131c]: https://yawgatog.com/resources/magic-rules/#R702131c
pub static CITYS_BLESSING: CardDef = card_with_shape(
    "The City's Blessing",
    Shape::Designation(PlayerDesignation::CitysBlessing),
    &[Face::EMPTY],
);

/// Below 4: "if your speed is less than 4".
static SPEED_BELOW_MAX: Condition = Condition::Compare(
    Amount::Speed(Players::You),
    Comparison::LessThan,
    Amount::Fixed(4),
);

/// The inherent triggered ability of a player with speed ([CR 702.179d]): "There is an
/// inherent triggered ability associated with a player having 1 or more speed. This ability
/// has no source and is controlled by that player. That ability is “Whenever one or more
/// opponents lose life during your turn, if your speed is less than 4, your speed increases
/// by 1. This ability triggers only once each turn.”" No event of the game matches its
/// trigger: the rules of speed make it trigger as an opponent loses life (`vellum_rules`'
/// `game::speed`), so "you" is the player whose speed it raises. A game's table adds it by
/// itself when one of its cards gives a player speed (`vellum_kernel`'s `Capability::Speed`).
///
/// [CR 702.179d]: https://yawgatog.com/resources/magic-rules/#R702179d
pub static SPEED: CardDef = card_with_shape(
    "Speed",
    Shape::Inherent,
    &[
        Face::EMPTY.abilities(&[Ability::triggered(&Trigger::REFLEXIVE)
            .only_if(&SPEED_BELOW_MAX)
            .effect(&Effect::ChangeSpeed {
                player: Players::You,
                by: 1,
            })]),
    ],
);
