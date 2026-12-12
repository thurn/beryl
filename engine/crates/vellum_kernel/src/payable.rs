//! Which costs the engine has code to pay, so that a card table refuses a definition with any
//! other ([`crate::table::TableError::Cost`]). The rules' casting steps then pay every part
//! of every cost in a game, and none is skipped
//! (see [CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h)): "The player pays the
//! total cost. ... Partial payments are not allowed. Unpayable costs can't be paid."
//!
//! The vocabulary says more than this ([`CostPart`]): a part the engine does not pay is a
//! rule not yet implemented, and a card whose cost has one cannot be played.
//!
//! Implements: none. Checks whether the engine supports the costs in a card definition.

use vellum_card::{
    Ability, AbilityKind, CardDef, Chosen, CostAction, CostPart, Measure, Zone, ZoneSet,
};

use crate::table::{
    is_hand_mana, is_sacrificed, is_tap_for_mana, is_tap_with_mana_price, removed_counter,
};

/// Why the engine cannot play a card for one of its costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unpayable {
    /// A part of a cost that no code pays.
    Part(CostPart),
    /// A mana ability whose cost is outside the supported forms: {T} with optional mana
    /// other than {X}, sacrificing its source with optional {T}, choosing one battlefield
    /// permanent to sacrifice or tap with optional {T}, removing a counter from its source with
    /// optional {T}, or exiling its card from its owner's hand.
    ManaAbility,
    /// An effect or an intervening "if" names what a cost took
    /// ([`vellum_card::Objects::Paid`]), which the engine does not keep.
    Named,
    /// A face with improvise and another keyword that pays for mana with objects. The
    /// casting steps only combine delve and convoke when sharing out the total cost.
    Substitutes,
    /// A modal spell outside the limits of the casting steps and target list.
    Modes,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CostContext {
    Spell,
    Activation,
}

/// Which printed cost parts the shared casting and activation steps can pay. Mana
/// abilities paid by their own paths are checked separately.
fn supports(part: &CostPart, context: CostContext) -> bool {
    match *part {
        CostPart::Life(_)
        | CostPart::PayCounters(..)
        | CostPart::Chosen(
            CostAction::Discard,
            Chosen {
                zone: Zone::Hand,
                measure: Measure::Count(_),
                ..
            },
        )
        | CostPart::Chosen(
            CostAction::Exile,
            Chosen {
                zone: Zone::Graveyard,
                measure: Measure::Count(_),
                ..
            },
        )
        | CostPart::Chosen(
            CostAction::Sacrifice,
            Chosen {
                zone: Zone::Battlefield,
                measure: Measure::Count(_),
                ..
            },
        )
        // Ninjutsu's "Return an unblocked attacking creature you control to its owner's hand"
        // is an activation's (see CR 702.49a).
        | CostPart::Chosen(
            CostAction::ReturnToHand,
            Chosen {
                zone: Zone::Battlefield,
                measure: Measure::Count(_),
                ..
            },
        ) => true,
        CostPart::This(
            CostAction::Tap
            | CostAction::Sacrifice
            | CostAction::Discard
            | CostAction::Reveal
            | CostAction::RemoveCounter(_)
            | CostAction::RemoveCounters(..),
        )
        | CostPart::Loyalty(_)
        // Craft's materials, exactly as many as it says (see CR 702.167a).
        | CostPart::Materials(Chosen { measure: Measure::Count(_), .. })
        | CostPart::Chosen(
            CostAction::Tap,
            Chosen {
                zone: Zone::Battlefield,
                measure: Measure::TotalPower(_) | Measure::ForGeneric(_),
                ..
            },
        ) => context != CostContext::Spell,
        CostPart::Chosen(
            CostAction::Exile,
            Chosen {
                zone: Zone::Hand,
                measure: Measure::Count(_),
                ..
            }
            // Nethergoyf's escape: "Exile any number of other cards from your graveyard with
            // four or more card types among them".
            | Chosen {
                zone: Zone::Graveyard,
                measure: Measure::CardTypes(_),
                ..
            },
        ) => context == CostContext::Spell,
        CostPart::This(_)
        | CostPart::Chosen(..)
        | CostPart::OneOf(_)
        | CostPart::DiscardHand
        | CostPart::Materials(_) => false,
    }
}

/// Whether the engine pays the cost of this ability. A mana ability is paid by the mana
/// solver, which taps its source, sacrifices it with optional {T}, pays a mana price
/// without {X} and taps it, optionally sacrificing it too, removes a counter from it with
/// optional {T} ([`removed_counter`]), or exiles its card from its owner's hand
/// ([`is_hand_mana`]). It may also be activated at priority as an instant-only mana
/// ability ([`is_instant_mana`]) or an outlet ([`is_outlet_mana`]).
fn ability(a: &Ability) -> Result<(), Unpayable> {
    if is_instant_mana(a) || is_hand_mana(a) {
        return Ok(());
    }
    if is_outlet_mana(a) {
        return if a.names_paid() {
            Err(Unpayable::Named)
        } else {
            Ok(())
        };
    }
    if a.kind() == AbilityKind::Mana
        && !is_tap_for_mana(a)
        && !is_sacrificed(a)
        && !is_tap_with_mana_price(a)
        && removed_counter(a).is_none()
    {
        return Err(Unpayable::ManaAbility);
    }
    let cost = a.cost();
    // "Exile this card from your graveyard", as encore says (see CR 702.141a): the steps exile
    // the card of an ability that works only in a graveyard, and craft's permanent.
    let exiles_from_graveyard = |part: &&CostPart| {
        matches!(part, CostPart::This(CostAction::Exile))
            && (a.zones() == ZoneSet::GRAVEYARD || a.is_craft())
    };
    if let Some(part) = cost
        .parts()
        .iter()
        .find(|part| !supports(part, CostContext::Activation) && !exiles_from_graveyard(part))
    {
        return Err(Unpayable::Part(*part));
    }
    // The sacrifice follows mana payment. A second chosen part could spend the same
    // permanent and needs joint planning before either part can be offered.
    if a.cost().chosen_sacrifice().is_some()
        && let Some(conflict) = a
            .cost()
            .parts()
            .iter()
            .find(|part| {
                matches!(
                    part,
                    CostPart::Chosen(action, _) if *action != CostAction::Sacrifice
                ) || matches!(part, CostPart::This(CostAction::Sacrifice))
            })
            .or_else(|| {
                a.cost()
                    .parts()
                    .iter()
                    .filter(|part| matches!(part, CostPart::Chosen(CostAction::Sacrifice, _)))
                    .nth(1)
            })
    {
        return Err(Unpayable::Part(*conflict));
    }
    // At most one part is paid rather than generic mana: the casting steps keep one count.
    let substitutes = |part: &&CostPart| matches!(part, CostPart::Chosen(_, chosen) if matches!(chosen.measure, Measure::ForGeneric(_)));
    if let Some(part) = a.cost().parts().iter().filter(substitutes).nth(1) {
        return Err(Unpayable::Part(*part));
    }
    if a.names_paid() {
        return Err(Unpayable::Named);
    }
    Ok(())
}

/// Whether the casting steps can pay for `face` with objects as its keywords say. Delve
/// can be followed by convoke, but improvise still needs a separate payment plan.
fn substitutes(face: &vellum_card::Face) -> Result<(), Unpayable> {
    use vellum_card::Keywords;
    let k = face.keywords;
    if k.contains(Keywords::IMPROVISE) && k.intersects(Keywords::DELVE.union(Keywords::CONVOKE)) {
        return Err(Unpayable::Substitutes);
    }
    Ok(())
}

/// The first cost of a card's faces the engine cannot pay, among the abilities each face has
/// and grants and the costs it is cast with.
pub(crate) fn check(def: &CardDef) -> Result<(), Unpayable> {
    for face in def.faces {
        substitutes(face)?;
        for a in face.abilities.iter().chain(face.grants) {
            ability(a)?;
            if let Some(modal) = a.modes() {
                check_modes(face, a, modal)?;
            }
        }
        let options = face.casting.iter().flat_map(|option| {
            if let vellum_card::CastingOption::Morph(cost) = option {
                cost.parts()
            } else {
                option.parts()
            }
        });
        if let Some(part) = face
            .additional_cost
            .iter()
            .chain(options)
            .find(|part| !supports(part, CostContext::Spell))
        {
            return Err(Unpayable::Part(*part));
        }
    }
    Ok(())
}

/// A modal spell must fit the packed mode picks and the stack entry's target list.
fn check_modes(
    face: &vellum_card::Face,
    ability: &Ability,
    modal: &vellum_card::Modal,
) -> Result<(), Unpayable> {
    use vellum_card::ModePicks;
    let max_choose = modal.extra.map_or(modal.choose, |extra| extra.max);
    if (modal.tiered && (modal.choose != 1 || modal.repeat || modal.extra.is_some()))
        // The casting steps announce X and Phyrexian life from the face's costs.
        // A mode currently supplies only fixed mana that needs no separate announcement.
        || (modal.has_mode_costs()
            && (face.cost.x != 0
                || face.cost.phyrexian() != 0
                || face.casting.iter().any(|option| {
                    option.cost().x != 0 || option.cost().phyrexian() != 0
                        || matches!(option, vellum_card::CastingOption::Replicate(_))
                })))
        || !face.is_instant_or_sorcery()
        || ability.kind() != AbilityKind::Spell
        || !ability.targets().is_empty()
        || !(2..=ModePicks::MAX_MODES).contains(&modal.modes.len())
        || !(1..=ModePicks::MAX_PICKS).contains(&modal.choose)
        || (!modal.repeat && usize::from(modal.choose) > modal.modes.len())
        || modal.extra.is_some_and(|extra| {
            extra.max < modal.choose
                || extra.max > ModePicks::MAX_PICKS
                || (!modal.repeat && usize::from(extra.max) > modal.modes.len())
        })
    {
        return Err(Unpayable::Modes);
    }
    let mut counts = [0; ModePicks::MAX_MODES];
    for (mode, count) in modal.modes.iter().zip(&mut counts) {
        // A target spec must have room for its choices. Forbidding empty specs also
        // bounds the number of specs by the number of targets.
        if mode.targets.iter().any(|spec| spec.count == 0)
            || mode.effect.starts().is_some()
            || mode.cost.x != 0
            || mode.cost.phyrexian() != 0
        {
            return Err(Unpayable::Modes);
        }
        *count = mode
            .targets
            .iter()
            .map(|spec| usize::from(spec.count))
            .sum();
    }
    counts.sort_unstable_by(|a, b| b.cmp(a));
    let choose = usize::from(max_choose);
    let max_targets = if modal.repeat {
        choose * counts[0]
    } else {
        counts[..choose].iter().sum()
    };
    if max_targets > crate::stack::TARGETS {
        return Err(Unpayable::Modes);
    }
    Ok(())
}

/// Whether an ability is a mana ability activated only while its controller has priority
/// ([`Timing::AsInstant`](vellum_card::Timing::AsInstant)), with no mana in its cost and parts
/// the engine pays as it activates it: tapping or sacrificing its source and discarding the
/// hand, as "Discard your hand, Sacrifice this artifact: Add three mana of any one color.
/// Activate only as an instant." It makes one kind of mana, or any one color, which its
/// controller chooses as they activate it. The mana solver never activates one: priority
/// offers it as an activation of its own.
#[inline]
pub fn is_instant_mana(a: &Ability) -> bool {
    let kinds = a.produces().colors;
    a.kind() == AbilityKind::Mana
        && a.timing() == vellum_card::Timing::AsInstant
        && (kinds.is_power_of_two() || kinds == ANY_COLOR)
        && a.cost().mana.is_zero()
        && a.cost().parts().iter().all(|part| {
            matches!(
                part,
                CostPart::This(CostAction::Tap | CostAction::Sacrifice) | CostPart::DiscardHand
            )
        })
}

/// The battlefield permanent cost part of an outlet mana ability: a mana ability with no mana
/// in its cost whose cost is one [`CostPart::Chosen`] part that sacrifices or taps one
/// permanent on the battlefield, with or without `{T}`, and that produces one kind of mana or
/// any one color.
#[inline]
pub fn outlet_part(a: &Ability) -> Option<(CostAction, Chosen)> {
    if a.kind() != AbilityKind::Mana || !a.cost().mana.is_zero() {
        return None;
    }
    let chosen = match a.cost().parts() {
        [CostPart::Chosen(action, chosen)]
        | [
            CostPart::This(CostAction::Tap),
            CostPart::Chosen(action, chosen),
        ]
        | [
            CostPart::Chosen(action, chosen),
            CostPart::This(CostAction::Tap),
        ] => (*action, *chosen),
        _ => return None,
    };
    let (action, spec) = chosen;
    let valid_part = matches!(action, CostAction::Sacrifice | CostAction::Tap)
        && spec.zone == Zone::Battlefield
        && spec.measure == Measure::Count(1);
    let kinds = a.produces().colors;
    let valid_product = kinds.is_power_of_two() || kinds == ANY_COLOR;
    (valid_part && valid_product).then_some(chosen)
}

/// Whether `a` is an outlet mana ability ([`outlet_part`]).
#[inline]
pub fn is_outlet_mana(a: &Ability) -> bool {
    outlet_part(a).is_some()
}

/// The five colors as a [`vellum_card::ManaSet`]'s bits: "any color" (no colorless).
pub const ANY_COLOR: u8 = 0b1_1111;

#[cfg(test)]
mod tests {
    use vellum_card::{
        Amount, Cost, CounterKind, Effect, Face, Filter, ManaColor, ManaCost, ManaSet, Objects,
        Players, Types,
    };

    use super::*;
    use crate::format::Format;
    use crate::table::{CardTable, GameTable, TableError};

    const CREATURE: Filter = Filter::Types(Types::CREATURE);

    const fn activated(cost: Cost) -> Ability {
        Ability::activated(cost)
    }

    static FILLER: CardDef = CardDef {
        name: "Filler",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// Every part of an activation cost the engine pays, and each cost a spell is cast with.
    static PAID: CardDef = CardDef {
        name: "Paid",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[
                activated(Cost::of(
                    ManaCost::generic(2),
                    &[
                        CostPart::TAP,
                        CostPart::SACRIFICE,
                        CostPart::remove(CounterKind::Story),
                        CostPart::waterbend(2),
                    ],
                )),
                activated(Cost::loyalty(-2)),
                Ability::cycling(ManaCost::generic(1)),
                Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
            ],
            grants: &[Ability::crew(3)],
            additional_cost: &[CostPart::exile(2, Zone::Graveyard, Filter::Any)],
            casting: &[vellum_card::CastingOption::Evoke {
                cost: ManaCost::NONE,
                parts: &[CostPart::exile(1, Zone::Hand, CREATURE)],
            }],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    const SACRIFICE_A_CREATURE: CostPart = CostPart::sacrifice(CREATURE);
    static ALTAR: CardDef = CardDef {
        name: "Altar",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[activated(Cost::of_parts(&[SACRIFICE_A_CREATURE]))],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static MAKER: CardDef = CardDef {
        name: "Maker",
        shape: vellum_card::definition::Shape::Single,
        faces: &[],
        tokens: &[&ALTAR],
    };
    static RITE: CardDef = CardDef {
        name: "Rite",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            additional_cost: &[SACRIFICE_A_CREATURE],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static BLOODLETTER: CardDef = CardDef {
        name: "Bloodletter",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[activated(Cost::of_parts(&[CostPart::This(
                CostAction::Exile,
            )]))],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static FORAGER: CardDef = CardDef {
        name: "Forager",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[activated(Cost::of_parts(&[CostPart::OneOf(&[
                Cost::TAP,
                Cost::mana(ManaCost::generic(3)),
            ])]))],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static TWICE_BENT: CardDef = CardDef {
        name: "Twice Bent",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[activated(Cost::of(
                ManaCost::generic(2),
                &[CostPart::waterbend(1), CostPart::waterbend(1)],
            ))],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static FILTER_LAND: CardDef = CardDef {
        name: "Filter Land",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana(
                Cost::of(ManaCost::generic(1), &[CostPart::TAP]),
                ManaSet::one(ManaColor::Blue),
            )],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// "{T}: Add {W}{U}.": two terms, which no payment adds yet.
    static KAROO: CardDef = CardDef {
        name: "Karoo",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana_of(
                Cost::TAP,
                &[
                    vellum_card::Term::one(ManaColor::White),
                    vellum_card::Term::one(ManaColor::Blue),
                ],
            )],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// Its effect reads the creature its crew cost tapped, which the engine does not keep.
    static REMEMBERER: CardDef = CardDef {
        name: "Rememberer",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::crew(1).effect(&Effect::GainLife {
                player: Players::You,
                amount: Amount::Power(Objects::Paid(CostAction::Tap)),
            })],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// "Sacrifice a creature: Add {C}.": an outlet mana ability.
    static OUTLET: CardDef = CardDef {
        name: "Outlet",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana(
                Cost::of(ManaCost::NONE, &[SACRIFICE_A_CREATURE]),
                ManaSet::one(ManaColor::Colorless),
            )],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// "{T}, Tap an untapped creature you control: Add one mana of any color."
    static TAP_OUTLET: CardDef = CardDef {
        name: "Tap Outlet",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana(
                Cost::of(
                    ManaCost::NONE,
                    &[
                        CostPart::TAP,
                        CostPart::Chosen(
                            CostAction::Tap,
                            Chosen {
                                zone: Zone::Battlefield,
                                filter: CREATURE,
                                measure: Measure::Count(1),
                                other: false,
                            },
                        ),
                    ],
                ),
                ManaSet::any_color(1),
            )],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// "{1}, Sacrifice a creature: Add {C}.": an outlet with a mana cost, not supported yet.
    static PRICED_OUTLET: CardDef = CardDef {
        name: "Priced Outlet",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana(
                Cost::of(ManaCost::generic(1), &[SACRIFICE_A_CREATURE]),
                ManaSet::one(ManaColor::Colorless),
            )],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// Delve and convoke on one face.
    static DELVING_CONVOKER: CardDef = CardDef {
        name: "Delving Convoker",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            keywords: vellum_card::Keywords::DELVE.union(vellum_card::Keywords::CONVOKE),
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// Convoke with a hybrid symbol, {G/W}.
    static HYBRID_CONVOKER: CardDef = CardDef {
        name: "Hybrid Convoker",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            keywords: vellum_card::Keywords::CONVOKE,
            cost: vellum_card::mana("{G/W}"),
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// Improvise with a hybrid symbol, which an artifact never pays.
    static HYBRID_IMPROVISER: CardDef = CardDef {
        name: "Hybrid Improviser",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            keywords: vellum_card::Keywords::IMPROVISE,
            cost: vellum_card::mana("{1}{G/W}"),
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// "Exile this card from your hand: Add {R}." beside the same cost on the battlefield,
    /// which no code pays.
    static HAND_MANA: CardDef = CardDef {
        name: "Hand Mana",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana(EXILE_THIS, ManaSet::one(ManaColor::Red)).in_hand()],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static FIELD_EXILER: CardDef = CardDef {
        name: "Field Exiler",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana(EXILE_THIS, ManaSet::one(ManaColor::Red))],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// "Remove a charge counter from this artifact: Add one mana of any color."
    static PRISM: CardDef = CardDef {
        name: "Prism",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana(
                Cost::of_parts(&[CostPart::remove(CounterKind::Charge)]),
                ManaSet::any_color(1),
            )],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// "{T}, Remove a mining counter from this land: Add one mana of any color."
    static MINE: CardDef = CardDef {
        name: "Mine",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana(
                Cost::of_parts(&[CostPart::TAP, CostPart::remove(CounterKind::Mining)]),
                ManaSet::any_color(1),
            )],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    /// "{1}, Remove a charge counter from this artifact: Add {C}{C}.": a counter with a mana
    /// price, which no payment pays yet.
    static PRICED_PRISM: CardDef = CardDef {
        name: "Priced Prism",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            abilities: &[Ability::mana(
                Cost::of(
                    ManaCost::generic(1),
                    &[CostPart::remove(CounterKind::Charge)],
                ),
                ManaSet::of(ManaColor::Colorless, 2),
            )],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    const EXILE_THIS: Cost = Cost::of_parts(&[CostPart::This(CostAction::Exile)]);
    static CARDS: CardTable = CardTable::new(&[
        &FILLER,
        &HAND_MANA,
        &FIELD_EXILER,
        &PRISM,
        &MINE,
        &PRICED_PRISM,
        &PAID,
        &ALTAR,
        &MAKER,
        &RITE,
        &BLOODLETTER,
        &FORAGER,
        &TWICE_BENT,
        &FILTER_LAND,
        &KAROO,
        &OUTLET,
        &TAP_OUTLET,
        &PRICED_OUTLET,
        &REMEMBERER,
        &DELVING_CONVOKER,
        &HYBRID_CONVOKER,
        &HYBRID_IMPROVISER,
    ]);

    fn table(card: &'static str) -> Result<GameTable, TableError> {
        GameTable::new(
            Format::CONSTRUCTED,
            &CARDS,
            [&[(4, "Filler")], &[(1, card)]],
        )
    }

    #[test]
    fn a_table_holds_every_cost_the_engine_pays() {
        assert!(table("Paid").is_ok());
        assert!(table("Rite").is_ok());
        assert!(table("Altar").is_ok());
        assert!(table("Maker").is_ok());
        assert!(table("Filter Land").is_ok());
        assert!(table("Karoo").is_ok());
        assert!(table("Outlet").is_ok());
        assert!(table("Tap Outlet").is_ok());
        assert!(table("Hybrid Improviser").is_ok());
        assert!(table("Hand Mana").is_ok());
        assert!(table("Prism").is_ok());
        assert!(table("Mine").is_ok());
    }

    #[test]
    fn a_table_accepts_hybrid_convoke_and_convoke_with_delve() {
        for card in ["Delving Convoker", "Hybrid Convoker"] {
            assert!(table(card).is_ok(), "{card}");
        }
    }

    /// A part no code pays would be skipped as its spell is cast or its ability activated:
    /// the table is not built, whether the card is in a deck or is a token a deck's card
    /// makes, and whether the part is an ability's or a spell's.
    #[test]
    fn a_table_refuses_a_cost_the_engine_cannot_pay() {
        let refused = |card, unpayable| Some(TableError::Cost { card, unpayable });
        assert_eq!(
            table("Bloodletter").err(),
            refused(
                "Bloodletter",
                Unpayable::Part(CostPart::This(CostAction::Exile))
            )
        );
        assert!(matches!(
            table("Forager").err(),
            Some(TableError::Cost {
                card: "Forager",
                unpayable: Unpayable::Part(CostPart::OneOf(_)),
            })
        ));
        assert_eq!(
            table("Twice Bent").err(),
            refused("Twice Bent", Unpayable::Part(CostPart::waterbend(1)))
        );
        assert_eq!(
            table("Priced Outlet").err(),
            refused("Priced Outlet", Unpayable::ManaAbility)
        );
        assert_eq!(
            table("Field Exiler").err(),
            refused("Field Exiler", Unpayable::ManaAbility)
        );
        assert_eq!(
            table("Priced Prism").err(),
            refused("Priced Prism", Unpayable::ManaAbility)
        );
    }

    /// Spells and abilities share some cost parts and each supports some of its own.
    #[test]
    fn a_spell_and_an_ability_each_pay_their_own_parts() {
        let spell = |part: &CostPart| supports(part, CostContext::Spell);
        let activation = |part: &CostPart| supports(part, CostContext::Activation);
        let exile = CostPart::exile(1, Zone::Hand, Filter::Any);
        assert!(spell(&exile) && !activation(&exile));
        for part in [CostPart::TAP, CostPart::crew(2), CostPart::Loyalty(1)] {
            assert!(activation(&part) && !spell(&part));
        }
        // Ninjutsu's parts are an ability's, and a returned creature can pay a spell's cost too.
        for part in [
            CostPart::Life(1),
            CostPart::discard(Filter::Any),
            CostPart::exile(3, Zone::Graveyard, Filter::Any),
            CostPart::return_to_hand(Filter::Unblocked),
            SACRIFICE_A_CREATURE,
        ] {
            assert!(activation(&part) && spell(&part));
        }
        // These steps can exile cards from a player's hand or graveyard.
        assert!(!activation(&CostPart::This(CostAction::Exile)));
        assert!(activation(&CostPart::This(CostAction::Reveal)));
        assert!(!spell(&CostPart::exile(1, Zone::Battlefield, Filter::Any)));
    }

    #[test]
    fn a_table_refuses_an_effect_that_names_what_a_cost_took() {
        let refused = TableError::Cost {
            card: "Rememberer",
            unpayable: Unpayable::Named,
        };
        assert_eq!(table("Rememberer").err(), Some(refused));
    }
}
