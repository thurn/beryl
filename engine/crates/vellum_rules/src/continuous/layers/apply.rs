//! What one continuous effect does as its layer applies: the change it makes to each
//! permanent it applies to. Which permanents those are is in [`members`], and what the
//! effect reads of the layers before it is in [`reads`].
//!
//! Implements: CR 205.1a, CR 305.7, CR 613.4

mod filtering;
mod members;
mod reads;

use vellum_kernel::derive::Rederive;
use vellum_kernel::static_ability::{self, GraveyardScope};

use vellum_card::mana::devotion_symbols;
use vellum_card::{Amount, Modification, Words, Zone};

use crate::bitboard::Bitboard;
use crate::card::Objects;
use crate::card::{BasicLandTypes, Colors, Keywords, Types};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{AbilityMask, Derived, GrantRow, GrantSource, LayerChange};
use crate::table::GameTable;
use filtering::passes;

pub(crate) use filtering::filter_reads;
pub(super) use members::{emblem_members, holds_after_layers, holds_from_base, static_members};
pub(super) use reads::{amount_reads, existence_reads};

/// Who reads a static ability as its layer applies: the controller of its permanent as the
/// layers so far left it ("you", see [CR 109.5]: "For a static ability, this is the current
/// controller of the object it's on"), and the text changes its color words and subtypes are
/// read through ([`vellum_kernel::State::words_of`]), and where that permanent is on the
/// battlefield, for the counters on it that an amount counts (none for an emblem's ability).
///
/// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
#[derive(Clone, Copy)]
pub(super) struct Reader {
    pub(super) you: Seat,
    pub(super) words: Words,
    pub(super) at: Option<usize>,
}

/// Applies `change` to each permanent in `members`, in battlefield order. One change to
/// each member commutes with the others, so the order is nothing to the results.
///
/// `by` reads the static ability the change is part of, for an amount the change reads ([`LayerChange::Read`]):
/// read once, unless it is the mana value of each permanent it changes
/// ([`static_ability::reads_each`]). `granter` is where the effect comes from, which a
/// change that grants an ability records in its row of the table of grants ([`grant`]).
///
/// [`Full`] if a removal of abilities had no place in a member's mask, or a grant no place
/// in the table of grants.
pub(super) fn apply_to_members<L: Layout>(
    s: &mut Rederive<'_, L>,
    t: &GameTable,
    members: Bitboard<L::Slot>,
    source: L::Card,
    change: LayerChange<L>,
    by: Option<Reader>,
    granter: Option<GrantSource<L>>,
) -> Result<(), Full> {
    if members.is_empty() {
        return Ok(());
    }
    if let LayerChange::Grant(index, _) = change {
        let row = GrantRow {
            card: source,
            grant: index,
            source: granter.expect("a grant has an effect that supplied it"),
        };
        return grant(s, members, row);
    }
    if let LayerChange::Lend {
        face,
        ability,
        part,
    } = change
    {
        let Some(GrantSource::Permanent(lender)) = granter else {
            unreachable!("a lending effect is a static ability of a permanent");
        };
        let lent_ix = super::granted::lent_index::<L>(t, source, face, ability, part);
        return grant(s, members, GrantRow::lent(source, lender, lent_ix));
    }
    let each = reads_each::<L>(t, source, change);
    let change = settle(s, t, source, change, by)?;
    let mut applied = Ok(());
    for_each_member(s, members, |s, i| {
        let change = if each {
            read(s, t, source, change, by, Some(s.battlefield()[i]))?
        } else {
            change
        };
        applied = applied.and(apply(s, t, i, change));
        Ok(())
    })?;
    applied
}

/// Calls `f` with the battlefield position of each permanent in `members`, in battlefield
/// order, until it fails. The positions come from each member's own record of its place
/// ([`vellum_kernel::State::battlefield_position`]), so a change that reaches a few of many
/// permanents tests only those. A battlefield of more permanents than [`Positions`] holds
/// is searched position by position instead.
fn for_each_member<L: Layout>(
    s: &mut Rederive<'_, L>,
    members: Bitboard<L::Slot>,
    mut f: impl FnMut(&mut Rederive<'_, L>, usize) -> Result<(), Full>,
) -> Result<(), Full> {
    if s.battlefield().len() > Positions::MAX {
        for i in 0..s.battlefield().len() {
            if members.contains(s.battlefield()[i]) {
                f(s, i)?;
            }
        }
        return Ok(());
    }
    // Setting a bit per member gives the same mask in any order.
    let positions = members.fold(Positions::default(), |mut positions, slot| {
        if let Some(i) = s.battlefield_position(slot) {
            positions.insert(i);
        }
        positions
    });
    for i in positions {
        f(s, i)?;
    }
    Ok(())
}

/// A set of battlefield positions below [`Positions::MAX`], read lowest first.
#[derive(Default)]
struct Positions([u64; 4]);

impl Positions {
    const MAX: usize = 256;

    fn insert(&mut self, i: usize) {
        self.0[i >> 6] |= 1 << (i & 63);
    }
}

impl Iterator for Positions {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        let (w, word) = self
            .0
            .iter_mut()
            .enumerate()
            .find(|(_, word)| **word != 0)?;
        let bit = word.trailing_zeros() as usize;
        *word &= *word - 1;
        Some(w * 64 + bit)
    }
}

/// Adds `row` to the table of grants, for an effect that grants an ability as its layer 6
/// change applies, and gives its bit to each permanent in `members` (see [CR 613.1f]):
/// "Layer 6: Ability-adding effects, keyword counters, ability-removing effects, and effects
/// that say an object can't have an ability are applied." The rows are written in the order
/// the changes apply, so an effect that removes abilities later clears the bits of those
/// before it and none after. [`Full`] if the table has no place for the row.
///
/// Out of line: only a game with a card that grants an ability comes here.
///
/// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
#[inline(never)]
fn grant<L: Layout>(
    s: &mut Rederive<'_, L>,
    members: Bitboard<L::Slot>,
    row: GrantRow<L>,
) -> Result<(), Full> {
    let k = s.add_grant(row)?;
    for_each_member(s, members, |s, i| {
        let d = &mut s.results()[i];
        // `add_grant` gives no place past the mask's width.
        d.granted = d.granted.with_row(k).ok_or(Full::here())?;
        Ok(())
    })
}

/// Whether `change` is a part of a static ability whose amounts read each permanent it
/// changes ([`static_ability::reads_each`]).
#[allow(
    clippy::disallowed_methods,
    reason = "reads a static ability by the card, face and place its layer change recorded"
)]
fn reads_each<L: Layout>(t: &GameTable, source: L::Card, change: LayerChange<L>) -> bool {
    let LayerChange::Read {
        face,
        ability,
        part,
        ..
    } = change
    else {
        return false;
    };
    t.def(source).face(face).abilities[ability.index()]
        .layer()
        .is_some_and(|spec| static_ability::reads_each(spec, part))
}

/// `change` with any amount it reads ([`LayerChange::Read`]) read now by `by`, which reads
/// the static ability the change is part of: what it does to each permanent it applies to.
pub(super) fn settle<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    source: L::Card,
    change: LayerChange<L>,
    by: Option<Reader>,
) -> Result<LayerChange<L>, Full> {
    match change {
        // One that reads each permanent is read as it changes each: what it does depends on
        // nothing the layers change, a permanent's mana value.
        LayerChange::Read { .. } if reads_each::<L>(t, source, change) => Ok(change),
        LayerChange::Read { .. } => read(s, t, source, change, by, None),
        // A static ability's "you control" names its permanent's controller as layer 2 has
        // it so far ([CR 613.1b]): "Layer 2: Control-changing effects are applied." So
        // whoever gains control of Control Magic gains control of the creature it enchants.
        //
        // [CR 613.1b]: https://yawgatog.com/resources/magic-rules/#R6131b
        LayerChange::Control(_) if let Some(by) = by => Ok(LayerChange::Control(by.you)),
        change @ (LayerChange::Control(_)
        | LayerChange::AddTypes(_)
        | LayerChange::AddSupertypes(_)
        | LayerChange::RemoveTypes(_)
        | LayerChange::SetTypes(_)
        | LayerChange::AddSubtype(_)
        | LayerChange::SetLandTypes(_)
        | LayerChange::AddKeywords(_)
        | LayerChange::Grant(..)
        | LayerChange::SetColors(_)
        | LayerChange::AddColors(_)
        | LayerChange::LoseAllAbilities
        | LayerChange::LoseAbility(_)
        | LayerChange::DefinedPower(_)
        | LayerChange::SetBasePt(..)
        | LayerChange::ModifyPt(..)
        | LayerChange::SwitchPt
        | LayerChange::SetSubtype(_)
        | LayerChange::DefinedPt(..)
        | LayerChange::AddProtection(_)
        | LayerChange::GrantEscape
        | LayerChange::GrantRetrace
        | LayerChange::AddEveryCreatureType
        | LayerChange::Lend { .. }) => Ok(change),
    }
}

/// The change `change`, a [`LayerChange::Read`] naming a part of a static ability of
/// `source`, makes, its amounts read now by `by`, which reads the ability, and of `member`, the permanent it changes, for one that reads each
/// ([`static_ability::reads_each`]): a characteristic-defining power ([CR 613.4a]): "Layer 7a: Effects from
/// characteristic-defining abilities that define power and/or toughness are applied", or a
/// base power and toughness ([CR 613.4b]): "Layer 7b: Effects that set power and/or
/// toughness to a specific number or value are applied." The layers before are done for
/// every permanent by now, so a count sees each one's final types and controller.
///
/// [CR 613.4a]: https://yawgatog.com/resources/magic-rules/#R6134a
/// [CR 613.4b]: https://yawgatog.com/resources/magic-rules/#R6134b
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads a static ability by the card, face and place its layer change recorded"
)]
fn read<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    source: L::Card,
    change: LayerChange<L>,
    by: Option<Reader>,
    member: Option<L::Slot>,
) -> Result<LayerChange<L>, Full> {
    let LayerChange::Read {
        face,
        ability,
        part,
        ..
    } = change
    else {
        unreachable!("only a part whose amounts the layers read is read");
    };
    let said_by = &t.def(source).face(face).abilities[ability.index()];
    let (Some(spec), Some(by)) = (said_by.layer(), by) else {
        unreachable!("a static ability's part names its ability and its controller");
    };
    let number = |amount| {
        let value = defined(s, t, amount, by, member)?;
        <L::Pt as vellum_kernel::Number>::try_from_usize(value).ok_or(Full::here())
    };
    Ok(match spec.modifications[usize::from(part)] {
        Modification::SetPower(power) => LayerChange::DefinedPower(number(power)?),
        Modification::SetPt(power, toughness) => {
            LayerChange::DefinedPt(number(power)?, number(toughness)?)
        }
        Modification::SetBasePt(power, toughness) => {
            LayerChange::SetBasePt(number(power)?, number(toughness)?)
        }
        Modification::ModifyPtBy(power, toughness) => {
            LayerChange::ModifyPt(number(power)?, number(toughness)?)
        }
        Modification::Control
        | Modification::AddTypes(_)
        | Modification::AddSupertypes(_)
        | Modification::RemoveTypes(_)
        | Modification::SetTypes(_)
        | Modification::AddSubtypeWord(_)
        | Modification::SetSubtypeWord(_)
        | Modification::SetLandTypeWords(_)
        | Modification::AddKeywords(_)
        | Modification::Grant(_)
        | Modification::ModifyPt(..)
        | Modification::LoseAllAbilities
        | Modification::LoseAbility(_)
        | Modification::SetColorWords(_)
        | Modification::AddColorWords(_)
        | Modification::AddChosenColor
        | Modification::SwitchPt
        | Modification::AddProtection(_)
        | Modification::GrantEscape
        | Modification::GrantRetrace
        | Modification::AddEveryCreatureType
        | Modification::Lend(_) => {
            unreachable!("the layers read the amounts of a part that has some")
        }
    })
}

/// Applies one change to the permanent at battlefield index `i`. [`Full`] if it removes an
/// ability the permanent's mask has no place for ([`AbilityMask`]): all the abilities of a
/// face with more than the mask is wide, or one past its width.
#[allow(
    clippy::disallowed_methods,
    reason = "the layers read a permanent's printed face up, by each ability's place on it"
)]
pub(super) fn apply<L: Layout>(
    s: &mut Rederive<'_, L>,
    t: &GameTable,
    i: usize,
    change: LayerChange<L>,
) -> Result<(), Full> {
    match change {
        LayerChange::LoseAllAbilities | LayerChange::SetLandTypes(_)
            if s.definition(s.battlefield()[i]).face(t).abilities.len() > L::AbilityMask::WIDTH =>
        {
            return Err(Full::here());
        }
        LayerChange::LoseAbility(ability) => {
            let d = &mut s.results()[i];
            d.lost = d.lost.with(ability).ok_or(Full::here())?;
            return Ok(());
        }
        LayerChange::Control(_)
        | LayerChange::AddTypes(_)
        | LayerChange::AddSupertypes(_)
        | LayerChange::RemoveTypes(_)
        | LayerChange::SetTypes(_)
        | LayerChange::AddSubtype(_)
        | LayerChange::SetLandTypes(_)
        | LayerChange::AddKeywords(_)
        | LayerChange::Grant(..)
        | LayerChange::SetColors(_)
        | LayerChange::AddColors(_)
        | LayerChange::LoseAllAbilities
        | LayerChange::DefinedPower(_)
        | LayerChange::SetBasePt(..)
        | LayerChange::ModifyPt(..)
        | LayerChange::SwitchPt
        | LayerChange::Read { .. }
        | LayerChange::SetSubtype(_)
        | LayerChange::DefinedPt(..)
        | LayerChange::AddProtection(_)
        | LayerChange::GrantEscape
        | LayerChange::GrantRetrace
        | LayerChange::AddEveryCreatureType
        | LayerChange::Lend { .. } => {}
    }
    modify(t, s.results(), i, change)
}

/// Applies one change that reads nothing but the permanent it changes to the permanent at
/// battlefield index `i`.
///
/// Out of line, as it was before it was generic over the layout: most recomputes apply
/// nothing, and inlined into the recompute it costs the rollout benchmark 0.07% of its
/// instructions.
#[inline(never)]
fn modify<L: Layout>(
    t: &GameTable,
    derived: &mut [Derived<L>],
    i: usize,
    change: LayerChange<L>,
) -> Result<(), Full> {
    let d = &mut derived[i];
    match change {
        // CR 613.1b: "Layer 2: Control-changing effects are applied."
        LayerChange::Control(player) => d.controller = player,
        // CR 613.1d: "Layer 4: Type-changing effects are applied. These include effects that
        // change an object's card type, subtype, and/or supertype."
        LayerChange::AddTypes(types) => d.types = d.types.union(types),
        LayerChange::AddSupertypes(set) => d.supertypes = d.supertypes.union(set),
        // CR 205.1a: "Some effects set an object's card type. In most such cases, the new
        // card type(s) replaces any existing card types. ... If an object's card type is
        // removed, the subtypes correlated with that card type will remain if they are also
        // the subtypes of a card type the object currently has; otherwise, they are also
        // removed".
        LayerChange::RemoveTypes(types) => {
            d.types = d.types.minus(types);
            d.subtypes = d.subtypes.of_types(t.subtypes(), d.types);
        }
        LayerChange::SetTypes(types) => {
            d.types = types;
            d.subtypes = d.subtypes.of_types(t.subtypes(), types);
        }
        // CR 305.7: "If a land gains one or more land types in addition to its own, it keeps
        // its land types and rules text, and it gains the new land types and mana
        // abilities." A basic land type it already has gives it nothing more.
        LayerChange::AddSubtype(subtype) => {
            if let Some(basic) = BasicLandTypes::of_subtype(subtype)
                && d.types.intersects(Types::LAND)
                && !d.subtypes.contains(t.subtypes(), subtype)
            {
                d.keywords = d.keywords.union(basic.mana());
            }
            d.subtypes = d.subtypes.with(t.subtypes(), subtype);
        }
        // see CR 205.3d: "An object can’t gain a subtype that doesn’t correspond to one of that
        // object’s types." A creature or kindred gains every creature type, as changeling
        // gives a card (see CR 702.73a): "“Changeling” means “This object is every creature
        // type.”"
        LayerChange::AddEveryCreatureType => {
            if d.types.intersects(Types::CREATURE.union(Types::KINDRED)) {
                d.subtypes = d.subtypes.with_every_creature_type();
            }
        }
        // CR 205.1a: "when an effect sets one or more of an object's subtypes, the new
        // subtype(s) replaces any existing subtypes from the appropriate set (creature types,
        // land types, artifact types, enchantment types, planeswalker types, or spell types)."
        LayerChange::SetSubtype(subtype) => {
            let kept = d.subtypes.without_types(t.subtypes(), subtype.card_type());
            d.subtypes = kept.with(t.subtypes(), subtype);
        }
        // CR 305.7: "If an effect sets a land's subtype to one or more of the basic land
        // types, the land no longer has its old land type. It loses all abilities generated
        // from its rules text, its old land types, and any copiable effects affecting that
        // land, and it gains the appropriate mana ability for each new basic land type." Its
        // other subtypes, a land creature's creature types, stay. In layer 4 no effect has
        // granted it anything yet, so all it has is its rules text's and what a copy effect's
        // exception gave it in layer 1, kept with the granted ones (`State::copy_grants`).
        LayerChange::SetLandTypes(types) => {
            d.granted = L::AbilityMask::default();
            let mut subtypes = d
                .subtypes
                .of_types(t.subtypes(), d.types.minus(Types::LAND));
            for subtype in types.subtypes() {
                subtypes = subtypes.with(t.subtypes(), subtype);
            }
            d.subtypes = subtypes;
            d.lost = L::AbilityMask::ALL;
            d.keywords = types.mana();
        }
        // CR 613.1f: "Layer 6: Ability-adding effects, keyword counters, ability-removing
        // effects, and effects that say an object can't have an ability are applied."
        LayerChange::AddKeywords(k) => d.keywords = d.keywords.union(k),
        LayerChange::AddProtection(colors) => d.protection = d.protection.union(colors),
        // see CR 702.138a: escape "functions while the card with escape is in a player's
        // graveyard", so a permanent that has it gets nothing a rule reads.
        // Retrace, like escape, functions only while the card is in a graveyard (see
        // CR 702.81a).
        LayerChange::GrantEscape | LayerChange::GrantRetrace => {}
        LayerChange::Grant(..) | LayerChange::Lend { .. } => {
            unreachable!("applied by `apply_to_members`")
        }
        // CR 613.1e: "Layer 5: Color-changing effects are applied."
        LayerChange::SetColors(colors) => d.colors = colors,
        LayerChange::AddColors(colors) => d.colors = d.colors.union(colors),
        // CR 613.1f: an ability-removing effect removes the abilities it has now: its
        // face's and those granted by effects applied before it in timestamp order. An
        // effect applied after it still adds its own.
        LayerChange::LoseAllAbilities => {
            d.lost = L::AbilityMask::ALL;
            d.keywords = Keywords::NONE;
            d.protection = Colors::NONE;
            d.granted = L::AbilityMask::default();
        }
        LayerChange::LoseAbility(_) => unreachable!("applied by `apply`"),
        // CR 613.4a: "Layer 7a: Effects from characteristic-defining abilities that define
        // power and/or toughness are applied."
        LayerChange::DefinedPower(power) => d.power = power,
        // The same in layer 7a, and CR 613.4b: "Layer 7b: Effects that set power and/or
        // toughness to a specific number or value are applied."
        LayerChange::DefinedPt(power, toughness) | LayerChange::SetBasePt(power, toughness) => {
            d.power = power;
            d.toughness = toughness;
        }
        LayerChange::ModifyPt(p, t) => {
            use vellum_kernel::Number as _;
            d.power = d.power.checked_add(p).ok_or(Full::here())?;
            d.toughness = d.toughness.checked_add(t).ok_or(Full::here())?;
        }
        // CR 613.4d: "Layer 7d: Effects that switch a creature's power and toughness are
        // applied."
        LayerChange::SwitchPt => {
            let (power, toughness) = (d.power, d.toughness);
            d.power = toughness;
            d.toughness = power;
        }
        LayerChange::Read { .. } => unreachable!("settled by `apply_to_members`"),
    }
    Ok(())
}

/// An amount from the perspective of `by` reads the types and controllers left by layers 2 to 6.
/// "Its mana value" reads `member` (see [CR 202.3]): "The mana value of an object is a number equal
/// to the total amount of mana in its mana cost, regardless of color." No layer changes it.
/// The card table admits only amounts supported by `static_ability::read_amounts`.
///
/// [CR 202.3]: https://yawgatog.com/resources/magic-rules/#R2023
#[allow(clippy::too_many_lines)] // One arm per amount the layers read.
fn defined<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    amount: &Amount,
    by: Reader,
    member: Option<L::Slot>,
) -> Result<usize, Full> {
    Ok(match *amount {
        Amount::Fixed(n) => usize::from(n),
        Amount::Times(n, amount) => usize::from(n)
            .checked_mul(defined(s, t, amount, by, member)?)
            .ok_or(Full::here())?,
        Amount::ManaValue(Objects::Those) => {
            let Some(member) = member else {
                unreachable!("a part that reads each permanent is read for each");
            };
            usize::try_from(s.mana_value(t, member)).map_err(|_| Full::here())?
        }
        Amount::Plus(n, amount) => defined(s, t, amount, by, member)?
            .checked_add(usize::from(n))
            .ok_or(Full::here())?,
        Amount::DividedBy { of, by: divisor } => {
            defined(s, t, of, by, member)? / usize::from(divisor)
        }
        Amount::Half { of, round_up } => {
            let whole = defined(s, t, of, by, member)?;
            if round_up {
                whole.div_ceil(2)
            } else {
                whole / 2
            }
        }
        Amount::Count(&Objects::All {
            zone: Zone::Battlefield,
            filter,
        }) => {
            if s.has_stacks() {
                let battlefield = s.battlefield();
                (0..battlefield.len())
                    .filter(|&i| passes(s, t, filter, i, by))
                    .fold(0usize, |acc, i| {
                        let mult =
                            usize::try_from(s.multiplicity(battlefield[i])).unwrap_or(usize::MAX);
                        acc.saturating_add(mult)
                    })
            } else {
                (0..s.battlefield().len())
                    .filter(|&i| passes(s, t, filter, i, by))
                    .count()
            }
        }
        Amount::Count(objects) => s.cards_in_graveyard_scope(
            GraveyardScope::of(objects).expect("card table checks graveyard amounts"),
            Some(by.you),
        ),
        Amount::CardTypesAmong(objects) => s.card_types_in_graveyard_scope(
            t,
            GraveyardScope::of(objects).expect("card table checks graveyard amounts"),
            Some(by.you),
        ),
        Amount::Devotion {
            players: crate::card::Players::You,
            colors,
        } => devotion(s, t, colors, by.you),
        // "For each +1/+1 counter on this Equipment": the counters on the permanent with the
        // ability, which no layer changes.
        Amount::Counters(Objects::This, kind) => {
            use vellum_kernel::Number as _;
            let Some(at) = by.at else {
                unreachable!("the card table refuses an emblem's ability that counts counters");
            };
            usize::try_from(s.counters_of(s.battlefield()[at], kind).to_i64()).unwrap_or(0)
        }
        // An X/X token's characteristic-defining ability reads the X it remembers from the
        // effect that created it (`Ability::sized_by_x`), which the card table admits only for
        // the permanent itself.
        Amount::X => {
            let Some(at) = by.at else {
                unreachable!("the card table admits X only in a permanent's own definition");
            };
            usize::try_from(vellum_kernel::UnsignedNumber::to_u64(
                s.x_of(s.battlefield()[at]),
            ))
            .map_err(|_| Full::here())?
        }
        Amount::ThatMany
        | Amount::Carried
        | Amount::ThoseOf(_)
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
        | Amount::Party(_) => {
            unreachable!("the card table refuses an amount the layers cannot read")
        }
    })
}

/// The devotion to `colors` of `you`, the controller after layer 2 of the permanent whose
/// ability reads it (see CR 700.5): the symbols of those colors in the mana costs of the
/// permanents `you` control as the layers so far left them, each cost after copy effects,
/// which apply before every layer (see CR 700.5a). A stack of tokens counts each token.
pub(super) fn devotion<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    colors: Colors,
    you: Seat,
) -> usize {
    s.battlefield()
        .iter()
        .zip(s.rows())
        .filter(|(_, row)| row.controller == you)
        .map(|(&slot, _)| {
            let symbols = devotion_symbols(s.copiable(slot).mana_cost(t), colors);
            let each = usize::try_from(symbols).unwrap_or(usize::MAX);
            each.saturating_mul(usize::try_from(s.multiplicity(slot)).unwrap_or(usize::MAX))
        })
        .fold(0, usize::saturating_add)
}

/// Layer 7c's counters ([CR 613.4c]): "Effects and counters that modify power and/or
/// toughness (but don't set power and/or toughness to a specific number or value) are
/// applied." Additions commute, so they follow the layer's effects.
///
/// [CR 613.4c]: https://yawgatog.com/resources/magic-rules/#R6134c
#[inline]
pub(super) fn counters<L: Layout>(s: &mut Rederive<'_, L>) -> Result<(), Full> {
    use vellum_kernel::Number as _;
    for i in 0..s.battlefield().len() {
        let c = s.object(s.battlefield()[i]).counters();
        if c.plus_one == c.minus_one {
            continue;
        }
        let d = &mut s.results()[i];
        let delta = c.plus_one.to_i64() - c.minus_one.to_i64();
        let adjust = |v: L::Pt| v.to_i64().checked_add(delta).and_then(L::Pt::try_from_i64);
        d.power = adjust(d.power).ok_or(Full::here())?;
        d.toughness = adjust(d.toughness).ok_or(Full::here())?;
    }
    Ok(())
}
