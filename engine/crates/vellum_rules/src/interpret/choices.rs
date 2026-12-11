//! Choices made while a spell or ability resolves
//! ([CR 608.2d](https://yawgatog.com/resources/magic-rules/#R6082d)): "If an effect of a
//! spell or ability offers any choices other than choices already made as part of casting the
//! spell, activating the ability, or otherwise putting the spell or ability on the stack, the
//! player announces these while applying the effect."
//!
//! A choice is put to its player as a prompt ([`vellum_card::prompt`]): a [`Prompt`] says what
//! it is for and, by its purpose, the [`Shape`] it is answered in. This module has the
//! functions that ask, by shape, and it is the one place in the rules where a resolution's
//! question becomes a [`Decision`]. A library function or a card's body builds the prompt and
//! calls one of these; it names no kind of decision.
//!
//! | Shape | Function | What one call asks |
//! | --- | --- | --- |
//! | [`Shape::YesNo`] | [`yes_no`] | The yes or no. Also the one that opens another shape's run ([`Part::Whether`], [`Part::Instead`]). |
//! | [`Shape::Pick`] | [`pick`] | One object, where one must be taken. |
//! | | [`retarget`] | A copy's target: the one it has, or a new one. |
//! | | [`pick_or_end`] | One more object, or the end of the picks. |
//! | | [`search_pick`] | A card to find, a card to cast, or the end of the search. |
//! | | [`pick_up_to`] | A whole run: up to a number of objects. |
//! | | [`may_pick`] | A whole run: one object, which may be declined. |
//! | [`Shape::Split`] | [`pick`], [`pick_or_end`] | A card for the destination the prompt's part names; the second way where the first destination's picks offer an end. |
//! | [`Shape::Number`] | [`number`] | A number among the values offered, as an amount of counters to pay. |
//! | [`Shape::Pay`] | [`pay`] | One step of a payment, or the whole of one the engine worked out. |
//! | [`Shape::Declare`] | [`aim`] | What objects already chosen are aimed at. |
//! | [`Shape::Catalog`] | [`catalog`] | A color, a creature type, a card name or a word. |
//! | | [`catalog_among`] | One of some of a catalog's values. |
//!
//! Casting during a resolution asks the casting machine's questions through the same answer
//! record ([`crate::casting::start::offer`]).
//!
//! In debug builds each function checks that the prompt it is given is one its question can
//! answer, so a purpose asked through the wrong function fails where it is written.
//!
//! # An effect that asks more than once
//!
//! A function here returns its answer, or stops the resolution with [`Stop::Pause`] when the
//! player has not given one. The caller passes that on with `?` and does nothing else about
//! it. Everything the resolution did is then thrown away, and once the player has answered
//! it runs again from its first instruction, on the game as it was, with every answer so far
//! (architecture §7.3). The record is the answers alone, in the order they were asked: the
//! third question of a run is answered by the third answer, whatever it is about. So an
//! effect that needs several answers follows one pattern:
//!
//! - **Ask in an order the game fixes.** Which question comes next, who is asked and among
//!   what may depend on the game and on the answers before, and on nothing else. Go through
//!   players in turn order and objects in an order the game keeps
//!   ([`State::in_game_order`](crate::state::State::in_game_order), for instance); these
//!   functions order their own candidates.
//! - **Do, then ask.** Carry out what an answer decides before asking the next question: a
//!   card picked for the bottom of a library goes there, and then the next is picked. The
//!   player answers looking at the game as it stands at their question, and the run after
//!   comes to the same question by doing the same things.
//! - **One prompt for one run.** The questions of a run are the picks of one prompt: build
//!   it once, with its purpose, count and places, and give each pick its part and what is
//!   still to take ([`Prompt::most`]). A dig is a [`Shape::Split`]: a [`pick`] at
//!   [`Part::First`] for each card kept, then one at [`Part::Second`] for each of the rest in
//!   the order they go. A put-back is a split's first part alone, and a search is a
//!   [`pick_up_to`] ([`crate::actions::search`]).
//! - **Leave the single answers in.** A question with one answer is not put to the player:
//!   it is answered for them, and takes no place in the record. Ask it all the same, so
//!   the profile that stops at every question still puts it to them.
//! - **Keep nothing between runs.** No count of runs and no memory of an earlier one: the
//!   record is all that carries over, and only these functions read it.
//!
//! The ability must say that it asks: effect data does by what it holds
//! ([`vellum_card::Effect::asks`]), a Rust body by its registration ([`crate::CustomBody::SAYS`]).
//!
//! How many questions an effect asks, in what order and with which candidates is part of
//! every save and every rollout, which replay the answers by their place. A change to any of
//! the three is a change of the save format.
//!
//! Implements: CR 608.2d

use vellum_card::ChosenKind;
use vellum_kernel::chosen::{ANOTHER, ChosenValue};

use crate::bitboard::Bitboard;
use crate::card::{Part, Prompt, Purpose, Shape, Stop};
use crate::decision::{Candidates, Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::resolution::{Resolution, picked};

/// Asks `player` to take one of `opts`, as a question of `kind`.
fn option<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    kind: DecisionKind,
    opts: impl IntoIterator<Item = Opt<L>>,
    prompt: Prompt,
    about: Bitboard<L::Slot>,
) -> Result<Opt<L>, Stop> {
    let d = Decision::options(player, kind, option_list::<L>(opts)?, prompt).about(about);
    let c = resolution.answer(game, &d)?;
    Ok(d.candidates.option(c).expect("an answer among the options"))
}

#[inline]
fn option_list<L: Layout>(
    opts: impl IntoIterator<Item = Opt<L>>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for o in opts {
        list.push(o)?;
    }
    Ok(list)
}

/// Asks `player` to take one of `numbers`, the options of a [`Shape::Mode`] whose purpose
/// says what each number names (a room among its dungeon's rooms, for [`Purpose::Room`]).
pub(crate) fn number_among<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    numbers: impl IntoIterator<Item = u8>,
    prompt: Prompt,
) -> Result<u8, Stop> {
    debug_assert_eq!(prompt.purpose.shape(), Shape::Mode);
    let opts = numbers.into_iter().map(|n| Opt::Number(L::Count::from(n)));
    let about = Bitboard::EMPTY;
    let chosen = option(
        game,
        resolution,
        player,
        DecisionKind::Mode,
        opts,
        prompt,
        about,
    )?;
    let Opt::Number(number) = chosen else {
        unreachable!("a mode is answered with one of its numbers")
    };
    Ok(vellum_kernel::UnsignedNumber::to_u8_saturating(number))
}

/// Asks `player` for one of `numbers`, the values a [`Shape::Number`] prompt offers, as how
/// many counters to pay for [`Purpose::PayAnyCounters`]. It is asked as the decision a
/// Phyrexian cost's number is ([`DecisionKind::Mode`] with [`Opt::Number`] options), and a
/// list too long for `Small` moves the game to `Large`.
pub(crate) fn number<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    numbers: impl IntoIterator<Item = L::Count>,
    prompt: Prompt,
) -> Result<L::Count, Stop> {
    debug_assert_eq!(prompt.purpose.shape(), Shape::Number);
    let list = option_list::<L>(numbers.into_iter().map(Opt::Number))?;
    let d = Decision::options(player, DecisionKind::Mode, list, prompt);
    let c = resolution.answer_with_ability(game, &d)?;
    let Some(Opt::Number(number)) = d.candidates.option(c) else {
        unreachable!("a number is answered with one of its numbers")
    };
    Ok(number)
}

/// Asks `player` for a value of `kind`: a color, a creature type or a card name, one entry of
/// the catalog [`crate::interpret::catalog`] numbers, about the objects `about`. The whole of a
/// [`Shape::Catalog`].
pub fn catalog<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    kind: ChosenKind,
    about: Bitboard<L::Slot>,
) -> Result<ChosenValue<L>, Stop> {
    let prompt = Prompt::new(kind.purpose());
    catalog_among(game, resolution, player, kind, prompt, about, |_| true)
}

/// Asks `player` for one of the values of `kind` that `keep` takes, by number, as `prompt`
/// says: a [`Shape::Catalog`] narrowed by an answer before it, as a text change's new word
/// is one of the kind of the word it replaces. A catalog longer than one decision holds is
/// asked a page at a time ([`crate::interpret::catalog::page`]), each page a question of its
/// own.
pub fn catalog_among<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    kind: ChosenKind,
    prompt: Prompt,
    about: Bitboard<L::Slot>,
    keep: impl Fn(u8) -> bool,
) -> Result<ChosenValue<L>, Stop> {
    use crate::interpret::catalog::{PAGE, page, value};
    debug_assert!(prompt.shape() == Shape::Catalog, "{prompt:?} is no catalog");
    let mut start = 0;
    loop {
        let (d, more) = page(game.table, player, kind, (prompt, about), &keep, start)?;
        let c = resolution.answer(game, &d)?;
        let chosen = d.candidates.option(c);
        if more && chosen == Some(Opt::Number(L::Count::from(ANOTHER))) {
            start += PAGE;
            continue;
        }
        return Ok(value(kind, chosen));
    }
}

/// Asks for a mana color or lets the player decline in the same catalog.
pub(crate) fn optional_mana_color<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    prompt: Prompt,
    about: Bitboard<L::Slot>,
) -> Result<Option<ChosenValue<L>>, Stop> {
    let kind = ChosenKind::Color;
    let options = ChosenValue::<L>::candidates(game.table, kind)
        .map(|number| Opt::Number(L::Count::from(number)))
        .chain([Opt::Done]);
    let answer = option(
        game,
        resolution,
        player,
        DecisionKind::ChooseUpTo,
        options,
        prompt,
        about,
    )?;
    Ok((answer != Opt::Done).then(|| crate::interpret::catalog::value(kind, Some(answer))))
}

/// Asks `player` yes or no, as `prompt` says, about the objects `about`: the cards the
/// question concerns, or what a yes goes on to pick among ([`vellum_card::prompt`], "The
/// object set"). The whole of a [`Shape::YesNo`], and the yes or no that opens another
/// shape's run.
pub fn yes_no<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    prompt: Prompt,
    about: Bitboard<L::Slot>,
) -> Result<bool, Stop> {
    debug_assert!(
        prompt.shape() == Shape::YesNo || matches!(prompt.part, Part::Whether | Part::Instead),
        "{prompt:?} is not answered yes or no"
    );
    let (kind, yes_no) = (DecisionKind::YesNo, [Opt::Yes, Opt::No]);
    Ok(option(game, resolution, player, kind, yes_no, prompt, about)? == Opt::Yes)
}

/// Asks `player` for one of `candidates`, which must not be empty: an object of a
/// [`Shape::Pick`] where one must be taken, or a card for either destination of a
/// [`Shape::Split`] where the pick offers no end. Interchangeable candidates are one answer
/// (§7.2).
pub fn pick<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    candidates: Bitboard<L::Slot>,
    prompt: Prompt,
) -> Result<L::Slot, Stop> {
    pick_about(
        game,
        resolution,
        player,
        candidates,
        prompt,
        Bitboard::EMPTY,
    )
}

/// [`pick`], of a prompt whose object set is `about`.
fn pick_about<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    candidates: Bitboard<L::Slot>,
    prompt: Prompt,
    about: Bitboard<L::Slot>,
) -> Result<L::Slot, Stop> {
    debug_assert!(
        match prompt.shape() {
            Shape::Pick => prompt.part == Part::Pick,
            Shape::Split => matches!(prompt.part, Part::First | Part::Second),
            Shape::Order
            | Shape::YesNo
            | Shape::Number
            | Shape::Mode
            | Shape::Catalog
            | Shape::Divide
            | Shape::Pay
            | Shape::Declare => false,
        },
        "{prompt:?} is not answered with an object"
    );
    let candidates = crate::engine::collapse(game.state, candidates);
    pick_prepared(game, resolution, player, candidates, prompt, about)
}

/// Picks from candidates the caller already collapsed into equivalent choices. Two otherwise
/// identical permanents can have different outcomes when one was already chosen to keep.
#[inline]
pub(crate) fn pick_prepared<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    candidates: Bitboard<L::Slot>,
    prompt: Prompt,
    about: Bitboard<L::Slot>,
) -> Result<L::Slot, Stop> {
    let d = Decision::objects(player, DecisionKind::ChooseObject, candidates, prompt).about(about);
    let c = resolution.answer(game, &d)?;
    let chosen = d.candidates.object(c).expect("an answer among the objects");
    Ok(crate::zones::tokens::stack::split_one(game.state, chosen)?)
}

/// Asks `player` for one more of `candidates` or for the end of the picks, `None`: a pick of
/// a [`Shape::Pick`] that takes up to a number, or a card for the first destination of a
/// [`Shape::Split`] that takes as many as the player gives it. The end is offered first, then
/// the objects in candidate order, interchangeable ones as one answer (§7.2).
pub fn pick_or_end<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    candidates: Bitboard<L::Slot>,
    prompt: Prompt,
) -> Result<Option<L::Slot>, Stop> {
    debug_assert!(
        match prompt.shape() {
            Shape::Pick => prompt.part == Part::Pick,
            Shape::Split => prompt.part == Part::First,
            Shape::Order
            | Shape::YesNo
            | Shape::Number
            | Shape::Mode
            | Shape::Catalog
            | Shape::Divide
            | Shape::Pay
            | Shape::Declare => false,
        },
        "{prompt:?} has no pick that may end"
    );
    let list = pick_or_end_options(game, candidates)?;
    let d = Decision::options(player, DecisionKind::ChooseUpTo, list, prompt);
    let answer = resolution.answer(game, &d)?;
    match picked(&d, answer) {
        Some(slot) => Ok(Some(crate::zones::tokens::stack::split_one(
            game.state, slot,
        )?)),
        None => Ok(None),
    }
}

/// The options of a pick that may end: the end first, then the objects of `candidates` in
/// candidate order, interchangeable ones as one option (§7.2).
#[inline]
pub(crate) fn pick_or_end_options<L: Layout>(
    game: &Game<'_, L>,
    candidates: Bitboard<L::Slot>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let left = crate::engine::collapse(game.state, candidates);
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    list.push(Opt::Done)?;
    Candidates::<L>::extend_options(&mut list, left, |out, slot| out.push(Opt::Object(slot)))?;
    Ok(list)
}

/// Before the player has found any card in their library, the search also offers legal
/// casts of cards that grant that permission. A cast is chosen in the search's question
/// (see CR 608.2d) and performed by the caller. When `must_find` is set (a search with no
/// stated quality while cards remain in the library), [`Opt::Done`] is not offered. With
/// nothing to find or cast, there is nothing to ask, as in [`pick_up_to`].
pub(crate) fn search_pick<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    found: Bitboard<L::Slot>,
    library: Bitboard<L::Slot>,
    must_find: bool,
    prompt: Prompt,
) -> Result<Opt<L>, Stop> {
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    if !must_find {
        list.push(Opt::Done)?;
    }
    let left = crate::engine::collapse(game.state, found);
    Candidates::<L>::extend_options(&mut list, left, |out, slot| out.push(Opt::Object(slot)))?;
    crate::casting::search_cast_options(game.state, game.table, library, player, &mut list)?;
    if !must_find && list.len() == 1 {
        return Ok(Opt::Done);
    }
    let kind = if must_find {
        DecisionKind::ChooseObject
    } else {
        DecisionKind::ChooseUpTo
    };
    let question = Decision::options(player, kind, list, prompt);
    let answer = resolution.answer(game, &question)?;
    Ok(question
        .candidates
        .option(answer)
        .expect("an answer among the options"))
}

/// Asks `player` to choose between `min` and `n` of `candidates`, one pick at a time, each a
/// pick of `prompt` as it is given: a mandatory [`pick`] until `min` have been chosen, then
/// [`pick_or_end`] until `n` have been chosen or the player ends the run. Returns those chosen.
pub fn pick_up_to<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    candidates: Bitboard<L::Slot>,
    min: u32,
    n: u32,
    prompt: Prompt,
) -> Result<Bitboard<L::Slot>, Stop> {
    let mut chosen = Bitboard::EMPTY;
    while chosen.count() < n && !(candidates & !chosen).is_empty() {
        let left = candidates & !chosen;
        if chosen.count() < min {
            chosen.insert(pick(game, resolution, player, left, prompt)?);
        } else {
            match pick_or_end(game, resolution, player, left, prompt)? {
                Some(slot) => chosen.insert(slot),
                None => break,
            }
        }
    }
    Ok(chosen)
}

/// Asks `player` to choose one of `candidates`, or none when they decline: the whole run of
/// a [`Shape::Pick`] that opens with a yes or no ([`Part::Whether`]) and then takes its
/// object ([`Part::Pick`]). Both carry the candidates as the prompt's object set: the yes or
/// no does not offer them, and the pick offers one of each group of interchangeable ones
/// (§7.2). With no candidates there is nothing to ask.
pub fn may_pick<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    candidates: Bitboard<L::Slot>,
    prompt: Prompt,
) -> Result<Option<L::Slot>, Stop> {
    let whether = prompt.part(Part::Whether);
    if candidates.is_empty() || !yes_no(game, resolution, player, whether, candidates)? {
        return Ok(None);
    }
    let pick = prompt.part(Part::Pick);
    pick_about(game, resolution, player, candidates, pick, candidates).map(Some)
}

/// Asks `player` for a target of a spell or ability: for a copy of a spell as it is made, or
/// for an entry on the stack whose targets an effect changes. `kept`, the target it has, is
/// listed first where it may be kept (see [CR 707.10c](https://yawgatog.com/resources/magic-rules/#R70710c)):
/// "The player may leave any number of the targets unchanged, even if those targets would be
/// illegal." None where it must be changed (see CR 115.7a), and `others`, the new targets it
/// may have instead, are then the whole choice, asked with `prompt`. A target spec that can
/// choose players lists them by seat, then any abilities on the stack, the top first, then any
/// objects in the candidate order, as the casting machine lists a target's options. Returns
/// the one chosen.
pub(crate) fn retarget<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    kept: Option<Opt<L>>,
    others: crate::casting::TargetSet<L>,
    prompt: Prompt,
) -> Result<Opt<L>, Stop> {
    let s = &*game.state;
    let mut opts: L::Queue<Opt<L>, OPTIONS> = Default::default();
    if let Some(kept) = kept {
        opts.push(kept)?;
    }
    for p in others.players.in_seat_order() {
        opts.push(Opt::Player(p))?;
    }
    let mut unlisted = others.abilities;
    while unlisted != 0 {
        let place = usize::try_from(unlisted.ilog2()).expect("a bit in a u64");
        unlisted &= !(1 << place);
        opts.push(Opt::Ability(crate::layout::index::<L>(place)))?;
    }
    Candidates::<L>::extend_options(
        &mut opts,
        crate::engine::collapse(s, others.objects),
        |out, slot| out.push(Opt::Object(slot)),
    )?;
    let first = usize::from(kept.is_some());
    let opts = opts.as_slice().iter().copied().enumerate();
    // The target kept is never listed twice.
    let opts = opts
        .filter(|&(i, opt)| i < first || Some(opt) != kept)
        .map(|(_, opt)| opt);
    let none = Bitboard::EMPTY;
    let picked = option(
        game,
        resolution,
        player,
        DecisionKind::Target,
        opts,
        prompt,
        none,
    )?;
    if let Opt::Object(slot) = picked {
        return Ok(Opt::Object(crate::zones::tokens::stack::split_one(
            game.state, slot,
        )?));
    }
    Ok(picked)
}

/// Asks `player` what the objects `aimed`, chosen already, are aimed at, one of `targets`:
/// the aim of a [`Shape::Declare`] with nothing left to declare. A resolution aims only
/// attackers (see [CR 508.4](https://yawgatog.com/resources/magic-rules/#R5084)): "If a creature
/// is put onto the battlefield attacking, its controller chooses which defending player,
/// planeswalker a defending player controls, or battle a defending player protects it's
/// attacking as it enters the battlefield". Returns the one chosen.
pub fn aim<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    aimed: Bitboard<L::Slot>,
    targets: &[Opt<L>],
    prompt: Prompt,
) -> Result<Opt<L>, Stop> {
    debug_assert!(
        prompt.purpose == Purpose::Attack && prompt.part == Part::Aim,
        "{prompt:?} does not aim an attacker"
    );
    let (kind, targets) = (DecisionKind::AttackTarget, targets.iter().copied());
    option(game, resolution, player, kind, targets, prompt, aimed)
}

/// Asks `player` for one answer of a [`Shape::Pay`], among `options`: at [`Part::Plan`] a
/// whole payment the engine worked out, and otherwise the next step of one made by hand
/// (see [CR 608.2g](https://yawgatog.com/resources/magic-rules/#R6082g)): "If an effect gives a
/// player the option to pay mana, they may activate mana abilities before taking that
/// action." Returns the one chosen ([`crate::casting::payment`] pays with it).
pub fn pay<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    options: &[Opt<L>],
    prompt: Prompt,
) -> Result<Opt<L>, Stop> {
    debug_assert!(
        prompt.shape() == Shape::Pay && matches!(prompt.part, Part::Pick | Part::Plan),
        "{prompt:?} is not a payment"
    );
    let kind = if prompt.part == Part::Plan {
        DecisionKind::PaymentPlan
    } else {
        DecisionKind::ManaPayment
    };
    let (options, none) = (options.iter().copied(), Bitboard::EMPTY);
    option(game, resolution, player, kind, options, prompt, none)
}

/// Asks `player` for one of `candidates`, cards of a hidden zone of theirs, or for none
/// (`Opt::Done`, offered first), without revealing which
/// ([CR 101.4a](https://yawgatog.com/resources/magic-rules/#R1014a)): "If an effect has each
/// player choose a card in a hidden zone, such as their hand or library, those cards may
/// remain face down as they're chosen." It is asked though no card passes, and never
/// answered silently: the other players do not know the candidates, so whether and how it is
/// asked must not depend on them. Interchangeable cards are one answer (§7.2). The answer is
/// recorded as the slot picked ([`Resolution::answer_hidden`]).
pub fn hidden_pick<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    candidates: Bitboard<L::Slot>,
    prompt: Prompt,
) -> Result<Option<L::Slot>, Stop> {
    let list = pick_or_end_options(game, candidates)?;
    let d = Decision::options(player, DecisionKind::ChooseUpTo, list, prompt);
    resolution.answer_hidden(game, &d)
}
