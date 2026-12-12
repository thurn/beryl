//! Costs (see [CR 118](https://yawgatog.com/resources/magic-rules/#R118)) paid while a spell or
//! ability resolves ([CR 118.12](https://yawgatog.com/resources/magic-rules/#R11812)): "The
//! action [do something] is a cost, paid when the spell or ability resolves."
//!
//! Implements: CR 107.1c, CR 118.12
//!
//! The cost of a spell or an ability is paid as it is cast or activated, by the engine's
//! casting steps. What is here is the cost an effect names ([`Effect::Unless`]), which a
//! player pays or declines in the middle of a resolution: mana ([`may_pay`]), life
//! ([`may_pay_life`]), or the discard of a card ([`may_discard`]).

use crate::fixed::Full;
use vellum_card::{
    Chosen, Cost, CostAction, CostPart, CounterKind, Effect, LibraryPosition, Measure, Objects,
    Place,
};
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::actions::discard;
use crate::bitboard::Bitboard;
use crate::card::{Flow, ManaCost, Part, Players, Prompt, Purpose, Stop};
use crate::decision::{Decision, OPTIONS, Opt};
use crate::filter::Evaluate;
use crate::game::{Game, life};
use crate::ids::Seat;
use crate::interpret::choices;
use crate::interpret::{Outcome, Run, no_primitive};
use crate::layout::{Layout, Queue, index};
use crate::mana;
use crate::profile::Payment;
use crate::replacement::event::Event;
use crate::resolution::Resolution;
use crate::state::{Zone, ZoneKey};

/// Whether `player` has left the game, so that a cost they would pay is not paid (see
/// [CR 800.4f]): "If an object requires a player who has left the game to pay a cost or choose
/// whether to pay a cost, that cost is not paid." Always false in `Small`.
///
/// [CR 800.4f]: https://yawgatog.com/resources/magic-rules/#R8004f
#[inline]
fn has_left<L: Layout>(s: &crate::state::State<L>, player: Seat) -> bool {
    s.has_departures() && !s.players().contains(player)
}

/// `player` pays `cost` or does not, as an effect offers
/// ([CR 118.12](https://yawgatog.com/resources/magic-rules/#R11812)): "[A player] may [do
/// something]. If [that player] [does, doesn't, or can't], [effect]." They are asked
/// `prompt`, a yes or no about the cost, and pay on a yes. A player who cannot pay is not
/// asked ([CR 118.3](https://yawgatog.com/resources/magic-rules/#R1183)): "A player can't pay
/// a cost without having the necessary resources to pay it fully." Returns whether they
/// paid.
///
/// See [CR 608.2g](https://yawgatog.com/resources/magic-rules/#R6082g): "If an effect gives a
/// player the option to pay mana, they may activate mana abilities before taking that
/// action."
pub fn may_pay<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    cost: ManaCost,
    prompt: Prompt,
    about: Bitboard<L::Slot>,
) -> Result<bool, Stop> {
    let none = Bitboard::EMPTY;
    if has_left(game.state, player)
        || !mana::payable(
            game.state,
            game.table,
            player,
            cost,
            none,
            mana::Paying::NOTHING,
        )?
        || !choices::yes_no(game, resolution, player, prompt.cost(cost), about)?
    {
        return Ok(false);
    }
    pay(game, resolution, player, cost)?;
    game.sink.note(Event::ResolutionPayment {
        player,
        item: resolution.entry.clone(),
    });
    Ok(true)
}

/// `player` pays `amount` life or does not, as an effect offers (CR 118.12). They are asked
/// `prompt` with the amount, about the objects `about` (none, or the card the effect a no lets
/// happen would move), and pay on a yes. A player who cannot pay is not asked
/// ([CR 118.3](https://yawgatog.com/resources/magic-rules/#R1183)): "A player can't pay a cost
/// without having the necessary resources to pay it fully." Paying life is losing it
/// (see [CR 119.4](https://yawgatog.com/resources/magic-rules/#R1194)): "If a player pays life, the
/// payment is subtracted from their life total; in other words, the player loses that much
/// life." It is not damage. Returns whether they paid.
#[cold]
#[inline(never)]
pub(crate) fn may_pay_life<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    amount: L::Life,
    prompt: Prompt,
    about: Bitboard<L::Slot>,
) -> Result<bool, Stop> {
    let count = u16::try_from(amount.to_i64()).map_err(|_| crate::fixed::Full::here())?;
    if has_left(game.state, player)
        || !life::can_pay_total(game.state, game.table, player, amount)
        || !choices::yes_no(game, resolution, player, prompt.count(count), about)?
    {
        return Ok(false);
    }
    life::lose(game, player, amount)?;
    game.sink.note(Event::ResolutionPayment {
        player,
        item: resolution.entry.clone(),
    });
    Ok(true)
}

/// Whether to pay life so that an [`Effect::Unless`] does not happen.
pub(crate) const UNLESS_LIFE: Prompt = Prompt::new(Purpose::UnlessPaysLife);

/// A player who can pay may remove their own counters (CR 118.12 and see
/// CR 107.14). The outcome records whether they did, for a reflexive trigger.
#[cold]
#[inline(never)]
pub(crate) fn may_pay_counters<L: Layout>(
    run: &mut Run<'_, '_, L>,
    who: Players,
    kind: CounterKind,
    count: u8,
) -> Result<Outcome<L>, Stop> {
    let Some(player) = run.one(who) else {
        return Ok(Outcome::NOTHING);
    };
    let (game, resolution) = run.resolving();
    let none = Bitboard::EMPTY;
    if !super::parts::counter_payment_fits(game.state, game.table, player, kind, u32::from(count))
        || !choices::yes_no(
            game,
            resolution,
            player,
            Prompt::pay_counters(kind, count),
            none,
        )?
    {
        return Ok(Outcome::NOTHING);
    }
    super::parts::pay_player_counters(game.state, game.sink, player, kind, count);
    Ok(Outcome {
        did: true,
        ..Outcome::of(none, u32::from(count))?
    })
}

/// A player may pay any number of their own counters of `kind`, from none to all they have
/// ([CR 107.1c]): "If a rule or ability instructs a player to choose “any number,” that
/// player may choose any positive number or zero." A player with none pays 0 without being
/// asked. The outcome's count is the number paid, which the next instruction reads as
/// [`vellum_card::Amount::ThatMany`], and it records a payment of more than 0 as done.
///
/// [CR 107.1c]: https://yawgatog.com/resources/magic-rules/#R1071c
#[cold]
#[inline(never)]
pub(crate) fn may_pay_any_counters<L: Layout>(
    run: &mut Run<'_, '_, L>,
    who: Players,
    kind: CounterKind,
) -> Result<Outcome<L>, Stop> {
    let Some(player) = run.one(who) else {
        return Ok(Outcome::NOTHING);
    };
    let (game, resolution) = run.resolving();
    let available = game.state.player_counters_of(player, kind);
    if available.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    let max = available.to_u64();
    let paid = if let Ok(most) = u8::try_from(max)
        && most <= 128
    {
        let prompt = Prompt::pay_any_counters(kind, u16::from(most));
        choices::number(
            game,
            resolution,
            player,
            (0..=most).map(L::Count::from),
            prompt,
        )?
    } else {
        let prompt = Prompt::pay_any_counters(kind, 0);
        let d = Decision::number_range(player, prompt, available);
        let answer = resolution.answer_range(game, &d)?;
        let Some(Opt::Number(paid)) = d.candidates.option(answer) else {
            return Err(Full::here().into());
        };
        paid
    };
    if paid > game.state.player_counters_of(player, kind) {
        return Err(Full::here().into());
    }
    super::parts::pay_player_counter_count(game.state, game.sink, player, kind, paid);
    Ok(Outcome::of_count(Bitboard::EMPTY, paid))
}

/// The mana an [`Effect::MayPay`] offers: `who` pays `cost` or does not, as the instruction
/// is reached (see CR 118.12). A player who cannot pay is not asked (see CR 118.3), and one
/// who says yes may activate mana abilities to pay (see CR 608.2g); both are [`may_pay`]'s.
/// The outcome records whether they paid, for a following "if you do" or "when you do".
#[cold]
#[inline(never)]
pub(crate) fn may_pay_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    who: Players,
    cost: ManaCost,
) -> Result<Outcome<L>, Stop> {
    let Some(player) = run.one(who) else {
        return Ok(Outcome::NOTHING);
    };
    let (game, resolution) = run.resolving();
    let none = Bitboard::EMPTY;
    if !may_pay(
        game,
        resolution,
        player,
        cost,
        Prompt::new(Purpose::MayPay),
        none,
    )? {
        return Ok(Outcome::NOTHING);
    }
    Ok(Outcome {
        did: true,
        ..Outcome::NOTHING
    })
}

/// `player` pays the mana cost `cost`, which they can pay, under the profile's payment rules
/// (§10): by hand, one source tapped or one floating mana spent with each answer until
/// nothing is left to pay, or else by one of the whole payments the engine worked out.
///
/// The mana abilities they activate for it are their own doing, inside the resolution that
/// asks (see [CR 605.3a](https://yawgatog.com/resources/magic-rules/#R6053a): "A player may
/// activate an activated mana ability ... whenever a rule or effect asks for a mana payment,
/// even if it's in the middle of casting or resolving a spell or activating or resolving an
/// ability."), and name the spell or ability resolving as what they pay for.
pub fn pay<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    cost: ManaCost,
) -> Flow {
    let (none, mana) = (Bitboard::EMPTY, Prompt::new(Purpose::Mana));
    if super::outlets::offered(game.state, game.table, player) {
        return super::outlets::pay_resolving(
            game,
            resolution,
            player,
            cost.map_generic(L::Mana::from)
                .try_map_symbols()
                .expect("printed symbols fit"),
        );
    }
    if game.state.profile().payment == Payment::Manual {
        let mut remaining = cost;
        while !remaining.is_zero() {
            let options = mana::manual_options(
                game.state,
                game.table,
                player,
                remaining,
                none,
                mana::Paying::NOTHING,
            )?;
            let (options, step) = (options.as_slice(), mana.cost(remaining));
            let option = choices::pay(game, resolution, player, options, step)?;
            let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
            sink.enter_action(player);
            let left =
                mana::manual_pay(s, t, sink, player, remaining, option, mana::Paying::NOTHING);
            sink.leave();
            remaining = left?.0;
        }
        return Ok(());
    }
    let greedy = game.state.profile().payment == Payment::Greedy;
    let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
    let plans = mana::plans(
        s,
        t,
        sink,
        player,
        cost,
        none,
        greedy,
        mana::Paying::NOTHING,
    )?;
    let mut opts: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for i in 0..plans.len() {
        opts.push(Opt::Plan(index::<L>(i)))?;
    }
    let plan = mana.cost(cost).part(Part::Plan);
    let Opt::Plan(i) = choices::pay(game, resolution, player, opts.as_slice(), plan)? else {
        unreachable!("a plan");
    };
    let plan = plans.get(i.into()).expect("an offered plan");
    let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
    sink.enter_action(player);
    let paid = mana::pay(s, t, sink, player, cost, none, plan, mana::Paying::NOTHING);
    sink.leave();
    paid?;
    Ok(())
}

/// `player` discards one of `cards`, cards in their hand, or does not, as an effect offers
/// ([CR 118.12](https://yawgatog.com/resources/magic-rules/#R11812)): "The action [do
/// something] is a cost, paid when the spell or ability resolves." They are asked `prompt`,
/// a yes or no about the cards, and on a yes choose which
/// (see [CR 701.9b](https://yawgatog.com/resources/magic-rules/#R7019b)). With no such card they
/// cannot pay and are not asked
/// ([CR 118.3](https://yawgatog.com/resources/magic-rules/#R1183)). Returns whether they
/// discarded.
pub fn may_discard<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    cards: Bitboard<L::Slot>,
    prompt: Prompt,
) -> Result<bool, Stop> {
    if cards.is_empty() || !choices::yes_no(game, resolution, player, prompt, cards)? {
        return Ok(false);
    }
    discard::discard_one_of(game, resolution, player, cards)?;
    Ok(true)
}

/// Whether to pay so that an [`Effect::Unless`] does not happen.
pub(crate) const UNLESS: Prompt = Prompt::new(Purpose::UnlessPays);

/// [`Effect::Unless`]: "[Effect] unless [player] pays [cost]"
/// ([CR 118.12a](https://yawgatog.com/resources/magic-rules/#R11812a)): "This means the same
/// thing as '[A player may do something else]. If [that player doesn't], [do something].'"
/// With no such player, no one pays. The outcome is the effect's, or nothing when the cost
/// was paid.
///
/// The cost is mana, life, mana and life together, the discard of one card, or the sacrifice
/// of one or more permanents. A filter describes what a player can discard or sacrifice.
pub(crate) fn unless_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    effect: &'static Effect,
    player: Players,
    cost: Cost,
) -> Flow {
    let paid = match (run.one(player), cost.parts()) {
        (None, _) => false,
        (Some(player), _) if has_left(run.state(), player) => false,
        (Some(player), []) => {
            let about = unless_about(run, effect);
            let (game, resolution) = run.resolving();
            may_pay(game, resolution, player, cost.mana, UNLESS, about)?
        }
        (Some(player), [CostPart::Life(n)]) if cost.mana.is_zero() => {
            let (prompt, about) = unless_life_about(run, effect);
            let (game, resolution) = run.resolving();
            may_pay_life(game, resolution, player, L::Life::from(*n), prompt, about)?
        }
        (Some(player), [CostPart::Life(n)]) => {
            let about = unless_about(run, effect);
            let (game, resolution) = run.resolving();
            may_pay_mana_and_life(game, resolution, player, cost.mana, *n, about)?
        }
        (
            Some(player),
            [
                CostPart::Chosen(
                    CostAction::Discard,
                    Chosen {
                        zone: Zone::Hand,
                        filter,
                        other: false,
                        measure: Measure::Count(1),
                    },
                ),
            ],
        ) if cost.mana.is_zero() => unless_discards(run, effect, player, *filter)?,
        (
            Some(player),
            [
                CostPart::Chosen(
                    CostAction::Sacrifice,
                    Chosen {
                        zone: Zone::Battlefield,
                        filter,
                        other: false,
                        measure: Measure::Count(n),
                    },
                ),
            ],
        ) if cost.mana.is_zero() && *n > 0 => {
            let about = unless_about(run, effect);
            unless_sacrifices(run, player, *filter, *n, about)?
        }
        _ => no_primitive(&cost),
    };
    run.carry_out_or_nothing((!paid).then_some(effect))
}

/// The objects an [`Effect::Unless`] question for mana is about: the permanents that a no would
/// destroy, sacrifice, exile or return to their owner's hand, as the Tabernacle at Pendrell
/// Vale's "destroy this creature unless you pay {1}" is about the creature that carries the
/// ability, or the spell that targeted a permanent which a no would counter, as ward's question
/// is. A counterspell's own question, "unless its controller pays {3}", stays about nothing. The player sees which permanent the payment keeps when several are asked in turn.
/// Any other effect leaves the question about nothing.
fn unless_about<L: Layout>(run: &Run<'_, '_, L>, effect: &'static Effect) -> Bitboard<L::Slot> {
    let (Effect::Destroy { objects, .. }
    | Effect::Sacrifice(objects)
    | Effect::Exile(objects)
    | Effect::ReturnToHand(objects)
    | Effect::Counter(objects @ Objects::TriggeredOn)) = *effect
    else {
        return Bitboard::EMPTY;
    };
    run.scene().objects(objects)
}

/// The question of an [`Effect::Unless`] that asks for life, and the objects it is about. Where
/// the effect a no lets happen puts cards on the top or bottom of their owner's library, as
/// Sylvan Library's "For each of those cards, pay 4 life or put the card on top of your
/// library" does, the question is about those cards, and its no puts them at that end: the
/// player sees which card the payment keeps where it is. Otherwise it is about nothing.
fn unless_life_about<L: Layout>(
    run: &Run<'_, '_, L>,
    effect: &'static Effect,
) -> (Prompt, Bitboard<L::Slot>) {
    let Effect::PutIntoLibrary { objects, position } = *effect else {
        return (UNLESS_LIFE, Bitboard::EMPTY);
    };
    let end = match position {
        LibraryPosition::Top | LibraryPosition::TopAnyOrder => Place::Top,
        LibraryPosition::Bottom
        | LibraryPosition::BottomRandom
        | LibraryPosition::BottomAnyOrder => Place::Bottom,
        LibraryPosition::TopOrBottom | LibraryPosition::FromTop(_) => {
            return (UNLESS_LIFE, Bitboard::EMPTY);
        }
    };
    (
        UNLESS_LIFE.places(Place::None, end),
        run.scene().objects(objects),
    )
}

/// The discard of an [`Effect::Unless`]: whether `player` discarded a card `filter` accepts
/// so that `effect` does not happen.
///
/// Where the effect is itself a discard by that player, "discard two cards unless you
/// discard a basic land card", the question is the discard's own, asked as one card
/// instead of that many ([`Part::Instead`]); and with one card in hand both ways discard
/// it, so nothing is asked and the effect's discard takes it.
fn unless_discards<L: Layout>(
    run: &mut Run<'_, '_, L>,
    effect: &'static Effect,
    player: Seat,
    filter: crate::filter::Filter,
) -> Result<bool, Stop> {
    let instead_of = discards_of(run, effect, player)?;
    let (game, resolution) = run.resolving();
    let hand = game.state.zone(ZoneKey::Of(player, Zone::Hand));
    if instead_of.is_some_and(|cards| cards > 0) && hand.count() == 1 {
        return Ok(false);
    }
    let words = resolution.words(game);
    let cards = filter.select(game.state, game.table, hand, player, &words);
    let instead = Prompt::new(Purpose::Discard)
        .most(u16::from(instead_of.unwrap_or(1)))
        .part(Part::Instead);
    may_discard(game, resolution, player, cards, instead)
}

/// Offers a sacrifice only if the player can pay ([CR 118.3]): "A player can't pay
/// a cost without having the necessary resources to pay it fully."
///
/// [CR 118.3]: https://yawgatog.com/resources/magic-rules/#R1183
#[cold]
#[inline(never)]
fn unless_sacrifices<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Seat,
    filter: crate::filter::Filter,
    n: u8,
    about: Bitboard<L::Slot>,
) -> Result<bool, Stop> {
    let (game, resolution) = run.resolving();
    let controlled = game
        .state
        .in_zone(Zone::Battlefield)
        .filter(|slot| game.state.controller(slot) == player);
    let words = resolution.words(game);
    let candidates = filter.select(game.state, game.table, controlled, player, &words);
    if n > 1 {
        return unless_sacrifices_several(game, resolution, player, candidates, n, about);
    }
    if candidates.is_empty() || !choices::yes_no(game, resolution, player, UNLESS, candidates)? {
        return Ok(false);
    }
    let slot = if candidates.count() == 1 {
        let slot = candidates.sole().expect("one candidate");
        crate::zones::tokens::stack::split_one(game.state, slot)?
    } else {
        choices::pick(
            game,
            resolution,
            player,
            candidates,
            Prompt::new(Purpose::Sacrifice).most(1),
        )?
    };
    let permanent = game
        .state
        .permanent_at(slot)
        .expect("a controlled permanent");
    crate::actions::sacrifice::sacrifice(game, permanent)?;
    Ok(true)
}

/// The sacrifice of `n` of `candidates`, more than one, all at once as one cost
/// (see CR 701.21a): asked only when `player` has that many (CR 118.3), as a yes or no about
/// what a no would lose (`about`), then a pick of each.
#[cold]
#[inline(never)]
fn unless_sacrifices_several<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    candidates: Bitboard<L::Slot>,
    n: u8,
    about: Bitboard<L::Slot>,
) -> Result<bool, Stop> {
    if candidates.count() < u32::from(n)
        || !choices::yes_no(game, resolution, player, UNLESS.count(n.into()), about)?
    {
        return Ok(false);
    }
    let prompt = Prompt::new(Purpose::Sacrifice).most(n.into());
    let n = u32::from(n);
    let chosen = choices::pick_up_to(game, resolution, player, candidates, n, n, prompt)?;
    crate::zones::move_all(
        game,
        chosen,
        Zone::Graveyard,
        crate::replacement::event::Reason::Sacrifice,
    )?;
    Ok(true)
}

/// `player` pays `mana` and `life` life together, or does not, as an [`Effect::Unless`] offers
/// ([CR 118.12a]): one question with both, asked only when both can be paid ([CR 118.3]): "A
/// player can't pay a cost without having the necessary resources to pay it fully." Ward's
/// "Ward—{2}, Pay 2 life." Returns whether they paid.
///
/// [CR 118.12a]: https://yawgatog.com/resources/magic-rules/#R11812a
/// [CR 118.3]: https://yawgatog.com/resources/magic-rules/#R1183
#[cold]
#[inline(never)]
fn may_pay_mana_and_life<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    mana: ManaCost,
    life: u8,
    about: Bitboard<L::Slot>,
) -> Result<bool, Stop> {
    let amount = L::Life::from(life);
    let none = Bitboard::EMPTY;
    let prompt = UNLESS.cost(mana).count(life.into());
    if !life::can_pay_total(game.state, game.table, player, amount)
        || !mana::payable(
            game.state,
            game.table,
            player,
            mana,
            none,
            mana::Paying::NOTHING,
        )?
        || !choices::yes_no(game, resolution, player, prompt, about)?
    {
        return Ok(false);
    }
    pay(game, resolution, player, mana)?;
    life::lose(game, player, amount)?;
    game.sink.note(Event::ResolutionPayment {
        player,
        item: resolution.entry.clone(),
    });
    Ok(true)
}

/// How many cards `effect` has `player` discard, when it is a discard by that player.
#[expect(
    clippy::too_many_lines,
    reason = "the exhaustive match classifies each effect instruction"
)]
fn discards_of<L: Layout>(
    run: &Run<'_, '_, L>,
    effect: &'static Effect,
    player: Seat,
) -> Result<Option<u8>, crate::fixed::Full> {
    Ok(match *effect {
        Effect::Discard { player: who, count } if run.one(who) == Some(player) => {
            Some(run.scene().byte_amount(count)?)
        }
        Effect::Sequence(_)
        | Effect::RollDie(vellum_card::Roll { .. })
        | Effect::If { .. }
        | Effect::May { .. }
        | Effect::Unless { .. }
        | Effect::ForEachPlayer { .. }
        | Effect::ForEachObject { .. }
        | Effect::Repeat { .. }
        | Effect::Choose { .. }
        | Effect::ChooseCards { .. }
        | Effect::KeepByTypeSacrificeRest { .. }
        | Effect::SacrificeChosen { .. }
        | Effect::ChooseAtRandom(_)
        | Effect::LookAt { .. }
        | Effect::ChooseValue { .. }
        | Effect::Counter(_)
        | Effect::CounterInto { .. }
        | Effect::CopySpell { .. }
        | Effect::Destroy { .. }
        | Effect::Regenerate(_)
        | Effect::Tap(_)
        | Effect::Untap(_)
        | Effect::SkipNextUntap(_)
        | Effect::Unattach(_)
        | Effect::PhaseOut(_)
        | Effect::Goad(_)
        | Effect::SetPrepared { .. }
        | Effect::Exile(_)
        | Effect::ExileUntilThisLeaves(_)
        | Effect::ExileLinked(_)
        | Effect::Sacrifice(_)
        | Effect::ReturnToHand(_)
        | Effect::PutIntoGraveyard(_)
        | Effect::ReturnToBattlefield(_)
        | Effect::PutOntoBattlefield(_)
        | Effect::ReturnTransformed { .. }
        | Effect::Transform(_)
        | Effect::Meld(_)
        | Effect::Flip(_)
        | Effect::Reveal(_)
        | Effect::PutIntoLibrary { .. }
        | Effect::PutBack { .. }
        | Effect::PutAnyOnBottom { .. }
        | Effect::Shuffle { .. }
        | Effect::ChangeSpeed { .. }
        | Effect::ShuffleInto { .. }
        | Effect::Dig { .. }
        | Effect::ExileUntil { .. }
        | Effect::RevealUntil { .. }
        | Effect::Fateseal { .. }
        | Effect::Wish { .. }
        | Effect::Search { .. }
        | Effect::SearchZones { .. }
        | Effect::Draw { .. }
        | Effect::Discard { .. }
        | Effect::DiscardCards(_)
        | Effect::DiscardUpTo { .. }
        | Effect::DiscardAtRandom { .. }
        | Effect::Mill { .. }
        | Effect::Scry { .. }
        | Effect::Surveil { .. }
        | Effect::Explore(_)
        | Effect::Keyword(_)
        | Effect::ManifestDread(_)
        | Effect::Manifest(_)
        | Effect::Amass { .. }
        | Effect::Subgame
        | Effect::FlipCoin(_)
        | Effect::DealDamage { .. }
        | Effect::PreventDamage { .. }
        | Effect::GainLife { .. }
        | Effect::LoseLife { .. }
        | Effect::CreateTokens { .. }
        | Effect::CreateTappedTokens { .. }
        | Effect::CreateSizedTokens(_)
        | Effect::CreateAttackingTokens { .. }
        | Effect::CreateCopies { .. }
        | Effect::BecomeCopy { .. }
        | Effect::Mutate(_)
        | Effect::AddCounters { .. }
        | Effect::Earthbend { .. }
        | Effect::AddPlayerCounters { .. }
        | Effect::MayPayCounters { .. }
        | Effect::MayPayAnyCounters { .. }
        | Effect::MayPay { .. }
        | Effect::RemoveCounters { .. }
        | Effect::RemoveAllCounters(_)
        | Effect::DoubleCounters { .. }
        | Effect::Monstrosity(_)
        | Effect::Adapt(_)
        | Effect::MarkAbilityUsed
        | Effect::ItBecomes(_)
        | Effect::Proliferate
        | Effect::AddMana { .. }
        | Effect::AddManaOfKind { .. }
        | Effect::AddManaInAnyCombination { .. }
        | Effect::AddManaOfOneColor { .. }
        | Effect::AddProduct { .. }
        | Effect::Modify { .. }
        | Effect::ChangeText { .. }
        | Effect::ExchangeControl(..)
        | Effect::Fight(..)
        | Effect::Attach { .. }
        | Effect::ChangeRule { .. }
        | Effect::ChangeMana { .. }
        | Effect::GainFlashback(_)
        | Effect::PermitCast { .. }
        | Effect::MayCast { .. }
        | Effect::UntapUpTo { .. }
        | Effect::Delay { .. }
        | Effect::GrantTrigger { .. }
        | Effect::Reflexive { .. }
        | Effect::GetEmblem { .. }
        | Effect::WinGame(_)
        | Effect::TakeDesignation { .. }
        | Effect::VentureIntoUndercity { .. }
        | Effect::Venture { .. }
        | Effect::RingTempts(_)
        | Effect::LoseGame(_)
        | Effect::ControlPlayer(_)
        | Effect::RestartGame { .. }
        | Effect::CumulativeUpkeep
        | Effect::OnStack(_)
        | Effect::EndTurn
        | Effect::AdditionalStep(_)
        | Effect::AdditionalPhases { .. }
        | Effect::ExtraTurn(..) => None,
    })
}
