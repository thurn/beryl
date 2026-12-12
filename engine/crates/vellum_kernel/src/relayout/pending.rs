//! The open question in another layout: a part of [`super::Relayout`].
//!
//! Implements: none. Converts the open question between storage layouts.

use crate::layout::{Layout, Queue};
use crate::pending::LethalAssignment;
use crate::state::{CastStep, Casting, ManaAction, ManaActionStart, PayingObjects, Pending};

use super::{Relayout, bits, number, queue, slot};

impl<L: Layout> Relayout for Pending<L> {
    type In<M: Layout> = Pending<M>;

    #[allow(clippy::too_many_lines)]
    fn relayout<M: Layout>(&self) -> Pending<M> {
        match self {
            Pending::None => Pending::None,
            &Pending::PlayOrDraw { chooser } => Pending::PlayOrDraw { chooser },
            Pending::Mulligans => Pending::Mulligans,
            Pending::Discard => Pending::Discard,
            &Pending::LegendRule { kept } => Pending::LegendRule { kept: bits(kept) },
            &Pending::OrderEntered { group } => Pending::OrderEntered { group: bits(group) },
            &Pending::EnterPayingLife { slot: s, life } => Pending::EnterPayingLife {
                slot: slot(s),
                life,
            },
            &Pending::EnterChoosing {
                slot: s,
                page,
                pay_life,
            } => Pending::EnterChoosing {
                slot: slot(s),
                page,
                pay_life,
            },
            &Pending::EnterPaying {
                slot: s,
                pay_life,
                picked,
            } => Pending::EnterPaying {
                slot: slot(s),
                pay_life,
                picked: picked.map(bits),
            },
            &Pending::ManaColor { slot: s, ability } => Pending::ManaColor {
                slot: slot(s),
                ability,
            },
            &Pending::Outlet {
                slot: s,
                ability,
                paid,
            } => Pending::Outlet {
                slot: slot(s),
                ability,
                paid: paid.map(slot),
            },
            Pending::ManaType(choice) => Pending::ManaType(crate::state::ManaType {
                source: choice.source.relayout(),
                player: choice.player,
                kinds: choice.kinds,
                remaining: number(choice.remaining),
                per_choice: number(choice.per_choice),
                production: choice.production.map(|p| crate::state::ManaProduction {
                    words: p.words,
                    exiled_colors: p.exiled_colors,
                    terms: p.terms,
                    multiplier: number(p.multiplier),
                    fixed: p.fixed.map(number),
                    type_produced: number(p.type_produced),
                    produced: p.produced,
                }),
            }),
            &Pending::ManaPrice {
                slot: s,
                ability,
                remaining,
            } => Pending::ManaPrice {
                slot: slot(s),
                ability,
                remaining,
            },
            &Pending::Companion { chooser } => Pending::Companion { chooser },
            &Pending::CompanionPayment { player, remaining } => {
                Pending::CompanionPayment { player, remaining }
            }
            &Pending::ArrangePiles { group } => Pending::ArrangePiles { group: bits(group) },
            &Pending::CommandZone { chosen } => Pending::CommandZone {
                chosen: bits(chosen),
            },
            &Pending::Exert { attacker } => Pending::Exert {
                attacker: slot(attacker),
            },
            &Pending::DeclareAttackers { attacker } => Pending::DeclareAttackers {
                attacker: attacker.map(slot),
            },
            &Pending::PayingToAttack { remaining } => Pending::PayingToAttack {
                remaining: vellum_card::ManaCost {
                    generic: number(remaining.generic),
                    symbols: remaining.symbols,
                    x: remaining.x,
                    hybrid: remaining.hybrid,
                },
            },
            &Pending::DeclareBlockers { blocker, done } => Pending::DeclareBlockers {
                blocker: blocker.map(slot),
                done,
            },
            Pending::CombatDamage {
                source,
                done,
                lethal,
            } => Pending::CombatDamage {
                source: slot(*source),
                done: bits(*done),
                lethal: queue(lethal.as_slice(), |choice| LethalAssignment {
                    source: slot(choice.source),
                    target: slot(choice.target),
                }),
            },
            Pending::ExactCombatDamage(dividing) => Pending::ExactCombatDamage(dividing.relayout()),
            &Pending::Casting(c) => Pending::Casting(Casting {
                player: c.player,
                kind: c.kind,
                step: match c.step {
                    CastStep::X => CastStep::X,
                    CastStep::Phyrexian => CastStep::Phyrexian,
                    CastStep::Replicate { most } => CastStep::Replicate { most: number(most) },
                    CastStep::Modes(picks) => CastStep::Modes(picks),
                    CastStep::TargetCount => CastStep::TargetCount,
                    CastStep::DivideDamage {
                        place,
                        remaining,
                        most,
                    } => CastStep::DivideDamage {
                        place,
                        remaining,
                        most,
                    },
                    CastStep::Target { left } => CastStep::Target { left },
                    CastStep::Plan => CastStep::Plan,
                    CastStep::Splice => CastStep::Splice,
                    CastStep::Emerge => CastStep::Emerge,
                    CastStep::Manual { remaining } => CastStep::Manual {
                        remaining: remaining
                            .map_generic(number)
                            .try_map_symbols()
                            .expect("payment fits"),
                    },
                    CastStep::Outlet {
                        slot: outlet,
                        ability,
                        paid,
                        remaining,
                    } => CastStep::Outlet {
                        slot: slot(outlet),
                        ability,
                        paid: paid.map(slot),
                        remaining: remaining.map(|cost| {
                            cost.map_generic(number)
                                .try_map_symbols()
                                .expect("payment fits")
                        }),
                    },
                    CastStep::Objects(p) => CastStep::Objects(PayingObjects {
                        part: p.part,
                        graveyard_from: p.graveyard_from,
                        chosen: bits(p.chosen),
                        left: p.left,
                    }),
                },
                spec: c.spec,
                substituted: c.substituted,
                paid_colors: c.paid_colors,
                paid_hybrid: c.paid_hybrid,
                from: c.from,
                from_graveyard_permission: c.from_graveyard_permission,
                phyrexian_life: c.phyrexian_life,
                replicates: number(c.replicates),
                activation_reduction: number(c.activation_reduction),
            }),
            Pending::ManaAction(action) => Pending::ManaAction(ManaAction {
                start: if let ManaActionStart::Priority(player, option) = action.start {
                    ManaActionStart::Priority(player, option.relayout())
                } else {
                    ManaActionStart::of(&action.start.pending().relayout()).expect("a mana action")
                },
                choice: action.choice,
                record: queue(action.record.as_slice(), |&i| {
                    crate::layout::index::<M>(i.into())
                }),
            }),
            Pending::Resolving(r) => Pending::Resolving(r.relayout()),
            Pending::StepActions(r) => Pending::StepActions(r.relayout()),
            Pending::TurnStart(r) => Pending::TurnStart(r.relayout()),
            &Pending::TurningFaceUp {
                slot: s,
                cost,
                payment,
            } => {
                use crate::pending::FaceUpPayment;
                let payment = match payment {
                    FaceUpPayment::ChooseCost { morph } => FaceUpPayment::ChooseCost { morph },
                    FaceUpPayment::Mana(remaining) => FaceUpPayment::Mana(remaining),
                    FaceUpPayment::Objects(p) => FaceUpPayment::Objects(PayingObjects {
                        part: p.part,
                        graveyard_from: p.graveyard_from,
                        chosen: bits(p.chosen),
                        left: p.left,
                    }),
                };
                Pending::TurningFaceUp {
                    slot: slot(s),
                    cost,
                    payment,
                }
            }
        }
    }
}
