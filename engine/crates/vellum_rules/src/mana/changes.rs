//! Live mana-changing effects ([`vellum_card::ManaChange`]) applied when a permanent is tapped
//! for mana, and the types of mana a permanent could produce ([CR 106.7]).
//!
//! Implements: CR 106.7, CR 106.12, CR 605.1b, CR 605.4a
//!
//! [CR 106.7]: https://yawgatog.com/resources/magic-rules/#R1067

use std::cell::OnceCell;

use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::ids::{CardId, Seat, SlotId};
use crate::layout::{Layout, Queue};
use crate::objects::linked::exiled_colors;
use crate::replacement::event::Sink;
use crate::state::{ManaEffect, ObjectRef, State};
use crate::table::{Capability, GameTable, ManaFace, has_dynamic_kinds};
use vellum_card::{
    Ability, AbilityKind, Added, Amount, Behavior, CostAction, Filter, Kinds, ManaChange,
    ManaColor, ManaSet, Prompt, Purpose, Tapped, Types, Words,
};
use vellum_kernel::Number as _;
use vellum_kernel::event::Replaces;

use super::KINDS;

/// Maximum mana amount or multiplier tracked in [`MatchingChanges`], matching `Large::ManaSupply`'s
/// `i64::MAX` cap.
const MAX_CHANGE_AMOUNT: u64 = i64::MAX as u64;

/// Additional mana and multipliers contributed by all live mana-changing effects and permanent
/// abilities when a permanent is tapped for mana.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct MatchingChanges<S> {
    /// Fixed additional mana of each kind ([`Added::Of`]).
    pub(super) fixed: [u64; KINDS],
    /// Count of triggered mana abilities that add one mana of any type the tap produced
    /// ([`Added::TypeProduced`]).
    pub(super) type_produced: u64,
    /// Product of all matching [`ManaChange::Multiplies`] replacement effects (1 when none).
    pub(super) multiplier: u64,
    replacements: Vec<(Option<S>, Replacement)>,
}

impl<S> Default for MatchingChanges<S> {
    fn default() -> Self {
        Self {
            fixed: [0; KINDS],
            type_produced: 0,
            multiplier: 1,
            replacements: Vec::new(),
        }
    }
}

/// A replacement of the ability's own production, before triggered mana is added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Replacement {
    Multiply(u8),
    Replace(u8, ManaSet),
}

/// The resulting product. If a threshold effect replaced the original kinds, subsequent
/// multipliers scale the replacement amount.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Product {
    pub(super) mana: Option<ManaSet>,
    pub(super) multiplier: u64,
}

impl Replacement {
    fn apply(self, base: u64, product: Product) -> Option<Product> {
        let amount = product.mana.map_or(base, |mana| u64::from(mana.amount));
        let total = amount.saturating_mul(product.multiplier);
        if total == 0 {
            return None;
        }
        match self {
            Self::Multiply(by) => Some(Product {
                multiplier: product.multiplier.saturating_mul(u64::from(by)),
                ..product
            }),
            Self::Replace(minimum, mana) if total >= u64::from(minimum) => Some(Product {
                mana: Some(mana),
                multiplier: 1,
            }),
            Self::Replace(..) => None,
        }
    }
}

impl<S: SlotId> MatchingChanges<S> {
    pub(super) fn can_replace(&self) -> bool {
        !self.replacements.is_empty()
    }

    /// Applies one effect at a time. [CR 106.12b] says these effects modify
    /// "the mana production event while such an ability is resolving".
    /// See [CR 616.1]: "the affected player chooses one to apply".
    /// See [CR 616.1f]: "taking into account only replacement or prevention effects that
    /// would now be applicable".
    /// See [CR 614.5]: a replacement effect "gets only one opportunity to affect an event".
    ///
    /// [CR 106.12b]: https://yawgatog.com/resources/magic-rules/#R10612b
    /// [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161
    /// [CR 616.1f]: https://yawgatog.com/resources/magic-rules/#R6161f
    /// [CR 614.5]: https://yawgatog.com/resources/magic-rules/#R6145
    pub(super) fn choose<L: Layout<Slot = S>>(
        &self,
        s: &State<L>,
        sink: &mut Sink<L>,
        player: Seat,
        amount: u64,
    ) -> Result<Product, Full> {
        self.choose_from(s, sink, player, amount, &[])
    }

    /// During a manual payment, only orders that let the rest of the cost be paid are offered.
    pub(super) fn choose_from<L: Layout<Slot = S>>(
        &self,
        s: &State<L>,
        sink: &mut Sink<L>,
        player: Seat,
        amount: u64,
        allowed: &[Product],
    ) -> Result<Product, Full> {
        let mut product = Product {
            mana: None,
            multiplier: self.multiplier,
        };
        if self.replacements.is_empty() {
            return Ok(product);
        }
        let mut unused = self.replacements.clone();
        loop {
            let mut candidates = Vec::new();
            for (i, &(_, effect)) in unused.iter().enumerate() {
                if candidates
                    .iter()
                    .any(|&(j, _): &(usize, Product)| unused[j].1 == effect)
                {
                    continue;
                }
                if let Some(next) = effect.apply(amount, product) {
                    candidates.push((i, next));
                }
            }
            if candidates.len() > 1 && !allowed.is_empty() {
                candidates.retain(|&(chosen, product)| {
                    let remaining = unused
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &(_, effect))| (i != chosen).then_some(effect));
                    outcomes(amount, product, remaining)
                        .iter()
                        .any(|p| allowed.contains(p))
                });
            }
            let Some(&(first, next)) = candidates.first() else {
                return Ok(product);
            };
            // Multipliers commute once no threshold effect remains. An inapplicable
            // threshold still matters because multiplying can make it apply.
            let (i, next) = if candidates.len() == 1
                || unused
                    .iter()
                    .all(|&(_, effect)| matches!(effect, Replacement::Multiply(_)))
            {
                (first, next)
            } else {
                let mut options = <L::Queue<Opt<L>, OPTIONS>>::default();
                for &(i, _) in &candidates {
                    let option = unused[i].0.map(Opt::Object);
                    let option = match option {
                        Some(option) if !options.as_slice().contains(&option) => option,
                        _ => Opt::Number(L::Count::try_from_u64(i as u64).ok_or(Full::here())?),
                    };
                    options.push(option)?;
                }
                let d = Decision::options(
                    player,
                    DecisionKind::ChooseObject,
                    options,
                    Prompt::new(Purpose::Replace),
                );
                let choice = crate::replacement::answer(s, sink, &d)?;
                candidates[usize::from(choice.index())]
            };
            unused.remove(i);
            product = next;
        }
    }

    /// All distinct products the affected player can obtain under the same replacement rules.
    pub(super) fn products(&self, amount: u64) -> Vec<Product> {
        let initial = Product {
            mana: None,
            multiplier: self.multiplier,
        };
        if self.replacements.is_empty() {
            return vec![initial];
        }
        outcomes(
            amount,
            initial,
            self.replacements.iter().map(|&(_, effect)| effect),
        )
    }

    /// Total extra mana when the tapped ability produced only `color`.
    pub(super) fn add_for_single_color(&self, color: ManaColor) -> Result<[u64; KINDS], Full> {
        let mut fixed = self.fixed;
        if self.type_produced > 0 {
            let k = color.index();
            fixed[k] = fixed[k]
                .checked_add(self.type_produced)
                .filter(|&n| n <= MAX_CHANGE_AMOUNT)
                .ok_or(Full::here())?;
        }
        Ok(fixed)
    }
}

fn outcomes(
    amount: u64,
    initial: Product,
    effects: impl IntoIterator<Item = Replacement>,
) -> Vec<Product> {
    let mut groups: Vec<(Replacement, usize)> = Vec::new();
    for effect in effects {
        if let Some((_, n)) = groups.iter_mut().find(|(existing, _)| *existing == effect) {
            *n += 1;
        } else {
            groups.push((effect, 1));
        }
    }
    // A linear list: there are few effects, and the engine crates may not use hashed sets.
    let mut seen = Vec::new();
    let mut products = Vec::new();
    product_outcomes(amount, initial, &mut groups, &mut seen, &mut products);
    products
}

/// Identical effects are interchangeable, but each instance can still apply once.
fn product_outcomes(
    amount: u64,
    product: Product,
    groups: &mut [(Replacement, usize)],
    seen: &mut Vec<(Product, Vec<usize>)>,
    products: &mut Vec<Product>,
) {
    let state = (product, groups.iter().map(|&(_, n)| n).collect::<Vec<_>>());
    if seen.contains(&state) {
        return;
    }
    seen.push(state);
    let mut applied = false;
    for i in 0..groups.len() {
        let (effect, count) = groups[i];
        if count > 0
            && let Some(next) = effect.apply(amount, product)
        {
            applied = true;
            groups[i].1 -= 1;
            product_outcomes(amount, next, groups, seen, products);
            groups[i].1 += 1;
        }
    }
    if !applied && !products.contains(&product) {
        products.push(product);
    }
}

/// Looks up the [`ManaChange`] data referenced by a live [`ManaEffect`].
#[inline]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the source card's printed face to look up the ChangeMana instruction data"
)]
pub(super) fn read_mana_change(
    t: &GameTable,
    source: impl CardId,
    effect: ManaEffect,
) -> &'static ManaChange {
    let face = t.def(source).face(effect.face);
    let ability = &face.abilities[effect.ability.index()];
    let Behavior::Data(root) = ability.body() else {
        unreachable!("ManaEffect points to a data ability");
    };
    root.mana_change_at(effect.part)
        .expect("ManaEffect part points to a ChangeMana instruction")
}

/// Whether any live mana-changing effect or permanent ability matches tapping `slot` for mana.
#[cold]
#[inline(never)]
pub(super) fn matches_any<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    let controller = s.controller(slot);
    active(s, t).any(|change| change.applies(s, t, slot, controller))
}

/// The live mana changes shared by the source checks of one payment or priority decision.
pub(super) struct ChangeScan<L: Layout> {
    active: OnceCell<Vec<ActiveChange<L>>>,
}

impl<L: Layout> ChangeScan<L> {
    pub(super) const fn new() -> Self {
        Self {
            active: OnceCell::new(),
        }
    }

    pub(super) fn matching(
        &self,
        s: &State<L>,
        t: &GameTable,
        slot: L::Slot,
    ) -> Result<MatchingChanges<L::Slot>, Full> {
        let active = self.active.get_or_init(|| active(s, t).collect());
        apply(s, t, slot, || active.iter())
    }

    pub(super) fn matches(&self, s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
        let active = self.active.get_or_init(|| active(s, t).collect());
        let controller = s.controller(slot);
        active
            .iter()
            .any(|change| change.applies(s, t, slot, controller))
    }
}

enum TapMatcher<L: Layout> {
    Filter(&'static Filter, Words),
    AttachedTo(L::Slot),
}

/// The filter and the inputs that depend on the effect or permanent that supplies it.
struct ActiveChange<L: Layout> {
    change: &'static ManaChange,
    matcher: TapMatcher<L>,
    controller: Seat,
    printed: Option<&'static Ability>,
    source: Option<L::Slot>,
}

impl<L: Layout> ActiveChange<L> {
    fn applies(&self, s: &State<L>, t: &GameTable, slot: L::Slot, controller: Seat) -> bool {
        if let ManaChange::ReplaceIfAtLeast { min_amount, .. } = self.change {
            let d = s.derived(slot);
            if !d.types.intersects(Types::LAND)
                || (matches!(
                    s.definition(slot).facts(t).mana,
                    ManaFace::Plain { amount, other: false, .. } if amount < *min_amount
                ) && d.supertypes.contains(vellum_card::Supertypes::BASIC)
                    && s.makes_card_mana_with(slot, d))
                || !(*min_amount <= 1 && s.intrinsic_mana(t, slot) != 0
                    || s.abilities(t, slot).any(|(_, ability)| {
                        ability.kind() == AbilityKind::Mana
                            && ability.cost().does(CostAction::Tap)
                            && (ability.produces().amount >= *min_amount
                                || (ability.produces() == ManaSet::NONE
                                    && !ability.product().is_empty()))
                    }))
            {
                return false;
            }
        }
        self.matches_source(s, t, slot, controller)
    }

    fn matches_source(&self, s: &State<L>, t: &GameTable, slot: L::Slot, controller: Seat) -> bool {
        // A multiplier and "whenever you tap" are only of the change's controller's own taps,
        // read before the filter.
        let yours = matches!(
            self.change,
            ManaChange::Multiplies { .. }
                | ManaChange::Adds {
                    tapped: Tapped::Your(_),
                    ..
                }
        );
        if yours && self.controller != controller {
            return false;
        }
        if matches!(self.change, ManaChange::ReplaceIfAtLeast { .. })
            && !s.derived(slot).types.intersects(Types::LAND)
        {
            return false;
        }
        match &self.matcher {
            TapMatcher::Filter(filter, words) => filter.matches(s, t, slot, self.controller, words),
            TapMatcher::AttachedTo(attached) => *attached == slot,
        }
    }
}

fn active<'a, L: Layout>(
    s: &'a State<L>,
    t: &'a GameTable,
) -> impl Iterator<Item = ActiveChange<L>> + 'a {
    let continuous = s.mana_effects().filter_map(move |(card, effect)| {
        let change = read_mana_change(t, card, effect);
        let filter = match change {
            ManaChange::Adds {
                tapped: Tapped::A(filter) | Tapped::Your(filter),
                ..
            }
            | ManaChange::Multiplies { tapped: filter, .. }
            | ManaChange::ReplaceIfAtLeast { tapped: filter, .. } => filter,
            ManaChange::Adds {
                tapped: Tapped::AttachedTo,
                ..
            } => return None,
        };
        Some(ActiveChange {
            change,
            matcher: TapMatcher::Filter(filter, Words::of_changes(effect.colors, effect.lands)),
            controller: effect.controller,
            printed: None,
            source: None,
        })
    });
    let permanents = if s.replacing().is_some_and(Replaces::has_mana_change) {
        s.battlefield()
    } else {
        &[]
    };
    let merges = t.can(Capability::Merges);
    let abilities = permanents
        .iter()
        .copied()
        .filter(move |&slot| merges || s.definition(slot).facts(t).has_mana_change())
        .flat_map(move |slot| s.abilities(t, slot).map(move |(_, a)| (slot, a)))
        .filter_map(move |(slot, a)| {
            let change = a.changes_mana()?;
            let matcher = match change {
                ManaChange::Adds {
                    tapped: Tapped::A(filter) | Tapped::Your(filter),
                    ..
                }
                | ManaChange::Multiplies { tapped: filter, .. }
                | ManaChange::ReplaceIfAtLeast { tapped: filter, .. } => {
                    TapMatcher::Filter(filter, s.words_of(slot))
                }
                ManaChange::Adds {
                    tapped: Tapped::AttachedTo,
                    ..
                } => TapMatcher::AttachedTo(s.object(slot).attached_to()?),
            };
            Some(ActiveChange {
                change,
                matcher,
                controller: s.controller(slot),
                printed: Some(a),
                source: Some(slot),
            })
        });
    continuous.chain(abilities)
}

/// Total additional fixed mana, [`Added::TypeProduced`] triggers, and multipliers contributed by
/// all live mana-changing effects and permanent abilities when `slot` is tapped for mana
/// ([CR 106.12]): "To 'tap [a permanent] for mana' is to activate a mana ability of that
/// permanent that includes the {T} symbol in its activation cost."
/// Under [CR 106.12a], a matching ability "triggers whenever such a mana ability resolves and
/// produces mana or the specified type of mana."
///
/// [CR 106.12]: https://yawgatog.com/resources/magic-rules/#R10612
/// [CR 106.12a]: https://yawgatog.com/resources/magic-rules/#R10612a
#[cold]
#[inline(never)]
pub(super) fn matching<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Result<MatchingChanges<L::Slot>, Full> {
    apply(s, t, slot, || active(s, t))
}

fn apply<L: Layout, I: IntoIterator<Item = impl std::borrow::Borrow<ActiveChange<L>>>>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    active: impl Fn() -> I,
) -> Result<MatchingChanges<L::Slot>, Full> {
    let controller = s.controller(slot);
    let mut out = MatchingChanges::default();
    for change in active() {
        let change = change.borrow();
        if !change.matches_source(s, t, slot, controller) {
            continue;
        }
        if let Some(a) = change.printed {
            crate::coverage::hit(a);
        }
        match *change.change {
            ManaChange::Adds { added, .. } => record_added(&mut out, added)?,
            ManaChange::ReplaceIfAtLeast {
                min_amount,
                replacement,
                ..
            } => {
                out.replacements
                    .push((change.source, Replacement::Replace(min_amount, replacement)));
            }
            ManaChange::Multiplies { by, .. } => {
                out.multiplier = out.multiplier.saturating_mul(u64::from(by));
            }
        }
    }
    if out.can_replace() && out.multiplier != 1 {
        out.multiplier = 1;
        out.replacements
            .extend(active().into_iter().filter_map(|change| {
                let change = change.borrow();
                let ManaChange::Multiplies { by, .. } = *change.change else {
                    return None;
                };
                change
                    .matches_source(s, t, slot, controller)
                    .then_some((change.source, Replacement::Multiply(by)))
            }));
    }
    Ok(out)
}

fn record_added<S>(out: &mut MatchingChanges<S>, added: Added) -> Result<(), Full> {
    match added {
        Added::Of(mana) => {
            let k = mana.colors.trailing_zeros() as usize;
            out.fixed[k] = out.fixed[k]
                .checked_add(u64::from(mana.amount))
                .filter(|&n| n <= MAX_CHANGE_AMOUNT)
                .ok_or(Full::here())?;
        }
        Added::TypeProduced => {
            out.type_produced = out
                .type_produced
                .checked_add(1)
                .filter(|&n| n <= MAX_CHANGE_AMOUNT)
                .ok_or(Full::here())?;
        }
    }
    Ok(())
}

/// The kinds of mana `slot`'s intrinsic or simple tap-for-mana abilities make when live mana
/// changes moved it out of `sources::source`, for standalone priority activations.
#[cold]
#[inline(never)]
pub(super) fn standalone_kinds<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    d: &crate::state::Derived<L>,
) -> u8 {
    if !super::sources::can_tap(s, player, slot, d) {
        return 0;
    }
    let mut kinds = s.intrinsic_mana(t, slot);
    for (ability, a) in s.abilities(t, slot) {
        let words = s.ability_words(slot, ability);
        if crate::table::is_simple(a) && super::sources::allowed(s, t, slot, a, player, || words) {
            if has_dynamic_kinds(a) {
                kinds |= dynamic_kinds(s, t, slot, a, &words);
            } else {
                kinds |= a.produces().colors;
            }
        }
    }
    kinds
}

/// Whether `player` may activate a mana ability of the permanent in `slot` now (see
/// [CR 602.5](https://yawgatog.com/resources/magic-rules/#R6025)): "A player can't begin to
/// activate an ability that's prohibited from being activated." Its "Activate only if you
/// control" and its "Activate only if [condition]" ([`Ability::condition`]) are read through
/// the words `words` returns, the second out of line, since only a game with such a card reads
/// one. The words are read only for an ability with one of the two, since most mana abilities
/// have neither.
#[inline]
pub(super) fn allowed<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    a: &Ability,
    player: Seat,
    words: impl FnOnce() -> Words,
) -> bool {
    let (only_if_you_control, condition) = (a.only_if_you_control(), a.condition());
    if only_if_you_control.is_none() && condition.is_none() {
        return true;
    }
    let words = words();
    only_if_you_control.is_none_or(|f| {
        s.battlefield()
            .iter()
            .any(|&other| s.controller(other) == player && f.matches(s, t, other, player, &words))
    }) && condition
        .is_none_or(|condition| crate::interpret::holds_for_source(s, t, slot, condition, words))
}

/// The current kinds of a single-term mana ability with dynamic kinds ([`has_dynamic_kinds`]).
#[cold]
#[inline(never)]
pub(super) fn dynamic_kinds<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    a: &Ability,
    words: &Words,
) -> u8 {
    let [term] = a.product() else {
        return 0;
    };
    match term.kinds {
        Kinds::CouldProduce(filter) => could_produce(s, t, s.controller(slot), filter, words),
        Kinds::ColorsOfExiledWithThis => exiled_colors(s, t, s.object_ref(slot)),
        Kinds::Fixed(_) => 0,
    }
}

/// The union of mana types that permanents matching `filter` (evaluated for `controller` with
/// `words`) could produce ([CR 106.7]), ignoring costs and tapped state and reading only
/// abilities of the permanents themselves (not `ManaChange::Adds` triggers). Abilities whose
/// own product is [`Kinds::CouldProduce`] start empty and are iterated to their least fixed
/// point in at most six rounds.
///
/// [CR 106.7]: https://yawgatog.com/resources/magic-rules/#R1067
#[cold]
#[inline(never)]
pub(super) fn could_produce<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    controller: Seat,
    filter: &Filter,
    words: &Words,
) -> u8 {
    let battlefield = s.battlefield();
    let mut known = vec![0u8; battlefield.len()];
    let mut has_dynamic = false;
    for (i, &slot) in battlefield.iter().enumerate() {
        let mut kinds = s.intrinsic_mana(t, slot);
        for (ability, a) in s.abilities(t, slot) {
            if a.kind() != AbilityKind::Mana {
                continue;
            }
            for term in a.product() {
                let amount = if let Amount::Fixed(n) = term.amount {
                    n
                } else {
                    crate::interpret::amount_through(
                        s,
                        t,
                        slot,
                        term.amount,
                        Some(s.ability_words(slot, ability)),
                    )
                    .unwrap_or(1)
                };
                if amount == 0 {
                    continue;
                }
                match term.kinds {
                    Kinds::Fixed(bits) => kinds |= bits,
                    Kinds::ColorsOfExiledWithThis => {
                        kinds |= exiled_colors(s, t, s.object_ref(slot));
                    }
                    Kinds::CouldProduce(_) => has_dynamic = true,
                }
            }
        }
        known[i] = kinds;
    }
    if has_dynamic {
        for _ in 0..KINDS {
            let mut changed = false;
            for (i, &slot) in battlefield.iter().enumerate() {
                let mut added = 0u8;
                let slot_controller = s.controller(slot);
                for (ability, a) in s.abilities(t, slot) {
                    if a.kind() != AbilityKind::Mana {
                        continue;
                    }
                    for term in a.product() {
                        let Kinds::CouldProduce(sub_filter) = term.kinds else {
                            continue;
                        };
                        let slot_words = s.ability_words(slot, ability);
                        let amount = if let Amount::Fixed(n) = term.amount {
                            n
                        } else {
                            crate::interpret::amount_through(
                                s,
                                t,
                                slot,
                                term.amount,
                                Some(slot_words),
                            )
                            .unwrap_or(1)
                        };
                        if amount == 0 {
                            continue;
                        }
                        for (j, &other) in battlefield.iter().enumerate() {
                            if known[j] != 0
                                && sub_filter.matches(s, t, other, slot_controller, &slot_words)
                            {
                                added |= known[j];
                            }
                        }
                    }
                }
                if known[i] | added != known[i] {
                    known[i] |= added;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    let mut out = 0u8;
    for (j, &slot) in battlefield.iter().enumerate() {
        if known[j] != 0 && filter.matches(s, t, slot, controller, words) {
            out |= known[j];
        }
    }
    out
}

/// Appends non-zero entries of `extra` onto `terms` starting at `fixed_start`, merging into an
/// existing non-uniform single-kind term in `terms[fixed_start..*count]` where present.
pub(super) fn append_extra_mana<M: vellum_kernel::UnsignedNumber>(
    terms: &mut [super::rich::EvaluatedTerm<M>; 8],
    fixed_start: usize,
    count: &mut usize,
    extra: [u64; KINDS],
) -> Result<(), Full> {
    for (k, &n) in extra.iter().enumerate() {
        if n == 0 {
            continue;
        }
        let amount = M::try_from_u64(n).ok_or(Full::here())?;
        let mask = 1u8 << k;
        if let Some(existing) = terms[fixed_start..*count]
            .iter_mut()
            .find(|t| t.kinds == mask && !t.uniform)
        {
            existing.amount = existing.amount.checked_add(amount).ok_or(Full::here())?;
        } else {
            if *count >= terms.len() {
                return Err(Full::here());
            }
            terms[*count] = super::rich::EvaluatedTerm {
                kinds: mask,
                amount,
                uniform: false,
            };
            *count += 1;
        }
    }
    Ok(())
}

/// Adds `extra` mana from live mana-changing effects ([CR 605.1b]) to `player`'s pool in the
/// current event group ([CR 605.4a]): "A triggered mana ability doesn't go on the stack, so it
/// can't be targeted, countered, or otherwise responded to. Rather, it resolves immediately
/// after the mana ability that triggered it, without waiting for priority."
///
/// [CR 605.1b]: https://yawgatog.com/resources/magic-rules/#R6051b
/// [CR 605.4a]: https://yawgatog.com/resources/magic-rules/#R6054a
#[cold]
#[inline(never)]
pub(super) fn add_extra<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    source: impl Into<ObjectRef<L>>,
    player: Seat,
    extra: [u64; KINDS],
) -> Result<(), Full> {
    let source = Some(source.into());
    for (k, &n) in extra.iter().enumerate() {
        if n > 0 {
            let amount = L::Mana::try_from_u64(n).ok_or(Full::here())?;
            let added = s.add_mana(player, source, ManaColor::ALL[k], amount)?;
            sink.note_from(source, added);
        }
    }
    Ok(())
}
