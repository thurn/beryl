//! Mana products that can ask for a choice as they resolve at priority.
//!
//! Implements: none. Resolves the products of the mana abilities that `mana::pay` implements.

use crate::card::{Ability, Amount, ChosenKind, CostAction, ManaColor, ObjectAbility};
use crate::decision::Opt;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::objects::linked::exiled_colors;
use crate::replacement::event::{self, Sink};
use crate::state::{ManaProduction, ManaType, ObjectRef, Pending, State, Zone};
use crate::table::{Capability, GameTable};
use beryl_card::Kinds;
use beryl_kernel::chosen::ChosenValue;
use beryl_kernel::reference::Permanent;

use super::changes::{self, MatchingChanges};
use super::solver::lowest_kind;

/// Pays the tap and any self-sacrifice costs, then adds the product, asking for its kinds
/// (see [CR 605.3b]): "Rather, it resolves immediately after it is activated."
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
    let slot = permanent.slot();
    let player = s.controller(slot);
    let source = permanent.into();
    let terms = printed.product();
    let changes = if t.can(Capability::ManaChanges) && s.has_mana_changes() {
        changes::matching(s, t, slot)?
    } else {
        MatchingChanges::default()
    };
    event::set_tapped(s, t, sink, permanent, true)?;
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
            multiplier: changes.multiplier,
            fixed: changes.fixed,
            type_produced: changes.type_produced,
            produced: 0,
        },
    )
}

fn continue_product<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    source: ObjectRef<L>,
    player: Seat,
    mut production: ManaProduction,
) -> Result<(), Full> {
    let words = production.words;
    while let Some((term, later)) = production.terms.split_first() {
        production.terms = later;
        let amount = if let Amount::Fixed(n) = term.amount {
            n
        } else {
            crate::interpret::mana_product_amount(s, t, source, player, term.amount, words)?
        };
        if amount == 0 {
            continue;
        }
        let kinds = match term.kinds {
            Kinds::Fixed(bits) => bits,
            Kinds::CouldProduce(filter) => changes::could_produce(s, t, player, filter, &words),
            Kinds::ColorsOfExiledWithThis => production.exiled_colors,
        };
        if kinds == 0 {
            continue;
        }
        let scaled = amount
            .checked_mul(production.multiplier)
            .ok_or(Full::here())?;
        if !kinds.is_power_of_two() {
            let (remaining, per_choice) = if term.uniform {
                (1, scaled)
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
    changes::add_extra(s, sink, source, player, production.fixed)?;
    let remaining = production.type_produced;
    if remaining > 0 {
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
                per_choice: 1,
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
    choice.remaining -= 1;
    if choice.remaining > 0 {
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
    amount: u8,
) -> Result<(), Full> {
    let source = Some(source);
    let added = s.add_mana(player, source, color, L::Mana::from(amount))?;
    sink.note_from(source, added);
    Ok(())
}
