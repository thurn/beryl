// Generated from the card store by `just card header`: notes go below the end marker.
//! Dismember {1}{B/P}{B/P}
//! Instant
//!
//! ({B/P} can be paid with either {B} or 2 life.)
//! Target creature gets -5/-5 until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Dismember
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&modify(
            target(),
            &[Modification::ModifyPt(-5, -5)],
            Duration::EndOfTurn,
        ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const DISMEMBER: &str = Card::Dismember;

    /// A 5/6 vanilla creature: -5/-5 leaves it a 0/1, so the size, the duration and the toughness
    /// are all observable.
    const DJINN: &str = Card::MahamotiDjinn;

    /// The Phyrexian question of the cast: how many of the two symbols are paid with life.
    const fn paying_life_for(symbols: u8) -> Action {
        ME.answers(DecisionKind::Mode, Pick::Number { n: symbols as u64 })
    }

    /// With `lands`, `ME` can cast Dismember on the opposing Djinn, the only creature, which is
    /// therefore the target without being asked.
    const fn with_lands(name: &'static str, lands: &'static [&'static str]) -> Scenario {
        Scenario::new(name)
            .battlefield(P0, lands)
            .hand(P0, &[DISMEMBER])
            .battlefield(P1, &[DJINN])
    }

    pub const SCENARIOS: &[Scenario] = &[
        with_lands(
            "Dismember paid with mana",
            &[Card::Swamp, Card::Swamp, Card::Swamp],
        )
        .actions(&[
            ME.casts(DISMEMBER),
            paying_life_for(0),
            Resolve,
            ME.life(20),
            THEM.pt(DJINN, 0, 1),
            advance_to(2, TurnStep::Upkeep),
            THEM.pt(DJINN, 5, 6),
        ]),
        with_lands(
            "Dismember with one symbol paid with 2 life",
            &[Card::Swamp, Card::Swamp],
        )
        .actions(&[
            ME.casts(DISMEMBER),
            paying_life_for(1),
            Resolve,
            ME.life(18),
            THEM.pt(DJINN, 0, 1),
        ]),
        with_lands(
            "Dismember with both symbols paid with 4 life",
            &[Card::Swamp, Card::Swamp],
        )
        .actions(&[
            ME.casts(DISMEMBER),
            paying_life_for(2),
            Resolve,
            ME.life(16),
            THEM.pt(DJINN, 0, 1),
        ]),
        // Thalia taxes the spell's total cost by {1}: {2}{B/P}{B/P}, so four Swamps pay it
        // with mana for both symbols.
        with_lands(
            "Dismember under Thalia costs one more with both symbols paid with mana",
            &[
                Card::Swamp,
                Card::Swamp,
                Card::Swamp,
                Card::Swamp,
                Card::ThaliaGuardianOfThraben,
            ],
        )
        .interaction(&[Card::ThaliaGuardianOfThraben])
        .actions(&[
            ME.casts(DISMEMBER),
            paying_life_for(0),
            ME.targets(DJINN),
            ME.tapped(Card::Swamp, 4),
            Resolve,
            ME.life(20),
            THEM.pt(DJINN, 0, 1),
        ]),
        // The increase is generic mana, so paying both symbols with life still leaves {2}.
        with_lands(
            "Dismember under Thalia costs one more with both symbols paid with life",
            &[
                Card::Swamp,
                Card::Swamp,
                Card::Swamp,
                Card::ThaliaGuardianOfThraben,
            ],
        )
        .interaction(&[Card::ThaliaGuardianOfThraben])
        .actions(&[
            ME.casts(DISMEMBER),
            paying_life_for(2),
            ME.targets(DJINN),
            ME.tapped(Card::Swamp, 2),
            Resolve,
            ME.life(16),
            THEM.pt(DJINN, 0, 1),
        ]),
        // Paid entirely with life the cost is {1}, which Trinisphere raises to three mana.
        with_lands(
            "Dismember under Trinisphere with both symbols paid with life costs three mana",
            &[Card::Swamp, Card::Swamp, Card::Swamp, Card::Trinisphere],
        )
        .interaction(&[Card::Trinisphere])
        .actions(&[
            ME.casts(DISMEMBER),
            paying_life_for(2),
            ME.tapped(Card::Swamp, 3),
            Resolve,
            ME.life(16),
            THEM.pt(DJINN, 0, 1),
        ]),
    ];
}
