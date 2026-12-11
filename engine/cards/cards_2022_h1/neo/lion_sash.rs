// Generated from the card store by `just card header`: notes go below the end marker.
//! Lion Sash {1}{W}
//! Artifact Creature — Equipment Cat, 1/1
//!
//! {W}: Exile target card from a graveyard. If it was a permanent card, put a +1/+1 counter on this
//! permanent.
//! Equipped creature gets +1/+1 for each +1/+1 counter on this Equipment.
//! Reconfigure {2} ({2}: Attach to target creature you control; or unattach from a creature.
//! Reconfigure only as a sorcery. While attached, this isn't a creature.)
// End of the generated card header.

use crate::prelude::*;

/// The +1/+1 counters on this Equipment, which its equipped creature gets as a bonus.
static COUNTERS: Amount = Amount::Counters(Objects::This, CounterKind::PlusOne);

pub static CARD: CardDef = Printed::LionSash
    .abilities(&[
        Ability::activated(Cost::mana(mana("{W}")))
            .target(&TargetSpec::one(TargetKind::GraveyardCard, Filter::Any))
            .effect(&sequence(&[
                exile(target()),
                if_then(
                    Condition::Is(those(), Filter::Types(Types::PERMANENT)),
                    &add_counters(this(), CounterKind::PlusOne, 1),
                ),
            ])),
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[Modification::ModifyPtBy(&COUNTERS, &COUNTERS)],
        }),
        Ability::reconfigure_attach(mana("{2}")),
        Ability::reconfigure_unattach(mana("{2}")),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SASH: &str = Card::LionSash;
    const BEAR: &str = Prop::Vanilla;

    pub const SCENARIOS: &[Scenario] = &[
        // An Equipment doesn't become tapped when the creature it is attached to does.
        Scenario::new("Lion Sash is untapped after its creature attacks and it unattaches")
            .battlefield(
                P0,
                &[
                    SASH,
                    BEAR,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(SASH, 2),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(BEAR),
                advance_to(1, TurnStep::PostcombatMain),
                ME.tapped(BEAR, 1),
                ME.activates(SASH, 3),
                Resolve,
                ME.creature(SASH, true),
                ME.tapped(SASH, 0),
            ]),
        // Reconfigure isn't the only way it becomes attached.
        Scenario::new("Brass Squire attaches Lion Sash to a creature")
            .interaction(&[Card::BrassSquire])
            .battlefield(P0, &[SASH, BEAR, Card::BrassSquire])
            .actions(&[
                ME.activates(Card::BrassSquire, 0),
                ME.targets(BEAR),
                Resolve,
                ME.creature(SASH, false),
                ME.has_subtype(SASH, Subtype::Cat, false),
            ]),
        // An Equipment can't equip itself, and nothing else is there to equip.
        Scenario::new("Lion Sash cannot reconfigure onto itself")
            .battlefield(P0, &[SASH, Card::Plains, Card::Plains])
            .hand(P0, &[Card::Plains])
            .actions(&[ME.can_activate(SASH, false)]),
        // Becoming attached doesn't untap it.
        Scenario::new("A tapped Lion Sash reconfigures and stays tapped")
            .permanents(
                P0,
                &[
                    Permanent::new(SASH).tapped(),
                    Permanent::new(BEAR),
                    Permanent::new(Card::Plains),
                    Permanent::new(Card::Plains),
                ],
            )
            .actions(&[
                ME.activates(SASH, 2),
                Resolve,
                ME.creature(SASH, false),
                ME.tapped(SASH, 1),
            ]),
        // Equipment on it becomes unattached as it stops being a creature, and stays off.
        Scenario::new("Leonin Scimitar falls off Lion Sash as it reconfigures")
            .battlefield(
                P0,
                &[
                    SASH,
                    Prop::Equipment,
                    BEAR,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .actions(&[
                ME.activates(Prop::Equipment, 1),
                ME.targets(SASH),
                Resolve,
                ME.pt(SASH, 2, 2),
                ME.activates(SASH, 2),
                Resolve,
                ME.creature(SASH, false),
                ME.activates(SASH, 3),
                Resolve,
                ME.pt(SASH, 1, 1),
                ME.pt(BEAR, 2, 1),
            ]),
    ];
}
