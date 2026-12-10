// Generated from the card store by `just card header`: notes go below the end marker.
//! Eldrazi Temple
//! Land
//!
//! {T}: Add {C}.
//! {T}: Add {C}{C}. Spend this mana only to cast colorless Eldrazi spells or activate abilities of
//! colorless Eldrazi.
// End of the generated card header.

use crate::prelude::*;

static COLORLESS_ELDRAZI: Filter =
    Filter::All(&[Filter::Subtype(Subtype::Eldrazi), Filter::Colorless]);

static FOR_COLORLESS_ELDRAZI: ManaRestriction = ManaRestriction {
    cast: COLORLESS_ELDRAZI,
    abilities: Some(&COLORLESS_ELDRAZI),
    of_chosen_type: false,
    rider: None,
};

pub static CARD: CardDef = Printed::EldraziTemple
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::tap_for_mana(ManaSet::of(ManaColor::Colorless, 2))
            .spent_only(&FOR_COLORLESS_ELDRAZI),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TEMPLE: &str = Card::EldraziTemple;

    pub const SCENARIOS: &[Scenario] = &[
        // Four Temples make eight colorless mana, which pays the {7} of a colorless Eldrazi.
        Scenario::new("Eldrazi Temple pays for a colorless Eldrazi spell")
            .interaction(&[Card::EldraziDevastator])
            .battlefield(P0, &[TEMPLE, TEMPLE, TEMPLE, TEMPLE])
            .hand(P0, &[Card::EldraziDevastator])
            .actions(&[
                ME.casts(Card::EldraziDevastator),
                ME.tapped(TEMPLE, 4),
                Resolve,
                ME.controls(Card::EldraziDevastator, 1),
            ]),
        // The same Temples cannot pay for a spell that is not an Eldrazi, so the spell is never
        // offered and priority passes with it still in hand.
        Scenario::new("Eldrazi Temple cannot pay for another spell")
            .battlefield(P0, &[TEMPLE, TEMPLE, TEMPLE, TEMPLE])
            .hand(P0, &[Prop::Vanilla])
            .actions(&[
                advance_to(2, TurnStep::PrecombatMain),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
            ]),
        // Sowing Mycospawn is a colorless Eldrazi (devoid), and mana spent on its kicker is
        // spent to cast it, so three Temples' restricted {C}{C} pay everything but the {G}, which a Forest pays.
        Scenario::new("Eldrazi Temple's two mana pays for Sowing Mycospawn and its kicker")
            .interaction(&[Card::SowingMycospawn])
            .hand(P0, &[Card::SowingMycospawn])
            .battlefield(P0, &[TEMPLE, TEMPLE, TEMPLE, Card::Forest])
            .battlefield(P1, &[Card::Island])
            .library(P0, &[Card::Plains, Card::Mountain])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::SowingMycospawn,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.tapped(TEMPLE, 3),
                Action::order_trigger(P0, Card::SowingMycospawn, 1),
                ME.targets(Card::Island),
                Resolve,
                ME.picks_up_to(Card::Plains),
                ME.controls(Card::Plains, 1),
                Resolve,
                THEM.has(Zone::Exile, Card::Island, 1),
                Resolve,
                ME.controls(Card::SowingMycospawn, 1),
            ]),
        // Force of Will is blue and not an Eldrazi, so only each Temple's plain {C} can pay its
        // {3}: all three Temples are tapped, though two restricted {C}{C} would have covered it.
        Scenario::new("Eldrazi Temple's two mana does not pay for Force of Will")
            .interaction(&[Card::ForceOfWill])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[TEMPLE, TEMPLE, TEMPLE, Card::Island, Card::Island])
            .hand(P0, &[Card::ForceOfWill])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Prop::Artifact, Card::Plains])
            .actions(&[
                THEM.casts(Prop::Artifact),
                ME.casts(Card::ForceOfWill),
                ME.tapped(TEMPLE, 3),
                ME.tapped(Card::Island, 2),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        // Under Yavimaya, Cradle of Growth each land also taps for {G}, so the Temple has
        // three mana abilities: {G}, {C} and the restricted {C}{C}. The Temple's {C}{C} and
        // Abundant Countryside's {C} pay Glaring Fleshraker's {2}{C}.
        Scenario::new("Eldrazi Temple's two mana pays for an Eldrazi under Yavimaya")
            .interaction(&[
                Card::AbundantCountryside,
                Card::YavimayaCradleOfGrowth,
                Card::GlaringFleshraker,
            ])
            .battlefield(P0, &[TEMPLE, Card::AbundantCountryside])
            .battlefield(P1, &[Card::YavimayaCradleOfGrowth])
            .hand(P0, &[Card::GlaringFleshraker])
            .actions(&[
                ME.casts(Card::GlaringFleshraker),
                ME.tapped(TEMPLE, 1),
                ME.tapped(Card::AbundantCountryside, 1),
                Resolve,
                ME.controls(Card::GlaringFleshraker, 1),
            ]),
    ];
}
