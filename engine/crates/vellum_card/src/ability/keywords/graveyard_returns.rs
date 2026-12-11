//! Keyword abilities that bring a card or a copy of it back from where it went: unearth,
//! eternalize and embalm from a graveyard, and rebound, which exiles a spell cast from the hand
//! as it resolves so that its owner may cast it again at their next upkeep.

use crate::characteristics::{Colors, Keywords, Subtype};
use crate::continuous::{Duration, Modification};
use crate::cost::{Cost, CostAction, CostPart};
use crate::effect::build::{create_copy_except, delay_with, exile, may_cast_free};
use crate::effect::{CopyChange, CopyException, Effect, KeywordEffect, Objects, Players};
use crate::ids::{TurnStep, ZoneSet};
use crate::index::{AbilityIx, ExceptIx};
use crate::mana::ManaCost;
use crate::trigger::Trigger;
use crate::words::ColorWords;
use crate::{Ability, AbilityKind, Behavior, Face, Timing};

use super::OfKind;

/// When rebound's delayed ability triggers: "at the beginning of your next upkeep".
pub(crate) static REBOUND_TRIGGER: Trigger = Trigger::step(TurnStep::Upkeep, Players::You).next();

/// What rebound's delayed ability does: "you may cast this card from exile without paying its
/// mana cost". The card is the one the spell became in exile, which the ability carries.
static REBOUND_CAST: Effect = may_cast_free(Players::You, Objects::Carried);

/// The most abilities a face lists before unearth's delayed exile: the index
/// [`Ability::unearth`] takes runs from 0 to this.
pub const UNEARTH_EXILE_MOST: u8 = 7;

/// The most copy exceptions a face lists before embalm's or eternalize's: the index
/// [`Ability::embalm`] and [`Ability::eternalize`] take runs from 0 to this.
pub const RETURN_EXCEPT_MOST: u8 = 3;

/// When unearth's delayed exile triggers: "at the beginning of the next end step".
pub(crate) static UNEARTH_EXILE_TRIGGER: Trigger =
    Trigger::step(TurnStep::End, Players::EachPlayer).next();

/// What unearth's delayed ability does: "Exile it", the permanent it carries, which is gone
/// if it left the battlefield and came back as a new object (see CR 400.7).
static UNEARTH_EXILE: Effect = exile(Objects::Carried);

/// "It gains haste."
static HASTE: [Modification; 1] = [Modification::AddKeywords(Keywords::HASTE)];

/// "If it would leave the battlefield, exile it instead of putting it anywhere else."
static EXILED_IF_IT_LEAVES: KeywordEffect = KeywordEffect::ExiledIfItLeaves(Objects::Those);

/// Unearth's instructions by the index of its delayed exile: return the card, give it haste,
/// exile it instead if it would leave, and create the delayed exile carrying it.
static UNEARTH_STEPS: [[Effect; 4]; UNEARTH_EXILE_MOST as usize + 1] = {
    let mut steps = [unearth_steps(0); UNEARTH_EXILE_MOST as usize + 1];
    let mut i = 1;
    while i <= UNEARTH_EXILE_MOST {
        steps[i as usize] = unearth_steps(i);
        i += 1;
    }
    steps
};

/// [`UNEARTH_STEPS`] as one instruction each.
static UNEARTH_EFFECTS: [Effect; UNEARTH_EXILE_MOST as usize + 1] = {
    let mut effects = [Effect::Sequence(&UNEARTH_STEPS[0]); UNEARTH_EXILE_MOST as usize + 1];
    let mut i = 1;
    while i <= UNEARTH_EXILE_MOST as usize {
        effects[i] = Effect::Sequence(&UNEARTH_STEPS[i]);
        i += 1;
    }
    effects
};

/// The steps of [`UNEARTH_STEPS`] whose delayed exile is the face's ability at `exile`.
const fn unearth_steps(exile: u8) -> [Effect; 4] {
    [
        Effect::ReturnToBattlefield(Objects::This),
        Effect::Modify {
            objects: Objects::Those,
            modifications: &HASTE,
            duration: Duration::Indefinite,
        },
        Effect::Keyword(&EXILED_IF_IT_LEAVES),
        delay_with(exile, Objects::Those),
    ]
}

/// Embalm's and eternalize's cost after its mana: "Exile this card from your graveyard".
static EXILE_THIS: [CostPart; 1] = [CostPart::This(CostAction::Exile)];

/// Embalm's and eternalize's instruction by the index of its copy exception: "Create a token
/// that's a copy of it, except ...".
static RETURN_COPIES: [Effect; RETURN_EXCEPT_MOST as usize + 1] = {
    let mut effects = [create_copy_except(Players::You, Objects::This, ExceptIx::new(0));
        RETURN_EXCEPT_MOST as usize + 1];
    let mut i = 1;
    while i <= RETURN_EXCEPT_MOST {
        effects[i as usize] = create_copy_except(Players::You, Objects::This, ExceptIx::new(i));
        i += 1;
    }
    effects
};

/// Eternalize's copy exception ([CR 702.129a]): "except it's black, it's 4/4, it has no mana
/// cost, and it's a Zombie in addition to its other types." A face with eternalize lists it in
/// [`crate::Face::excepts`] at the index [`Ability::eternalize`] names.
///
/// [CR 702.129a]: https://yawgatog.com/resources/magic-rules/#R702129a
pub static ETERNALIZED: CopyException = CopyException(&[
    CopyChange::Colors(ColorWords::new(Colors::BLACK)),
    CopyChange::PowerToughness(4, 4),
    CopyChange::WithoutManaCost,
    CopyChange::AddSubtype(Subtype::Zombie),
]);

/// Embalm's copy exception ([CR 702.128a]): "except it's white, it has no mana cost, and it's
/// a Zombie in addition to its other types." A face with embalm lists it in
/// [`crate::Face::excepts`] at the index [`Ability::embalm`] names.
///
/// [CR 702.128a]: https://yawgatog.com/resources/magic-rules/#R702128a
pub static EMBALMED: CopyException = CopyException(&[
    CopyChange::Colors(ColorWords::new(Colors::WHITE)),
    CopyChange::WithoutManaCost,
    CopyChange::AddSubtype(Subtype::Zombie),
]);

/// Which of the two keywords that exile a card to copy it an ability is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraveyardCopy {
    /// Embalm ([`Ability::embalm`]).
    Embalm,
    /// Eternalize ([`Ability::eternalize`]).
    Eternalize,
}

impl Ability {
    /// Unearth [cost] ([CR 702.84a]): "[Cost]: Return this card from your graveyard to the
    /// battlefield. It gains haste. Exile it at the beginning of the next end step. If it would
    /// leave the battlefield, exile it instead of putting it anywhere else. Activate only as a
    /// sorcery."
    ///
    /// `exile` is the index on the same face of [`Ability::unearth_exile`], the delayed ability
    /// that exiles the permanent at the next end step, as Sneak Attack lists its delayed
    /// sacrifice. It runs from 0 to [`UNEARTH_EXILE_MOST`]. The replacement is an Effects-store
    /// entry on the returned permanent, so a permanent that leaves and comes back is a new
    /// object without it, and the delayed ability no longer finds it (see CR 400.7). Dregscape
    /// Zombie, Hellspark Elemental and Priest of Fell Rites have it.
    ///
    /// [CR 702.84a]: https://yawgatog.com/resources/magic-rules/#R70284a
    pub const fn unearth(cost: ManaCost, exile: u8) -> Ability {
        assert!(
            exile <= UNEARTH_EXILE_MOST,
            "unearth's exile index runs from 0 to 7"
        );
        Ability::activated(Cost::mana(cost))
            .in_zones(ZoneSet::GRAVEYARD)
            .as_a_sorcery()
            .effect(&UNEARTH_EFFECTS[exile as usize])
    }

    /// Unearth's delayed ability ([CR 702.84a]): "Exile it at the beginning of the next end
    /// step." It carries the permanent unearth returned, and says nothing of its own: the
    /// keyword line says it.
    ///
    /// [CR 702.84a]: https://yawgatog.com/resources/magic-rules/#R70284a
    pub const fn unearth_exile() -> Ability {
        Ability {
            of_kind: OfKind::UnearthExile,
            ..Ability::triggered(&UNEARTH_EXILE_TRIGGER).effect(&UNEARTH_EXILE)
        }
    }

    /// Whether this is unearth's delayed ability ([`Ability::unearth_exile`]).
    pub const fn is_unearth_exile(&self) -> bool {
        matches!(self.of_kind, OfKind::UnearthExile)
    }

    /// The index of its delayed exile if this is unearth's activated ability
    /// ([`Ability::unearth`]): an activated ability of a graveyard card, at sorcery timing,
    /// that follows unearth's steps.
    pub const fn unearth_exile_index(&self) -> Option<AbilityIx> {
        let zones = self.zones();
        let shape = matches!(self.kind(), AbilityKind::Activated)
            && zones.includes(ZoneSet::GRAVEYARD)
            && ZoneSet::GRAVEYARD.includes(zones)
            && matches!(self.timing(), Timing::Sorcery)
            && self.cost().parts().is_empty();
        if !shape {
            return None;
        }
        let Behavior::Data(Effect::Sequence(
            [
                Effect::ReturnToBattlefield(Objects::This),
                Effect::Modify {
                    objects: Objects::Those,
                    modifications: [Modification::AddKeywords(Keywords::HASTE)],
                    duration: Duration::Indefinite,
                },
                Effect::Keyword(KeywordEffect::ExiledIfItLeaves(Objects::Those)),
                Effect::Delay {
                    ability,
                    carrying: None,
                    object: Some(Objects::Those),
                },
            ],
        )) = self.body()
        else {
            return None;
        };
        Some(*ability)
    }

    /// Embalm [cost] ([CR 702.128a]): "[Cost], Exile this card from your graveyard: Create a
    /// token that's a copy of this card, except it's white, it has no mana cost, and it's a
    /// Zombie in addition to its other types. Activate only as a sorcery."
    ///
    /// The face lists [`EMBALMED`] in [`crate::Face::excepts`] at `except`, which runs from 0
    /// to [`RETURN_EXCEPT_MOST`]. The copy is of the card as it is in exile, its printed
    /// values (see CR 707.2), since the cost moved it there before the ability resolves.
    /// Sacred Cat, Anointer Priest and Aven Initiate have it.
    ///
    /// [CR 702.128a]: https://yawgatog.com/resources/magic-rules/#R702128a
    pub const fn embalm(cost: ManaCost, except: u8) -> Ability {
        Ability::exile_to_copy(cost, except)
    }

    /// Eternalize [cost] ([CR 702.129a]): "[Cost], Exile this card from your graveyard: Create
    /// a token that's a copy of this card, except it's black, it's 4/4, it has no mana cost,
    /// and it's a Zombie in addition to its other types. Activate only as a sorcery."
    ///
    /// The face lists [`ETERNALIZED`] in [`crate::Face::excepts`] at `except`, as
    /// [`Ability::embalm`] lists its exception. Champion of Wits, Earthshaker Khenra and
    /// Timeless Witness have it.
    ///
    /// [CR 702.129a]: https://yawgatog.com/resources/magic-rules/#R702129a
    pub const fn eternalize(cost: ManaCost, except: u8) -> Ability {
        Ability::exile_to_copy(cost, except)
    }

    /// The activated ability embalm and eternalize share, which the exception it names tells
    /// apart.
    const fn exile_to_copy(cost: ManaCost, except: u8) -> Ability {
        assert!(
            except <= RETURN_EXCEPT_MOST,
            "embalm's and eternalize's exception index runs from 0 to 3"
        );
        Ability::activated(Cost::of(cost, &EXILE_THIS))
            .in_zones(ZoneSet::GRAVEYARD)
            .as_a_sorcery()
            .effect(&RETURN_COPIES[except as usize])
    }

    /// Whether this is embalm or eternalize on `face`, and which: an activated ability of a
    /// graveyard card, at sorcery timing, that exiles its card to create one copy of it with
    /// the face's [`EMBALMED`] or [`ETERNALIZED`] exception, told apart by whether the
    /// exception sets power and toughness.
    pub fn graveyard_copy(&self, face: &Face) -> Option<GraveyardCopy> {
        if self.kind() != AbilityKind::Activated
            || self.zones() != ZoneSet::GRAVEYARD
            || self.timing() != Timing::Sorcery
            || self.cost().parts() != EXILE_THIS.as_slice()
        {
            return None;
        }
        let Behavior::Data(Effect::CreateCopies {
            player: Players::You,
            of: Objects::This,
            count: crate::effect::Amount::Fixed(1),
            except: Some(except),
        }) = self.body()
        else {
            return None;
        };
        match face.excepts.get(except.index())?.0 {
            [
                CopyChange::Colors(colors),
                CopyChange::PowerToughness(4, 4),
                CopyChange::WithoutManaCost,
                CopyChange::AddSubtype(Subtype::Zombie),
            ] if *colors == ColorWords::new(Colors::BLACK) => Some(GraveyardCopy::Eternalize),
            [
                CopyChange::Colors(colors),
                CopyChange::WithoutManaCost,
                CopyChange::AddSubtype(Subtype::Zombie),
            ] if *colors == ColorWords::new(Colors::WHITE) => Some(GraveyardCopy::Embalm),
            _ => None,
        }
    }

    /// Rebound ([CR 702.88a]): "Rebound appears on some instants and sorceries. It represents
    /// a static ability that functions while the spell is on the stack and may create a
    /// delayed triggered ability. 'Rebound' means 'If
    /// this spell was cast from your hand, instead of putting it into your graveyard as it
    /// resolves, exile it and, at the beginning of your next upkeep, you may cast this card
    /// from exile without paying its mana cost.'"
    ///
    /// The ability is the delayed triggered ability the replacement creates, carrying the card
    /// it exiled, and the rules exile the spell as it resolves when its face has one. A spell
    /// with two is exiled once, and one delayed ability is created ([CR 702.88c]): "Multiple
    /// instances of rebound on the same spell are redundant." Its trigger is always
    /// [`REBOUND_TRIGGER`], which [`Ability::trigger`] returns. Staggershock, Distortion Strike
    /// and Ephemerate have it.
    ///
    /// [CR 702.88a]: https://yawgatog.com/resources/magic-rules/#R70288a
    /// [CR 702.88c]: https://yawgatog.com/resources/magic-rules/#R70288c
    pub const fn rebound() -> Ability {
        Ability {
            of_kind: OfKind::Rebound,
            ..Ability::triggered(&REBOUND_TRIGGER).effect(&REBOUND_CAST)
        }
    }

    /// Whether this is rebound's delayed ability ([`Ability::rebound`]).
    pub const fn is_rebound(&self) -> bool {
        matches!(self.of_kind, OfKind::Rebound)
    }
}
