// Generated from the card store by `just card header`: notes go below the end marker.
//! Boon Satyr {1}{G}{G}
//! Enchantment Creature — Satyr, 4/2
//!
//! Flash
//! Bestow {3}{G}{G} (If you cast this card for its bestow cost, it's an Aura spell with enchant
//! creature. It becomes a creature again if it's not attached.)
//! Enchanted creature gets +4/+2.
// End of the generated card header.

use crate::prelude::*;

const SATYR: Face = Printed::BoonSatyr
    .keywords(Keywords::FLASH)
    .casting(&[CastingOption::Bestow(mana("{3}{G}{G}"))])
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: Objects::AttachedTo,
        condition: None,
        modifications: &[Modification::ModifyPt(4, 2)],
    })]);

pub static CARD: CardDef = card(Card::BoonSatyr, &[SATYR, SATYR.bestowed()]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SATYR: &str = Card::BoonSatyr;

    /// P0 casts Boon Satyr for its bestow cost.
    const BESTOWED: Action = Action::Cast {
        player: P0,
        card: SATYR,
        face: FaceIx::BESTOWED,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        // Bestowed, it is an Aura that gives the Elk +4/+2. When the Elk leaves, the Satyr
        // stays on the battlefield as a 4/2 creature (CR 702.103f).
        Scenario::new("bestowed Boon Satyr pumps its creature and stays when the creature leaves")
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Prop::Vanilla,
                ],
            )
            .hand(P0, &[SATYR])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                BESTOWED,
                Resolve,
                ME.pt(Prop::Vanilla, 6, 3),
                ME.creature(SATYR, false),
                ME.passes(),
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::Vanilla),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                ME.controls(SATYR, 1),
                ME.creature(SATYR, true),
                ME.pt(SATYR, 4, 2),
            ]),
        // The Elk leaves in response, so the bestowed spell's target is illegal: it resolves
        // as a creature spell rather than being countered (CR 702.103e).
        Scenario::new("bestowed Boon Satyr whose target left resolves as a creature")
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Prop::Vanilla,
                ],
            )
            .hand(P0, &[SATYR])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                BESTOWED,
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::Vanilla),
                Resolve,
                ME.controls(SATYR, 1),
                ME.creature(SATYR, true),
                ME.pt(SATYR, 4, 2),
            ]),
    ];
}
