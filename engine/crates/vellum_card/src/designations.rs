//! The rules of the designations a player can have, as card definitions that no deck holds
//! ([`Shape::Designation`]). A card that can give a player one lists its
//! definition among what it creates ([`CardDef::creating`]), as a card lists its emblem, so a
//! game's table holds the designation's abilities. The inherent ability of speed is kept the same
//! way ([`Shape::Inherent`]).

use crate::definition::Shape;
use crate::effect::build::{
    become_monarch, carried_object, creature, delay_with, discard, draw, lose_life, permanents,
    sacrifice, sequence, take_initiative, venture_into_undercity, you,
};
use crate::{
    Ability, Amount, CardDef, CombatDamageRecipient, Comparison, Condition, Effect, Face, Filter,
    Governed, LayerSpec, Modification, Objects, PlayerDesignation, Players, RuleChange, Subject,
    Supertypes, Trigger, TriggerEvent, TurnStep, Types, When, card, card_with_shape,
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
/// The emblem's name (see CR 701.54c).
const RING_NAME: &str = "The Ring";

/// "Your Ring-bearer": the creature its holder chose as the Ring last tempted them (see
/// CR 701.54e).
const RING_BEARER: Filter = Filter::RingBearer(&Players::You);

/// "Your Ring-bearer is legendary".
const LEGENDARY: Ability = Ability::static_ability(&LayerSpec {
    affected: permanents(RING_BEARER),
    condition: None,
    modifications: &[Modification::AddSupertypes(Supertypes::LEGENDARY)],
});

/// "... and can't be blocked by creatures with greater power."
const EVASIVE: Ability = Ability::rule_change(&RuleChange {
    players: Players::You,
    what: Governed::NotBlockedByGreaterPower(permanents(RING_BEARER)),
    when: When::AsUsual,
});

/// "Whenever your Ring-bearer attacks, draw a card, then discard a card."
const LOOTS: Ability =
    Ability::triggered(&Trigger::of(TriggerEvent::Attacks, Subject::A(RING_BEARER)))
        .effect(&sequence(&[draw(you(), 1), discard(you(), 1)]));

/// "Whenever your Ring-bearer becomes blocked by a creature, that creature's controller
/// sacrifices it at end of combat." Its delayed ability is [`SACRIFICES`], the fifth of the
/// emblem's abilities.
const BLOCKED: Ability = Ability::triggered(&Trigger::of(
    TriggerEvent::BecomesBlocked {
        by: Some(&Filter::Types(Types::CREATURE)),
    },
    Subject::A(RING_BEARER),
))
.effect(&delay_with(4, Objects::TriggeredOn));

/// [`BLOCKED`]'s delayed ability: "... sacrifices it at end of combat."
const SACRIFICES: Ability =
    Ability::triggered(&Trigger::step(TurnStep::EndOfCombat, Players::EachPlayer).next())
        .effect(&sacrifice(carried_object()));

/// "Whenever your Ring-bearer deals combat damage to a player, each opponent loses 3 life."
const DRAINS: Ability = Ability::triggered(&Trigger::of(
    TriggerEvent::DealsCombatDamageToPlayer(CombatDamageRecipient::Player),
    Subject::A(RING_BEARER),
))
.effect(&lose_life(Players::EachOpponent, 3));

/// The emblem named The Ring, one definition for each number of times the Ring has tempted
/// its holder, up to four ([CR 701.54c]): "As long as the Ring has tempted that player two or
/// more times, it has “Whenever your Ring-bearer attacks, draw a card, then discard a card.”"
/// and so on for three and four times. Level `n` (at index `n - 1`) has the first `n` of
/// its abilities, so a player's emblem says how often the Ring has tempted them. A card
/// that makes the Ring tempt lists all four among what it creates ([`RING_LEVELS`]).
///
/// [CR 701.54c]: https://yawgatog.com/resources/magic-rules/#R70154c
pub static THE_RING: [CardDef; 4] = [
    card(
        RING_NAME,
        &[Face::EMPTY.abilities(RING_ABILITIES.split_at(2).0)],
    ),
    card(
        RING_NAME,
        &[Face::EMPTY.abilities(RING_ABILITIES.split_at(3).0)],
    ),
    card(
        RING_NAME,
        &[Face::EMPTY.abilities(RING_ABILITIES.split_at(5).0)],
    ),
    card(RING_NAME, &[Face::EMPTY.abilities(&RING_ABILITIES)]),
];

/// Every ability the Ring's emblem can have, in the order it gains them. Each level's
/// definition has the first of them, so every level shares one copy of each ability.
static RING_ABILITIES: [Ability; 6] = [LEGENDARY, EVASIVE, LOOTS, BLOCKED, SACRIFICES, DRAINS];

/// The four definitions of [`THE_RING`], for [`CardDef::creating`] on a card that makes the
/// Ring tempt a player: "When this creature enters, the Ring tempts you."
pub static RING_LEVELS: [&CardDef; 4] = [&THE_RING[0], &THE_RING[1], &THE_RING[2], &THE_RING[3]];
