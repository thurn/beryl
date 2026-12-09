// Generated from the card store by `just card header`: notes go below the end marker.
//! Craterhoof Behemoth {5}{G}{G}{G}
//! Creature — Beast, 5/5
//!
//! Haste
//! When this creature enters, creatures you control gain trample and get +X/+X until end of turn,
//! where X is the number of creatures you control.
// End of the generated card header.

use crate::prelude::*;

const CREATURES: Objects = permanents(creature_you_control());
const CREATURE_COUNT: Amount = Amount::Count(&CREATURES);

pub static CARD: CardDef = Printed::CraterhoofBehemoth
    .keywords(Keywords::HASTE)
    .abilities(&[when_enters(&modify(
        CREATURES,
        &[
            Modification::AddKeywords(Keywords::TRAMPLE),
            Modification::ModifyPtBy(&CREATURE_COUNT, &CREATURE_COUNT),
        ],
        Duration::EndOfTurn,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use vellum_scenario_types::PermanentState;

    const BEHEMOTH: &str = Card::CraterhoofBehemoth;

    const fn behemoth_state(size: i8, keywords: Keywords) -> Action {
        Action::assert(Assertion::PermanentState {
            object: SnapshotRef {
                zone: Zone::Battlefield,
                player: P0,
                name: Some(BEHEMOTH),
                index: 0,
            },
            state: PermanentState {
                colors: Colors::GREEN,
                types: Types::CREATURE,
                subtypes: Subtypes::of(&[Subtype::Beast]),
                all_creature_types: false,
                keywords,
                damage: 0,
                attached_to: None,
                enchanted_player: None,
                pt: Some((size, size)),
            },
        })
    }

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Craterhoof Behemoth fixes the count and affected creatures on resolution")
            .interaction(&[Card::DryadArbor])
            .permanents(P0, &[Permanent::new(Card::Forest); 8])
            .battlefield(
                P0,
                &[
                    Prop::Vanilla,
                    Prop::ColorlessCreature,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .battlefield(
                P1,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Prop::GreenCreature,
                ],
            )
            // An instant P0 can cast keeps priority visible between the two resolutions.
            .hand(P0, &[BEHEMOTH, Card::DryadArbor, Prop::Removal])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                ME.casts(BEHEMOTH),
                Resolve,
                stack(1),
                ME.passes(),
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::ColorlessCreature),
                Resolve,
                stack(1),
                Resolve,
                ME.pt(BEHEMOTH, 7, 7),
                ME.pt(Prop::Vanilla, 4, 3),
                THEM.pt(Prop::GreenCreature, 2, 2),
                ME.plays(Card::DryadArbor),
                ME.pt(Card::DryadArbor, 1, 1),
                ME.pt(BEHEMOTH, 7, 7),
                ME.pt(Prop::Vanilla, 4, 3),
            ]),
        Scenario::new("Craterhoof Behemoth attacks immediately and gains trample for the turn")
            .battlefield(P0, &[Card::Forest; 8])
            .hand(P0, &[BEHEMOTH])
            .actions(&[
                ME.casts(BEHEMOTH),
                Resolve,
                Resolve,
                behemoth_state(6, Keywords::HASTE.union(Keywords::TRAMPLE)),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(BEHEMOTH),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(14),
                advance_to(2, TurnStep::PrecombatMain),
                behemoth_state(5, Keywords::HASTE),
            ]),
    ];
}
