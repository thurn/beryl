//! Splice ([CR 702.47]): cards revealed from their caster's hand as a spell is cast, whose
//! rules text the spell gains, paying each card's splice cost as an additional cost.
//!
//! [CR 702.47]: https://yawgatog.com/resources/magic-rules/#R70247
//!
//! A card with splice lists [`vellum_card::Ability::splice_onto`], a static ability that works
//! in the hand. As a spell is cast, once it is on the stack and before its modes and targets
//! (see CR 601.2b), its caster may pick cards from their hand one at a time
//! ([`CastStep::Splice`], [`Purpose::Splice`]) among those whose splice accepts the spell, whose
//! text can have its targets chosen now and whose cost can be paid with the rest
//! ([`candidates`]). Each card picked is revealed and remembered on the spell
//! ([`Memo::Spliced`]), in the order picked. Its splice cost adds to the spell's total cost
//! ([`add_costs`]), its targets follow the spell's own ([`target_spec`]), and its spell
//! ability runs after the spell's own as the spell resolves ([`resolve`]). The memos leave
//! with the spell ([CR 702.47e]): "The spell loses any splice changes once it leaves the
//! stack for any reason." A copy of the spell copies them ([`copy`]), as it copies every
//! choice made for the spell (see CR 707.10).
//!
//! All of it runs only in a game with a card with splice ([`Capability::Splice`]).
//!
//! [CR 702.47e]: https://yawgatog.com/resources/magic-rules/#R70247e
//!
//! Implements: CR 702.47

use vellum_card::{Ability, ManaCost, Prompt, Purpose, SpecIx, TargetSpec};
use vellum_kernel::memos::Memo;

use crate::bitboard::Bitboard;
use crate::card::Flow;
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::filter::Evaluate as _;
use crate::fixed::Full;
use crate::game::Game;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Sink;
use crate::resolution::Resolution;
use crate::state::{
    CastKind, Casting, DamageShares, StackEntry, StackItem, State, Target, TargetPlace,
    TargetPlaces, Zone, ZoneKey, placed,
};
use crate::table::{Capability, GameTable};

use super::costs::{Payability, total_cost};
use super::steps::top;
use super::targets::{Itself, targetable};

/// The card spliced onto the spell in `slot` `n`th, counting from 0, if there is one.
fn spliced_at<L: Layout>(s: &State<L>, slot: L::Slot, n: usize) -> Option<L::Card> {
    s.memos(slot)
        .iter()
        .filter_map(|memo| {
            if let Memo::Spliced(card) = memo {
                Some(card)
            } else {
                None
            }
        })
        .nth(n)
}

/// The cards spliced onto the spell in `slot`, in the order they were spliced.
fn spliced<L: Layout>(s: &State<L>, slot: L::Slot) -> impl Iterator<Item = L::Card> + '_ {
    (0..).map_while(move |n| spliced_at(s, slot, n))
}

/// The spell ability and the splice of the printed face of `card`, a card with splice. The
/// rules text a spliced card adds is its spell ability (see CR 702.47a).
#[allow(
    clippy::disallowed_methods,
    reason = "a card in a hand, and the text it adds, are its printed face"
)]
fn text_of<L: Layout>(t: &GameTable, card: L::Card) -> Option<(&'static Ability, ManaCost)> {
    let face = t.def(card).front();
    let (_, cost) = face.abilities.iter().find_map(Ability::splice)?;
    Some((face.spell_ability()?, cost))
}

/// Whether the spell in `slot` has any card spliced onto it. One AND in a game with no card
/// with splice.
#[inline]
pub(crate) fn has_spliced<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    t.can(Capability::Splice) && spliced(s, slot).next().is_some()
}

/// Whether the text of a card spliced onto the spell `entry` may ask its controller a question
/// as it resolves, so that the spell's resolution can pause (see CR 702.47b: the effects of
/// the main spell happen first, then each spliced card's).
pub(crate) fn text_may_ask<L: Layout>(s: &State<L>, t: &GameTable, entry: &StackEntry<L>) -> bool {
    let Some(spell) = entry.spell() else {
        return false;
    };
    spliced(s, spell.slot).any(|card| text_of::<L>(t, card).is_some_and(|(text, _)| text.asks()))
}

/// The cards in the hand of the player casting `c` that they may splice onto its spell now
/// ([CR 702.47a]): "You may reveal this card from your hand as you cast a [quality] spell."
/// One whose splice accepts the spell; not one already spliced onto it ([CR 702.47b]): "You
/// can’t splice any one card onto the same spell more than once." The spell remembers which
/// card each memo is of, so of several copies of one card in the hand, as many can be spliced
/// as there are. Not one whose text can't have its targets chosen ([CR 702.47b]): "You can’t
/// choose to use a splice ability if you can’t make the required choices (targets, etc.) for
/// that card’s rules text." And not one whose cost can't be paid with the spell's and the
/// cards' already spliced (see CR 601.2f), so the casting can always be completed. A card
/// whose text is modal is never offered: its modes would be chosen apart from the spell's.
///
/// [CR 702.47a]: https://yawgatog.com/resources/magic-rules/#R70247a
/// [CR 702.47b]: https://yawgatog.com/resources/magic-rules/#R70247b
#[allow(
    clippy::disallowed_methods,
    reason = "a card in a hand has the abilities of its printed face"
)]
fn candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<Bitboard<L::Slot>, Full> {
    let entry = top(s);
    let StackItem::Spell { object, .. } = entry.item else {
        return Ok(Bitboard::EMPTY);
    };
    if !matches!(c.kind, CastKind::Spell { .. }) || entry.ability_in(t).is_none() {
        return Ok(Bitboard::EMPTY);
    }
    let player = c.player;
    let hand = s.zone(ZoneKey::Of(player, Zone::Hand));
    let mut found = Bitboard::EMPTY;
    for slot in hand.sorted(|slot| slot) {
        let Some((quality, _)) = s
            .copiable(slot)
            .face(t)
            .abilities
            .iter()
            .find_map(Ability::splice)
        else {
            continue;
        };
        let (card, _) = s.definition(slot).record(t);
        let Some((text, _)) = text_of::<L>(t, card) else {
            continue;
        };
        // The spell remembers which card it was spliced with, not which copy: copies of one
        // card are alike to splice, so as many of them as were spliced are passed over, from the
        // first in the hand, and each copy is spliced at most once.
        let earlier = hand.filter(|other| other < slot && s.definition(other).record(t).0 == card);
        let used = spliced(s, object.slot).filter(|&c| c == card).count();
        if usize::try_from(earlier.count()).unwrap_or(usize::MAX) < used
            || text.modes().is_some()
            || !quality.matches(s, t, object.slot, player, &s.words_of(object.slot))
            || !targetable(s, t, Some(text), player, Itself::top(entry), 0, None)
        {
            continue;
        }
        let mut trial = s.clone();
        trial.remember(object.slot, Memo::Spliced(card))?;
        let trial_entry = top(&trial);
        let cost = total_cost(&trial, t, trial_entry, c)?;
        if Payability::of(&trial, t, trial_entry).covers(&trial, t, c, trial_entry, cost)? {
            found.insert(slot);
        }
    }
    Ok(found)
}

/// Whether the casting `c` asks which cards to splice onto its spell: there is one it may
/// splice ([`candidates`]). Out of line: only a game with a card with splice comes here.
#[cold]
#[inline(never)]
pub(super) fn asks<L: Layout>(s: &State<L>, t: &GameTable, c: &Casting<L>) -> Result<bool, Full> {
    Ok(!candidates(s, t, c)?.is_empty())
}

/// The question of [`crate::state::CastStep::Splice`]: the next card to splice, or the end,
/// option 0 ([`Purpose::Splice`]).
#[cold]
#[inline(never)]
pub(super) fn decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<Decision<L>, Full> {
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    list.push(Opt::Done)?;
    for slot in candidates(s, t, c)?.sorted(|slot| slot) {
        list.push(Opt::Object(slot))?;
    }
    Ok(Decision::options(
        c.player,
        DecisionKind::ChooseUpTo,
        list,
        Prompt::new(Purpose::Splice),
    ))
}

/// Splices the card the answer to [`decision`] picked, if it picked one: the spell remembers
/// it, and it is revealed to every player ([CR 702.47a]): "You may reveal this card from your
/// hand". It stays in its owner's hand. Returns whether a card was picked.
///
/// [CR 702.47a]: https://yawgatog.com/resources/magic-rules/#R70247a
#[cold]
#[inline(never)]
pub(super) fn choose<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    c: &Casting<L>,
    option: Option<Opt<L>>,
    object: Option<L::Slot>,
) -> Result<bool, Full> {
    let ((Some(Opt::Object(slot)), _) | (None, Some(slot))) = (option, object) else {
        return Ok(false);
    };
    let spell = top(s).spell().expect("a spell being cast").slot;
    let (card, _) = s.definition(slot).record(t);
    s.remember(spell, Memo::Spliced(card))?;
    #[allow(
        clippy::disallowed_methods,
        reason = "a card in a hand has the abilities of its printed face"
    )]
    if let Some(ability) = t
        .def(card)
        .front()
        .abilities
        .iter()
        .find(|a| a.splice().is_some())
    {
        crate::coverage::hit(ability);
    }
    s.reveal(sink, c.player, slot);
    Ok(true)
}

/// `cost`, the spell in `slot`'s cost, with the splice cost of each card spliced onto it
/// added ([CR 702.47a]): "you pay [cost] as an additional cost to cast that spell."
///
/// [CR 702.47a]: https://yawgatog.com/resources/magic-rules/#R70247a
#[cold]
#[inline(never)]
pub(super) fn add_costs<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    cost: vellum_card::ManaCost<u64>,
) -> vellum_card::ManaCost<u64> {
    spliced(s, slot).fold(cost, |cost, card| {
        let Some((_, splice)) = text_of::<L>(t, card) else {
            return cost;
        };
        cost.map_generic(|_| 0u8)
            .plus(splice)
            .map_generic(|generic| cost.generic.saturating_add(u64::from(generic)))
    })
}

/// The number of target specs of the spell `entry`'s own text: its spell ability's, or those
/// of its chosen modes.
fn own_specs<L: Layout>(s: &State<L>, t: &GameTable, entry: &StackEntry<L>) -> usize {
    let Some(ability) = entry.ability_in(t) else {
        return 0;
    };
    match (ability.modes(), entry.spell()) {
        (Some(modal), Some(spell)) => modal
            .chosen(s.spell_modes(spell.slot))
            .map(|mode| mode.targets.len())
            .sum(),
        _ => ability.targets().len(),
    }
}

/// The target spec at `spec` of the spell `entry`, counting past the specs of its own text
/// into those of the cards spliced onto it, in the order they were spliced: the targets of a
/// spliced card's text are chosen after the spell's own, as one list (see CR 601.2c). `None`
/// past the last.
pub(crate) fn target_spec<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    spec: SpecIx,
) -> Option<&'static TargetSpec> {
    let spell = entry.spell()?;
    let mut left = spec.index().checked_sub(own_specs(s, t, entry))?;
    for card in spliced(s, spell.slot) {
        let (text, _) = text_of::<L>(t, card)?;
        let targets = text.targets();
        if let Some(found) = targets.get(left) {
            return Some(found);
        }
        left -= targets.len();
    }
    None
}

/// Whether `target`, a target of a card spliced onto the spell `entry`, is still legal as the
/// spell resolves (see CR 608.2b).
pub(crate) fn still_legal<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    target: Target<L>,
) -> bool {
    target_spec(s, t, entry, target.spec())
        .is_some_and(|spec| super::still_legal_for_spec(s, t, entry, spec, target))
}

/// Resolves a spell with cards spliced onto it: its own text, then each spliced card's text in
/// the order they were spliced ([CR 702.47b]): "choose the order in which their effects will
/// happen. The effects of the main spell must happen first." The spell is the source of each
/// ([CR 702.47c]): "Text gained by the spell that refers to a card by name refers to the spell
/// on the stack, not the card from which the text was copied." Each part sees only its own
/// targets, numbered from its own first spec. The spell was countered as it began to resolve
/// only if all of its targets, its own and the spliced cards', were illegal ([CR 702.47d]):
/// "Note that a spell with one or more targets won’t resolve if all of its targets are illegal
/// on resolution." Otherwise a part's illegal targets are only not affected by it (see
/// CR 608.2b).
///
/// [CR 702.47b]: https://yawgatog.com/resources/magic-rules/#R70247b
/// [CR 702.47c]: https://yawgatog.com/resources/magic-rules/#R70247c
/// [CR 702.47d]: https://yawgatog.com/resources/magic-rules/#R70247d
#[cold]
#[inline(never)]
pub(crate) fn resolve<'a, L: Layout>(
    game: &mut Game<'a, L>,
    resolution: &mut Resolution<'a, L>,
    own: impl FnOnce(&mut Game<'a, L>, &mut Resolution<'a, L>) -> Flow,
) -> Flow {
    let spell = resolution.entry.spell().expect("a spell with splice").slot;
    let main = resolution.ability;
    let targets = std::mem::take(&mut resolution.entry.targets);
    let legal = std::mem::take(&mut resolution.legal);
    let shares = std::mem::take(&mut resolution.damage_shares);
    let mut from = own_specs(game.state, game.table, &resolution.entry);
    take_part(resolution, targets.as_slice(), &legal, &shares, 0, from);
    own(game, resolution)?;
    let mut picked = 0;
    while let Some(card) = spliced_at(game.state, spell, picked) {
        picked += 1;
        let Some((text, _)) = text_of::<L>(game.table, card) else {
            continue;
        };
        let to = from + text.targets().len();
        take_part(resolution, targets.as_slice(), &legal, &shares, from, to);
        from = to;
        resolution.ability = text;
        resolution.mode_specs = Some(text.targets());
        resolution.text_of = Some((card, crate::card::FaceIx::FRONT));
        let flow = crate::interpret::resolve_own(game, resolution);
        resolution.ability = main;
        resolution.text_of = None;
        resolution.mode_specs = None;
        flow?;
    }
    Ok(())
}

/// Gives `resolution` the targets of `targets` whose specs are in `from..to`, renumbered from
/// 0, with which of them are legal and their damage shares.
fn take_part<L: Layout>(
    resolution: &mut Resolution<'_, L>,
    targets: &[Target<L>],
    legal: &TargetPlaces<L>,
    shares: &DamageShares<L>,
    from: usize,
    to: usize,
) {
    resolution.entry.targets.clear();
    resolution.legal = TargetPlaces::default();
    resolution.damage_shares = DamageShares::default();
    for (place, target) in placed(targets) {
        let spec = target.spec().index();
        if !(from..to).contains(&spec) {
            continue;
        }
        let local_place = TargetPlace::new(resolution.entry.targets.len());
        let share = shares.get(place);
        if share != 0 {
            resolution.damage_shares.record(local_place, share);
        }
        if legal.contains(place) {
            resolution.legal.insert(local_place);
        }
        let local = SpecIx::new(u8::try_from(spec - from).expect("a spec within one text"));
        resolution
            .entry
            .targets
            .push_bounded(target.with_spec(local));
    }
}

/// Has the copy in `to` remember the cards spliced onto the spell in `from`, which it copies
/// (see CR 707.10): "A copy of a spell or ability copies both the characteristics of the
/// spell or ability and all decisions made for it".
#[cold]
#[inline(never)]
pub(crate) fn copy<L: Layout>(s: &mut State<L>, from: L::Slot, to: L::Slot) -> Result<(), Full> {
    let mut i = 0;
    while let Some(card) = spliced_at(s, from, i) {
        s.remember(to, Memo::Spliced(card))?;
        i += 1;
    }
    Ok(())
}
