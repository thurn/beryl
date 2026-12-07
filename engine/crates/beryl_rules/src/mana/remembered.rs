//! Mana that remembers ([CR 106.6]): "Some spells or abilities that produce mana restrict how
//! that mana can be spent, have an additional effect that affects the spell or ability that mana
//! is spent on, or create a delayed triggered ability (see rule 603.7a) that triggers when that
//! mana is spent. This doesn't affect the mana's type."
//!
//! Implements: CR 106.6
//!
//! A source whose mana ability makes restricted mana is a class of its own in a payment its
//! restriction accepts, and in no other ([`super::sources::Sources::of`]). Mana that remembers
//! in a pool pays only what its restriction accepts. Spent on a spell, its rider becomes a rule
//! change on that spell, which `beryl_kernel`'s [`State::effect_rules_on`] reads. Everything
//! here is read only in a game whose cards make such mana ([`Capability::RemembersMana`]).
//!
//! [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066

use beryl_card::{AbilityIx, Behavior, Effect, ManaRestriction, ObjectAbility, Players};

use crate::card::{Face, FaceIx, ManaColor, Words};
use crate::continuous::rule_change;
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small};
use crate::replacement::event::Sink;
use beryl_kernel::chosen::ChosenValue;
use beryl_kernel::mana_memory::{RememberedMana, RestrictionId};
use beryl_kernel::reference::{Permanent, Spell};

use crate::state::{Continuous, Derived, Duration, StackEntry, StackItem, State, Subject};
use crate::table::{Capability, GameTable, is_tap_for_mana};

use super::sources::{allowed, can_tap};

/// What a payment is for, as mana whose restriction reads it sees it: the spell it casts, if
/// it casts one, or the permanent whose activated ability it activates.
#[derive(Clone, Copy, Debug)]
pub struct Paying<L: Layout = Small> {
    /// The spell's card and the face it is cast as.
    spell: Option<(L::Card, FaceIx)>,
    /// The spell on the stack, which a rider changes: none while the rules check whether a
    /// card could be cast at all.
    object: Option<Spell<L>>,
    /// For an activated ability of a permanent, the restrictions whose
    /// [`ManaRestriction::abilities`] accept that permanent, a bit per restriction by the
    /// game's number: read as the payment starts, while the permanent is on the battlefield.
    /// The game numbers such restrictions first ([`GameTable::restriction`]).
    abilities: u32,
    /// Whether the spell reads the colors of mana spent to cast it (`Amount::ColorsSpent`), so
    /// that plans spending different colors are different choices ([`super::colors`]).
    colors: bool,
}

impl<L: Layout> Paying<L> {
    /// A payment for no spell: an ability's cost, or one an effect asks for. Restricted mana
    /// pays none of it.
    pub const NOTHING: Paying<L> = Paying {
        spell: None,
        object: None,
        abilities: 0,
        colors: false,
    };

    /// A payment for casting `face` of `card`, which is not yet on the stack.
    pub(crate) fn card(card: L::Card, face: FaceIx) -> Paying<L> {
        Paying {
            spell: Some((card, face)),
            object: None,
            abilities: 0,
            colors: false,
        }
    }

    /// A payment for activating an activated ability of the object in `slot`: in a game whose
    /// cards make no restricted mana, or for an object that is not a permanent, one for
    /// nothing. Mana whose restriction lets it pay for "abilities of colorless Eldrazi" pays
    /// for no ability of an Eldrazi card in a graveyard, which is no permanent.
    #[inline]
    pub fn activating(s: &State<L>, t: &GameTable, slot: L::Slot) -> Paying<L> {
        if !t.can(Capability::RemembersMana) || !s.object(slot).on_battlefield() {
            return Paying::NOTHING;
        }
        abilities_of(s, t, slot)
    }

    /// A payment for casting the card in `slot` as its face `face`, not yet on the stack: in a
    /// game whose cards make no restricted mana, one for nothing, which reads nothing.
    #[inline]
    pub fn casting(s: &State<L>, t: &GameTable, slot: L::Slot, face: FaceIx) -> Paying<L> {
        if !t.can(Capability::RemembersMana) {
            return Paying::NOTHING;
        }
        let (card, face) = s.copiable(slot).turned(t, face).record(t);
        Paying::card(card, face)
    }

    /// A payment for the spell or ability `entry` being cast: in a game whose cards make no
    /// restricted mana, one for nothing, which reads nothing.
    #[inline]
    pub(crate) fn entry(s: &State<L>, t: &GameTable, entry: &StackEntry<L>) -> Paying<L> {
        if !t.can(Capability::RemembersMana) {
            return Paying::colors_of(t, entry, Paying::NOTHING);
        }
        let paying = match entry.item {
            StackItem::Spell { card, face, .. } => Paying {
                spell: Some((card, face)),
                object: entry.spell().and_then(|spell| s.spell(spell)),
                abilities: 0,
                colors: false,
            },
            StackItem::Activated { of } => (of.source)
                .and_then(|source| s.permanent(source))
                .map_or(Paying::NOTHING, |permanent| {
                    abilities_of(s, t, permanent.slot())
                }),
            StackItem::Triggered { .. } => Paying::NOTHING,
        };
        Paying::colors_of(t, entry, paying)
    }

    /// `paying`, marked as a payment for a spell that reads the colors of mana spent to cast
    /// it if `entry` is one. One AND in a game whose cards never read them.
    #[inline]
    fn colors_of(t: &GameTable, entry: &StackEntry<L>, paying: Paying<L>) -> Paying<L> {
        if !t.can_either(Capability::ColorsSpent, Capability::ManaSpent) {
            return paying;
        }
        Paying::reading_colors(t, entry, paying)
    }

    #[cold]
    #[inline(never)]
    fn reading_colors(t: &GameTable, entry: &StackEntry<L>, paying: Paying<L>) -> Paying<L> {
        let colors = matches!(entry.item, StackItem::Spell { card, face, .. }
            if crate::casting::reads_colors_spent(t, card, face)
                || crate::casting::reads_color_spent(t, card, face));
        Paying { colors, ..paying }
    }

    /// Whether the spell paid for reads the colors of mana spent to cast it, so that the
    /// payment's plans differ by the colors they spend.
    #[inline]
    pub(crate) fn reads_colors(&self) -> bool {
        self.colors
    }

    /// Whether restricted mana may pay any of it: a spell, or an ability of a permanent some
    /// restriction accepts, in a game whose cards make such mana. One AND in any other game.
    #[inline]
    pub(crate) fn reads_restrictions(&self, t: &GameTable) -> bool {
        (self.spell.is_some() || self.abilities != 0) && t.can(Capability::RemembersMana)
    }

    /// Whether mana under the restriction the game numbered `restriction` may be spent on it,
    /// whose source had chosen the creature type `chosen_type`
    /// ([`RememberedMana::chosen_type`]).
    #[allow(
        clippy::disallowed_methods,
        reason = "reads the face of the spell the mana was spent on"
    )]
    pub(crate) fn accepts(
        &self,
        t: &GameTable,
        restriction: RestrictionId,
        chosen_type: u8,
    ) -> bool {
        let Some((card, face)) = self.spell else {
            return restriction.index() < 32 && self.abilities & (1 << restriction.index()) != 0;
        };
        let restriction: &ManaRestriction = t.restriction(restriction);
        let spell: &Face = t.def(card).face(face);
        rule_change::accepts(restriction.cast, spell, 0)
            && (!restriction.of_chosen_type
                || t.face_subtypes(card, face).has_creature_type(chosen_type))
    }
}

/// [`Paying::activating`] for the permanent in `slot`: out of line, as only a game whose cards
/// make restricted mana comes here.
#[cold]
#[inline(never)]
fn abilities_of<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> Paying<L> {
    let you = s.controller(slot);
    let mut abilities = 0u32;
    for (i, restriction) in t.restrictions().iter().enumerate() {
        // The game numbers the restrictions that pay for abilities first.
        let Some(filter) = restriction.abilities else {
            break;
        };
        if filter.matches(s, t, slot, you, &Words::NONE) {
            abilities |= 1 << i;
        }
    }
    Paying {
        spell: None,
        object: None,
        abilities,
        colors: false,
    }
}

/// A permanent's mana ability whose mana is restricted, which the solver taps only for a
/// payment its restriction accepts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Restricted<L: Layout = Small> {
    pub(super) slot: L::Slot,
    /// The kinds of mana it makes, a bit per [`ManaColor`].
    pub(super) kinds: u8,
    /// Its restriction, by the game's number.
    pub(crate) restriction: RestrictionId,
    /// The creature type the permanent chose as it entered, by the game's number.
    pub(super) chosen_type: u8,
    /// How much mana the ability makes: "{T}: Add {C}{C}." makes two, each of which floats
    /// as mana that remembers if the payment leaves it unspent.
    pub(super) amount: u8,
}

/// The creature type the permanent in `slot` chose as it entered, by the game's number, as a
/// restriction to "the chosen type" reads it.
pub(super) fn chosen_type<L: Layout>(s: &State<L>, slot: L::Slot) -> u8 {
    match s.chosen(slot) {
        Some(ChosenValue::CreatureType(Some(n))) => n,
        _ => RememberedMana::<L>::NO_TYPE,
    }
}

/// The restricted mana ability of the permanent in `slot`, whose derived characteristics are
/// `d`, if `player` may tap it for mana now, with its place on the face.
fn restricted_ability<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    d: &Derived<L>,
) -> Option<(AbilityIx, &'static beryl_card::Ability)> {
    if !s.definition(slot).facts(t).has_restricted_mana || !can_tap(s, player, slot, d) {
        return None;
    }
    // Its own abilities, which `State::abilities` gives only while it has them.
    s.abilities(t, slot).find_map(|(ability, a)| match ability {
        ObjectAbility::Own(index)
            if is_tap_for_mana(a)
                && a.spend().is_some()
                && allowed(s, t, slot, a, player, || s.words_of(slot)) =>
        {
            Some((index, a))
        }
        ObjectAbility::Own(_)
        | ObjectAbility::Granted(_)
        | ObjectAbility::Merged(..)
        | ObjectAbility::Lent(..) => None,
    })
}

/// The sources of restricted mana a [`Small`] payment considers. One past it is [`Full`].
pub(crate) const RESTRICTED: usize = 4;

/// The restricted source info for `slot` if `player` may tap it for restricted mana now.
#[cold]
#[inline(never)]
pub(super) fn restricted_of_slot<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    d: &Derived<L>,
) -> Option<Restricted<L>> {
    let (_, a) = restricted_ability(s, t, player, slot, d)?;
    Some(Restricted {
        slot,
        kinds: a.produces().colors,
        amount: a.produces().amount,
        restriction: (a.spend())
            .and_then(|r| t.restriction_id(r))
            .expect("numbered"),
        chosen_type: chosen_type(s, slot),
    })
}

/// The permanents `player` controls with a restricted mana ability they may tap now, whatever
/// it would pay for: none in a game whose cards make no restricted mana.
pub(crate) fn restricted_sources<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> Result<L::Queue<Restricted<L>, RESTRICTED>, Full> {
    let mut out: L::Queue<Restricted<L>, RESTRICTED> = Default::default();
    if !t.can(Capability::RemembersMana) {
        return Ok(out);
    }
    let locked = super::sources::locked(s, t, player);
    for (slot, d) in super::sources::controlled(s, player) {
        if !s.definition(slot).facts(t).has_restricted_mana || locked.contains(slot) {
            continue;
        }
        if let Some(r) = restricted_of_slot(s, t, player, slot, d) {
            out.push(r)?;
        }
    }
    Ok(out)
}

/// The mana that remembers in `player`'s pool that `paying` accepts: each entry's place in
/// the pool, its kind as a [`ManaColor`] index, and whether its restriction has a rider.
pub(crate) fn accepted_entries<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    paying: Paying<L>,
) -> L::Queue<(u8, u8, bool), 4> {
    let mut out: L::Queue<(u8, u8, bool), 4> = Default::default();
    if !paying.reads_restrictions(t) {
        return out;
    }
    let entries = s.player(player).remembered_mana().iter();
    for (i, mana) in (0u8..).zip(entries) {
        if paying.accepts(t, mana.restriction, mana.chosen_type)
            && !out.push_if_room((
                i,
                u8::try_from(mana.color.index()).expect("one of six mana kinds"),
                t.restriction(mana.restriction).rider.is_some(),
            ))
        {
            break;
        }
    }
    out
}

/// Whether the restricted mana ability of `permanent` makes `color`, so that tapping it for
/// that mana uses it: for a source whose unrestricted abilities make none.
pub(super) fn makes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    permanent: Permanent<L>,
    color: ManaColor,
) -> Option<(AbilityIx, &'static beryl_card::Ability)> {
    if !t.can(Capability::RemembersMana) {
        return None;
    }
    let slot = permanent.slot();
    let player = s.controller(slot);
    restricted_ability(s, t, player, slot, s.derived(slot))
        .filter(|(_, a)| a.produces().includes(color))
}

/// Adds the mana a restricted mana ability of `source` makes, of the kind
/// `color`, as mana that remembers its restriction and what the restriction reads of the
/// source now (CR 106.6), its costs paid. The ability's whole effect is to add the mana. Each
/// unit it makes is an entry of its own: "{T}: Add {C}{C}." adds two, and the one a payment
/// leaves unspent floats with its restriction.
pub(super) fn add<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    source: Permanent<L>,
    ability: &'static beryl_card::Ability,
    color: ManaColor,
) -> Result<(), Full> {
    crate::coverage::hit(ability);
    debug_assert!(
        matches!(
            ability.body(),
            Behavior::Data(&Effect::AddMana {
                player: Players::You,
                ..
            })
        ),
        "a restricted mana ability only adds mana"
    );
    let restriction = ability.spend().expect("a restricted mana ability");
    let mana = RememberedMana {
        color,
        restriction: t.restriction_id(restriction).expect("numbered"),
        chosen_type: chosen_type(s, source.slot()),
        source: s.definition(source.slot()).record(t).0,
    };
    let player = s.controller(source.slot());
    let source = Some(source.into());
    for _ in 0..ability.produces().amount {
        let added = s.add_remembered_mana(player, source, mana)?;
        sink.note_from(source, added);
    }
    crate::continuous::layers::refresh(s, t, sink)
}

/// Spends the mana that remembers at `index` in `player`'s pool on what `paying` is for. Its
/// rider, if it has one, becomes a rule change on the spell, for as long as the spell stays
/// on the stack (CR 106.6), whose card is the source of the mana.
pub(super) fn spend<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    player: Seat,
    index: usize,
    paying: Paying<L>,
) -> Result<ManaColor, Full> {
    let mana = s.spend_remembered_mana(player, index);
    debug_assert!(
        paying.accepts(t, mana.restriction, mana.chosen_type),
        "mana spent on what its restriction refuses"
    );
    if let (Some(rider), Some(spell)) = (t.restriction(mana.restriction).rider, paying.object) {
        let id = t.rule_id(rider).expect("a rider the game numbered");
        let change = Continuous::Rule(Subject::Object(spell.into()), id);
        s.start_effect(mana.source, change, Duration::Indefinite)?;
    }
    Ok(mana.color)
}
