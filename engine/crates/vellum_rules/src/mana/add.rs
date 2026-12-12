//! Adding mana ([CR 106.4](https://yawgatog.com/resources/magic-rules/#R1064)).
//!
//! Implements: CR 106.3

use vellum_card::{Amount, ChosenKind, Players, Prompt};
use vellum_kernel::{Number, UnsignedNumber as _, chosen::ChosenValue};

use crate::bitboard::Bitboard;
use crate::card::{ManaColor, ManaSet, Purpose, Stop};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::{Layout, Queue};
use crate::state::ObjectRef;

/// Adds mana to a player's mana pool, as an effect of `source`
/// ([CR 106.4](https://yawgatog.com/resources/magic-rules/#R1064)): "When an effect
/// instructs a player to add mana, that mana goes into a player's mana pool." Nothing
/// triggers on adding mana, so it skips the event pipeline.
#[inline]
pub fn add<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    source: Option<ObjectRef<L>>,
    color: ManaColor,
    amount: L::Mana,
) -> Result<(), Full> {
    let added = game.state.add_mana(player, source, color, amount)?;
    game.sink.note(added);
    Ok(())
}

/// [`Effect::AddMana`](vellum_card::Effect::AddMana): "[Player] adds [mana]" ([CR 106.3]): "A
/// spell or ability that produces mana instructs a player to add that mana", of the kind its
/// activator chose among those it produces. The outcome is the mana added.
///
/// [CR 106.3]: https://yawgatog.com/resources/magic-rules/#R1063
pub(crate) fn add_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    mana: ManaSet,
) -> Result<Outcome<L>, Full> {
    let (source, color) = (run.resolution().entry.object(), run.resolution().mana);
    debug_assert!(mana.includes(color));
    let mut added = L::Count::ZERO;
    let amount = L::Mana::from(mana.amount);
    let count = L::Count::from(mana.amount);
    for player in run.in_turn_order(players) {
        add(run.game(), player, source, color, amount)?;
        added = added.checked_add(count).ok_or(Full::here())?;
    }
    Ok(Outcome::of_count(Bitboard::EMPTY, added))
}

/// [`Effect::AddProduct`](vellum_card::Effect::AddProduct): "[Player] adds [the mana ability's
/// terms]" (see CR 106.3), each term's amount as it is now. A term of one kind adds that kind.
/// A term of several kinds adds the kind its activator chose as they activated the ability,
/// which must be one of them: the payments that choose a kind for each unit apart plan with
/// the terms themselves. The outcome is the mana added.
pub(crate) fn add_product_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
) -> Result<Outcome<L>, Full> {
    let resolution = run.resolution();
    let (source, chosen) = (resolution.entry.object(), resolution.mana);
    let terms = resolution.ability.product();
    let mut added = L::Count::ZERO;
    for term in terms {
        let kind = match term.kinds {
            vellum_card::Kinds::Fixed(bits) if bits.is_power_of_two() => {
                vellum_card::ManaColor::ALL[bits.trailing_zeros() as usize]
            }
            vellum_card::Kinds::Fixed(bits) => {
                debug_assert!(bits & (1 << chosen.index()) != 0);
                chosen
            }
            vellum_card::Kinds::CouldProduce(filter) => {
                let controller = run.resolution().entry.controller();
                let words = run.scene().words();
                let g = run.game();
                let bits =
                    super::changes::could_produce(g.state, g.table, controller, filter, &words);
                if bits == 0 {
                    continue;
                }
                debug_assert!(bits & (1 << chosen.index()) != 0);
                chosen
            }
            vellum_card::Kinds::CommanderIdentity => {
                let controller = run.resolution().entry.controller();
                let bits = run.game().table.commander_identity(controller);
                if bits == 0 {
                    continue;
                }
                debug_assert!(bits & (1 << chosen.index()) != 0);
                chosen
            }
            vellum_card::Kinds::ColorsOfExiledWithThis => {
                let g = run.game();
                let bits = source.map_or(0, |source| {
                    crate::objects::linked::exiled_colors(g.state, g.table, source)
                });
                if bits == 0 {
                    continue;
                }
                debug_assert!(bits & (1 << chosen.index()) != 0);
                chosen
            }
        };
        let count = run.scene().amount(term.amount)?;
        let amount = L::Mana::try_from_u64(count.to_u64()).ok_or(Full::here())?;
        for player in run.in_turn_order(players) {
            add(run.game(), player, source, kind, amount)?;
            added = added.checked_add(count).ok_or(Full::here())?;
        }
    }
    Ok(Outcome::of_count(Bitboard::EMPTY, added))
}

/// [`Effect::AddManaOfKind`](vellum_card::Effect::AddManaOfKind): "[Player] adds [amount]
/// mana of [kind]" (CR 106.4), by a spell or an ability that is no mana ability, of the one
/// kind it names. The outcome is the mana added.
pub(crate) fn add_of_kind_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    kind: ManaColor,
    amount: Amount,
) -> Result<Outcome<L>, Full> {
    let source = run.resolution().entry.object();
    let count = run.scene().amount(amount)?;
    let amount = L::Mana::try_from_u64(count.to_u64()).ok_or(Full::here())?;
    let mut added = L::Count::ZERO;
    for player in run.in_turn_order(players) {
        add(run.game(), player, source, kind, amount)?;
        added = added.checked_add(count).ok_or(Full::here())?;
    }
    Ok(Outcome::of_count(Bitboard::EMPTY, added))
}

/// [`Effect::AddManaUntilEndOfCombat`](vellum_card::Effect::AddManaUntilEndOfCombat):
/// "[Player] adds [amount] mana of [kind]. Until end of combat, you don't lose this mana as
/// steps and phases end." (see CR 702.189a) The mana goes into the pool as any mana does,
/// with a marker per mana that the turn's step ends read (`turn::next_step`). The outcome is
/// the mana added.
#[cold]
#[inline(never)]
pub(crate) fn add_until_end_of_combat_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    kind: ManaColor,
    amount: Amount,
) -> Result<Outcome<L>, Full> {
    let source = run.resolution().entry.object();
    let count = run.scene().amount(amount)?;
    if count.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    let mut added = L::Count::ZERO;
    for player in run.in_turn_order(players) {
        let game = run.game();
        let event = game
            .state
            .add_kept_mana(player, source, kind, count.to_u64())?;
        game.sink.note(event);
        added = added.checked_add(count).ok_or(Full::here())?;
    }
    Ok(Outcome::of_count(Bitboard::EMPTY, added))
}

/// [`Effect::AddManaInAnyCombination`](vellum_card::Effect::AddManaInAnyCombination):
/// the player chooses the color of each mana as the effect is applied (see [CR 608.2d]):
/// "the player announces these while applying the effect."
///
/// If several players add mana, they choose in turn order before any of it is added
/// (see [CR 101.4]): "Then the actions happen simultaneously." The resolution's answer
/// record replays the choices when the spell resumes.
///
/// [CR 101.4]: https://yawgatog.com/resources/magic-rules/#R1014
/// [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
#[cold]
#[inline(never)]
pub(crate) fn add_in_any_combination_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    amount: Amount,
) -> Result<Outcome<L>, Stop> {
    let amount = run
        .scene()
        .amount(amount)?
        .to_layout::<u32>()
        .ok_or(Full::here())?;
    let source = run.resolution().entry.object();
    let about = source
        .filter(|&object| run.state().is_current(object))
        .map_or(Bitboard::EMPTY, |object| Bitboard::single(object.slot));
    let kind = ChosenKind::Color;
    // Prompt counts are optional byte-sized display hints. The effect can still add
    // more mana in Large, where its amount and the answer record have room.
    let count = u16::try_from(amount).unwrap_or_default();
    let prompt = Prompt::new(Purpose::ManaColor).count(count);
    let mut picks = L::Queue::<(Seat, usize), 32>::default();
    let mut outcome = Outcome::NOTHING;
    for player in run.in_turn_order(players) {
        outcome = outcome.with(Outcome::of(Bitboard::EMPTY, amount)?)?;
        for remaining in (1..=amount).rev() {
            let prompt = prompt.most(u16::try_from(remaining).unwrap_or_default());
            let (game, resolution) = run.resolving();
            let ChosenValue::Color(color) =
                choices::catalog_among(game, resolution, player, kind, prompt, about, |_| true)?
            else {
                unreachable!("an answer among the five colors");
            };
            picks.push((player, color.0.trailing_zeros() as usize))?;
        }
    }
    for &(player, kind) in picks.as_slice() {
        add(
            run.game(),
            player,
            source,
            ManaColor::ALL[kind],
            L::Mana::ONE,
        )?;
    }
    Ok(outcome)
}

/// [`Effect::AddManaOfOneColor`](vellum_card::Effect::AddManaOfOneColor):
/// each player chooses one color while the effect resolves (see [CR 608.2d]):
/// "the player announces these while applying the effect."
/// If several players choose, they do so in turn order before any mana is added
/// (see [CR 101.4]): "Then the actions happen simultaneously."
///
/// [CR 101.4]: https://yawgatog.com/resources/magic-rules/#R1014
/// [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
#[cold]
#[inline(never)]
pub(crate) fn add_of_one_color_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    amount: Amount,
    optional: bool,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().amount(amount)?;
    if count.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    let amount = L::Mana::try_from_u64(count.to_u64()).ok_or(Full::here())?;
    let source = run.resolution().entry.object();
    let about = source
        .filter(|&object| run.state().is_current(object))
        .map_or(Bitboard::EMPTY, |object| Bitboard::single(object.slot));
    let total = u16::try_from(count.to_u64()).unwrap_or(u16::MAX);
    // A single mana has the same prompt as a one-mana combination.
    let prompt = Prompt::new(Purpose::ManaColor)
        .count(total)
        .most(u16::from(total == 1));
    let mut picks = L::Queue::<(Seat, usize), 32>::default();
    let mut added = L::Count::ZERO;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        let chosen = if optional {
            let Some(chosen) =
                choices::optional_mana_color(game, resolution, player, prompt, about)?
            else {
                continue;
            };
            chosen
        } else {
            choices::catalog_among(
                game,
                resolution,
                player,
                ChosenKind::Color,
                prompt,
                about,
                |_| true,
            )?
        };
        let ChosenValue::Color(color) = chosen else {
            unreachable!("an answer among the five colors");
        };
        picks.push((player, color.0.trailing_zeros() as usize))?;
        added = added.checked_add(count).ok_or(Full::here())?;
    }
    for &(player, kind) in picks.as_slice() {
        add(run.game(), player, source, ManaColor::ALL[kind], amount)?;
    }
    Ok(Outcome::of_count(Bitboard::EMPTY, added))
}
