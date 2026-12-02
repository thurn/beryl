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
    ];
}
