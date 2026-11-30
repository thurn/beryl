// Generated from the card store by `just card header`: notes go below the end marker.
//! Deathrite Shaman {B/G}
//! Creature — Elf Shaman, 1/2
//!
//! {T}: Exile target land card from a graveyard. Add one mana of any color. (Activate only as an
//! instant.)
//! {B}, {T}: Exile target instant or sorcery card from a graveyard. Each opponent loses 2 life.
//! {G}, {T}: Exile target creature card from a graveyard. You gain 2 life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DeathriteShaman
    .abilities(&[
        Ability::activated(Cost::TAP)
            .target(&TargetSpec::graveyard_card(Filter::Types(Types::LAND)))
            .effect(&sequence(&[
                exile(target()),
                add_mana_in_any_combination(you(), Amount::Fixed(1)),
            ])),
        Ability::activated(Cost::of(mana("{B}"), &[CostPart::TAP]))
            .target(&TargetSpec::graveyard_card(instant_or_sorcery()))
            .effect(&sequence(&[exile(target()), lose_life(each_opponent(), 2)])),
        Ability::activated(Cost::of(mana("{G}"), &[CostPart::TAP]))
            .target(&TargetSpec::graveyard_card(creature()))
            .effect(&sequence(&[exile(target()), gain_life(you(), 2)])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SHAMAN: &str = Card::DeathriteShaman;

    const SETUP: Scenario = Scenario::setup()
        .battlefield(P0, &[SHAMAN, Card::Swamp, Card::Forest])
        .graveyard(P0, &[Card::Forest, Prop::Flier, Prop::Sorcery])
        .graveyard(P1, &[Card::Island, Prop::Vanilla, Prop::Instant]);

    pub const SCENARIOS: &[Scenario] = &[
        SETUP
            .titled("Choose a mana color after exiling an opponent's land card")
            .actions(&[
                ME.activates(SHAMAN, 0),
                ME.targets(Card::Island),
                stack(1),
                THEM.has(Zone::Graveyard, Card::Island, 1),
                ME.mana(ManaColor::Red, 0),
                Resolve,
                ME.deciding(DecisionKind::ChooseObject, 5),
                ME.chooses_color(Colors::RED),
                advance_to(1, TurnStep::PrecombatMain),
                stack(0),
                ME.tapped(SHAMAN, 1),
                THEM.has(Zone::Exile, Card::Island, 1),
                ME.has(Zone::Graveyard, Card::Forest, 1),
                ME.mana(ManaColor::Red, 1),
            ]),
        SETUP
            .titled("Removing the targeted land in response prevents the mana choice")
            .interaction(&[Card::TormodsCrypt])
            .battlefield(P0, &[SHAMAN, Card::TormodsCrypt])
            .actions(&[
                ME.activates(SHAMAN, 0),
                ME.targets(Card::Island),
                ME.activates(Card::TormodsCrypt, 0),
                ME.targets_player(THEM),
                stack(2),
                Resolve,
                THEM.has(Zone::Exile, Card::Island, 1),
                Resolve,
                stack(0),
                ME.mana(ManaColor::White, 0),
                ME.mana(ManaColor::Blue, 0),
                ME.mana(ManaColor::Black, 0),
                ME.mana(ManaColor::Red, 0),
                ME.mana(ManaColor::Green, 0),
                ME.mana(ManaColor::Colorless, 0),
            ]),
        SETUP
            .titled("Exile an opponent's instant card to make them lose life")
            .actions(&[
                ME.activates(SHAMAN, 1),
                ME.targets(Prop::Instant),
                Resolve,
                THEM.has(Zone::Exile, Prop::Instant, 1),
                ME.has(Zone::Graveyard, Prop::Sorcery, 1),
                THEM.life(18),
                ME.life(20),
                ME.tapped(Card::Swamp, 1),
                ME.tapped(SHAMAN, 1),
            ]),
        SETUP
            .titled("Exile a sorcery card to make an opponent lose life")
            .actions(&[
                ME.activates(SHAMAN, 1),
                ME.targets(Prop::Sorcery),
                Resolve,
                ME.has(Zone::Exile, Prop::Sorcery, 1),
                THEM.life(18),
            ]),
        SETUP
            .titled("Exile an opponent's creature card to gain life")
            .actions(&[
                ME.activates(SHAMAN, 2),
                ME.targets(Prop::Vanilla),
                Resolve,
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Prop::Flier, 1),
                ME.life(22),
                THEM.life(20),
                ME.tapped(Card::Forest, 1),
                ME.tapped(SHAMAN, 1),
            ]),
    ];
}
