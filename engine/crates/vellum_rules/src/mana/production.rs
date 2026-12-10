//! Mana products that can ask for a choice as they resolve at priority.
//!
//! Implements: none. Resolves the products of the mana abilities that `mana::pay` implements.

use crate::card::{Ability, AbilityIx, Amount, ChosenKind, CostAction, ManaColor, ObjectAbility};
use crate::decision::Opt;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::objects::linked::exiled_colors;
use crate::replacement::event::{self, Sink};
use crate::state::{
    AbilityRef, ManaProduction, ManaType, ObjectRef, Pending, PendingTrigger, State,
    TriggeredAbility, Zone,
};
use crate::table::{Capability, GameTable};
use vellum_card::Kinds;
use vellum_kernel::chosen::ChosenValue;
use vellum_kernel::reference::Permanent;
use vellum_kernel::{Number as _, UnsignedNumber as _};

use super::changes::{self, MatchingChanges};
use super::solver::lowest_kind;

/// Pays the tap, any self-sacrifice and any counter removal costs, then adds the product,
/// asking for its kinds (see [CR 605.3b]): "Rather, it resolves immediately after it is
/// activated." A cost that removes a counter from the source may have no {T}
/// ([`crate::table::removed_counter`]).
///
/// [CR 605.3b]: https://yawgatog.com/resources/magic-rules/#R6053b
#[cold]
#[inline(never)]
pub(super) fn activate_product<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    ability: ObjectAbility,
    printed: &'static Ability,
) -> Result<(), Full> {
    let permanent = crate::zones::tokens::stack::split_permanent(s, permanent)?;
    let slot = permanent.slot();
    let player = s.controller(slot);
    let source = permanent.into();
    let terms = printed.product();
    let (card, face) = s.definition(slot).record(t);
    // Effects that change what a source makes apply when it is tapped for mana.
    let tapped = printed.cost().does(CostAction::Tap);
    let changes = if tapped && t.can(Capability::ManaChanges) && s.has_mana_changes() {
        changes::matching(s, t, slot)?
    } else {
        MatchingChanges::default()
    };
    if tapped {
        event::set_tapped(s, t, sink, permanent, true)?;
    }
    remove_cost_counter(s, t, sink, source, crate::table::removed_counter(printed))?;
    let words = s.ability_words(slot, ability);
    let linked_colors = if terms
        .iter()
        .any(|term| term.kinds == Kinds::ColorsOfExiledWithThis)
    {
        exiled_colors(s, t, source)
    } else {
        0
    };
    if printed.cost().does(CostAction::Sacrifice) {
        if terms
            .iter()
            .any(|term| !matches!(term.amount, Amount::Fixed(_)))
        {
            s.record_last_known(permanent)?;
        }
        // See [CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h):
        // "The player pays the total cost." The source leaves before the ability resolves.
        event::move_one(s, t, sink, slot, Zone::Graveyard, event::Reason::Sacrifice)?;
    }
    crate::coverage::hit(printed);
    let mut fixed = [L::Mana::ZERO; 6];
    for (dst, &n) in fixed.iter_mut().zip(&changes.fixed) {
        *dst = L::Mana::try_from_u64(n).ok_or(Full::here())?;
    }
    let product = if changes.can_replace() {
        let total = product_amount(s, t, source, player, terms, words, linked_colors)?;
        changes.choose(s, sink, player, total)?
    } else {
        changes::Product {
            mana: None,
            multiplier: changes.multiplier,
        }
    };
    let (terms, produced) = if let Some(mana) = product.mana {
        add(
            s,
            sink,
            source,
            player,
            ManaColor::ALL[lowest_kind(mana.colors)],
            L::Mana::try_from_u64(
                u64::from(mana.amount)
                    .checked_mul(product.multiplier)
                    .ok_or(Full::here())?,
            )
            .ok_or(Full::here())?,
        )?;
        if !printed.after_mana().is_empty() {
            let index = match ability {
                ObjectAbility::Own(i) | ObjectAbility::Merged(_, i) => i,
                ObjectAbility::Granted(_) | ObjectAbility::Lent(..) => AbilityIx::new(0),
            };
            let activation = PendingTrigger {
                of: AbilityRef {
                    source: Some(source),
                    controller: player.into(),
                    ability: TriggeredAbility::own(index),
                    card,
                    face,
                },
                ..PendingTrigger::default()
            };
            crate::interpret::after_mana(s, t, sink, activation, printed, Some(words))?;
        }
        (&[][..], mana.colors)
    } else {
        (terms, 0)
    };
    continue_product(
        s,
        t,
        sink,
        source,
        player,
        ManaProduction {
            words,
            exiled_colors: linked_colors,
            terms,
            multiplier: L::Mana::try_from_u64(product.multiplier).ok_or(Full::here())?,
            fixed,
            type_produced: L::Mana::try_from_u64(changes.type_produced).ok_or(Full::here())?,
            produced,
        },
    )
}

/// Removes one counter of `kind`, if any, from `source` as a mana ability's cost
/// ([`crate::table::removed_counter`]). It is paid before the ability adds its mana (see
/// CR 605.3b), and the ability was offered or planned only while the source had one.
pub(super) fn remove_cost_counter<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    source: ObjectRef<L>,
    kind: Option<vellum_card::CounterKind>,
) -> Result<(), Full> {
    let Some(kind) = kind else {
        return Ok(());
    };
    debug_assert!(
        s.current(source)
            .is_some_and(|o| !s.counters_of(o.reference().slot, kind).is_zero()),
        "a counter to remove"
    );
    crate::zones::counters::remove_from_object(
        &mut crate::game::Game::new(s, t, sink),
        source,
        kind,
        L::Count::ONE,
    )
}

fn product_amount<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    source: ObjectRef<L>,
    player: Seat,
    terms: &[vellum_card::Term],
    words: vellum_card::Words,
    linked_colors: u8,
) -> Result<u64, Full> {
    let mut total = 0u64;
    for term in terms {
        let kinds = match term.kinds {
            Kinds::Fixed(bits) => bits,
            Kinds::CouldProduce(filter) => changes::could_produce(s, t, player, filter, &words),
            Kinds::ColorsOfExiledWithThis => linked_colors,
            Kinds::CommanderIdentity => t.commander_identity(player),
        };
        if kinds != 0 {
            let amount =
                crate::interpret::mana_product_amount(s, t, source, player, term.amount, words)?;
            total = total.saturating_add(amount.to_u64());
        }
    }
    Ok(total)
}

fn continue_product<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    source: ObjectRef<L>,
    player: Seat,
    mut production: ManaProduction<L>,
) -> Result<(), Full> {
    let words = production.words;
    while let Some((term, later)) = production.terms.split_first() {
        production.terms = later;
        let amount = if let Amount::Fixed(n) = term.amount {
            L::Mana::from(n)
        } else {
            crate::interpret::mana_product_amount(s, t, source, player, term.amount, words)?
        };
        if amount.is_zero() {
            continue;
        }
        let kinds = match term.kinds {
            Kinds::Fixed(bits) => bits,
            Kinds::CouldProduce(filter) => changes::could_produce(s, t, player, filter, &words),
            Kinds::ColorsOfExiledWithThis => production.exiled_colors,
            Kinds::CommanderIdentity => t.commander_identity(player),
        };
        if kinds == 0 {
            continue;
        }
        let scaled = amount
            .to_u64()
            .checked_mul(production.multiplier.to_u64())
            .ok_or(Full::here())?;
        let scaled = L::Mana::try_from_u64(scaled).ok_or(Full::here())?;
        if !kinds.is_power_of_two() {
            let (remaining, per_choice) = if term.uniform {
                (L::Mana::ONE, scaled)
            } else {
                (amount, production.multiplier)
            };
            s.ask(Pending::ManaType(ManaType {
                source,
                player,
                kinds,
                remaining,
                per_choice,
                production: Some(production),
            }));
            return Ok(());
        }
        add(
            s,
            sink,
            source,
            player,
            ManaColor::ALL[lowest_kind(kinds)],
            scaled,
        )?;
        production.produced |= kinds;
    }

    let kinds = production.produced;
    // Both kinds of triggered additions require the ability to produce mana (see CR 106.12a).
    if kinds == 0 {
        return crate::continuous::layers::refresh(s, t, sink);
    }
    changes::add_extra(
        s,
        sink,
        source,
        player,
        production.fixed.map(vellum_kernel::UnsignedNumber::to_u64),
    )?;
    let remaining = production.type_produced;
    if !remaining.is_zero() {
        if kinds.is_power_of_two() {
            add(
                s,
                sink,
                source,
                player,
                ManaColor::ALL[lowest_kind(kinds)],
                remaining,
            )?;
        } else {
            s.ask(Pending::ManaType(ManaType {
                source,
                player,
                kinds,
                remaining,
                per_choice: L::Mana::ONE,
                production: None,
            }));
        }
    }
    crate::continuous::layers::refresh(s, t, sink)
}

/// Adds the chosen kind and continues any remaining choices or terms of this activation.
pub(crate) fn choose_mana_type<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut choice: ManaType<L>,
    opt: Option<Opt<L>>,
) -> Result<(), Full> {
    let color = match opt {
        Some(Opt::Mana { color, .. }) => color,
        other => {
            let ChosenValue::Color(colors) =
                crate::interpret::catalog::value(ChosenKind::Color, other)
            else {
                unreachable!("a mana type among the offered types");
            };
            ManaColor::ALL[lowest_kind(colors.0)]
        }
    };
    add(
        s,
        sink,
        choice.source,
        choice.player,
        color,
        choice.per_choice,
    )?;
    if let Some(production) = &mut choice.production {
        production.produced |= 1 << color.index();
    }
    choice.remaining -= L::Mana::ONE;
    if !choice.remaining.is_zero() {
        s.ask(Pending::ManaType(choice));
    } else if let Some(production) = choice.production {
        return continue_product(s, t, sink, choice.source, choice.player, production);
    }
    Ok(())
}

fn add<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    source: ObjectRef<L>,
    player: Seat,
    color: ManaColor,
    amount: L::Mana,
) -> Result<(), Full> {
    let source = Some(source);
    let added = s.add_mana(player, source, color, amount)?;
    sink.note_from(source, added);
    Ok(())
}
