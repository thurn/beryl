//! The interpreter: what an ability's [`Behavior`] does to a game.
//!
//! A [`Behavior::Custom`] is a Rust body, called with the game and the resolution. A
//! [`Behavior::Data`] is effect data: [`run`] carries out its instructions with the
//! library's functions, and [`scene`] reads its expressions. The data is the same for every
//! layout; only the interpreter is compiled for each.
//!
//! Implements: CR 101.4, CR 608.2c

pub(crate) mod catalog;
pub mod choices;
mod choose;
mod fight;
mod keyword;
mod may;
mod modal;
mod named;
mod repeat;
mod run;
mod scene;

use vellum_card::{Amount, Condition, Effect, Objects, Players, Zone};
use vellum_kernel::memos::{LinkKind, ObjectMarks};

use crate::bodies::Bodies;
use crate::card::{Ability, Behavior, FaceIx, Flow, ManaColor, ObjectAbility, Stop, Words};
use crate::continuous::layers;
use crate::filter::Filter;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::Sink;
use crate::resolution::Resolution;
use crate::state::TriggeredAbility;
use crate::state::{AbilityRef, ObjectRef, PendingTrigger, State, Tracker, TriggerInfo, ZoneKey};
use crate::table::GameTable;

pub use run::Run;
pub(crate) use run::no_primitive;
pub(crate) use scene::Outcome;
use scene::Registers;
pub(crate) use scene::Scene;
pub(crate) use scene::party;

/// Resolves the ability `resolution` is of
/// ([CR 608.2c](https://yawgatog.com/resources/magic-rules/#R6082c)): "The controller of the
/// spell or ability follows its instructions in the order written."
#[inline]
pub fn resolve<'a, L: Layout>(game: &mut Game<'a, L>, resolution: &mut Resolution<'a, L>) -> Flow {
    if let Some(spell) = resolution.entry.spell()
        && crate::casting::splice::has_spliced(game.state, game.table, spell.slot)
    {
        return crate::casting::splice::resolve(game, resolution, resolve_own);
    }
    resolve_own(game, resolution)
}

/// Carries out the resolving spell's or ability's own text: [`resolve`] without the cards
/// spliced onto a spell, or the text of one of them.
pub(crate) fn resolve_own<'a, L: Layout>(
    game: &mut Game<'a, L>,
    resolution: &mut Resolution<'a, L>,
) -> Flow {
    if game.table.can(crate::table::Capability::ModalSpells)
        && let Some(modes) = resolution.ability.modes()
    {
        return modal::resolve(game, resolution, modes);
    }
    match resolution.ability.body() {
        Behavior::Custom(custom) => {
            let bodies = custom.get::<Bodies>().expect("a body made by custom_body");
            bodies.of::<L>()(game, resolution)
        }
        Behavior::Data(effect) => data(game, resolution, effect),
    }
}

/// Carries out an ability written as data. Out of line: most of what resolves in a game is
/// a permanent spell, which has no ability to run, or a mana ability, which
/// [`mana_ability`] does without coming here.
#[inline(never)]
fn data<'a, L: Layout>(
    game: &mut Game<'a, L>,
    resolution: &mut Resolution<'a, L>,
    effect: &'static Effect,
) -> Flow {
    Run::new(game, resolution).carry_out(effect)
}

/// Carries out the instructions of a replacement of draws in place of `player`'s draw, as a
/// resolution carries out instructions, with `player` as "that player"
/// (see [CR 614.1a](https://yawgatog.com/resources/magic-rules/#R6141a)): "Effects that use the
/// word 'instead' are replacement effects." The card table holds only such replacements whose
/// body is data (`vellum_kernel::replacement::instead_of_drawing`).
pub(crate) fn instead_of_drawing<'a, L: Layout>(
    game: &mut Game<'a, L>,
    resolution: &mut Resolution<'a, L>,
    player: Seat,
) -> Flow {
    let Behavior::Data(effect) = resolution.ability.body() else {
        return Ok(());
    };
    Run::new(game, resolution)
        .for_player(player)
        .carry_out(effect)
}

/// Ends a resolution that came to `flow`, with a layer refresh for what follows. Returns
/// whether it paused at a question, or [`Full`] if a capacity ran out: the one place a
/// resolution's `Full` becomes the engine's (the crate's contract, "How a resolution stops").
#[inline]
pub fn finish<L: Layout>(game: &mut Game<'_, L>, flow: Flow) -> Result<bool, Full> {
    layers::refresh(game.state, game.table, game.sink)?;
    match flow {
        Ok(()) | Err(Stop::EndTurn | Stop::RestartGame) => Ok(false),
        Err(Stop::Pause) => Ok(true),
        Err(Stop::Full(full)) => Err(full),
    }
}

/// Carries out a mana ability whose costs are paid, making mana of the kind `color` its
/// activator chose (see [CR 605.3b](https://yawgatog.com/resources/magic-rules/#R6053b)): "An
/// activated mana ability doesn't go on the stack, so it can't be targeted, countered, or
/// otherwise responded to. Rather, it resolves immediately after it is activated."
///
/// One whose whole effect is to add mana, as a land's is, needs none of what resolving an
/// ability sets up, so it is done here directly: the mana solver taps for these in every
/// payment. `activation` describes the ability for any other.
///
/// What it does is the effect of an ability of its source, where its costs were its
/// controller's doing ([`Cause::Object`](crate::replacement::event::Cause::Object)). The mana added
/// directly is tagged so as it is noted, which opens no scope.
#[inline]
pub(crate) fn mana_ability<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    activation: impl FnOnce() -> PendingTrigger<L>,
    ability: &'static Ability,
    color: ManaColor,
    words: Option<Words>,
) -> Result<(), Full> {
    crate::coverage::hit(ability);
    if let Behavior::Data(&Effect::AddMana {
        player: Players::You,
        mana,
    }) = ability.body()
    {
        debug_assert!(mana.includes(color));
        let activation = activation();
        let (player, source) = (activation.of.controller.seat(), activation.of.source);
        let added = s.add_mana(player, source, color, L::Mana::from(mana.amount))?;
        sink.note_from(source, added);
        return layers::refresh(s, t, sink);
    }
    // A mana ability has no targets (see CR 605.1a). Its body may ask a choice.
    resolve_mana(s, t, sink, activation(), ability, words, Some(color))
}

/// Resolves the remaining instructions after the caller adds the ability's mana.
#[cold]
#[inline(never)]
pub(crate) fn after_mana<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    activation: PendingTrigger<L>,
    ability: &'static Ability,
    words: Option<Words>,
) -> Result<(), Full> {
    if ability.after_mana().is_empty() {
        return layers::refresh(s, t, sink);
    }
    resolve_mana(s, t, sink, activation, ability, words, None)
}

#[allow(clippy::too_many_arguments)]
fn resolve_mana<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    activation: PendingTrigger<L>,
    ability: &'static Ability,
    words: Option<Words>,
    color: Option<ManaColor>,
) -> Result<(), Full> {
    let mut resolution = Resolution::of_trigger(&activation, ability);
    if let Some(color) = color {
        resolution.mana = color;
    }
    resolution.direct_words = words;
    if let Some(source) = activation.of.source {
        sink.enter_source(|| source);
    }
    let mut game = Game::new(s, t, sink);
    let flow = if color.is_some() {
        resolve(&mut game, &mut resolution)
    } else {
        let mut run = Run::new(&mut game, &mut resolution);
        ability
            .after_mana()
            .iter()
            .try_for_each(|effect| run.carry_out(effect))
    };
    let done = if let Some(question) = resolution.question.take() {
        // An answer is needed by the enclosing transaction, which shares the sink's record
        // with this ability. Unwind back to it the same way a replacement choice does.
        Err(game.sink.asking.stop(question))
    } else {
        finish(&mut game, flow).map(|_| ())
    };
    if activation.of.source.is_some() {
        sink.leave();
    }
    done
}

/// Carries out the action of an ability that acts from an opening hand
/// ([`vellum_card::Ability::opening_hand`]), as a mana ability is carried out: with no stack
/// entry, the card in its owner's hand as its source and that player as its controller. A
/// question its body asks stops the enclosing run of the step's actions, which shares the
/// sink's record of answers (`turn::paused_step`). Out of line: only a game with such a card
/// comes here, once.
#[cold]
#[inline(never)]
pub(crate) fn opening_hand_action<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    activation: &PendingTrigger<L>,
    ability: &'static Ability,
) -> Result<(), Full> {
    crate::coverage::hit(ability);
    let mut resolution = Resolution::of_trigger(activation, ability);
    let source = activation.of.source;
    if let Some(source) = source {
        sink.enter_source(|| source);
    }
    let mut game = Game::new(s, t, sink);
    let flow = resolve(&mut game, &mut resolution);
    let done = match resolution.question.take() {
        Some(question) => Err(game.sink.asking.stop(question)),
        None => finish(&mut game, flow).map(|_| ()),
    };
    if source.is_some() {
        sink.leave();
    }
    done
}

/// [`mana_ability`] with a multiplier from [`vellum_card::ManaChange::Multiplies`] (`multiplier > 1`).
/// Out of line: only called when a multiplier replacement effect applies to this tap.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn mana_ability_multiplied<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    activation: impl FnOnce() -> PendingTrigger<L>,
    ability: &'static Ability,
    color: ManaColor,
    multiplier: u64,
    words: Option<Words>,
) -> Result<(), Full> {
    use vellum_kernel::{Number as _, UnsignedNumber as _};

    crate::coverage::hit(ability);
    if let Behavior::Data(&Effect::AddMana {
        player: Players::You,
        mana,
    }) = ability.body()
    {
        debug_assert!(mana.includes(color));
        let amount = u64::from(mana.amount)
            .checked_mul(multiplier)
            .ok_or(Full::here())?;
        let amount = L::Mana::try_from_u64(amount).ok_or(Full::here())?;
        let activation = activation();
        let (player, source) = (activation.of.controller.seat(), activation.of.source);
        let added = s.add_mana(player, source, color, amount)?;
        sink.note_from(source, added);
        return layers::refresh(s, t, sink);
    }
    if let Behavior::Data(&Effect::AddProduct {
        player: Players::You,
    }) = ability.body()
    {
        let activation = activation();
        let (player, source) = (activation.of.controller.seat(), activation.of.source);
        let slot = source.filter(|&r| s.is_current(r)).map(|r| r.slot);
        for term in ability.product() {
            let amount = if let vellum_card::Amount::Fixed(n) = term.amount {
                u64::from(n)
            } else if let Some(sl) = slot {
                counted_amount_through(s, t, sl, term.amount, words.unwrap_or_default())?.to_u64()
            } else {
                0
            };
            if amount == 0 {
                continue;
            }
            let scaled = amount.checked_mul(multiplier).ok_or(Full::here())?;
            let scaled = L::Mana::try_from_u64(scaled).ok_or(Full::here())?;
            let kind = match term.kinds {
                vellum_card::Kinds::Fixed(bits) if bits.is_power_of_two() => {
                    ManaColor::ALL[bits.trailing_zeros() as usize]
                }
                vellum_card::Kinds::Fixed(_)
                | vellum_card::Kinds::CouldProduce(_)
                | vellum_card::Kinds::ColorsOfExiledWithThis
                | vellum_card::Kinds::CommanderIdentity => color,
            };
            let added = s.add_mana(player, source, kind, scaled)?;
            sink.note_from(source, added);
        }
        return layers::refresh(s, t, sink);
    }
    let activation = activation();
    let (player, source) = (activation.of.controller.seat(), activation.of.source);
    let extra = u64::from(ability.produces().amount)
        .checked_mul(multiplier - 1)
        .ok_or(Full::here())?;
    let extra = L::Mana::try_from_u64(extra).ok_or(Full::here())?;
    mana_ability(s, t, sink, || activation, ability, color, words)?;
    if !extra.is_zero() {
        let added = s.add_mana(player, source, color, extra)?;
        sink.note_from(source, added);
    }
    Ok(())
}

/// Whether the condition of a static or replacement ability of the permanent in `slot`
/// holds, or it has none: its "as long as" or "while", read for the permanent as "this"
/// and its controller as "you". `ability` names it among the permanent's abilities
/// ([`crate::state::State::abilities`]): one of the face that is up, or one of a card under a
/// merged permanent, which is read as that card's ability, as its triggered abilities are
/// (see [CR 702.140e]): "A mutated permanent has all abilities of each card and token that
/// represents it."
///
/// # Panics
///
/// For a granted ability: the card table refuses a card that grants a replacement effect or
/// a rule change (`TableError::Granted`), the only abilities asked here.
///
/// [CR 702.140e]: https://yawgatog.com/resources/magic-rules/#R702140e
#[inline]
pub(crate) fn static_condition_holds<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
) -> bool {
    let Some(condition) = a.condition() else {
        return true;
    };
    if let Some(holds) = without_a_scene(s, slot, condition) {
        return holds;
    }
    let (card, face, index) = match ability {
        ObjectAbility::Own(index) => {
            let (card, face) = s.definition(slot).record(t);
            (card, face, index)
        }
        ObjectAbility::Merged(..) => {
            let Some((card, face, index, _)) = s.merged_ability(t, slot, ability) else {
                return false;
            };
            (card, face, index)
        }
        ObjectAbility::Granted(_) | ObjectAbility::Lent(..) => {
            unreachable!("the card table refuses a granted or lent replacement or rule change")
        }
    };
    let subject = ability_of(s, slot, card, face, TriggeredAbility::own(index));
    condition_holds(s, t, &subject, a)
}

/// The ability `ability` of the object in `slot`, printed on `card`'s `face`, as the trigger
/// it would be with nothing triggering it: the object as "this" and its controller as "you".
#[inline]
fn ability_of<L: Layout>(
    s: &State<L>,
    slot: L::Slot,
    card: L::Card,
    face: FaceIx,
    ability: TriggeredAbility,
) -> PendingTrigger<L> {
    PendingTrigger {
        of: AbilityRef {
            source: Some(s.object_ref(slot)),
            card,
            face,
            ability,
            controller: s.controller(slot).into(),
        },
        info: TriggerInfo::default(),
        words: None,
        batch: Default::default(),
    }
}

/// What `read` finds of a scene of `subject` with no resolution: no resolving spell's costs,
/// X or targets, nothing done yet, and its source's words as they are now. A cast trigger
/// carries its source's paid costs in `subject`.
#[inline]
fn without_resolution<L: Layout, R>(
    s: &State<L>,
    t: &GameTable,
    subject: &PendingTrigger<L>,
    direct_words: Option<Words>,
    read: impl FnOnce(&Scene<'_, L>) -> R,
) -> R {
    read(&Scene {
        s,
        t,
        subject,
        costs: None,
        x: <L::Count as vellum_kernel::Number>::ZERO,
        targets: &[],
        registers: &Registers::default(),
        words: subject.words.unwrap_or(crate::state::READ_NOW),
        direct_words,
        paid: None,
    })
}

/// Whether `objects` names nothing, read for the object in `slot` as "this" and its
/// controller as "you": what an ability of it would find to act on, were it activated now
/// ([`Ability::needs`]).
#[inline]
pub(crate) fn names_nothing<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    objects: Objects,
    words: Words,
) -> bool {
    // See CR 607.2a: a linked ability finds only the cards exiled with its own source.
    if objects == Objects::ExiledWithThis {
        return s
            .linked(LinkKind::ExiledWith, s.object_ref(slot))
            .is_empty();
    }
    let (card, face) = s.definition(slot).record(t);
    let subject = ability_of(s, slot, card, face, TriggeredAbility::default());
    without_resolution(s, t, &subject, Some(words), |scene| {
        scene.objects(objects).is_empty()
    })
}

/// Reads an amount through the word map of the ability being evaluated.
pub(crate) fn amount_through<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    amount: vellum_card::Amount,
    words: Option<Words>,
) -> Result<u8, Full> {
    let (card, face) = s.definition(slot).record(t);
    let subject = ability_of(s, slot, card, face, TriggeredAbility::default());
    without_resolution(s, t, &subject, words, |scene| scene.byte_amount(amount))
}

/// Whether `condition` holds for the permanent in `slot` as "this" and its controller as
/// "you", read through `words`: a mana ability's "Activate only if" (see CR 602.5), read
/// before it is activated.
#[cold]
#[inline(never)]
pub(crate) fn holds_for_source<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    condition: &Condition,
    words: Words,
) -> bool {
    let (card, face) = s.definition(slot).record(t);
    let subject = ability_of(s, slot, card, face, TriggeredAbility::default());
    without_resolution(s, t, &subject, Some(words), |scene| scene.holds(condition))
}

/// The value of `amount`, never below zero, read for the object in `slot` as "this" and
/// `player` as "you": a static ability's "for each" as what it changes is found. A spell's own
/// ability is read with its caster as "you", whose spell it is as the cost is determined
/// (see CR 601.2f), even before the card is on the stack.
pub(crate) fn amount_for<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    player: Seat,
    amount: Amount,
) -> Result<u32, Full> {
    let subject = of_player(s, t, slot, player);
    without_resolution(s, t, &subject, None, |scene| scene.count_amount(amount))
}

/// Whether the condition of `ability`, a static ability of the object in `slot`, holds with
/// `player` as "you" ([`amount_for`]).
pub(crate) fn condition_holds_for<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    player: Seat,
    ability: &Ability,
) -> bool {
    condition_holds(s, t, &of_player(s, t, slot, player), ability)
}

/// Whether `condition` holds with the object in `slot` as "this" and `player` as "you",
/// such as a modal spell's cast-time extra-mode condition (see CR 601.2b).
#[cold]
#[inline(never)]
pub(crate) fn holds_for<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    player: Seat,
    condition: &Condition,
) -> bool {
    holds(s, t, &of_player(s, t, slot, player), condition)
}

/// The object in `slot` as the source of an ability with nothing triggering it, with `player`
/// as its controller.
fn of_player<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    player: Seat,
) -> PendingTrigger<L> {
    let (card, face) = s.definition(slot).record(t);
    let mut subject = ability_of(s, slot, card, face, TriggeredAbility::default());
    subject.of.controller = player.into();
    subject
}

/// Reads the amount a resolving mana ability makes. The activation keeps its own source
/// and controller even if paying the cost removed the permanent (see CR 113.7a).
pub(crate) fn mana_product_amount<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    source: ObjectRef<L>,
    player: Seat,
    amount: Amount,
    words: Words,
) -> Result<L::Mana, Full> {
    use vellum_kernel::{Number as _, UnsignedNumber as _};

    let subject = PendingTrigger {
        of: AbilityRef {
            source: Some(source),
            controller: player.into(),
            ..AbilityRef::default()
        },
        ..PendingTrigger::default()
    };
    let count = without_resolution(s, t, &subject, Some(words), |scene| scene.amount(amount))?;
    L::Mana::try_from_u64(count.to_u64()).ok_or(Full::here())
}

/// Like [`amount_through`], with the layout's width for counted amounts.
pub(crate) fn counted_amount_through<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    amount: vellum_card::Amount,
    words: Words,
) -> Result<L::Count, Full> {
    let (card, face) = s.definition(slot).record(t);
    let subject = ability_of(s, slot, card, face, TriggeredAbility::default());
    without_resolution(s, t, &subject, Some(words), |scene| scene.amount(amount))
}

/// Whether `condition` holds for the permanent in `slot` as "this" and its controller as
/// "you", where that can be read of the permanent and its controller's own zones: what a
/// scene would answer ([`Scene::holds`]), with none made. None for any other condition. A
/// static ability's condition is read at every check of what it does, and most are these.
#[inline]
pub(crate) fn without_a_scene<L: Layout>(
    s: &State<L>,
    slot: L::Slot,
    condition: &Condition,
) -> Option<bool> {
    match *condition {
        Condition::EnteredThisTurn(Objects::This) => {
            Some(s.tracked(Tracker::EnteredThisTurn, slot))
        }
        Condition::Is(Objects::This, Filter::Tapped) => Some(s.object(slot).is_tapped()),
        Condition::Monstrous(Objects::This) => Some(s.is_monstrous(slot)),
        Condition::Renowned(Objects::This) => Some(s.marks(slot).contains(ObjectMarks::RENOWNED)),
        Condition::EchoDue => Some(s.marks(slot).contains(ObjectMarks::ECHO_DUE)),
        Condition::Is(Objects::This, Filter::Not(&Filter::Tapped)) => {
            Some(!s.object(slot).is_tapped())
        }
        Condition::Compare(left, comparison, right) => {
            let you = s.controller(slot);
            let (left, right) = (own_amount(s, you, left)?, own_amount(s, you, right)?);
            Some(comparison.holds_wide(left, right))
        }
        Condition::Did
        | Condition::AbilityNotUsedThisTurn
        | Condition::ItIs(_)
        | Condition::Paid(_)
        | Condition::SpentMana(_)
        | Condition::Is(..)
        | Condition::EnteredThisTurn(_)
        | Condition::OnBattlefield(_)
        | Condition::Token(_)
        | Condition::Cast(_)
        | Condition::Monstrous(_)
        | Condition::Renowned(_)
        | Condition::Paired(_)
        | Condition::WasControlledBy(..)
        | Condition::HasChosenName(_)
        | Condition::WonFlip
        | Condition::WonClash
        | Condition::DrewInDrawStep(_)
        | Condition::TurnOf(_)
        | Condition::StartingPlayer(_)
        | Condition::Holds(..)
        | Condition::RingTempted { .. }
        | Condition::CompletedDungeon(_)
        | Condition::CompletedDungeonNamed(..)
        | Condition::AttackedThisTurn(_)
        | Condition::GainedLifeThisTurn(_)
        | Condition::DealtDamageThisTurn(_)
        | Condition::LostLifeThisTurn(_)
        | Condition::CastSpellOfColor(..)
        | Condition::PermanentLeftBattlefield(_)
        | Condition::MeldPair(_)
        | Condition::Not(_)
        | Condition::All(_)
        | Condition::Any(_) => None,
    }
}

/// The value of `amount` for the player `you`, where it is a printed number or the number
/// of cards in a zone of their own; none for any other. Counts have the same width as in
/// [`Scene::value`].
#[inline]
fn own_amount<L: Layout>(s: &State<L>, you: Seat, amount: Amount) -> Option<i64> {
    match amount {
        Amount::Fixed(n) => Some(i64::from(n)),
        Amount::Count(&Objects::All {
            zone: zone @ (Zone::Library | Zone::Hand | Zone::Graveyard),
            filter: Filter::Whose(&Players::You),
        }) => {
            let cards = s.zone(ZoneKey::Of(you, zone));
            Some(vellum_kernel::Number::to_i64(s.count_objects(cards)))
        }
        Amount::X
        | Amount::ThatMany
        | Amount::Carried
        | Amount::ThoseOf(_)
        | Amount::Count(_)
        | Amount::Times(..)
        | Amount::DividedBy { .. }
        | Amount::Half { .. }
        | Amount::Plus(..)
        | Amount::CardTypesAmong(_)
        | Amount::Power(_)
        | Amount::Toughness(_)
        | Amount::Devoured(_)
        | Amount::ManaValue(_)
        | Amount::Counters(..)
        | Amount::PlayerCounters(..)
        | Amount::Life(_)
        | Amount::Most(..)
        | Amount::Fewest(..)
        | Amount::PlayersWho(..)
        | Amount::Devotion { .. }
        | Amount::If { .. }
        | Amount::SpellsCast(_)
        | Amount::SpellsCastThisGame(_)
        | Amount::Speed(_)
        | Amount::CardsDrawn(_)
        | Amount::SpellsCastBefore
        | Amount::TimesReplicated
        | Amount::TimesKicked
        | Amount::ColorsSpent
        | Amount::ManaSpent(_)
        | Amount::DifferentPowers(_)
        | Amount::Party(_) => None,
    }
}

/// Whether an ability's condition holds, or it has none, read for `subject`: the ability
/// as the trigger it would be, with its source and its controller as "you". A triggered
/// ability's intervening "if" is read this way as it triggers and again as it resolves
/// (see [CR 603.4](https://yawgatog.com/resources/magic-rules/#R6034)): "When the trigger event
/// occurs, the ability checks whether the stated condition is true. The ability triggers only
/// if it is; otherwise it does nothing. If the ability triggers, it checks the stated
/// condition again as it resolves." A static ability's "as long as" or "while" is read this
/// way too, as often as it is asked.
#[inline]
pub(crate) fn condition_holds<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    subject: &PendingTrigger<L>,
    ability: &Ability,
) -> bool {
    condition_holds_through(s, t, subject, ability, None)
}

/// Reads an intervening condition with a grant's word map before it enters the queue.
#[inline]
pub(crate) fn condition_holds_through<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    subject: &PendingTrigger<L>,
    ability: &Ability,
    words: Option<Words>,
) -> bool {
    ability.condition().is_none_or(|condition| {
        // see CR 720.3a: "if [condition] and this Case is not solved".
        let can_solve = ability.designation() != vellum_card::Designation::ToSolve
            || subject
                .of
                .source
                .and_then(|source| s.permanent(source))
                .is_some_and(|case| !s.is_solved(case.slot()));
        can_solve && without_resolution(s, t, subject, words, |scene| scene.holds(condition))
    })
}

/// Whether `condition` holds for a triggered ability, read for its source as "this" and its
/// controller as "you", before it is on the stack: an intervening "if" (see CR 603.4) or a state
/// trigger's condition (see CR 603.8).
pub(crate) fn holds<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    subject: &PendingTrigger<L>,
    condition: &Condition,
) -> bool {
    without_resolution(s, t, subject, None, |scene| scene.holds(condition))
}
